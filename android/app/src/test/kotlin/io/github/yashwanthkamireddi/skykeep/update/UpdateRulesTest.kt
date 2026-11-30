package io.github.yashwanthkamireddi.skykeep.update

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.security.MessageDigest

/** Skykeep's own updates on Android: which version is newer, which file is the update, and whether a download is it. */
class UpdateRulesTest {
  private fun v(text: String) = Version.parse(text)!!

  /** Compared number by number, never as text: 0.1.10 is later than 0.1.9, 0.2.0 than 0.1.99. */
  @Test
  fun versionsCompareAsNumbers() {
    assertTrue(v("0.1.10") > v("0.1.9"))
    assertTrue(v("0.2.0") > v("0.1.99"))
    assertTrue(v("1.0.0") > v("0.99.99"))
    assertTrue(v("0.1.47") > v("0.1.46"))
    assertEquals(0, v("0.1.46").compareTo(v("0.1.46")))
  }

  /** A tag's "v" and the build metadata change nothing, and 0.1 is 0.1.0. */
  @Test
  fun tagsAndVersionNamesAreTheSameVersion() {
    assertEquals(0, v("v0.1.46").compareTo(v("0.1.46")))
    assertEquals(0, v("0.1.46+build.7").compareTo(v("0.1.46")))
    assertEquals(0, v("0.1").compareTo(v("0.1.0")))
  }

  /** Semantic Versioning's order for prereleases: each before its release, numbers before words. */
  @Test
  fun aPrereleaseComesBeforeItsRelease() {
    val order = listOf("1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2", "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0")
    for ((a, b) in order.zipWithNext()) assertTrue("$a < $b", v(a) < v(b))
    assertTrue(v("1.0.0-rc.1") > v("0.9.9"))
  }

  /** Anything that isn't a version is null: no update is offered on a guess. */
  @Test
  fun aNonVersionIsNull() {
    for (bad in listOf(null, "", "latest", "v", "0..1", "0.1.x", "1.0.0-", "1.0.0-rc..1", "1.2.3.4.5", "nightly-2026"))
      assertNull(bad, Version.parse(bad))
  }

  private val apk = Asset("Skykeep-0.1.47-android.apk", 16_239_311, "${DOWNLOADS}v0.1.47/Skykeep-0.1.47-android.apk")
  private val sums = Asset(SUMS, 93, "${DOWNLOADS}v0.1.47/$SUMS")
  private val unversioned = Asset("Skykeep-android.apk", 16_239_311, "${DOWNLOADS}v0.1.47/Skykeep-android.apk")

  /** The update is the APK named with the release's version, beside its checksum list. */
  @Test
  fun theReleasesVersionedApkIsTheUpdate() {
    val release = releaseOf("v0.1.47", listOf(unversioned, sums, apk, Asset("latest.json", 1, "${DOWNLOADS}v0.1.47/latest.json")))!!
    assertEquals(v("0.1.47"), release.version)
    assertEquals(apk, release.apk)
    assertEquals(sums, release.sums)
  }

  /** A release missing its APK or its checksums, or with a file from elsewhere, is never offered. */
  @Test
  fun aHalfPublishedOrForeignReleaseIsNotOffered() {
    assertNull(releaseOf("v0.1.47", listOf(unversioned, sums)))
    assertNull(releaseOf("v0.1.47", listOf(apk)))
    assertNull(releaseOf("v0.1.47", listOf(apk.copy(url = "https://example.com/Skykeep-0.1.47-android.apk"), sums)))
    assertNull(releaseOf("v0.1.47", listOf(apk.copy(size = 0), sums)))
    assertNull(releaseOf("latest", listOf(apk, sums)))
  }

  private val hash = "ce1b2fe1ca141cb17395186b6139555260e114f27ac6c93ae9a7fda15bbd43f7"

  /** sha256sum's own line, text or binary mode, read for the file it names and no other. */
  @Test
  fun theChecksumListGivesTheFilesHash() {
    assertEquals(hash, checksumOf("$hash  Skykeep-0.1.47-android.apk\n", apk.name))
    assertEquals(hash, checksumOf("$hash *Skykeep-0.1.47-android.apk", apk.name))
    assertEquals(hash, checksumOf("${hash.uppercase()}  Skykeep-0.1.47-android.apk\r\n", apk.name))
    assertNull(checksumOf("$hash  Skykeep-0.1.46-android.apk\n", apk.name))
    assertNull(checksumOf("$hash  Skykeep-0.1.47-android.apk.old\n", apk.name))
    assertNull(checksumOf("abc123  Skykeep-0.1.47-android.apk\n", apk.name))
    assertNull(checksumOf("", apk.name))
  }

  /** Two different hashes for one file, or GitHub's digest disagreeing with the list: not trusted. */
  @Test
  fun disagreeingChecksumsAreNotTrusted() {
    val other = "0".repeat(64)
    assertNull(checksumOf("$hash  ${apk.name}\n$other  ${apk.name}\n", apk.name))
    assertEquals(hash, checksumOf("$hash  ${apk.name}\n$hash  ${apk.name}\n", apk.name))
    assertEquals(hash, checksumOf("$hash  ${apk.name}", apk.name, "sha256:$hash"))
    assertNull(checksumOf("$hash  ${apk.name}", apk.name, "sha256:$other"))
  }

  private fun sha(bytes: ByteArray) = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }

  /** The exact file, at its listed size and hash, is copied whole and passes. */
  @Test
  fun theExactFilePasses() {
    val bytes = ByteArray(300_000) { (it * 31).toByte() }
    val out = ByteArrayOutputStream()
    var heard = 0L
    assertEquals(Check.Matches, copyChecked(ByteArrayInputStream(bytes), out, bytes.size.toLong(), sha(bytes).uppercase()) { heard = it })
    assertTrue(out.toByteArray().contentEquals(bytes))
    assertEquals(bytes.size.toLong(), heard)
  }

  /** A download cut short, or longer than listed, fails on its size; a longer one stops early. */
  @Test
  fun aWrongSizeFails() {
    val bytes = ByteArray(200_000) { it.toByte() }
    assertEquals(Check.WrongSize(100_000), copyChecked(ByteArrayInputStream(bytes, 0, 100_000), ByteArrayOutputStream(), 200_000, sha(bytes)))
    val out = ByteArrayOutputStream()
    val longer = copyChecked(ByteArrayInputStream(bytes), out, 100_000, sha(bytes))
    assertTrue(longer is Check.WrongSize)
    assertTrue("stopped before writing past the listed size", out.size() <= 100_000)
  }

  /** One byte changed, at the right size, fails on its hash. */
  @Test
  fun oneChangedByteFails() {
    val bytes = ByteArray(200_000) { it.toByte() }
    val damaged = bytes.copyOf().also { it[123_456] = (it[123_456] + 1).toByte() }
    val check = copyChecked(ByteArrayInputStream(damaged), ByteArrayOutputStream(), bytes.size.toLong(), sha(bytes))
    assertEquals(Check.WrongChecksum(sha(damaged)), check)
  }
}
