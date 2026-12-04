package io.github.yashwanthkamireddi.skykeep.ui

import java.io.ByteArrayInputStream
import java.util.zip.ZipInputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Report a Problem on the phone holds what the desktop's does, scrubbed by the same rules
 * (src-tauri/src/report.rs): nothing of the person's, the zip exactly what Review showed, and an
 * issue address GitHub accepts.
 */
class ProblemReportTest {
  private val scrub = Scrub("/data/user/0/io.github.yashwanthkamireddi.skykeep")

  @Test fun nothingOfThePersonsIsLeft() {
    val out = scrub.text(
      "Couldn't upload /storage/emulated/0/DCIM/Camera/Holiday.heic for alex.smith@example.com\n" +
        "record FOLDER::com.apple.CloudDocs::1F2E3D4C5B6A79880 gone\n" +
        "opened /data/user/0/io.github.yashwanthkamireddi.skykeep/files/library.db",
    )
    for (gone in listOf("Holiday", "alex", "example.com", "1F2E3D4C", "Camera", "DCIM")) assertFalse("$gone in:\n$out", gone in out)
    val lines = out.lines()
    assertTrue(out, lines[0].startsWith("Couldn't upload /storage/emulated/0/") && lines[0].endsWith(".heic for […]"))
    assertEquals("record […] gone", lines[1])
    assertTrue(out, lines[2].startsWith("opened <app>/files/") && lines[2].endsWith(".db"))
  }

  /** The desktop's nothing_of_the_persons_is_left, on the phone's paths. */
  @Test fun namesWithSpacesAndDotsAreTakenOutWhole() {
    val out = scrub.text(
      "failed to read /storage/emulated/0/Pictures/Holiday in Goa.heic: denied\n" +
        "uploading \"Tax return 2026.pdf\" (3 of 5)\n" +
        "kept my.family.vacation.heic, IMG_2024.06.15.jpg and John.Smith.CV.docx\n" +
        "moved “/storage/emulated/0/My Photos/Beach day.jpg” to Drive",
    )
    for (gone in listOf("Pictures", "Holiday", "Goa", "Tax", "return", "family", "vacation", "2024.06", "John", "Smith", "My Photos", "Beach")) {
      assertFalse("$gone left in:\n$out", gone in out)
    }
    val lines = out.lines()
    assertTrue(out, lines[0].startsWith("failed to read /storage/emulated/0/") && lines[0].endsWith(".heic: denied"))
    assertTrue(out, lines[1].startsWith("uploading \"") && lines[1].endsWith(".pdf\" (3 of 5)"))
    assertTrue(out, Regex("""^kept [0-9a-f]{8}\.heic, [0-9a-f]{8}\.jpg and [0-9a-f]{8}\.docx$""").matches(lines[2]))
    assertTrue(out, lines[3].startsWith("moved “/storage/emulated/0/") && lines[3].endsWith(".jpg” to Drive"))
  }

  @Test fun packagesAndVersionsAreNotFiles() {
    for (kept in listOf(
      "installer org.fdroid.fdroid", "opened com.google.android.documentsui", "Skykeep 0.1.58 (158)",
      "java.io.IOException: ENOSPC", "\tat dalvik.system.NativeStart.main(Native Method)", "→ GET p123-ckdatabasews.icloud.com",
    )) assertEquals(kept, scrub.text(kept))
    // Someone's own server is theirs: its name is hashed, its path too.
    val other = scrub.text("← 401 cal.alexsmith.example.org/dav/calendars")
    assertFalse(other, "alexsmith" in other)
  }

  @Test fun codeInATraceStaysReadable() {
    val trace = "\tat io.github.yashwanthkamireddi.skykeep.ui.MainActivity.onCreate(MainActivity.kt:42)"
    assertEquals(trace, scrub.text(trace))
    val host = "← 421 p123-ckdatabasews.icloud.com"
    assertEquals(host, scrub.text(host))
  }

  @Test fun theSameNameHashesTheSameWay() {
    assertEquals(scrub.text("open Report.docx").substringAfter(' '), scrub.text("close Report.docx").substringAfter(' '))
  }

  @Test fun theLogTailStartsAtALineAndFits() {
    val log = "first line\nsecond line\nthird line\n"
    assertEquals(log, ProblemReport.tail(log, 1000))
    assertEquals("third line\n", ProblemReport.tail(log, 15))
    val big = "x".repeat(100) + "\n" + "é".repeat(ProblemReport.LOG_TAIL)
    assertTrue(ProblemReport.tail(big, ProblemReport.LOG_TAIL).toByteArray().size <= ProblemReport.LOG_TAIL)
  }

  @Test fun theZipHoldsExactlyWhatReviewShowed() {
    val parts = ProblemReport.parts(
      "Photos", "Holiday.heic from alex@example.com never uploads",
      listOf("Skykeep" to "0.1.58 (158)", "Android" to "16 (API 36)"),
      "12-03 21:00:00.000  4242  4242 W Skykeep : A photo wasn't backed up",
      List(5) { "crash $it" }, scrub,
    )
    assertEquals(listOf("report.txt", "system.txt", "logcat.txt", "crash-1.txt", "crash-2.txt", "crash-3.txt"), parts.map { it.name })
    val back = mutableListOf<Pair<String, String>>()
    ZipInputStream(ByteArrayInputStream(ProblemReport.zip(parts))).use { z ->
      while (true) {
        val e = z.nextEntry ?: break
        back += e.name to z.readBytes().decodeToString()
      }
    }
    assertEquals(parts.map { it.name to it.text }, back)
    val all = parts.joinToString("") { it.text }
    assertFalse(all, "alex" in all || "Holiday" in all)
    assertTrue(all, "Part of Skykeep: Photos" in all && "Android: 16 (API 36)" in all)
  }

  @Test fun theIssueAddressIsFilledInAndNeverTooLong() {
    val report = "Skykeep problem report\nWhat happened: " + "a long story ".repeat(2000) + "\n"
    val url = ProblemReport.issueUrl("iCloud Drive", report, "0.1.58", "Android 16, Pixel 9", "Skykeep report 2026-12-03 21.07.30.zip")
    assertTrue(url.length.toString(), url.length <= 7_500)
    assertTrue(url, url.startsWith("https://github.com/YashwanthKamireddi/Skykeep/issues/new?template=bug_report.yml&title=iCloud%20Drive%3A%20a%20long"))
    assertTrue(url, "&version=0.1.58&" in url && "&system=Android%2016%2C%20Pixel%209&" in url)
    val short = ProblemReport.issueUrl("Notes", "What happened: It hangs & stops\n", "0.1.58", "Android", "r.zip")
    assertTrue(short, "&what=It%20hangs%20%26%20stops&" in short)
  }

  @Test fun everyPartIsAnOptionOfTheBugForm() {
    val form = java.io.File("../../.github/ISSUE_TEMPLATE/bug_report.yml").readText()
    for (area in ProblemReport.AREAS) assertTrue("$area is not an option of the form", "        - $area\n" in form)
  }

  @Test fun theInstallerIsNamed() {
    assertEquals("a file, or adb", ProblemReport.installedFrom(null))
    assertEquals("Obtainium", ProblemReport.installedFrom("dev.imranr.obtainium"))
    assertEquals("a downloaded APK", ProblemReport.installedFrom("com.google.android.packageinstaller"))
    assertEquals("com.example.store", ProblemReport.installedFrom("com.example.store"))
  }
}
