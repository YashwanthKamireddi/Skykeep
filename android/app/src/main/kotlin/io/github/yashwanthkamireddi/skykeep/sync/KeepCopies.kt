package io.github.yashwanthkamireddi.skykeep.sync

import android.content.ContentResolver
import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.SystemClock
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.io.File
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.DItem
import uniffi.quince_mobile.KCopy
import uniffi.quince_mobile.KKind
import uniffi.quince_mobile.KPhoto
import uniffi.quince_mobile.PSize

/**
 * Copies kept where other apps see them (#590), as iCloud for Windows keeps them on a PC, when
 * the person turns them on (off by default): each photo's and film's original in
 * Pictures/Skykeep, where the gallery and every app's picker find it, and each iCloud Drive file
 * in Download/Skykeep, in its folders. Written through MediaStore as this app's own files, so no
 * storage permission is asked for.
 *
 * Kept up to date as iCloud changes: new photos after each Photos sync, Drive gone through every
 * few hours (Drive has no sync of its own here), a file changed in iCloud written again in
 * place, one moved or renamed moved with it. Never deleted from here: a copy stays when its photo
 * or file is deleted in iCloud, and one the person deletes on the phone is not made again (until
 * the setting is turned off and on, which brings every missing copy back). The engine keeps the
 * record of what was copied where (keep.rs), so nothing is copied twice.
 *
 * Its own WorkManager work, on Wi-Fi (or any unmetered network), never with the battery or
 * storage low, and never filling the phone: it stops with [SPARE_BYTES] still free. A run stops
 * after [BUDGET_MS], inside Android's ten minutes for a job, and the next carries on.
 */
object KeepCopies {
  private const val PREFS = "keep-copies"

  /** How long one run copies before it hands over to the next. */
  private const val BUDGET_MS = 9L * 60 * 1000

  /** How often a run comes on its own: iCloud Drive is gone through at most this often. */
  private const val EVERY_HOURS = 6L

  /** Room always left free on the phone: copies stop before they would take it. */
  private const val SPARE_BYTES = 2L shl 30

  /** Where the copies go, as MediaStore names folders. */
  private val PICTURES = "${android.os.Environment.DIRECTORY_PICTURES}/Skykeep/"
  private val DOWNLOADS = "${android.os.Environment.DIRECTORY_DOWNLOADS}/Skykeep/"

  private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

  private fun key(kind: KKind) = if (kind == KKind.PHOTOS) "photos" else "drive"

  fun on(context: Context, kind: KKind) = prefs(context).getBoolean(key(kind), false)

  /**
   * Turned on or off. Turned on, every copy the record has that is no longer on the phone is let
   * go of first, so the run makes it again: turning it on means every copy is there.
   */
  fun set(context: Context, kind: KKind, on: Boolean) {
    prefs(context).edit().putBoolean(key(kind), on).apply {
      if (on) putBoolean("recheck-${key(kind)}", true).putLong("drive-walked", 0)
    }.commit()
    schedule(context)
    if (on) Work.scope.launch { now(context) }
  }

  /** Why copying stopped, when the phone is too full to go on; null otherwise. */
  fun full(context: Context) = prefs(context).getBoolean("full", false)

  /** The signed-in account's tag, from its phone account: what the work is named for. */
  private fun tag(context: Context): String? = currentAccount(context)?.let { Work.tagOf(context, it) }

  private fun constraints() = Constraints.Builder()
    .setRequiredNetworkType(NetworkType.UNMETERED)
    .setRequiresBatteryNotLow(true)
    .setRequiresStorageNotLow(true)
    .build()

  /** The work made to match the settings: a run every few hours while either is on; none when both are off. */
  fun schedule(context: Context) {
    val tag = tag(context) ?: return
    val manager = WorkManager.getInstance(context)
    if (!on(context, KKind.PHOTOS) && !on(context, KKind.DRIVE)) {
      for (kind in listOf("keep-copies", "keep-copies-every")) manager.cancelUniqueWork(Work.name(kind, tag))
      return
    }
    val every = PeriodicWorkRequestBuilder<KeepCopiesWorker>(EVERY_HOURS, TimeUnit.HOURS)
      .setInputData(workDataOf("tag" to tag))
      .setConstraints(constraints())
      .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 1, TimeUnit.MINUTES)
      .addTag(Work.accountTag(tag))
      .build()
    manager.enqueueUniquePeriodicWork(Work.name("keep-copies-every", tag), ExistingPeriodicWorkPolicy.UPDATE, every)
  }

  /** A run as soon as the conditions allow (after a Photos sync, a setting turned on), once more after one running now. */
  suspend fun now(context: Context) {
    if (!on(context, KKind.PHOTOS) && !on(context, KKind.DRIVE)) return
    val tag = tag(context) ?: return
    val request = OneTimeWorkRequestBuilder<KeepCopiesWorker>()
      .setInputData(workDataOf("tag" to tag))
      .setConstraints(constraints())
      .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 1, TimeUnit.MINUTES)
      .addTag(Work.accountTag(tag))
      .build()
    Work.enqueueOnceMore(context, Work.name("keep-copies", tag), request)
  }

  /** One run at a time, whichever work started it. */
  internal val lane = Mutex()

  /** How a run ended. */
  enum class Ended {
    /** Everything there is to copy is copied. */
    Done,

    /** Out of time, or Android asked the work to stop: the next run carries on. */
    More,

    /** Left Wi-Fi: carried on once back on it. */
    Offline,

    /** The phone is nearly full: nothing more until there is room (a later run looks again). */
    Full,
  }

  /** On a network that costs nothing per byte. */
  private fun unmetered(context: Context): Boolean {
    val cm = context.getSystemService(android.net.ConnectivityManager::class.java) ?: return false
    return cm.activeNetwork != null && !cm.isActiveNetworkMetered
  }

  private class Budget(val until: Long, val stopped: () -> Boolean, val online: () -> Boolean) {
    fun out() = SystemClock.elapsedRealtime() >= until || stopped()

    /**
     * Room for `size` more bytes (unknown: as much as a large photo) with [SPARE_BYTES] left over.
     * Counted twice: a copy is fetched whole into the cache before it goes into shared storage, so
     * both are on the phone at once — once only, a 4 GB film with 7 GB free ran the phone to 0.
     */
    fun room(size: Long?): Boolean {
      @Suppress("DEPRECATION")
      val free = android.os.StatFs(android.os.Environment.getExternalStorageDirectory().path).availableBytes
      return free - 2 * (size ?: (64L shl 20)) > SPARE_BYTES
    }

    /** Why the loop must stop before the next copy, or null to go on. */
    fun stop(size: Long?): Ended? = when {
      out() -> Ended.More
      !online() -> Ended.Offline
      !room(size) -> Ended.Full
      else -> null
    }
  }

  /**
   * One run: photos first (the newest first), then iCloud Drive when it is due. `online`: whether
   * copying may go on over the network the phone is on now.
   */
  fun run(context: Context, engine: AccountInterface, until: Long, stopped: () -> Boolean, online: () -> Boolean = { unmetered(context) }): Ended {
    // Copies a run killed part-way left in the cache: let go of before any new one is fetched.
    File(context.cacheDir, "keep").listFiles()?.forEach { it.delete() }
    // Each kind stops between copies once it is turned off, not at the end of a run of minutes.
    fun budget(kind: KKind) = Budget(until, { stopped() || !on(context, kind) }, online)
    val p = prefs(context)
    val photos = if (on(context, KKind.PHOTOS)) keepPhotos(context, engine, budget(KKind.PHOTOS)) else Ended.Done
    val drive = if (photos == Ended.Done && on(context, KKind.DRIVE)) keepDrive(context, engine, budget(KKind.DRIVE)) else photos
    p.edit().putBoolean("full", drive == Ended.Full).apply()
    return drive
  }

  /** The copies made here still on the phone, in `collection` under `folder`: each one's address, with where it is now. */
  private fun owned(resolver: ContentResolver, collection: Uri, folder: String): Map<String, Placed> {
    val out = HashMap<String, Placed>()
    resolver.query(
      collection,
      arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.MediaColumns.DISPLAY_NAME),
      "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?", arrayOf("$folder%"), null,
    )?.use { c ->
      while (c.moveToNext()) out[ContentUris.withAppendedId(collection, c.getLong(0)).toString()] = Placed(c.getString(1) ?: "", c.getString(2) ?: "")
    }
    return out
  }

  private data class Placed(val folder: String, val name: String)

  private val images get() = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
  private val videos get() = MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
  private val downloads get() = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)

  /** Copies the record has that the phone no longer does, let go of (once, after the setting is turned on). */
  private fun recheck(context: Context, engine: AccountInterface, kind: KKind, here: Set<String>) {
    val p = prefs(context)
    val flag = "recheck-${key(kind)}"
    if (!p.getBoolean(flag, false)) return
    val gone = engine.keepCopies(kind).filter { it.uri !in here }.map { it.item }
    if (gone.isNotEmpty()) engine.keepForget(kind, gone)
    p.edit().putBoolean(flag, false).apply()
  }

  private fun keepPhotos(context: Context, engine: AccountInterface, budget: Budget): Ended {
    val resolver = context.contentResolver
    recheck(context, engine, KKind.PHOTOS, owned(resolver, images, PICTURES).keys + owned(resolver, videos, PICTURES).keys)
    // Photos that couldn't be copied this run (no original at Apple, a moment's failure): left for the next.
    val skip = ArrayList<String>()
    while (true) {
      val due = engine.keepPhotosDue(25u, skip)
      if (due.isEmpty()) return Ended.Done
      for (photo in due) {
        budget.stop(photo.size)?.let { return it }
        val copied = try {
          copyPhoto(context, engine, photo)
        } catch (x: Exception) {
          if (!x.fromEngine() && x !is java.io.IOException && x !is IllegalStateException && x !is SecurityException) throw x
          android.util.Log.w("Skykeep", "A photo's copy wasn't made this time: ${x.javaClass.simpleName}")
          false
        }
        if (!copied) skip += photo.id
      }
    }
  }

  /** The photo's original fetched into the cache, then into Pictures/Skykeep, then recorded. */
  private fun copyPhoto(context: Context, engine: AccountInterface, photo: KPhoto): Boolean {
    val staged = staged(context, photo.id)
    try {
      if (!engine.photoFile(photo.id, PSize.ORIGINAL, staged.path)) return false
      val name = publicName(photo.name)
      val uri = insert(context.contentResolver, if (photo.video) videos else images, PICTURES, name, mimeOf(name, photo.video), staged, photo.takenAt * 1000)
      engine.keepDone(KKind.PHOTOS, photo.id, uri.toString(), staged.length(), null)
      return true
    } finally {
      staged.delete()
    }
  }

  /**
   * iCloud Drive gone through, folder by folder from the top, read fresh from Apple: each file
   * new to the phone copied, each changed in iCloud written again in place, each moved or
   * renamed moved with it. At most every few hours, unless the last walk was cut short.
   */
  private fun keepDrive(context: Context, engine: AccountInterface, budget: Budget): Ended {
    val p = prefs(context)
    val walked = p.getLong("drive-walked", 0)
    if (System.currentTimeMillis() - walked < TimeUnit.HOURS.toMillis(EVERY_HOURS) - TimeUnit.MINUTES.toMillis(15)) return Ended.Done
    val resolver = context.contentResolver
    val here = owned(resolver, downloads, DOWNLOADS)
    recheck(context, engine, KKind.DRIVE, here.keys)
    val records = engine.keepCopies(KKind.DRIVE).associateBy { it.item }
    // A walk cut short (out of time) goes on from the folders the last run read from Apple, kept
    // in the library: only those it never reached are asked for, not the whole Drive again.
    val resumed = p.getLong("drive-walk-started", 0) > walked
    if (!resumed) p.edit().putLong("drive-walk-started", System.currentTimeMillis()).apply()
    val folders = ArrayDeque(listOf(engine.driveRoot() to DOWNLOADS))
    while (folders.isNotEmpty()) {
      budget.stop(0)?.let { return it }
      val (folder, at) = folders.removeFirst()
      for (item in engine.driveChildren(folder, !resumed)) {
        if (item.folder) { folders += item.id to "$at${publicName(item.name)}/"; continue }
        budget.stop(item.size)?.let { return it }
        try {
          keepFile(context, engine, item, at, records[item.id], here)
        } catch (x: Exception) {
          if (!x.fromEngine() && x !is java.io.IOException && x !is IllegalStateException && x !is SecurityException) throw x
          android.util.Log.w("Skykeep", "A Drive file's copy wasn't made this time: ${x.javaClass.simpleName}")
        }
      }
    }
    p.edit().putLong("drive-walked", System.currentTimeMillis()).apply()
    return Ended.Done
  }

  /** One Drive file kept: copied when new, written again when changed in iCloud, moved when moved. */
  private fun keepFile(context: Context, engine: AccountInterface, item: DItem, at: String, kept: KCopy?, here: Map<String, Placed>) {
    val resolver = context.contentResolver
    val name = publicName(item.name)
    if (kept == null) {
      val staged = staged(context, item.id)
      try {
        engine.driveDownload(item.id, staged.path)
        val uri = insert(resolver, downloads, at, name, mimeOf(name, false), staged, null)
        engine.keepDone(KKind.DRIVE, item.id, uri.toString(), staged.length(), item.etag)
      } finally {
        staged.delete()
      }
      return
    }
    // Deleted on the phone by the person: left deleted.
    val placed = here[kept.uri] ?: return
    val uri = Uri.parse(kept.uri)
    if (kept.version != item.etag) {
      val staged = staged(context, item.id)
      try {
        engine.driveDownload(item.id, staged.path)
        resolver.openOutputStream(uri, "wt")?.use { out -> staged.inputStream().use { it.copyTo(out) } } ?: throw java.io.IOException("not writable")
        engine.keepDone(KKind.DRIVE, item.id, kept.uri, staged.length(), item.etag)
      } finally {
        staged.delete()
      }
    }
    if (placed.folder != at || placed.name != name) {
      resolver.update(uri, ContentValues().apply {
        put(MediaStore.MediaColumns.RELATIVE_PATH, at)
        put(MediaStore.MediaColumns.DISPLAY_NAME, name)
      }, null, null)
    }
  }

  /**
   * A name from iCloud (its owner's, or whoever shared it) made one plain, visible name in shared
   * storage: no slash, never hidden (a leading dot), never empty.
   */
  private fun publicName(name: String): String = DriveFiles.safeName(name).trimStart('.').ifEmpty { "file" }

  /** Where a copy is fetched to before it goes into shared storage: the app's cache, emptied after. */
  private fun staged(context: Context, id: String): File =
    File(context.cacheDir, "keep/${DriveFiles.keyOf(id)}").also { it.parentFile?.mkdirs(); it.delete() }

  private fun mimeOf(name: String, video: Boolean): String =
    MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase())
      ?: if (video) "video/quicktime" else "application/octet-stream"

  /**
   * `file` copied into `collection` at `folder` as `name`: hidden from other apps (pending) until
   * it is whole, so no app ever opens half a copy; taken away again if the copy fails.
   */
  private fun insert(resolver: ContentResolver, collection: Uri, folder: String, name: String, mime: String, file: File, takenMs: Long?): Uri {
    val uri = resolver.insert(collection, ContentValues().apply {
      put(MediaStore.MediaColumns.DISPLAY_NAME, name)
      put(MediaStore.MediaColumns.MIME_TYPE, mime)
      put(MediaStore.MediaColumns.RELATIVE_PATH, folder)
      put(MediaStore.MediaColumns.IS_PENDING, 1)
      takenMs?.let { put(MediaStore.MediaColumns.DATE_TAKEN, it) }
    }) ?: throw java.io.IOException("MediaStore made no entry")
    try {
      resolver.openOutputStream(uri, "w")?.use { out -> file.inputStream().use { it.copyTo(out) } } ?: throw java.io.IOException("not writable")
      resolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
      return uri
    } catch (x: Exception) {
      runCatching { resolver.delete(uri, null, null) }
      throw x
    }
  }
}

/** One run of keeping copies, for the account it was asked for only. */
class KeepCopiesWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
  override suspend fun doWork(): Result {
    val engine = io.github.yashwanthkamireddi.skykeep.Engine.account(applicationContext)
    // Signed out, or another Apple Account signed in since: nobody else's iCloud is copied here.
    val tag = inputData.getString("tag")
    if (tag == null || tag != engine.accountTag()) return Result.success()
    when (PhotoBackup.before(SessionEnded.ended(applicationContext, tag)) { withContext(Dispatchers.IO) { engine.ensureSession() } }) {
      PhotoBackup.Before.Send -> {}
      PhotoBackup.Before.Later -> return Result.retry()
      PhotoBackup.Before.Ended -> { SessionEnded.mark(applicationContext, tag); return Result.success() }
      PhotoBackup.Before.Stop -> return Result.success()
    }
    val until = SystemClock.elapsedRealtime() + 9L * 60 * 1000
    val ended = try {
      KeepCopies.lane.withLock {
        withContext(Dispatchers.IO) { KeepCopies.run(applicationContext, engine, until, { isStopped }) }
      }
    } catch (x: Exception) {
      // Apple out of reach mid-way (a Drive folder that couldn't be read): tried again later.
      if (!x.fromEngine()) throw x
      return Result.retry()
    }
    return when (ended) {
      KeepCopies.Ended.Done, KeepCopies.Ended.Full -> Result.success()
      KeepCopies.Ended.More -> { KeepCopies.now(applicationContext); Result.success() }
      KeepCopies.Ended.Offline -> Result.retry()
    }
  }
}
