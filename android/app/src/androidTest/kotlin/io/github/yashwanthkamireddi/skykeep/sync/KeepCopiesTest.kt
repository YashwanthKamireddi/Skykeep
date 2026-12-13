package io.github.yashwanthkamireddi.skykeep.sync

import android.content.ContentResolver
import android.content.ContentUris
import android.graphics.Bitmap
import android.net.Uri
import android.provider.MediaStore
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.lang.reflect.Proxy
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.DItem
import uniffi.quince_mobile.KCopy
import uniffi.quince_mobile.KKind
import uniffi.quince_mobile.KPhoto
import uniffi.quince_mobile.PSize

private val refuse = Proxy.newProxyInstance(
  AccountInterface::class.java.classLoader, arrayOf(AccountInterface::class.java),
) { _, m, _ -> throw UnsupportedOperationException("fake engine: ${m.name}") } as AccountInterface

/** A made-up iCloud: two photos, and a Drive of a folder and two files, changed as a test says. */
private class FakeCloud : AccountInterface by refuse {
  val records = HashMap<Pair<KKind, String>, KCopy>()
  val photos = listOf(KPhoto("p1", "IMG_0001.JPG", 1_700_000_000, false, null), KPhoto("p2", "../IMG_0002.JPG", 1_700_000_100, false, null))
  val files = linkedMapOf(
    "FILE::a" to DItem("FILE::a", "FOLDER::docs", "a.txt", false, 3, null, null, "v1"),
    "FILE::b" to DItem("FILE::b", ROOT, "b.txt", false, 3, null, null, "v1"),
  )
  val bytes = hashMapOf("FILE::a" to "one", "FILE::b" to "bee")

  override fun keepPhotosDue(limit: UInt, skip: List<String>) =
    photos.filter { (KKind.PHOTOS to it.id) !in records && it.id !in skip }.take(limit.toInt())

  override fun photoFile(id: String, size: PSize, path: String): Boolean {
    check(size == PSize.ORIGINAL)
    val picture = Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888)
    File(path).outputStream().use { picture.compress(Bitmap.CompressFormat.JPEG, 90, it) }
    return true
  }

  override fun keepCopies(kind: KKind) = records.filterKeys { it.first == kind }.values.toList()
  override fun keepDone(kind: KKind, item: String, uri: String, size: Long, version: String?) { records[kind to item] = KCopy(item, uri, version) }
  override fun keepForget(kind: KKind, items: List<String>) { items.forEach { records.remove(kind to it) } }

  override fun driveRoot() = ROOT
  override fun driveChildren(folder: String, fresh: Boolean): List<DItem> =
    (if (folder == ROOT) listOf(DItem("FOLDER::docs", ROOT, "Docs", true, null, null, 1, "f")) else emptyList()) +
      files.values.filter { it.parentId == folder }

  override fun driveDownload(id: String, path: String) = File(path).writeText(bytes.getValue(id))

  companion object { const val ROOT = "FOLDER::root" }
}

/**
 * The copies kept in shared storage (#590), through the real MediaStore: photos land in
 * Pictures/Skykeep once each; Drive files in Download/Skykeep in their folders, written again in
 * place when iCloud has a new version and moved when moved there; a copy the person deleted is not
 * made again until the setting is turned on again. A copy made twice, or written over the wrong
 * file, is the person's storage and trust; so is one brought back after they deleted it.
 */
@RunWith(AndroidJUnit4::class)
class KeepCopiesTest {
  private val context = InstrumentationRegistry.getInstrumentation().targetContext
  private val cr: ContentResolver = context.contentResolver
  private val cloud = FakeCloud()
  private val images = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
  private val downloads = MediaStore.Downloads.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)

  private fun run() = assertEquals(
    KeepCopies.Ended.Done,
    KeepCopies.run(context, cloud, android.os.SystemClock.elapsedRealtime() + 60_000, { false }, { true }),
  )

  /** Every copy of ours in `collection` under `folder`: "folder/name" to its address. */
  private fun kept(collection: Uri, folder: String): Map<String, Uri> {
    val out = sortedMapOf<String, Uri>()
    cr.query(
      collection, arrayOf(MediaStore.MediaColumns._ID, MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.MediaColumns.DISPLAY_NAME),
      "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?", arrayOf("$folder%"), null,
    )?.use { c -> while (c.moveToNext()) out[c.getString(1) + c.getString(2)] = ContentUris.withAppendedId(collection, c.getLong(0)) }
    return out
  }

  private fun text(uri: Uri) = cr.openInputStream(uri)!!.use { it.readBytes().decodeToString() }

  private fun clear() {
    cr.delete(images, "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?", arrayOf("Pictures/Skykeep/%"))
    cr.delete(downloads, "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?", arrayOf("Download/Skykeep/%"))
  }

  @Before fun setUp() {
    clear()
    KeepCopies.set(context, KKind.PHOTOS, true)
    KeepCopies.set(context, KKind.DRIVE, true)
  }

  @After fun tearDown() {
    clear()
    KeepCopies.set(context, KKind.PHOTOS, false)
    KeepCopies.set(context, KKind.DRIVE, false)
  }

  @Test fun photosAreCopiedOnceEachIntoPictures() {
    run()
    run()
    // The second photo's name came with "../": it lands in Pictures/Skykeep all the same, not hidden.
    assertEquals(listOf("Pictures/Skykeep/IMG_0001.JPG", "Pictures/Skykeep/_IMG_0002.JPG"), kept(images, "Pictures/Skykeep/").keys.toList())
    assertEquals(2, cloud.keepCopies(KKind.PHOTOS).size)
  }

  @Test fun driveFilesAreKeptUpToDateInTheirFolders() {
    run()
    var here = kept(downloads, "Download/Skykeep/")
    assertEquals(listOf("Download/Skykeep/Docs/a.txt", "Download/Skykeep/b.txt"), here.keys.toList())
    val a = here.getValue("Download/Skykeep/Docs/a.txt")
    assertEquals("one", text(a))

    // A new version in iCloud, then a.txt renamed and moved to the top: the same copy, written
    // again and moved, never a second one beside it.
    cloud.bytes["FILE::a"] = "two!"
    cloud.files["FILE::a"] = DItem("FILE::a", FakeCloud.ROOT, "c.txt", false, 4, null, null, "v2")
    KeepCopies.set(context, KKind.DRIVE, true) // due now, not in six hours
    run()
    here = kept(downloads, "Download/Skykeep/")
    assertEquals(listOf("Download/Skykeep/b.txt", "Download/Skykeep/c.txt"), here.keys.toList())
    assertEquals(a, here.getValue("Download/Skykeep/c.txt"))
    assertEquals("two!", text(a))
  }

  @Test fun aCopyThePersonDeletedComesBackOnlyWhenTurnedOnAgain() {
    run()
    cr.delete(kept(downloads, "Download/Skykeep/").getValue("Download/Skykeep/b.txt"), null, null)
    cloud.files["FILE::b"] = cloud.files.getValue("FILE::b").copy(etag = "v2")
    // Walked again (as every few hours), with a new version in iCloud: still left deleted.
    context.getSharedPreferences("keep-copies", android.content.Context.MODE_PRIVATE).edit().putLong("drive-walked", 0).commit()
    run()
    assertNull(kept(downloads, "Download/Skykeep/")["Download/Skykeep/b.txt"])
    // Turned on again: every copy is there once more.
    KeepCopies.set(context, KKind.DRIVE, true)
    run()
    assertEquals("bee", text(kept(downloads, "Download/Skykeep/").getValue("Download/Skykeep/b.txt")))
  }
}
