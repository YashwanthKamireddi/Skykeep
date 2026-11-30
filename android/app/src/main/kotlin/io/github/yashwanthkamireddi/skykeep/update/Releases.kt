package io.github.yashwanthkamireddi.skykeep.update

import java.io.InputStream
import java.io.OutputStream
import java.security.MessageDigest

/**
 * The rules of Skykeep's own updates that need nothing of Android: which version is newer, which
 * file of a release is this phone's, and whether a downloaded file is exactly the one the
 * release lists. Kept apart so each is proven by a plain test (UpdateRulesTest).
 */

/**
 * A version as Skykeep's tags and Android's versionName write it: 0.1.46, v0.1.46, 1.0.0-rc.1.
 * Compared as Semantic Versioning does: number by number, and a prerelease (1.0.0-rc.1) before
 * the release it leads to (1.0.0). Build metadata (+abc) is ignored, as the standard says.
 */
data class Version(val numbers: List<Int>, val pre: List<String>) : Comparable<Version> {
  override fun compareTo(other: Version): Int {
    // 0.1 and 0.1.0 are the same version: a missing number counts as 0.
    for (i in 0 until maxOf(numbers.size, other.numbers.size)) {
      val c = numbers.getOrElse(i) { 0 }.compareTo(other.numbers.getOrElse(i) { 0 })
      if (c != 0) return c
    }
    if (pre.isEmpty() || other.pre.isEmpty()) return other.pre.size.compareTo(0) - pre.size.compareTo(0)
    for (i in 0 until minOf(pre.size, other.pre.size)) {
      val a = pre[i]
      val b = other.pre[i]
      val an = a.toIntOrNull()
      val bn = b.toIntOrNull()
      val c = when {
        an != null && bn != null -> an.compareTo(bn)
        // Numbers come before words: rc.2 before rc.beta.
        an != null -> -1
        bn != null -> 1
        else -> a.compareTo(b)
      }
      if (c != 0) return c
    }
    return pre.size.compareTo(other.pre.size)
  }

  override fun toString() = numbers.joinToString(".") + if (pre.isEmpty()) "" else "-" + pre.joinToString(".")

  companion object {
    /** The version `text` writes, or null for anything else: never a guess that could offer a wrong update. */
    fun parse(text: String?): Version? {
      val core = text?.trim()?.removePrefix("v")?.substringBefore('+') ?: return null
      val numbers = core.substringBefore('-').split('.')
      if (numbers.isEmpty() || numbers.size > 4 || numbers.any { it.isEmpty() || !it.all(Char::isDigit) || it.length > 9 }) return null
      val pre = if ('-' in core) core.substringAfter('-').split('.') else emptyList()
      if (pre.any { it.isEmpty() || !it.all { c -> c.isLetterOrDigit() || c == '-' } }) return null
      return Version(numbers.map(String::toInt), pre)
    }
  }
}

/** One file of a GitHub release, as its API lists it. [digest] is GitHub's own "sha256:…", when it gives one. */
data class Asset(val name: String, val size: Long, val url: String, val digest: String? = null)

/** A release this phone can update to: its version, its APK, and the checksum list that names the APK. */
data class Release(val version: Version, val apk: Asset, val sums: Asset)

/** Where every release's files are: anything else in a release's list is never downloaded. */
const val DOWNLOADS = "https://github.com/YashwanthKamireddi/Skykeep/releases/download/"

/** The checksum list release.yml publishes beside the APK (linux.yml writes it, with sha256sum). */
const val SUMS = "SHA256SUMS-android.txt"

/**
 * The release `tag` names as this phone's update, from its files: the APK named with the version
 * (Skykeep-0.1.46-android.apk, the same bytes as Skykeep-android.apk; the versioned one is chosen
 * so the file can never be a later release's) and the checksum list. Null when either is missing,
 * a file is somewhere other than this project's releases, or the tag is not a version, so a
 * half-published release is never offered.
 */
fun releaseOf(tag: String, assets: List<Asset>): Release? {
  val version = Version.parse(tag) ?: return null
  val bare = tag.trim().removePrefix("v")
  fun named(name: String) = assets.firstOrNull { it.name == name && it.url.startsWith(DOWNLOADS) && it.size > 0 }
  val apk = named("Skykeep-$bare-android.apk") ?: return null
  val sums = named(SUMS) ?: return null
  return Release(version, apk, sums)
}

/**
 * The SHA-256 the checksum list gives for the file `name`, in lowercase hex, or null when the list
 * doesn't name it. sha256sum writes "<hash>  <name>" (or "<hash> *<name>" in binary mode). When
 * GitHub also gives its own digest of the file, the two must agree, or the release is not
 * trusted at all.
 */
fun checksumOf(sums: String, name: String, digest: String? = null): String? {
  val listed = sums.lineSequence()
    .map { it.trim() }
    .mapNotNull { line ->
      val hash = line.substringBefore(' ').lowercase()
      val file = line.substringAfter(' ', "").trimStart().removePrefix("*")
      hash.takeIf { file == name && it.length == 64 && it.all { c -> c in '0'..'9' || c in 'a'..'f' } }
    }
    .toList()
  // A list naming the file twice, with two hashes, says nothing certain.
  val hash = listed.distinct().singleOrNull() ?: return null
  val github = digest?.takeIf { it.startsWith("sha256:") }?.removePrefix("sha256:")?.lowercase()
  return if (github == null || github == hash) hash else null
}

/** How a downloaded file compared with what the release says it is. */
sealed interface Check {
  data object Matches : Check
  /** More or fewer bytes than the release lists: cut short, or not the file at all. */
  data class WrongSize(val got: Long) : Check
  /** The right size and different bytes: damaged on the way, or replaced. */
  data class WrongChecksum(val got: String) : Check
}

/**
 * `input` copied to `output` while it is measured and hashed, then compared with the `size` and
 * `sha256` the release lists. Stops as soon as more bytes arrive than the release lists, so a
 * wrong file can never fill the phone. [progress] hears the bytes copied so far.
 */
fun copyChecked(input: InputStream, output: OutputStream, size: Long, sha256: String, progress: (Long) -> Unit = {}): Check {
  val digest = MessageDigest.getInstance("SHA-256")
  val buffer = ByteArray(64 * 1024)
  var copied = 0L
  while (true) {
    val n = input.read(buffer)
    if (n < 0) break
    copied += n
    if (copied > size) return Check.WrongSize(copied)
    digest.update(buffer, 0, n)
    output.write(buffer, 0, n)
    progress(copied)
  }
  if (copied != size) return Check.WrongSize(copied)
  val got = digest.digest().joinToString("") { "%02x".format(it) }
  return if (got == sha256.lowercase()) Check.Matches else Check.WrongChecksum(got)
}
