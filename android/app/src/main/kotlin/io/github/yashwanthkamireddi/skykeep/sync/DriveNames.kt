package io.github.yashwanthkamireddi.skykeep.sync

import android.content.Context
import android.provider.DocumentsContract.Document
import android.webkit.MimeTypeMap

/**
 * The name a new file or folder takes in an iCloud Drive folder, as Android's own storage names
 * one (FileSystemProvider): the type's extension added when the name lacks it, and "name (1)",
 * "name (2)" … when the folder has that name already, so nothing made here ever lands as a
 * conflicted copy of another file. Pure, so it is tested off the phone.
 */
object DriveNames {
  /**
   * [name] with the extension [mime] has, unless it has one already that means that type (or
   * the type has none: a folder, any kind of file). `extensionOf` and `mimeOf` are the phone's
   * own table (MimeTypeMap).
   */
  fun withExtension(
    name: String,
    mime: String,
    extensionOf: (String) -> String? = { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) },
    mimeOf: (String) -> String? = { MimeTypeMap.getSingleton().getMimeTypeFromExtension(it) },
  ): String {
    if (mime == Document.MIME_TYPE_DIR || mime == "application/octet-stream") return name
    val ext = extensionOf(mime) ?: return name
    val has = name.substringAfterLast('.', "").lowercase()
    if (has.isNotEmpty() && name.length > has.length + 1 && mimeOf(has) == mime) return name
    return "$name.$ext"
  }

  /** [name], or the first "name (n).ext" no item in [taken] has, case aside, as Apple compares. */
  fun unique(name: String, taken: Collection<String>, folder: Boolean = false): String {
    val lower = taken.mapTo(HashSet()) { it.lowercase() }
    if (name.lowercase() !in lower) return name
    val dot = if (folder) -1 else name.lastIndexOf('.').takeIf { it > 0 } ?: -1
    val stem = if (dot > 0) name.substring(0, dot) else name
    val ext = if (dot > 0) name.substring(dot) else ""
    var n = 1
    while (true) {
      val next = "$stem ($n)$ext"
      if (next.lowercase() !in lower) return next
      n++
    }
  }

  /**
   * The name an uploaded file goes into a folder under, given the folder's names (lower case) and
   * sizes: its own, or "name (1)" where that is taken. Null when this file was already on its way
   * on a run that ended before it could say so ([resumed]) and the folder has it at its size:
   * it went, and is not sent a second time.
   */
  fun forUpload(name: String, size: Long, taken: Map<String, Long>, resumed: Boolean): String? {
    if (resumed && taken[name.lowercase()] == size) return null
    return unique(name, taken.keys)
  }

  /** The names in a folder now: as Apple lists it, or as the phone last saw it when offline. */
  fun takenIn(context: Context, folder: String): List<String> {
    val engine = io.github.yashwanthkamireddi.skykeep.Engine.account(context)
    val items = runCatching { engine.driveChildren(folder, true) }.getOrNull()
      ?: runCatching { engine.driveChildren(folder, false) }.getOrDefault(emptyList())
    return items.map { it.name }
  }
}
