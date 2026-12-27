package io.github.yashwanthkamireddi.skykeep.update

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageInstaller
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.annotation.StringRes
import io.github.yashwanthkamireddi.skykeep.BuildConfig
import io.github.yashwanthkamireddi.skykeep.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * Skykeep's own updates on Android, from the project's GitHub Releases, as the desktop has them
 * (src-tauri/src/updates.rs). There is no store to update the APK, so without this a phone kept
 * the version it was first given: most people never had a fix.
 *
 * At most once a day, when the app is opened, the latest release is read from GitHub's API (the
 * only thing sent is the request itself; nothing about the person or their iCloud). A newer
 * version is said once, calmly, in Account, and is always in Account › About. Nothing is
 * downloaded until the person presses Update, and on mobile data not before they say so. The
 * download is kept in the app's cache, and is handed to Android only when its size and SHA-256
 * are exactly what the release lists (its SHA256SUMS-android.txt, and GitHub's own digest when
 * it gives one), it is Skykeep, it is newer, and it is signed with the same key as this copy.
 * Android then asks the person to confirm, and refuses by itself anything signed by another key.
 *
 * Installed through a PackageInstaller session, as F-Droid's client does on Android 10 and
 * later: the file is written into the session (no FileProvider, nothing exposed to other apps),
 * and Android's answer comes back to [InstallResult]. A check made on its own that fails
 * (offline, GitHub busy) is never said; one asked for in Settings is, plainly.
 */
object Updates {
  /** What the update is doing now, for Account and About. */
  sealed interface State {
    /** Nothing known beyond this copy's version. */
    data object Idle : State
    data object Checking : State
    /** This copy is the latest release. */
    data object UpToDate : State
    data class Available(val release: Release) : State
    /** On mobile data: the download waits for the person to say so. */
    data class AskMobileData(val release: Release) : State
    /** Android lets Skykeep install apps only once the person allows it in Settings. */
    data class NeedsPermission(val release: Release) : State
    data class Downloading(val release: Release, val done: Long) : State
    /** Handed to Android, which asks the person to confirm. */
    data class Installing(val release: Release) : State
    /** Android's confirmation, which it couldn't show by itself: shown when the person presses Install. */
    data class Confirm(val release: Release, val dialog: Intent) : State
    /**
     * Something went wrong, said in words (a string resource, so in the person's language);
     * [release] is what can be tried again, if anything. [check] marks Check for Updates
     * failing, which only Settings says. [detail] is Android's own reason, when it gave one.
     */
    data class Failed(@StringRes val message: Int, val release: Release?, val check: Boolean = false, val detail: String? = null) : State
  }

  private val mutable = MutableStateFlow<State>(State.Idle)
  val state: StateFlow<State> = mutable

  /** Outlives the screen: a download keeps going when the person leaves Settings. */
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
  private val busy = Mutex()

  private const val API = "https://api.github.com/repos/YashwanthKamireddi/Skykeep/releases/latest"
  private const val DAY_MS = 24 * 60 * 60 * 1000L
  /** After a check that failed on its own: again in a few hours, never sooner (the desktop's rule). */
  private const val AFTER_FAILURE_MS = 3 * 60 * 60 * 1000L

  private const val PREFS = "updates"
  private const val CHECKED_AT = "checked_at"
  private const val FAILED_AT = "failed_at"
  private const val LATEST = "latest"
  private const val NOT_NOW = "not_now"

  /** This copy's version, as the build wrote it from tauri.conf.json. */
  val installed: Version? get() = Version.parse(BuildConfig.VERSION_NAME)

  /**
   * On opening the app: the release last seen, said again without asking GitHub, then GitHub
   * asked if a day has passed since the last check. Only the release build checks on its own; a
   * development or verify build is never offered the store-signed APK by itself.
   */
  fun onAppOpened(context: Context) {
    val app = context.applicationContext
    scope.launch {
      clearOldDownloads(app)
      if (mutable.value == State.Idle) remembered(app)?.let { if (newer(it)) mutable.value = State.Available(it) }
      if (BuildConfig.BUILD_TYPE != "release") return@launch
      // Installed by an app store (F-Droid's client and its kin, which the IzzyOnDroid repo is
      // read through, or Obtainium): that store updates it, so Skykeep never offers the same
      // update a second time. Check for Updates in Settings still asks GitHub when pressed.
      if (installedByStore(app)) return@launch
      val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
      val now = System.currentTimeMillis()
      val checked = prefs.getLong(CHECKED_AT, 0)
      val failed = prefs.getLong(FAILED_AT, 0)
      // A clock moved backwards counts as due, so a wrong date never stops the checks for good.
      fun due(at: Long, every: Long) = at > now || now - at >= every
      if (due(checked, DAY_MS) && due(failed, AFTER_FAILURE_MS)) check(app, asked = false)
    }
  }

  /** The stores that keep Skykeep up to date by themselves. */
  private val STORES = setOf(
    "org.fdroid.fdroid",
    "org.fdroid.basic",
    "com.looker.droidify",
    "com.machiav3lli.fdroid",
    "dev.imranr.obtainium",
    "dev.imranr.obtainium.fdroid",
    "com.aurora.store",
    "com.android.vending",
  )

  /** Whether one of [STORES] installed this copy (Android 11 and later say so). */
  private fun installedByStore(context: Context): Boolean {
    if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.R) return false
    val by = runCatching {
      context.packageManager.getInstallSourceInfo(context.packageName).installingPackageName
    }.getOrNull()
    return by in STORES
  }

  /** Check for Updates in Settings: always asks GitHub, and says how it went. */
  fun checkNow(context: Context) {
    val app = context.applicationContext
    scope.launch { check(app, asked = true) }
  }

  private suspend fun check(context: Context, asked: Boolean) = busy.withLock {
    // A download or an install under way is never interrupted by a check.
    when (mutable.value) {
      is State.Downloading, is State.Installing, is State.Confirm -> return@withLock
      else -> {}
    }
    val before = mutable.value
    if (asked) mutable.value = State.Checking
    val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    runCatching { latest() }
      .onSuccess { release ->
        prefs.edit().putLong(CHECKED_AT, System.currentTimeMillis()).remove(FAILED_AT)
          .putString(LATEST, release?.let(::encode)).apply()
        mutable.value = when {
          release == null && asked -> State.Failed(R.string.update_failed_no_apk, null, check = true)
          release != null && newer(release) -> State.Available(release)
          asked || before is State.Available -> State.UpToDate
          else -> before
        }
      }
      .onFailure {
        prefs.edit().putLong(FAILED_AT, System.currentTimeMillis()).apply()
        mutable.value = if (asked) State.Failed(R.string.update_failed_unreachable, null, check = true) else before
      }
  }

  /** Whether `release` is later than this copy. */
  fun newer(release: Release): Boolean = installed?.let { release.version > it } ?: false

  /** Whether the notice in Account was put away for this version ("Not Now"); a later one is said again. */
  fun putAway(context: Context, release: Release): Boolean =
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(NOT_NOW, null) == release.version.toString()

  fun notNow(context: Context, release: Release) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(NOT_NOW, release.version.toString()).apply()
  }

  /**
   * Update, pressed: on mobile data the person is asked first ([mobileDataOk] once they agree),
   * without permission to install apps they are sent to Android's setting for it, and otherwise
   * the APK is downloaded, checked and handed to Android.
   */
  fun update(context: Context, release: Release, mobileDataOk: Boolean = false) {
    val app = context.applicationContext
    // Pressed twice: the download already under way carries on, never a second one.
    if (mutable.value is State.Downloading || mutable.value is State.Installing) return
    if (!app.packageManager.canRequestPackageInstalls()) {
      mutable.value = State.NeedsPermission(release)
      return
    }
    val metered = app.getSystemService(ConnectivityManager::class.java)?.isActiveNetworkMetered ?: true
    if (metered && !mobileDataOk && !downloaded(app, release)) {
      mutable.value = State.AskMobileData(release)
      return
    }
    // Said at once, before the work starts, so a second press finds it under way.
    mutable.value = State.Downloading(release, 0)
    scope.launch {
      busy.withLock {
        runCatching { fetchAndInstall(app, release) }
          .onSuccess { failed -> if (failed != null) mutable.value = failed }
          .onFailure { mutable.value = State.Failed(R.string.update_failed_download, release) }
      }
    }
  }

  /** OK on a failure: back to the plain notice when there is still an update, else nothing. */
  fun dismiss(release: Release?) {
    mutable.value = release?.let { State.Available(it) } ?: State.Idle
  }

  /** The download put off ("Not Now" on mobile data): back to the plain notice. */
  fun cancelAsk(release: Release) {
    mutable.value = State.Available(release)
  }

  /** Android's "Install unknown apps" setting for Skykeep, where the person allows updates. */
  fun permissionSettings(context: Context): Intent =
    Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

  /** Back from that setting: allowed, the update carries on; not, the notice says so again. */
  fun onResumed(context: Context) {
    val now = mutable.value
    if (now is State.NeedsPermission && context.packageManager.canRequestPackageInstalls()) update(context, now.release)
  }

  /** The latest release's Android update, or null when it has no APK and checksum list. */
  private fun latest(): Release? {
    val json = JSONObject(get(API, json = true).use { it.readBytes().decodeToString() })
    // releases/latest never lists a draft or a prerelease; said again so a change there can't slip one in.
    if (json.optBoolean("draft") || json.optBoolean("prerelease")) return null
    val list = json.getJSONArray("assets")
    val assets = (0 until list.length()).map { i ->
      val a = list.getJSONObject(i)
      Asset(a.getString("name"), a.getLong("size"), a.getString("browser_download_url"), a.optString("digest").ifEmpty { null })
    }
    return releaseOf(json.getString("tag_name"), assets)
  }

  /** Where a release's APK is kept: the app's cache, which Android may clear, and which nothing else can read. */
  private fun fileFor(context: Context, release: Release) = File(File(context.cacheDir, "updates"), release.apk.name)

  /** Whether the APK is already here in full (a download finished before an install was cancelled). */
  private fun downloaded(context: Context, release: Release) = fileFor(context, release).length() == release.apk.size

  /** The APK downloaded (or the kept copy reused), checked and handed to Android; what went wrong, or null once Android has it. */
  private fun fetchAndInstall(context: Context, release: Release): State? {
    val sums = get(release.sums.url).use { it.readBytes().decodeToString() }
    val sha = checksumOf(sums, release.apk.name, release.apk.digest)
      ?: return State.Failed(R.string.update_failed_checksums, release)
    val file = fileFor(context, release)
    file.parentFile?.mkdirs()
    // A copy kept from before is used only if it is still exactly the release's file.
    val kept = file.length() == release.apk.size && file.inputStream().use {
      copyChecked(it, Nowhere, release.apk.size, sha) == Check.Matches
    }
    if (!kept) {
      val partial = File(file.path + ".part")
      var said = 0L
      val check = get(release.apk.url).use { input ->
        partial.outputStream().use { output ->
          copyChecked(input, output, release.apk.size, sha) { done ->
            // Said every 256 KB, not on every read.
            if (done - said >= 256 * 1024 || done == release.apk.size) { said = done; mutable.value = State.Downloading(release, done) }
          }
        }
      }
      if (check != Check.Matches) {
        partial.delete()
        return State.Failed(R.string.update_failed_damaged, release)
      }
      if (!partial.renameTo(file)) return State.Failed(R.string.update_failed_save, release)
    }
    sameApp(context, file, release)?.let { file.delete(); return State.Failed(it, null) }
    // Said before the session is committed: Android's answer can arrive before commit returns.
    mutable.value = State.Installing(release)
    return runCatching { install(context, file) }.fold(
      onSuccess = { null },
      onFailure = { State.Failed(R.string.update_failed_start, release) },
    )
  }

  /**
   * Why the downloaded APK must not be installed over this copy, or null when it may: it must be
   * Skykeep under this copy's own id, of the release's version, and signed with this copy's key.
   * Android itself refuses a different key; said here first, in words, rather than its "App not
   * installed". A development or verify build (debug key, or another id) ends here.
   */
  @StringRes
  private fun sameApp(context: Context, file: File, release: Release): Int? {
    val pm = context.packageManager
    // GET_SIGNATURES as well: Android 10 and early Android 13 read an archive's certificates
    // only with it, and leave signingInfo empty otherwise.
    @Suppress("DEPRECATION")
    val flags = PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
    val apk = pm.getPackageArchiveInfo(file.path, flags)
      ?: return R.string.update_failed_unreadable
    val mine = pm.getPackageInfo(context.packageName, flags)
    val testBuild = R.string.update_failed_test_build
    if (apk.packageName != context.packageName) return testBuild
    if (Version.parse(apk.versionName)?.compareTo(release.version) != 0) return R.string.update_failed_version
    val theirs = signers(apk)
    val ours = signers(mine)
    // Unreadable on this phone: Android's own check, at install, still refuses another key.
    if (theirs.isEmpty() || ours.isEmpty()) return null
    val history = apk.signingInfo?.signingCertificateHistory?.toSet().orEmpty()
    return if (theirs == ours || ours.any { it in history }) null else testBuild
  }

  private fun signers(info: PackageInfo): Set<Signature> {
    val signing = info.signingInfo
    @Suppress("DEPRECATION")
    return (if (signing != null) signing.apkContentsSigners else info.signatures)?.toSet().orEmpty()
  }

  /**
   * The APK written into a PackageInstaller session and committed. Android answers through
   * [InstallResult]: first that the person must confirm (its own dialog, shown at once), then
   * whether it installed. Skykeep is replaced, so a success ends this process.
   */
  private fun install(context: Context, file: File) {
    val installer = context.packageManager.packageInstaller
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
      setAppPackageName(context.packageName)
      setSize(file.length())
      setInstallReason(PackageManager.INSTALL_REASON_USER)
    }
    val id = installer.createSession(params)
    // A session that fails half-written is abandoned, so its space is given back at once.
    try {
      write(context, installer, id, file)
    } catch (e: Exception) {
      runCatching { installer.abandonSession(id) }
      throw e
    }
  }

  private fun write(context: Context, installer: PackageInstaller, id: Int, file: File) {
    installer.openSession(id).use { session ->
      session.openWrite("skykeep.apk", 0, file.length()).use { out ->
        file.inputStream().use { it.copyTo(out) }
        session.fsync(out)
      }
      val intent = Intent(context, InstallResult::class.java).setPackage(context.packageName)
      // Mutable: Android adds its answer (the status, and the dialog to show) as extras.
      val flags = PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
      session.commit(PendingIntent.getBroadcast(context, id, intent, flags).intentSender)
    }
  }

  /** Android's answer to an install, from [InstallResult]. */
  internal fun answered(context: Context, status: Int, message: String?) {
    val release = when (val now = mutable.value) {
      is State.Installing -> now.release
      is State.Confirm -> now.release
      else -> remembered(context)
    }
    mutable.value = when (status) {
      PackageInstaller.STATUS_SUCCESS -> State.UpToDate
      // Cancelled in Android's dialog: the download is kept, so Update again needs no data.
      PackageInstaller.STATUS_FAILURE_ABORTED -> release?.let { State.Available(it) } ?: State.Idle
      PackageInstaller.STATUS_FAILURE_STORAGE -> State.Failed(R.string.update_failed_space, release)
      PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE ->
        State.Failed(R.string.update_failed_conflict, null, detail = message)
      else -> State.Failed(R.string.update_failed_install, release, detail = message)
    }
  }

  /**
   * Android's confirmation dialog, shown at once. Should Android not let it open from here (the
   * person left Skykeep while it downloaded), it waits in Account and About for them to press
   * Install, which opens it from the screen.
   */
  internal fun confirm(context: Context, dialog: Intent) {
    val release = (mutable.value as? State.Installing)?.release ?: remembered(context) ?: return
    val shown = runCatching { context.startActivity(Intent(dialog).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }.isSuccess
    if (!shown) mutable.value = State.Confirm(release, dialog)
  }

  /** Install pressed on a [State.Confirm]: Android's dialog, opened from the screen. */
  fun showConfirm(context: Context, waiting: State.Confirm) {
    mutable.value = State.Installing(waiting.release)
    context.startActivity(waiting.dialog)
  }

  /** Downloads of versions this copy already is (or is past) removed: their job is done. */
  private fun clearOldDownloads(context: Context) {
    val now = installed ?: return
    File(context.cacheDir, "updates").listFiles()?.forEach { f ->
      val v = Version.parse(f.name.removePrefix("Skykeep-").substringBefore("-android"))
      if (v == null || v <= now) f.delete()
    }
  }

  /** An HTTPS GET, redirects followed (GitHub sends each download to its file servers). */
  private fun get(url: String, json: Boolean = false): java.io.InputStream {
    val connection = URL(url).openConnection() as HttpURLConnection
    connection.connectTimeout = 15_000
    connection.readTimeout = 30_000
    connection.instanceFollowRedirects = true
    // GitHub refuses requests that don't name themselves.
    connection.setRequestProperty("User-Agent", "Skykeep-Android/${BuildConfig.VERSION_NAME}")
    if (json) {
      connection.setRequestProperty("Accept", "application/vnd.github+json")
      connection.setRequestProperty("X-GitHub-Api-Version", "2022-11-28")
    }
    if (connection.responseCode != HttpURLConnection.HTTP_OK) {
      connection.disconnect()
      error("GitHub answered ${connection.responseCode}")
    }
    return connection.inputStream
  }

  private fun encode(r: Release): String = JSONObject()
    .put("version", r.version.toString())
    .put("apk", JSONObject().put("name", r.apk.name).put("size", r.apk.size).put("url", r.apk.url).put("digest", r.apk.digest))
    .put("sums", JSONObject().put("name", r.sums.name).put("size", r.sums.size).put("url", r.sums.url))
    .toString()

  /** The release last seen by a check, so the notice is there before (or without) the next one. */
  private fun remembered(context: Context): Release? = runCatching {
    val json = JSONObject(context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(LATEST, null) ?: return null)
    fun asset(o: JSONObject) = Asset(o.getString("name"), o.getLong("size"), o.getString("url"), o.optString("digest").ifEmpty { null })
    releaseOf(json.getString("version"), listOf(asset(json.getJSONObject("apk")), asset(json.getJSONObject("sums"))))
  }.getOrNull()
}

/**
 * Android's answer to an install session: that the person must confirm (its dialog is shown
 * now; Skykeep is on screen, since they just pressed Update), or how it ended.
 */
class InstallResult : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
      val confirm = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
      else @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
      if (confirm != null) Updates.confirm(context, confirm)
      return
    }
    Updates.answered(context, status, intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE))
  }
}

/** Where a kept download is read to when only its checksum is wanted. */
private object Nowhere : java.io.OutputStream() {
  override fun write(b: Int) {}
  override fun write(b: ByteArray, off: Int, len: Int) {}
}
