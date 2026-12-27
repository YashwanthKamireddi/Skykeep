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
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.KCopy
import uniffi.quince_mobile.KKind
import uniffi.quince_mobile.KPhoto
import uniffi.quince_mobile.PSize

private val refuse = Proxy.newProxyInstance(
  AccountInterface::class.java.classLoader, arrayOf(AccountInterface::class.java),
) { _, m, _ -> throw UnsupportedOperationException("fake engine: ${m.name}") } as AccountInterface

/** A made-up iCloud of two photos. */
private class FakeCloud : AccountInterface by refuse {
  val records = HashMap<Pair<KKind, String>, KCopy>()
  val photos = listOf(KPhoto("p1", "IMG_0001.JPG", 1_700_000_000, false, null), KPhoto("p2", "../IMG_0002.JPG", 1_700_000_100, false, null))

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
}

/**
 * The copies of photos kept in shared storage (#590), through the real MediaStore: each lands in
 * Pictures/Skykeep once; a copy the person deleted is not made again until the setting is turned
 * on again. A copy made twice is the person's storage; one brought back after they deleted it is
 * their trust.
 */
@RunWith(AndroidJUnit4::class)
class KeepCopiesTest {
  private val context = InstrumentationRegistry.getInstrumentation().targetContext
  private val cr: ContentResolver = context.contentResolver
  private val cloud = FakeCloud()
  private val images = MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)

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

  private fun clear() {
    cr.delete(images, "${MediaStore.MediaColumns.RELATIVE_PATH} LIKE ?", arrayOf("Pictures/Skykeep/%"))
  }

  @Before fun setUp() {
    clear()
    KeepCopies.set(context, true)
  }

  @After fun tearDown() {
    clear()
    KeepCopies.set(context, false)
  }

  @Test fun photosAreCopiedOnceEachIntoPictures() {
    run()
    run()
    // The second photo's name came with "../": it lands in Pictures/Skykeep all the same, not hidden.
    assertEquals(listOf("Pictures/Skykeep/IMG_0001.JPG", "Pictures/Skykeep/_IMG_0002.JPG"), kept(images, "Pictures/Skykeep/").keys.toList())
    assertEquals(2, cloud.keepCopies(KKind.PHOTOS).size)
  }

  @Test fun aCopyThePersonDeletedComesBackOnlyWhenTurnedOnAgain() {
    run()
    cr.delete(kept(images, "Pictures/Skykeep/").getValue("Pictures/Skykeep/IMG_0001.JPG"), null, null)
    run()
    assertEquals(listOf("Pictures/Skykeep/_IMG_0002.JPG"), kept(images, "Pictures/Skykeep/").keys.toList())
    // Turned on again: every copy is there once more.
    KeepCopies.set(context, true)
    run()
    assertEquals(listOf("Pictures/Skykeep/IMG_0001.JPG", "Pictures/Skykeep/_IMG_0002.JPG"), kept(images, "Pictures/Skykeep/").keys.toList())
  }
}
