package io.github.yashwanthkamireddi.skykeep.sync

import android.content.ContentUris
import android.content.Context
import android.net.Uri
import android.provider.MediaStore

/**
 * A photo or video picked (Android's photo picker, the Files app) or shared from a gallery, read
 * as the phone keeps it. The photo picker hands apps a copy named after its number ("27.jpg")
 * with the location removed, and it refuses to give the original
 * (MediaStore.setRequireOriginal on a picker address is unsupported), so an upload from it would
 * reach iCloud without its name or where it was taken. When the person has let Skykeep read
 * their photos (as Photo Backup asks), the same item is read from its MediaStore row instead:
 * its own name, and its original bytes, location included when that was allowed too.
 */
object PickedMedia {
  /** The photo picker's provider for what is on this phone (not a cloud provider's items). */
  internal const val PICKER_LOCAL = "com.android.providers.media.photopicker"

  /** The Files app's Images and Videos (Android 10–12's picker too, through androidx). */
  internal const val MEDIA_DOCUMENTS = "com.android.providers.media.documents"

  /** A MediaStore row: its id, and whether it is a video (null when the address doesn't say). */
  data class Row(val id: Long, val video: Boolean?)

  /**
   * The MediaStore row an address stands for, from its parts alone, or null when it stands for
   * none on this phone for this user:
   * - the photo picker's, content://media/picker/0/com.android.providers.media.photopicker/media/27
   *   (picker_get_content when it came through Get Content), whose number is the row's id;
   * - MediaStore's own, content://media/external/images/media/27 (a gallery's share);
   * - the Files app's, content://com.android.providers.media.documents/document/image:27.
   * A cloud provider's picker item (a photo only in Google Photos) has no row here.
   */
  fun rowOf(authority: String?, segments: List<String>, user: Int): Row? = when (authority) {
    MediaStore.AUTHORITY -> when {
      segments.size == 5 && segments[0] in PICKED && segments[2] == PICKER_LOCAL && segments[3] == "media" ->
        segments[4].toLongOrNull()?.takeIf { segments[1] == user.toString() }?.let { Row(it, null) }
      segments.size == 4 && segments[2] == "media" && segments[1] in COLLECTIONS ->
        segments[3].toLongOrNull()?.let { Row(it, segments[1] == "video") }
      else -> null
    }
    MEDIA_DOCUMENTS -> segments.takeIf { it.size == 2 && it[0] == "document" }?.get(1)?.split(':')
      ?.takeIf { it.size == 2 && it[0] in DOCUMENTS }
      ?.let { (kind, id) -> id.toLongOrNull()?.let { Row(it, kind == "video") } }
    else -> null
  }

  private val PICKED = setOf("picker", "picker_get_content")
  private val COLLECTIONS = setOf("images", "video")
  private val DOCUMENTS = setOf("image", "video")

  /** A picked item as MediaStore keeps it: where to read it, its own name, and whether its location comes too. */
  data class Original(val read: Uri, val name: String, val located: Boolean)

  /**
   * The item read from its MediaStore row, or null when it has none or Skykeep may not read it
   * there (no photo access, or Android 14's "selected photos" access without this one). Access is
   * proved by reading the row, never assumed from a permission.
   */
  fun original(context: Context, uri: Uri): Original? {
    // Android's own user number: a picker item from a work profile is another user's row.
    val row = rowOf(uri.authority, uri.pathSegments, android.os.Process.myUid() / 100_000) ?: return null
    val video = row.video ?: context.contentResolver.getType(uri)?.startsWith("video/") ?: return null
    val collection = if (video) MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
    else MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
    val store = ContentUris.withAppendedId(collection, row.id)
    val name = runCatching {
      context.contentResolver.query(store, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)
        ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
    }.getOrNull() ?: return null
    val read = PhotoBackup.original(context, store)
    return Original(read, name, located = read != store)
  }
}
