package io.github.yashwanthkamireddi.skykeep.ui.drive

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.provider.DocumentsContract
import android.text.format.DateUtils
import android.text.format.Formatter
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.DriveFiles
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.mark
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.DItem

/** The mark for a Drive item by its name: a folder, or a file's kind (Drive, Search). */
internal fun driveIcon(name: String, folder: Boolean): Int {
  if (folder) return R.drawable.ic_folder
  val mime = DriveFiles.mimeOfName(name)
  val ext = name.substringAfterLast('.', "").lowercase()
  return when {
    mime.startsWith("image/") -> R.drawable.ic_file_image
    mime.startsWith("video/") -> R.drawable.ic_file_video
    mime.startsWith("audio/") -> R.drawable.ic_file_audio
    ext in setOf("zip", "gz", "tar", "7z", "rar", "xz") -> R.drawable.ic_file_archive
    ext in setOf("numbers", "xlsx", "xls", "csv", "ods") -> R.drawable.ic_file_sheet
    ext in setOf("key", "pptx", "ppt", "odp") -> R.drawable.ic_file_slides
    mime.startsWith("text/") || ext in setOf("pdf", "pages", "docx", "doc", "rtf", "md", "odt") -> R.drawable.ic_file_text
    else -> R.drawable.ic_file
  }
}

/** An item's address in iCloud Drive's own provider, which serves it as another app reads it. */
private fun uriOf(context: Context, item: DItem) = DocumentsContract.buildDocumentUri("${context.packageName}.drive", item.id)

/**
 * A Drive file opened in the app the phone uses for its kind: a plain view, so Android offers
 * "Always" for the kind, handed over through iCloud Drive's own provider, which serves the file
 * as that app reads it (a film plays, a long PDF opens, before it has all arrived). Answers what
 * to say when no app opens it.
 */
internal fun openDriveFile(context: Context, item: DItem): String? {
  val view = Intent(Intent.ACTION_VIEW).setDataAndType(uriOf(context, item), DriveFiles.mimeOf(item))
    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
  return try {
    context.startActivity(view)
    null
  } catch (_: ActivityNotFoundException) {
    val ext = item.name.substringAfterLast('.', "")
    if (ext.isEmpty()) context.getString(R.string.drive_no_app_kind) else context.getString(R.string.drive_no_app_ext, ext)
  }
}

/** A Drive file handed to the share sheet, read through the provider as the app it goes to asks. */
internal fun shareDriveFile(context: Context, item: DItem) {
  val send = Intent(Intent.ACTION_SEND).setType(DriveFiles.mimeOf(item))
    .putExtra(Intent.EXTRA_STREAM, uriOf(context, item))
    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
  runCatching { context.startActivity(Intent.createChooser(send, item.name).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
}

/** A row's second line: "date · size" for a file, "n items" for a folder. */
internal fun detailOf(context: Context, item: DItem): String? =
  if (item.folder) item.children?.let { context.resources.getQuantityString(R.plurals.drive_items, it.toInt(), it.toInt()) }
  else listOfNotNull(
    item.modifiedAt?.let { DateUtils.getRelativeTimeSpanString(it * 1000, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString() },
    item.size?.let { Formatter.formatShortFileSize(context, it) },
  ).joinToString(" · ").ifEmpty { null }

/** How a folder is listed: by name (A to Z), date (newest first), size (largest first) or kind; folders first. */
internal enum class DriveSort(val label: Int) {
  Name(R.string.drive_sort_name), Date(R.string.drive_sort_date), Size(R.string.drive_sort_size), Kind(R.string.drive_sort_kind);

  fun order(items: List<DItem>): List<DItem> {
    val byName = compareBy<DItem, String>(String.CASE_INSENSITIVE_ORDER) { it.name }
    val within: Comparator<DItem> = when (this) {
      Name -> byName
      Date -> compareByDescending<DItem> { it.modifiedAt ?: 0 }.then(byName)
      Size -> compareByDescending<DItem> { it.size ?: 0 }.then(byName)
      Kind -> compareBy<DItem> { it.name.substringAfterLast('.', "").lowercase() }.then(byName)
    }
    return items.sortedWith(compareBy<DItem> { !it.folder }.then(within))
  }
}

/** Drive's view options, as the Files app keeps them: list or icons, and the order. */
internal object DriveView {
  private fun prefs(context: Context) = context.getSharedPreferences("drive", Context.MODE_PRIVATE)
  fun icons(context: Context) = prefs(context).getBoolean("icons", false)
  fun setIcons(context: Context, on: Boolean) = prefs(context).edit().putBoolean("icons", on).apply()
  fun sort(context: Context) = runCatching { DriveSort.valueOf(prefs(context).getString("sort", null) ?: "") }.getOrDefault(DriveSort.Name)
  fun setSort(context: Context, sort: DriveSort) = prefs(context).edit().putString("sort", sort.name).apply()
}

/** Pictures of files drawn lately, kept in memory by file and version (about 12 MB). */
private val thumbs = object : LruCache<String, ImageBitmap>(12 * 1024 * 1024) {
  override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4
}

/**
 * A file's picture, as the Files app gets it: through iCloud Drive's own provider, which asks
 * Apple for a whole folder's at once and keeps them (DriveProvider.openDocumentThumbnail). Null
 * until it comes, and for a file there is none of.
 */
@Composable
private fun rememberThumb(item: DItem, px: Int): ImageBitmap? {
  val context = LocalContext.current
  val key = "${item.id}:${item.etag ?: item.modifiedAt}:$px"
  val held = remember(key) { thumbs.get(key) }
  if (held != null || !DriveFiles.thumbnailable(item)) return held
  val got by produceState<ImageBitmap?>(null, key) {
    value = withContext(Dispatchers.IO) {
      runCatching {
        DocumentsContract.getDocumentThumbnail(context.contentResolver, uriOf(context, item), android.graphics.Point(px, px), null)
          ?.asImageBitmap()?.also { thumbs.put(key, it) }
      }.getOrNull()
    }
  }
  return got
}

/**
 * An item's mark at [size]: its picture where it has one (an image, a film, a PDF, a document
 * Apple draws), else its kind's glyph on a quiet tile, a folder in Drive's blue.
 */
@Composable
internal fun DriveMark(item: DItem, size: Dp, glyph: Dp) {
  val px = with(LocalDensity.current) { size.roundToPx() }
  val picture = rememberThumb(item, px)
  if (picture != null) {
    Image(picture, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.size(size).clip(MaterialTheme.shapes.small))
    return
  }
  val tint = if (item.folder) mark(Palette.App.Drive) else MaterialTheme.colorScheme.onSurfaceVariant
  Box(Modifier.size(size).background(tint.copy(alpha = if (item.folder) 0.14f else 0.09f), MaterialTheme.shapes.small), contentAlignment = Alignment.Center) {
    Icon(painterResource(driveIcon(item.name, item.folder)), contentDescription = null, tint = tint, modifier = Modifier.size(glyph))
  }
}
