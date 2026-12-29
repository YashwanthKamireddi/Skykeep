package io.github.yashwanthkamireddi.skykeep.sync

import android.app.NotificationManager
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.PersistableBundle
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import androidx.core.app.NotificationCompat
import androidx.work.CoroutineWorker
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.ExistingWorkPolicy
import androidx.work.Constraints
import androidx.work.NetworkType
import androidx.work.workDataOf
import io.github.yashwanthkamireddi.skykeep.Engine
import io.github.yashwanthkamireddi.skykeep.R
import java.io.File
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.quince_mobile.PBackup

/**
 * Send to iPhone, as the desktop's: each file to where the iPhone shows it. A photo or video
 * iCloud Photos takes goes to Photos; anything else (a video too large for Photos included) to
 * iCloud Drive, in a folder named after this phone ("From Pixel 9"), so nothing sent is refused
 * for its kind. Nothing is asked of the iPhone.
 *
 * The person started it and is waiting for it, so it runs as Android has such transfers run: on
 * Android 14 and later a user-initiated data transfer job (JobScheduler, the only kind of
 * background work not cut off after ten minutes and not deferred, shown in the notification shade
 * and the Task Manager), earlier as expedited WorkManager work in the foreground. Either way it
 * outlives the Share sheet and the process: the shared files wait in cache/send/<batch>/, one
 * folder each ("<n>/<name>"), each deleted once it has gone, so work started again after the
 * process was killed sends only what had not gone yet.
 *
 * Photos' Upload button sends the same way, in batches named [UPLOAD]…: told as an upload to
 * iCloud Photos, a file that couldn't go for now kept to be tried again, and the batch kept
 * until Photos has shown how it ended ([uploads]). Drive's Upload too, in batches named
 * [DRIVE]… that hold the folder they go to: each file into that folder under its own name
 * ("name (1)" where the folder has it), leaving Drive or the process ending losing none, and
 * one that couldn't go kept in the folder's list to be tried again ([driveUploads]).
 */
object SendToIphone {
  private const val CHANNEL = Channels.TRANSFERS
  private const val NOTE = 7101
  private const val SENDING = 7103

  /** Where a batch's shared copies wait until they have gone. */
  fun batches(context: Context) = File(context.cacheDir, "send")

  /** The start of an upload's batch name: one from Photos' Upload button, not the Share sheet. */
  const val UPLOAD = "photos-"

  /** The start of a Drive upload's batch name. */
  const val DRIVE = "drive-"

  private fun isUpload(batch: File) = batch.name.startsWith(UPLOAD)
  private fun isDrive(batch: File) = batch.name.startsWith(DRIVE)

  /** The Drive folder a Drive upload's files go into (its id), kept beside them. */
  private fun folderOf(batch: File) = File(batch, ".folder")

  /** Marks a file of a Drive upload as on its way: a run started again checks Apple has it before sending it twice. */
  private fun going(batch: File, item: File) = File(batch, ".going-${item.parentFile?.name}")

  /** Marks an upload's batch as through: what is left in it waits for Try Again. */
  private fun ended(batch: File) = File(batch, ".ended")

  /**
   * What an item is called: its own name when the app it came from gives one, else the last part
   * of its address; with the extension its type has when the name lacks one (a photo nameless as
   * "image/jpeg" is a .jpg, so it goes to Photos as a photo, not to Drive).
   */
  fun nameOf(context: Context, uri: Uri, type: String? = null): String {
    val given = runCatching {
      context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
    }.getOrNull() ?: uri.lastPathSegment?.substringAfterLast('/')
    // The file's name in iCloud, not a word on screen: one name whatever the phone's language.
    val name = given?.let { DriveFiles.safeName(it) }?.takeIf { it != "file" } ?: "Shared file"
    if ('.' in name.substringAfterLast('/').drop(1)) return name
    val ext = (context.contentResolver.getType(uri) ?: type)?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }
    return if (ext != null) "$name.$ext" else name
  }

  /**
   * A batch made ready to go: how many of its items had to be taken as the picker gives them
   * (named after their number, location removed), and how many came without their location.
   */
  data class Staged(val batch: File, val unnamed: Int, val unlocated: Int)

  /**
   * The items copied under their own names into a new batch, each in a folder of its own numbered
   * in the order given (two of one name never clash), where they wait until they have gone. A
   * photo or video the phone keeps is read from MediaStore when Skykeep may ([PickedMedia]), so
   * it goes with its own name and where it was taken. Only content addresses are taken, as
   * Android hands them to apps: a plain file path could point into Skykeep's own storage and have
   * it upload its private files. Null when none could be read.
   */
  fun stage(context: Context, uris: List<Uri>, upload: Boolean, type: String? = null, prefix: String = if (upload) UPLOAD else ""): Staged? {
    val batch = File(batches(context), prefix + UUID.randomUUID())
    var unnamed = 0
    var unlocated = 0
    val copied = uris.withIndex().count { (n, uri) ->
      runCatching {
        if (uri.scheme != ContentResolver.SCHEME_CONTENT) return@runCatching false
        val original = PickedMedia.original(context, uri)
        val name = original?.name?.let { DriveFiles.safeName(it) } ?: nameOf(context, uri, type)
        val file = File(batch, "$n/$name").also { it.parentFile?.mkdirs() }
        // The original refused after all (its permission withdrawn just now): the copy Android
        // offers goes instead, under the item's own name still.
        val read = original?.let { o -> runCatching { context.contentResolver.openInputStream(o.read) }.getOrNull() }
        (read ?: context.contentResolver.openInputStream(uri)!!).use { input -> file.outputStream().use { input.copyTo(it) } }
        if (original == null) unnamed++
        if (read == null || original?.located != true) unlocated++
        true
      }.getOrDefault(false)
    }
    if (copied == 0) {
      batch.deleteRecursively()
      return null
    }
    return Staged(batch, unnamed, unlocated)
  }

  /**
   * Photos and videos picked in Photos uploaded to iCloud Photos, as Send to iPhone sends them
   * (the engine's photo backup, so a photo iCloud already has is taken as done, never a second
   * copy). Called while Skykeep is on screen, as a user-initiated job must be. Null when none
   * could be read, or no one is signed in.
   */
  fun upload(context: Context, uris: List<Uri>): Staged? {
    val tag = Engine.account(context).accountTag() ?: return null
    val staged = stage(context, uris, upload = true) ?: return null
    start(context, staged.batch, tag)
    return staged
  }

  /**
   * Files picked in Drive uploaded into `folder` (its id), as the Files app's copy into a folder
   * goes: staged first, so the upload is the job's from then on. Called while Skykeep is on
   * screen. Null when none could be read, or no one is signed in.
   */
  fun uploadToDrive(context: Context, uris: List<Uri>, folder: String): Staged? {
    val tag = Engine.account(context).accountTag() ?: return null
    val staged = stage(context, uris, upload = true, prefix = DRIVE) ?: return null
    folderOf(staged.batch).writeText(folder)
    start(context, staged.batch, tag)
    return staged
  }

  /**
   * A file of a Drive upload as the folder lists it: its name, and why it couldn't go when it
   * is waiting to be tried again (null while it is on its way).
   */
  data class DriveUpload(val batch: File, val item: File, val name: String, val reason: String?)

  /** Every file uploading into `folder`, or kept there to be tried again, oldest first. */
  fun driveUploads(context: Context, folder: String): List<DriveUpload> = driveUploadsIn(batches(context), folder)

  internal fun driveUploadsIn(dir: File, folder: String): List<DriveUpload> =
    (dir.listFiles { f -> f.isDirectory && isDrive(f) } ?: emptyArray())
      .filter { runCatching { folderOf(it).readText() }.getOrNull() == folder }
      .sortedBy { it.lastModified() }
      .flatMap { b ->
        val ended = ended(b).exists()
        val lines = lines(b)
        items(b).map { f ->
          val reason = if (!ended) null else lines.firstOrNull { it.startsWith("R\t${f.name}: ") }?.substringAfter("R\t${f.name}: ")
          DriveUpload(b, f, f.name, reason ?: if (ended) "" else null)
        }
      }

  /** A file of a Drive upload let go of (Remove); the batch with it once nothing is left in it. */
  fun letGo(upload: DriveUpload) {
    upload.item.parentFile?.deleteRecursively()
    if (items(upload.batch).isEmpty()) upload.batch.deleteRecursively()
  }

  /** An upload as Photos shows it: how far it has come, and whether it is through. */
  data class Upload(val batch: File, val tally: Tally, val ended: Boolean)

  /** Every upload from Photos not yet let go of, oldest first, read from their folders. */
  fun uploads(context: Context): List<Upload> =
    (batches(context).listFiles { f -> f.isDirectory && isUpload(f) } ?: emptyArray())
      .sortedBy { it.lastModified() }
      .map { b -> Upload(b, Tally.of(lines(b), items(b).size), ended(b).exists()) }

  /** Those of an ended upload that couldn't go for now, sent again under the same keys. */
  fun tryAgain(context: Context, batch: File) {
    val tag = Engine.account(context).accountTag() ?: return
    ended(batch).delete()
    start(context, batch, tag)
  }

  /** An ended upload let go of, with any files still waiting in it. */
  fun dismiss(batch: File) {
    batch.deleteRecursively()
  }

  private fun lines(batch: File) =
    runCatching { outcome(batch).readLines() }.getOrDefault(emptyList()).filter { it.isNotEmpty() }

  /**
   * The iCloud Drive folder sent files land in: "From" and this phone's name. Kept in English
   * whatever language Skykeep is in: it is a folder's name in iCloud, found again by that name,
   * so a phone switched to German keeps filling the same folder rather than starting another.
   */
  fun folderName(): String = "From ${Build.MODEL.ifBlank { "Android phone" }}"

  /**
   * Sends the files waiting in `batch` (copies made for this share), for the Apple Account
   * signed in now (`tag`). Called while the Share sheet is on screen: Android lets a
   * user-initiated job be scheduled only by an app the person can see.
   */
  fun start(context: Context, batch: File, tag: String) {
    val app = context.applicationContext
    if (Build.VERSION.SDK_INT >= 34 && scheduleJob(app, batch, tag)) return
    val request = OneTimeWorkRequestBuilder<SendWorker>()
      .setInputData(workDataOf("batch" to batch.name, "tag" to tag))
      .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
      .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
      .addTag(Work.accountTag(tag))
      .build()
    WorkManager.getInstance(app).enqueueUniqueWork("send:${batch.name}", ExistingWorkPolicy.KEEP, request)
  }

  /** A batch's job id: in a range of its own, far above the ids WorkManager counts up from 0. */
  internal fun jobId(batch: String) = 0x5E00_0000 + (batch.hashCode() and 0xF_FFFF)

  @RequiresApi(34)
  private fun scheduleJob(context: Context, batch: File, tag: String): Boolean {
    val bytes = items(batch).sumOf { it.length() }
    fun info(persisted: Boolean) = JobInfo.Builder(jobId(batch.name), ComponentName(context, SendJob::class.java))
      .setUserInitiated(true)
      .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
      .setEstimatedNetworkBytes(JobInfo.NETWORK_BYTES_UNKNOWN.toLong(), bytes)
      .setPersisted(persisted)
      .setExtras(PersistableBundle().apply { putString("batch", batch.name); putString("tag", tag) })
      .build()
    val scheduler = context.getSystemService(JobScheduler::class.java)
    // Kept across a restart where Android allows it; a refusal (not visible, the permission
    // withdrawn) falls back to WorkManager.
    return runCatching { scheduler.schedule(info(true)) == JobScheduler.RESULT_SUCCESS }
      .recoverCatching { scheduler.schedule(info(false)) == JobScheduler.RESULT_SUCCESS }
      .getOrDefault(false)
  }

  /** The files still waiting in a batch, in the order shared. */
  internal fun items(batch: File): List<File> =
    (batch.listFiles { f -> f.isDirectory } ?: emptyArray())
      .sortedBy { it.name.toIntOrNull() ?: Int.MAX_VALUE }
      .mapNotNull { dir -> dir.listFiles()?.firstOrNull { it.isFile } }

  /**
   * What has gone so far, kept beside the files so the notification at the end counts what went
   * before a restart too: one line per file, "P<tab>name" (Photos), "D<tab>name" (Drive),
   * "F<tab>name: reason" (refused) or, in an upload, "R<tab>name: reason" (to try again).
   */
  private fun outcome(batch: File) = File(batch, ".outcome")

  /**
   * Every file still waiting in `batch` sent, each deleted once it has gone, then one
   * notification says how it ended. `tag` is the Apple Account it was shared to: signed out or
   * another account signed in since, nothing goes to it. `progress` is told after each file.
   *
   * One run per batch at a time. Android stops the job when the network drops and starts it
   * again when it is back, but the file being uploaded then can't be stopped mid-way, so the
   * new run waits for it: otherwise both take the same file, and the one that finds it already
   * gone said "couldn't be uploaded" about a photo that went (seen on a Wi-Fi blip).
   *
   * Answers whether to go again: the network went, or `stopped`, with files still waiting. A
   * share's are kept then, as nobody is there to share them again.
   */
  fun send(context: Context, batch: File, tag: String?, stopped: () -> Boolean = { false }, progress: (Int, Int) -> Unit = { _, _ -> }): Boolean =
    synchronized(running.computeIfAbsent(batch.name) { Any() }) { sendNow(context, batch, tag, stopped, progress) }

  private fun online(context: Context) =
    context.getSystemService(android.net.ConnectivityManager::class.java).activeNetwork != null

  private val running = ConcurrentHashMap<String, Any>()

  private fun sendNow(context: Context, batch: File, tag: String?, stopped: () -> Boolean, progress: (Int, Int) -> Unit): Boolean {
    val engine = Engine.account(context)
    val drive = isDrive(batch)
    val upload = isUpload(batch) || drive
    val log = outcome(batch)
    if (tag == null || engine.accountTag() != tag) {
      if (upload) {
        // Kept for Try Again once signed in: these were picked to go.
        log.writeText(
          Tally.forAnotherTry(lines(batch)).joinToString("") { "$it\n" } +
            items(batch).joinToString("") { "R\t${it.name}: ${context.getString(R.string.share_reason_sign_in)}\n" },
        )
        ended(batch).createNewFile()
        tell(context, context.getString(R.string.share_nothing_uploaded), detail = if (drive) null else context.getString(R.string.share_nothing_uploaded_detail))
        return false
      }
      tell(context, context.getString(R.string.share_nothing_sent), detail = context.getString(R.string.share_nothing_sent_detail))
      batch.deleteRecursively()
      return false
    }
    // Let go of already (OK on its card): nothing is left to send or tell.
    if (!batch.isDirectory) return false
    if (upload) {
      // Going again (Try Again, or Android restarting the job once the network is back): no
      // longer ended, so Photos shows it uploading and never lets it go while it goes.
      ended(batch).delete()
      // Those kept from an earlier try go now: their failure is let go of.
      log.writeText(Tally.forAnotherTry(lines(batch)).joinToString("") { "$it\n" })
    }
    val todo = items(batch)
    var folder: String? = if (drive) runCatching { folderOf(batch).readText() }.getOrNull() else null
    // A Drive upload's folder as Apple lists it (name, lower case, to size), read once per run.
    var taken: MutableMap<String, Long>? = null
    todo.forEachIndexed { i, file ->
      if (!batch.isDirectory) return false
      if (stopped()) return true
      progress(i, todo.size)
      val name = file.name
      // A key of its own per batch and place: sent again after a restart, Photos takes it as
      // the same photo (Duplicate), never a second copy.
      val key = "send:${batch.name}/${file.parentFile?.name}"
      // What the file is called now: a Drive upload's takes a name of its own in the folder.
      var current = name
      val line = try {
        if (drive) {
          val into = folder ?: throw IllegalStateException("A Drive upload without its folder")
          val names = taken ?: engine.driveChildren(into, true).associate { it.name.lowercase() to (it.size ?: -1L) }.toMutableMap().also { taken = it }
          val marker = going(batch, file)
          when (val target = DriveNames.forUpload(name, file.length(), names, resumed = marker.exists())) {
            // Sent on a run that ended before it could say so: Apple has it.
            null -> "D\t$name"
            else -> {
              marker.createNewFile()
              val sending = if (target == name) file else File(file.parentFile, target).also { if (file.renameTo(it)) current = target }
              engine.driveWriteBack(into, sending.path)
              names[target.lowercase()] = sending.length()
              "D\t$target"
            }
          }.also { marker.delete() }
        } else if (engine.photoAccepts(name, file.length().toULong())) {
          when (val r = engine.photoBackup(key, file.path, name)) {
            is PBackup.Sent, is PBackup.Duplicate -> "P\t$name"
            is PBackup.Refused -> "F\t$name: ${r.reason}"
            is PBackup.Full -> "F\t$name: ${r.reason}"
          }
        } else {
          val into = folder ?: run {
            val root = engine.driveRoot()
            val want = folderName()
            (engine.driveChildren(root, true).firstOrNull { it.folder && it.name.equals(want, ignoreCase = true) }?.id
              ?: engine.driveMkdir(root, want).id).also { folder = it }
          }
          engine.driveWriteBack(into, file.path)
          "D\t$name"
        }
      } catch (e: Exception) {
        if (!e.fromEngine()) throw e
        if (!upload && (stopped() || !online(context))) return true
        // An upload keeps the file to try again, under the same key (a photo Apple named on this
        // try is found then, never sent twice); a share has no one there to try again.
        if (upload) "R\t$current: ${e.reason(context.getString(R.string.share_reason_not_uploaded))}" else "F\t$current: ${e.reason(context.getString(R.string.share_reason_not_sent))}"
      }
      // Let go of while this file went: nothing is left to tell.
      if (runCatching { log.appendText(line + "\n") }.isFailure) return false
      if (!line.startsWith("R\t")) file.parentFile?.deleteRecursively()
    }
    val lines = lines(batch)
    // An upload is kept until Photos has shown how it ended; a share is through. A Drive upload
    // is through once everything went (each file is in the folder then); one that couldn't go
    // is kept there, to be tried again.
    if (drive && items(batch).isEmpty()) batch.deleteRecursively()
    else if (upload) ended(batch).createNewFile() else batch.deleteRecursively()
    val photos = lines.count { it.startsWith("P") }
    val inDrive = lines.count { it.startsWith("D") }
    val failed = lines.filter { it.startsWith("F\t") || it.startsWith("R\t") }.map { it.substring(2) }
    val res = context.resources
    val where = listOfNotNull(
      if (photos > 0) res.getQuantityString(R.plurals.share_where_photos, photos, photos) else null,
      if (inDrive > 0) res.getQuantityString(R.plurals.share_where_drive, inDrive, inDrive, folderName()) else null,
    ).joinToString(context.getString(R.string.share_list_separator))
    when {
      lines.isEmpty() -> Unit
      drive && failed.isEmpty() -> tell(context, context.getString(R.string.drive_uploaded))
      drive -> tell(context, res.getQuantityString(R.plurals.share_some_not_uploaded, failed.size, failed.size, lines.size))
      upload && failed.isEmpty() -> tell(context, context.getString(R.string.share_uploaded), detail = where)
      upload -> tell(
        context, res.getQuantityString(R.plurals.share_some_not_uploaded, failed.size, failed.size, lines.size),
        detail = context.getString(R.string.share_some_not_uploaded_detail),
      )
      failed.isEmpty() -> tell(context, context.getString(R.string.share_sent), detail = where)
      photos + inDrive == 0 -> tell(context, context.getString(R.string.share_nothing_could_be_sent), detail = failed.first())
      else -> tell(
        context, res.getQuantityString(R.plurals.share_some_not_sent, failed.size, failed.size, lines.size),
        detail = context.getString(R.string.share_where_then_reason, where, failed.first()),
      )
    }
    return false
  }

  private fun channel(context: Context): NotificationManager {
    Channels.ensure(context)
    return context.getSystemService(NotificationManager::class.java)
  }

  /** The notification while it sends: how many have gone of how many. */
  internal fun sending(context: Context, done: Int, total: Int, upload: Boolean = false, drive: Boolean = false): android.app.Notification {
    channel(context)
    val title = when {
      drive && total <= 1 -> context.getString(R.string.drive_uploading_one)
      drive -> context.getString(R.string.drive_uploading_progress, done + 1, total)
      upload && total <= 1 -> context.getString(R.string.share_uploading_one)
      upload -> context.getString(R.string.share_uploading_progress, done + 1, total)
      total <= 1 -> context.getString(R.string.share_sending_one)
      else -> context.getString(R.string.share_sending_progress, done + 1, total)
    }
    return NotificationCompat.Builder(context, CHANNEL)
      .setSmallIcon(R.drawable.ic_upload)
      .setContentTitle(title)
      .setOngoing(true)
      .setSilent(true)
      .setProgress(total, done, total <= 1)
      .build()
  }

  internal const val SENDING_ID = SENDING

  private fun tell(context: Context, title: String, detail: String? = null) {
    val manager = channel(context)
    val note = NotificationCompat.Builder(context, CHANNEL)
      .setSmallIcon(R.drawable.ic_upload)
      .setContentTitle(title)
      .apply { detail?.let { setContentText(it).setStyle(NotificationCompat.BigTextStyle().bigText(it)) } }
      .setAutoCancel(true)
      .build()
    runCatching { manager.notify(NOTE, note) }
  }
}

/**
 * Send to iPhone on Android 14 and later: a user-initiated data transfer job. Its notification
 * is shown from the start (Android requires it) and taken away at the end, when the one saying
 * how it went appears. Stopped by Android (the network gone), it is run again later and carries
 * on; stopped by the person (Task Manager), the files waiting are let go of.
 */
@RequiresApi(34)
class SendJob : JobService() {
  private val running = ConcurrentHashMap<Int, Job>()

  override fun onStartJob(params: JobParameters): Boolean {
    val name = params.extras.getString("batch") ?: return false
    val batch = File(SendToIphone.batches(this), name)
    val upload = name.startsWith(SendToIphone.UPLOAD)
    val drive = name.startsWith(SendToIphone.DRIVE)
    setNotification(params, SendToIphone.SENDING_ID, SendToIphone.sending(this, 0, 0, upload, drive), JOB_END_NOTIFICATION_POLICY_REMOVE)
    running[params.jobId] = Work.scope.launch {
      var again = false
      try {
        again = SendToIphone.send(applicationContext, batch, params.extras.getString("tag"), { !isActive }) { done, total ->
          runCatching { setNotification(params, SendToIphone.SENDING_ID, SendToIphone.sending(this@SendJob, done, total, upload, drive), JOB_END_NOTIFICATION_POLICY_REMOVE) }
        }
      } finally {
        running.remove(params.jobId)
        jobFinished(params, again)
      }
    }
    return true
  }

  override fun onStopJob(params: JobParameters): Boolean {
    running.remove(params.jobId)?.cancel()
    val byPerson = params.stopReason == JobParameters.STOP_REASON_USER
    if (byPerson) params.extras.getString("batch")?.let { File(SendToIphone.batches(this), it).deleteRecursively() }
    return !byPerson
  }
}

/** Send to iPhone before Android 14: expedited work, in the foreground while it sends. */
class SendWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
  override suspend fun doWork(): Result {
    val name = inputData.getString("batch") ?: return Result.success()
    val batch = File(SendToIphone.batches(applicationContext), name)
    runCatching { setForeground(getForegroundInfo()) }
    val again = SendToIphone.send(applicationContext, batch, inputData.getString("tag"), { isStopped }) { done, total ->
      runCatching { setForegroundAsync(info(done, total)) }
    }
    return if (again) Result.retry() else Result.success()
  }

  private fun info(done: Int, total: Int) =
    androidx.work.ForegroundInfo(
      SendToIphone.SENDING_ID,
      SendToIphone.sending(
        applicationContext, done, total,
        upload = inputData.getString("batch")?.startsWith(SendToIphone.UPLOAD) == true,
        drive = inputData.getString("batch")?.startsWith(SendToIphone.DRIVE) == true,
      ),
      android.content.pm.ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
    )

  override suspend fun getForegroundInfo() = info(0, 0)
}

/**
 * What an upload has come to, from its outcome lines ("P"/"D" went, "F" refused for good, "R"
 * couldn't go for now and waits to be tried again) and how many files still wait in its folder.
 */
data class Tally(val uploaded: Int, val failed: List<String>, val again: Int, val through: Int, val total: Int) {
  companion object {
    fun of(lines: List<String>, waiting: Int): Tally {
      val kept = lines.filter { it.isNotEmpty() }
      val went = kept.count { it.startsWith("P") || it.startsWith("D") }
      val refused = kept.filter { it.startsWith("F\t") }
      val again = kept.filter { it.startsWith("R\t") }
      return Tally(
        uploaded = went,
        failed = (refused + again).map { it.substring(2) },
        again = again.size,
        through = kept.size,
        // A file waiting to be tried again is both a line and a file: counted once, as a file.
        total = went + refused.size + waiting,
      )
    }

    /** The lines before another try: those waiting are tried again, so their failure is let go of. */
    fun forAnotherTry(lines: List<String>): List<String> = lines.filterNot { it.startsWith("R\t") }
  }
}
