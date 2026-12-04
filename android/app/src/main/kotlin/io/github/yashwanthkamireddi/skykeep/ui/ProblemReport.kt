package io.github.yashwanthkamireddi.skykeep.ui

import android.content.Context
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/**
 * Report a Problem on the phone, as the desktop has it (src-tauri/src/report.rs): what went wrong
 * in a sentence, an optional recording while the person makes it happen again, every word that
 * will be included shown first, then one zip handed to the share sheet and GitHub's bug form
 * opened filled in. Nothing is sent by Skykeep.
 *
 * The zip holds what the person wrote, the phone's facts (Skykeep's version, the phone, Android,
 * where it was installed from, battery optimisation), Skykeep's own lines from the system log
 * (its process alone: an app may read its own lines without READ_LOGS) and Android's record of
 * Skykeep's last crashes. Every file passes through [Scrub] first, by the desktop's rules.
 */
object ProblemReport {
  /** The bug form's own names for the parts of Skykeep: the report and the issue use these. */
  val AREAS = listOf(
    "Notes", "Reminders", "Calendar", "Contacts", "iCloud Drive", "Photos", "Sign-in or account",
    "Sync in general", "Folders in the file manager or File Explorer", "Settings, install or updates", "Something else",
  )

  /** A recording ends by itself after this long, as on the desktop. */
  const val RECORD_FOR_MS = 30 * 60 * 1000L

  /** The most of the log a report carries: its newest lines. */
  const val LOG_TAIL = 2 * 1024 * 1024

  private const val NEW_ISSUE = "https://github.com/YashwanthKamireddi/Skykeep/issues/new"
  private const val URL_MOST = 7_500
  private const val PREFS = "report"
  private const val STARTED = "recordingSince"

  data class Part(val name: String, val text: String)

  // ---- Recording ----

  /** When the recording started, while one runs; none past its 30 minutes. */
  fun recordingSince(context: Context, now: Long = System.currentTimeMillis()): Long? {
    val since = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getLong(STARTED, 0L)
    return since.takeIf { it > 0 && now - it < RECORD_FOR_MS }
  }

  fun startRecording(context: Context) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putLong(STARTED, System.currentTimeMillis()).apply()
    android.util.Log.i("Skykeep", "Recording for a report started")
  }

  fun stopRecording(context: Context) {
    android.util.Log.i("Skykeep", "Recording for a report stopped")
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().remove(STARTED).apply()
  }

  // ---- What is gathered ----

  /** The phone's facts, each a label and its value. */
  fun facts(context: Context): List<Pair<String, String>> {
    val pm = context.packageManager
    val info = runCatching { pm.getPackageInfo(context.packageName, 0) }.getOrNull()
    val code = info?.let { if (android.os.Build.VERSION.SDK_INT >= 28) it.longVersionCode else @Suppress("DEPRECATION") it.versionCode.toLong() }
    val installer = runCatching {
      if (android.os.Build.VERSION.SDK_INT >= 30) pm.getInstallSourceInfo(context.packageName).installingPackageName
      else @Suppress("DEPRECATION") pm.getInstallerPackageName(context.packageName)
    }.getOrNull()
    val power = context.getSystemService(Context.POWER_SERVICE) as? android.os.PowerManager
    val battery = when (power?.isIgnoringBatteryOptimizations(context.packageName)) {
      true -> "not optimised (unrestricted)"
      false -> "optimised"
      null -> "unknown"
    }
    return listOf(
      "Skykeep" to "${info?.versionName ?: "unknown"} (${code ?: "?"})",
      "Installed from" to installedFrom(installer),
      "Phone" to "${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}",
      "Android" to "${android.os.Build.VERSION.RELEASE} (API ${android.os.Build.VERSION.SDK_INT})",
      "ABI" to (android.os.Build.SUPPORTED_ABIS.firstOrNull() ?: "unknown"),
      "Battery optimisation" to battery,
    )
  }

  /** Who installed this copy, by the installer's package. */
  fun installedFrom(installer: String?): String = when (installer) {
    null, "" -> "a file, or adb"
    "com.android.vending" -> "Google Play"
    "org.fdroid.fdroid", "org.fdroid.basic" -> "F-Droid"
    "dev.imranr.obtainium", "dev.imranr.obtainium.fdroid" -> "Obtainium"
    "com.google.android.packageinstaller", "com.android.packageinstaller" -> "a downloaded APK"
    else -> installer
  }

  /** Skykeep's own lines from the system log: since the recording started, or the newest. */
  fun log(since: Long?): String = runCatching {
    val pid = android.os.Process.myPid().toString()
    val args = mutableListOf("logcat", "-d", "-v", "threadtime", "--pid=$pid")
    if (since != null) args += listOf("-T", "%d.%03d".format(since / 1000, since % 1000)) else args += listOf("-t", "3000")
    val process = ProcessBuilder(args).redirectErrorStream(true).start()
    val text = process.inputStream.bufferedReader().use { it.readText() }
    process.waitFor()
    tail(text, LOG_TAIL)
  }.getOrDefault("")

  /** Android's record of Skykeep's last crashes and freezes (Android 11 and later). */
  fun crashes(context: Context, most: Int = 3): List<String> {
    if (android.os.Build.VERSION.SDK_INT < 30) return emptyList()
    val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? android.app.ActivityManager ?: return emptyList()
    val kinds = mapOf(
      android.app.ApplicationExitInfo.REASON_CRASH to "crash",
      android.app.ApplicationExitInfo.REASON_CRASH_NATIVE to "native crash",
      android.app.ApplicationExitInfo.REASON_ANR to "not responding",
    )
    return runCatching { am.getHistoricalProcessExitReasons(context.packageName, 0, 20) }.getOrDefault(emptyList())
      .filter { it.reason in kinds }
      .take(most)
      .map { e ->
        buildString {
          append("Skykeep ended: ${kinds[e.reason]}\n")
          append("When: ${java.time.Instant.ofEpochMilli(e.timestamp)}\n")
          append("Process: ${e.processName}\n")
          e.description?.let { append("What: $it\n") }
          // A crash's Java trace comes with the record; a native one is a binary tombstone, left out.
          if (e.reason != android.app.ApplicationExitInfo.REASON_CRASH_NATIVE) {
            val trace = runCatching { e.traceInputStream?.bufferedReader()?.use { it.readText() } }.getOrNull()
            if (!trace.isNullOrBlank()) append("\n").append(trace.lines().take(80).joinToString("\n"))
          }
        }
      }
  }

  // ---- The report ----

  fun parts(area: String, summary: String, facts: List<Pair<String, String>>, log: String, crashes: List<String>, scrub: Scrub): List<Part> {
    val out = mutableListOf(
      Part("report.txt", scrub.text("Skykeep problem report\nPart of Skykeep: ${area.trim()}\nWhat happened: ${summary.trim()}\n")),
      Part("system.txt", scrub.text("Skykeep diagnostic report\n" + facts.joinToString("") { (k, v) -> "$k: $v\n" })),
    )
    if (log.isNotBlank()) out += Part("logcat.txt", scrub.text(log))
    crashes.take(3).forEachIndexed { i, c -> out += Part("crash-${i + 1}.txt", scrub.text(c)) }
    return out
  }

  /** The newest [most] bytes of a log, from the start of a line. */
  fun tail(text: String, most: Int): String {
    val bytes = text.toByteArray()
    if (bytes.size <= most) return text
    var from = bytes.size - most
    // Past any UTF-8 continuation byte, then to the next line.
    while (from < bytes.size && (bytes[from].toInt() and 0xC0) == 0x80) from++
    val rest = String(bytes, from, bytes.size - from)
    val nl = rest.indexOf('\n')
    return if (nl >= 0) rest.substring(nl + 1) else rest
  }

  /** A zip of the parts, in the order Review showed them. */
  fun zip(parts: List<Part>): ByteArray {
    val out = ByteArrayOutputStream()
    ZipOutputStream(out).use { z ->
      for (p in parts) {
        z.putNextEntry(ZipEntry(p.name))
        z.write(p.text.toByteArray())
        z.closeEntry()
      }
    }
    return out.toByteArray()
  }

  /**
   * The zip written where the share sheet may hand it on (the cache's share/ folder): whole, or
   * not at all, so a full phone never leaves half a zip to share. Throws [java.io.IOException].
   */
  fun save(context: Context, parts: List<Part>, name: String): File {
    val dir = File(context.cacheDir, "share")
    if (!dir.isDirectory && !dir.mkdirs()) throw java.io.IOException("Couldn't make $dir")
    val file = File(dir, name)
    val part = File(dir, "$name.part")
    try {
      part.writeBytes(zip(parts))
      if (!part.renameTo(file)) throw java.io.IOException("Couldn't name the report $name")
    } finally {
      part.delete()
    }
    return file
  }

  /** The bug form, filled in: the title and the text fields GitHub fills from the address. */
  fun issueUrl(area: String, scrubbedReport: String, version: String, system: String, zip: String): String {
    val said = scrubbedReport.lines().firstNotNullOfOrNull { it.removePrefix("What happened: ").takeIf { s -> s != it } } ?: ""
    val log = "The attached $zip has the full report, made by Settings › Report a Problem."
    fun build(s: String) = "$NEW_ISSUE?template=bug_report.yml&title=${encode("${area.trim()}: $s".take(120))}" +
      "&what=${encode(s)}&version=${encode(version)}&system=${encode(system)}&log=${encode(log)}"
    var cut = said
    var url = build(cut)
    while (url.length > URL_MOST && cut.isNotEmpty()) {
      cut = cut.take(cut.length * 3 / 4)
      url = build("$cut…")
    }
    return url
  }

  private fun encode(s: String) = URLEncoder.encode(s, "UTF-8").replace("+", "%20")
}

/**
 * What a report must never carry, taken out by the desktop's rules (report.rs): an address or an
 * id becomes […], a file's name a short hash with its extension kept, a path's own folders the
 * same, and Skykeep's data folder's path is put as <app>.
 */
class Scrub(private val appDir: String?) {
  fun text(text: String): String = text.lines().joinToString("\n") { line(it) }

  private fun line(line: String): String {
    var l = line
    if (!appDir.isNullOrEmpty() && appDir.length > 1) l = l.replace(appDir, "<app>")
    l = namesWithSpaces(l)
    val out = StringBuilder()
    val word = StringBuilder()
    for (c in l) {
      if (c.isWhitespace()) { out.append(word(word.toString())); word.clear(); out.append(c) } else word.append(c)
    }
    out.append(word(word.toString()))
    return out.toString()
  }

  /**
   * A file's name with spaces in it, hashed whole before the line is taken word by word, which
   * would leave all but its last word: one in quotes ("Tax return 2026.pdf"), or a path whose
   * last part runs on to a word with an extension (`/storage/emulated/0/Pictures/Holiday in Goa.heic`).
   */
  private fun namesWithSpaces(line: String): String {
    val out = StringBuilder()
    var rest = line
    // Quoted: the quotes stay, what is inside becomes one hashed name.
    while (true) {
      val open = rest.indexOfFirst { it == '"' || it == '“' }
      if (open < 0) break
      val close = if (rest[open] == '“') '”' else '"'
      val end = rest.indexOf(close, open + 1)
      if (end < 0) break
      val inner = rest.substring(open + 1, end)
      out.append(rest, 0, open + 1)
      // Hashed parts have no spaces left; a kept folder's are put back.
      if (' ' in inner && (fileName(inner) != null || '/' in inner)) out.append(path(inner.replace(' ', NBSP)).replace(NBSP, ' '))
      else out.append(inner)
      out.append(close)
      rest = rest.substring(end + 1)
    }
    out.append(rest)
    // A path running on: its words joined to the one with an extension, at most four on.
    val words = out.split(' ')
    val joined = ArrayList<String>(words.size)
    var i = 0
    while (i < words.size) {
      val w = words[i]
      if ('/' in w && "://" !in w && fileName(w.trimEnd(*TRAILING)) == null) {
        val end = (i + 1 until minOf(words.size, i + 5)).firstOrNull { fileName(words[it].trimEnd(*TRAILING)) != null }
        if (end != null) {
          val whole = words.subList(i, end + 1).joinToString(NBSP.toString())
          val name = whole.trimEnd(*TRAILING)
          joined += path(name) + whole.substring(name.length)
          i = end + 1
          continue
        }
      }
      joined += w
      i++
    }
    return joined.joinToString(" ")
  }

  private fun word(w: String): String {
    if (w.isEmpty()) return w
    // The app's own folder, put as <app> by line(): its brackets are the marker's, not quotes.
    if (w.startsWith("<app>")) return "<app>" + word(w.substring(5))
    val start = w.indexOfFirst { it !in "\"'([<`“‘" }.let { if (it < 0) w.length else it }
    val end = w.indexOfLast { it !in "\"')]>`,;:”’." } + 1
    if (start >= end) return w
    val inner = w.substring(start, end)
    if (inner == "<app>" || inner == "[…]" || inner == "…") return w
    val kept = when {
      '@' in inner -> "[…]"
      '/' in inner -> path(inner)
      code(inner) || host(inner) -> inner
      idLike(inner) -> "[…]"
      else -> fileName(inner) ?: inner
    }
    return w.substring(0, start) + kept + w.substring(end)
  }

  /**
   * A frame of a Kotlin or Java trace (`….MainActivity.onCreate(MainActivity.kt:42`), a class of
   * the platform's or Skykeep's, or an app's package (`com.google.android.documentsui`,
   * `org.fdroid.fdroid`): code, kept so a crash still says where it was. A file's name with dots
   * in it (`my.family.vacation.heic`) is none of these, and [fileName] hashes it.
   */
  private fun code(w: String): Boolean =
    Regex("""^[\w$.]+\([\w$]+\.(kt|java):\d+$""").matches(w) ||
      Regex("""^(io\.github\.yashwanthkamireddi|java|javax|kotlin|kotlinx|android|androidx|uniffi|dalvik|libcore)\.[\w$.<>]+$""").matches(w) ||
      Regex("""^(com|org|net|io|dev)(\.[A-Za-z_][\w$]*){2,}$""").matches(w)

  /** Apple's and GitHub's hosts, which Skykeep talks to: never the person's. */
  private fun host(w: String): Boolean =
    listOf("icloud.com", "apple.com", "icloud.com.cn", "apple.com.cn", "github.com").any { w == it || w.endsWith(".$it") }

  private fun idLike(w: String): Boolean {
    val digits = w.count { it.isDigit() }
    return (w.length > 24 && digits > 0) ||
      (digits >= 6 && digits * 2 >= w.length && ':' !in w && '.' !in w) ||
      "::" in w || '%' in w
  }

  private fun path(w: String): String = if (host(w.removePrefix("https://").substringBefore('/'))) {
    // An address of Apple's or GitHub's: its path is an endpoint's; only an id is taken out.
    w.split('/').mapIndexed { i, part -> if (i > 0 && idLike(part)) "…" else part }.joinToString("/")
  } else w.split('/').joinToString("/") { part ->
    val plain = part in PLAIN || part.startsWith("<app>") || part.startsWith("io.github.yashwanthkamireddi") ||
      part.endsWith(".so") || part.endsWith(".kt") || part.endsWith(".java") || part.endsWith(".apk")
    if (plain) part else fileName(part) ?: hashed(part)
  }

  /**
   * A word that is a file's name (`Holiday.heic`, `IMG_2024.06.15.jpg`) as its hash and
   * extension, split at its last dot as the desktop's file_name is. Domains are not file names;
   * code was told apart before this, by [code].
   */
  private fun fileName(w: String): String? {
    val dot = w.lastIndexOf('.')
    if (dot <= 0) return null
    val ext = w.substring(dot + 1)
    if (ext.length !in 1..5 || !ext.all { it.isLetterOrDigit() && it.code < 128 } || ext.all { it.isDigit() }) return null
    if (ext.lowercase() in NOT_FILES) return null
    return hashed(w.substring(0, dot)) + "." + ext
  }

  private fun hashed(s: String): String =
    MessageDigest.getInstance("SHA-256").digest(s.toByteArray()).take(4).joinToString("") { "%02x".format(it) }

  private companion object {
    /** Holds a name's words together while it is hashed whole (namesWithSpaces). */
    const val NBSP = '\u00a0'

    /** What may follow a name in a sentence without being part of it. */
    val TRAILING = charArrayOf(':', ',', ';', '.', ')', ']', '"', '\'', '”', '’')

    val PLAIN = setOf(
      "", ".", "..", "data", "user", "0", "storage", "emulated", "sdcard", "system", "lib", "lib64", "apex",
      "vendor", "cache", "files", "proc", "dev", "share", "app",
    )
    val NOT_FILES = setOf("com", "net", "org", "cn", "io", "dev", "apple", "so", "kt", "java", "json", "apk")
  }
}
