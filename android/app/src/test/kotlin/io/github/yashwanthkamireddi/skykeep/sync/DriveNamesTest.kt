package io.github.yashwanthkamireddi.skykeep.sync

import android.provider.DocumentsContract.Document
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * What a new file is called in an iCloud Drive folder, and which uploads a folder lists: a name
 * clash never goes up as a conflicted copy, a file never loses its type, an upload resumed after
 * the process ended is never sent twice, and one that couldn't go stays listed with its reason.
 */
class DriveNamesTest {
  @get:Rule val tmp = TemporaryFolder()

  private val exts = mapOf("text/plain" to "txt", "application/pdf" to "pdf", "image/jpeg" to "jpg")
  private fun ext(name: String, mime: String) =
    DriveNames.withExtension(name, mime, { exts[it] }, { e -> exts.entries.firstOrNull { it.value == e || (e == "jpeg" && it.value == "jpg") }?.key })

  @Test fun aNewFileGetsItsTypesExtension() {
    assertEquals("Notes.txt", ext("Notes", "text/plain"))
    assertEquals("Notes.txt", ext("Notes.txt", "text/plain"))
    assertEquals("photo.jpeg", ext("photo.jpeg", "image/jpeg"))
    assertEquals("v1.2.pdf", ext("v1.2", "application/pdf"))
    assertEquals("Folder", ext("Folder", Document.MIME_TYPE_DIR))
    assertEquals("blob", ext("blob", "application/octet-stream"))
  }

  @Test fun aClashTakesTheNextFreeNumber() {
    assertEquals("Report.pdf", DriveNames.unique("Report.pdf", listOf("Other.pdf")))
    assertEquals("Report (1).pdf", DriveNames.unique("Report.pdf", listOf("report.PDF")))
    assertEquals("Report (2).pdf", DriveNames.unique("Report.pdf", listOf("Report.pdf", "Report (1).pdf")))
    assertEquals("Trip.2026 (1)", DriveNames.unique("Trip.2026", listOf("Trip.2026"), folder = true))
    assertEquals(".env (1)", DriveNames.unique(".env", listOf(".env")))
  }

  @Test fun anUploadResumedIsNotSentTwice() {
    val taken = mapOf("scan.pdf" to 100L)
    assertNull(DriveNames.forUpload("scan.pdf", 100, taken, resumed = true))
    assertEquals("scan (1).pdf", DriveNames.forUpload("scan.pdf", 100, taken, resumed = false))
    assertEquals("scan (1).pdf", DriveNames.forUpload("scan.pdf", 99, taken, resumed = true))
    assertEquals("new.pdf", DriveNames.forUpload("new.pdf", 1, taken, resumed = true))
  }

  @Test fun aFolderListsItsOwnUploadsWithWhyOneDidntGo() {
    val dir = tmp.root
    fun batch(name: String, folder: String, files: List<String>, outcome: String? = null, ended: Boolean = false) =
      java.io.File(dir, name).apply {
        mkdirs()
        java.io.File(this, ".folder").writeText(folder)
        files.forEachIndexed { i, f -> java.io.File(this, "$i/$f").apply { parentFile!!.mkdirs(); writeText("x") } }
        outcome?.let { java.io.File(this, ".outcome").writeText(it) }
        if (ended) java.io.File(this, ".ended").createNewFile()
      }
    batch("drive-a", "F1", listOf("a.pdf", "b.pdf"))
    batch("drive-b", "F1", listOf("c.pdf"), outcome = "D\tz.pdf\nR\tc.pdf: Apple refused it\n", ended = true)
    batch("drive-c", "F2", listOf("other.pdf"))
    batch("photos-d", "F1", listOf("photo.jpg"))
    val listed = SendToIphone.driveUploadsIn(dir, "F1")
    assertEquals(listOf("a.pdf", "b.pdf", "c.pdf"), listed.map { it.name }.sorted())
    assertEquals(listOf(null, null, "Apple refused it"), listed.sortedBy { it.name }.map { it.reason })
    SendToIphone.letGo(listed.first { it.name == "c.pdf" })
    assertEquals(false, java.io.File(dir, "drive-b").exists())
  }
}
