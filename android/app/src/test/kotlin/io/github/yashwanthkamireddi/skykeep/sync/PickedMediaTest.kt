package io.github.yashwanthkamireddi.skykeep.sync

import io.github.yashwanthkamireddi.skykeep.sync.PickedMedia.Row
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Which MediaStore row a picked or shared address stands for, so it uploads with its name and location. */
class PickedMediaTest {
  private fun row(address: String, user: Int = 0): Row? {
    val rest = address.removePrefix("content://")
    return PickedMedia.rowOf(rest.substringBefore('/'), rest.substringAfter('/').split('/'), user)
  }

  /** The photo picker's item on this phone carries the row's id; whether it is a video, it doesn't say. */
  @Test
  fun photoPickerItemIsItsRow() {
    assertEquals(Row(27, null), row("content://media/picker/0/com.android.providers.media.photopicker/media/27"))
    assertEquals(Row(1000000034, null), row("content://media/picker_get_content/0/com.android.providers.media.photopicker/media/1000000034"))
  }

  /** A photo only in a cloud provider (Google Photos), or another user's (a work profile), has no row here. */
  @Test
  fun cloudOrOtherUsersItemHasNone() {
    assertNull(row("content://media/picker/0/com.google.android.apps.photos.cloudpicker/media/AF1Qip"))
    assertNull(row("content://media/picker/10/com.android.providers.media.photopicker/media/27"))
    assertEquals(Row(27, null), row("content://media/picker/10/com.android.providers.media.photopicker/media/27", user = 10))
    assertNull(row("content://media/picker_transcoded/0/com.android.providers.media.photopicker/media/27"))
  }

  /** A gallery's share and the Files app's Images and Videos name the row and its kind. */
  @Test
  fun mediaStoreAndFilesAppAddresses() {
    assertEquals(Row(27, false), row("content://media/external/images/media/27"))
    assertEquals(Row(31, true), row("content://media/external_primary/video/media/31"))
    assertEquals(Row(27, false), row("content://com.android.providers.media.documents/document/image:27"))
    assertEquals(Row(31, true), row("content://com.android.providers.media.documents/document/video:31"))
  }

  /** Anything else is read as Android hands it over. */
  @Test
  fun othersHaveNone() {
    assertNull(row("content://com.android.providers.media.documents/document/audio:5"))
    assertNull(row("content://com.android.externalstorage.documents/document/primary:DCIM/a.jpg"))
    assertNull(row("content://media/external/images/media/notanumber"))
    assertNull(row("content://media/external/audio/media/5"))
    assertNull(row("content://com.whatsapp.provider.media/item/27"))
  }
}
