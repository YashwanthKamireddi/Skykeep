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
import uniffi.quince_mobile.KKind
import uniffi.quince_mobile.KPhoto
import uniffi.quince_mobile.PSize

/**
 * Copies of photos kept where other apps see them (#590), as iCloud for Windows keeps them on a
 * PC, when the person turns them on (off by default): each photo's and film's original in
 * Pictures/Skykeep, where the gallery and every app's picker find it. Written through MediaStore
 * as this app's own files, so no storage permission is asked for.
 *
 * New photos are copied after each Photos sync. Never deleted from here: a copy stays when its
 * photo is deleted in iCloud, and one the person deletes on the phone is not made again (until
 * the setting is turned off and on, which brings every missing copy back). The engine keeps the
 * record of what was copied where (keep.rs), so nothing is copied twice.
 *
 * iCloud Drive files were once kept here too, in Download/Skykeep. That is gone: the Files app
 * already opens and saves them both ways (DriveProvider), and a one-way copy wrote over the
 * person's own edits. Copies made then are the person's files and stay where they are.
 *
 * Its own WorkManager work, on Wi-Fi (or any unmetered network), never with the battery or
 * storage low, and never filling the phone: it stops with [SPARE_BYTES] still free. A run stops
 * after nine minutes, inside Android's ten minutes for a job, and the next carries on.
 */
object KeepCopies {
  private const val PREFS = "keep-copies"

  /** How often a run comes on its own, for photos a run after a sync didn't reach. */
  private const val EVERY_HOURS = 6L

  /** Room always left free on the phone: copies stop before they would take it. */
  private const val SPARE_BYTES = 2L shl 30

  /** Where the copies go, as MediaStore names folders. */
  private val PICTURES = "${android.os.Environment.DIRECTORY_PICTURES}/Skykeep/"

  private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

  fun on(context: Context) = prefs(context).getBoolean("photos", false)

  /**
   * Turned on or off. Turned on, every copy the record has that is no longer on the phone is let
   * go of first, so the run makes it again: turning it on means every copy is there.
   */
  fun set(context: Context, on: Boolean) {
    prefs(context).edit().putBoolean("photos", on).apply { if (on) putBoolean("recheck-photos", true) }.commit()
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

  /** The work made to match the setting: a run every few hours while it is on; none when it is off. */
  fun schedule(context: Context) {
    val tag = tag(context) ?: return
    val manager = WorkManager.getInstance(context)
    if (!on(context)) {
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
    if (!on(context)) return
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
   * One run, the newest photos first. `online`: whether copying may go on over the network the
   * phone is on now.
   */
  fun run(context: Context, engine: AccountInterface, until: Long, stopped: () -> Boolean, online: () -> Boolean = { unmetered(context) }): Ended {
    // Copies a run killed part-way left in the cache: let go of before any new one is fetched.
    File(context.cacheDir, "keep").listFiles()?.forEach { it.delete() }
    if (!on(context)) return Ended.Done
    // Stops between copies once it is turned off, not at the end of a run of minutes.
    val ended = keepPhotos(context, engine, Budget(until, { stopped() || !on(context) }, online))
    prefs(context).edit().putBoolean("full", ended == Ended.Full).apply()
    return ended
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

  /** Copies the record has that the phone no longer does, let go of (once, after the setting is turned on). */
  private fun recheck(context: Context, engine: AccountInterface, here: Set<String>) {
    val p = prefs(context)
    if (!p.getBoolean("recheck-photos", false)) return
    val gone = engine.keepCopies(KKind.PHOTOS).filter { it.uri !in here }.map { it.item }
    if (gone.isNotEmpty()) engine.keepForget(KKind.PHOTOS, gone)
    p.edit().putBoolean("recheck-photos", false).apply()
  }

  private fun keepPhotos(context: Context, engine: AccountInterface, budget: Budget): Ended {
    val resolver = context.contentResolver
    recheck(context, engine, owned(resolver, images, PICTURES).keys + owned(resolver, videos, PICTURES).keys)
    // Photos that couldn't be copied this run (no original at Apple, a moment's failure): left for the next.
    val skip = ArrayList<String>()
    // One too large for the room left is passed over: the newest come first, and a single long
    // film held back every photo older than it.
    var tooLarge = false
    while (true) {
      val due = engine.keepPhotosDue(25u, skip)
      if (due.isEmpty()) return if (tooLarge) Ended.Full else Ended.Done
      for (photo in due) {
        when (val stop = budget.stop(photo.size)) {
          null -> {}
          Ended.Full -> {
            if (!budget.room(null)) return stop
            tooLarge = true
            skip += photo.id
            continue
          }
          else -> return stop
        }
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
   * A photo's name from iCloud (its owner's, or whoever shared it) made one plain, visible name in
   * shared storage: no slash, never hidden (a leading dot), never empty.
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
    // Turned off since (or work left from when iCloud Drive was kept too): the work goes, and
    // Apple isn't asked anything.
    if (!KeepCopies.on(applicationContext)) {
      KeepCopies.schedule(applicationContext)
      return Result.success()
    }
    // Photos switched off: nothing of the library is downloaded. The setting stays on, and the
    // first Photos sync once it is back on starts copying again.
    if (switchedOff(applicationContext, PHOTOS_AUTHORITY)) return Result.success()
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
      // Apple out of reach mid-way: tried again later.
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
