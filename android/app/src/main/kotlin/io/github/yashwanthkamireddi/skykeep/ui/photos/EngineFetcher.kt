package io.github.yashwanthkamireddi.skykeep.ui.photos

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import coil3.ImageLoader
import coil3.decode.DataSource
import coil3.decode.ImageSource
import coil3.fetch.FetchResult
import coil3.fetch.Fetcher
import coil3.fetch.SourceFetchResult
import coil3.key.Keyer
import coil3.memory.MemoryCache
import coil3.request.ImageRequest
import coil3.size.Precision
import coil3.size.Scale
import io.github.yashwanthkamireddi.skykeep.sync.DriveFiles
import io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.switchedOff
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import okio.FileSystem
import okio.Path.Companion.toOkioPath
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.PSize

/** A photo's picture of one size, as the engine fetches it: what the image loader is asked for. */
internal data class PhotoPicture(val id: String, val size: PSize, val engine: AccountInterface)

/** Where a photo's picture of a size is kept on the phone (the cache Android clears when it must). */
internal fun cached(context: Context, id: String, size: PSize): File =
  File(context.cacheDir, "photos/${size.name.lowercase()}/${DriveFiles.keyOf(id)}")

/**
 * A few pictures fetched from Apple at once: a grid flung fast asks for hundreds, and a cell that
 * scrolls away before its turn is never fetched (its request is cancelled while it waits).
 */
private val FETCHING: CoroutineDispatcher = Dispatchers.IO.limitedParallelism(6)

/**
 * A photo's picture of [size]: the phone's copy, or fetched once from Apple and kept. A film is
 * fetched on its own ([video]), outside the six, so one long download never holds up the grid.
 * With Photos switched off in Account, only the phone's copies show: nothing is downloaded.
 */
internal suspend fun fetched(context: Context, engine: AccountInterface, id: String, size: PSize, video: Boolean = false): File? {
  val file = cached(context, id, size)
  if (file.exists()) return file
  if (withContext(Dispatchers.IO) { switchedOff(context, PHOTOS_AUTHORITY) }) return null
  // One fetch of a picture at a time (a row asked for ahead and its cell can ask together): the
  // second finds the first's copy.
  return LOCKS[(file.path.hashCode() and Int.MAX_VALUE) % LOCKS.size].withLock {
    withContext(if (video) Dispatchers.IO else FETCHING) {
      runCatching { file.exists() || engine.photoFile(id, size, file.path) }.getOrDefault(false)
    }
  }.let { if (it) file else null }
}

private val LOCKS = Array(64) { Mutex() }

/** The engine's pictures for the image loader: read from the phone's copy, fetched when there is none. */
private class EngineFetcher(private val picture: PhotoPicture, private val context: Context) : Fetcher {
  override suspend fun fetch(): FetchResult {
    val had = cached(context, picture.id, picture.size).exists()
    val file = fetched(context, picture.engine, picture.id, picture.size) ?: throw IOException("${picture.size} of ${picture.id} not fetched")
    return SourceFetchResult(ImageSource(file.toOkioPath(), FileSystem.SYSTEM), null, if (had) DataSource.DISK else DataSource.NETWORK)
  }
}

/**
 * The one image loader for photos. Its memory holds the decoded pictures shown most recently,
 * within the cap the grid always had: a quarter of the app's heap allowance, between 32 and 96 MB.
 * It keeps nothing on disk of its own: the engine's copies in the cache are the pictures on disk,
 * so nothing is stored twice.
 */
internal object Pictures {
  @Volatile private var loader: ImageLoader? = null

  private val CAP = (Runtime.getRuntime().maxMemory() / 4).coerceIn(32L shl 20, 96L shl 20)

  fun loader(context: Context): ImageLoader = loader ?: synchronized(this) {
    loader ?: build(context.applicationContext).also { loader = it }
  }

  private fun build(app: Context) = ImageLoader.Builder(app)
    .components {
      add(Keyer<PhotoPicture> { p, _ -> key(p.id, p.size) })
      add(Fetcher.Factory<PhotoPicture> { p, _, _ -> EngineFetcher(p, app) })
    }
    .memoryCache { MemoryCache.Builder().maxSizeBytes(CAP).build() }
    .diskCache(null)
    .build()

  /** Every picture in memory let go of: signed out, no one else's photos stay. */
  fun forget() {
    loader?.memoryCache?.clear()
  }

  fun key(id: String, size: PSize) = "${size.name}:$id"

  /**
   * A photo's width over its height, from a picture of it in memory (its thumbnail, or the
   * viewer's), or null when none is.
   */
  fun aspect(context: Context, id: String): Float? {
    val cache = loader(context).memoryCache ?: return null
    val image = (cache[MemoryCache.Key(key(id, PSize.MEDIUM))] ?: cache[MemoryCache.Key(key(id, PSize.THUMB))])?.image ?: return null
    return if (image.height > 0) image.width / image.height.toFloat() else null
  }
}

/**
 * A photo's thumbnail for a square cell [px] wide, decoded at that size. While a sharper one is
 * decoded (a pinch to bigger cells), the one in memory shows, so the grid never blanks.
 */
internal fun thumbRequest(context: Context, engine: AccountInterface, id: String, px: Int): ImageRequest {
  val key = Pictures.key(id, PSize.THUMB)
  return ImageRequest.Builder(context)
    .data(PhotoPicture(id, PSize.THUMB, engine))
    .size(px.coerceAtLeast(120)).scale(Scale.FILL).precision(Precision.INEXACT)
    .memoryCacheKey(key).placeholderMemoryCacheKey(key)
    .build()
}

@Composable
internal fun rememberThumb(engine: AccountInterface, id: String, px: Int): ImageRequest {
  val context = LocalContext.current
  return remember(id, px) { thumbRequest(context, engine, id, px) }
}

/**
 * A photo at the viewer's size, its long side no more than [px] (the screen's, at most 2048): its
 * thumbnail shows until it comes.
 */
internal fun pictureRequest(context: Context, engine: AccountInterface, id: String, px: Int): ImageRequest =
  ImageRequest.Builder(context)
    .data(PhotoPicture(id, PSize.MEDIUM, engine))
    .size(px.coerceAtMost(2048)).scale(Scale.FIT).precision(Precision.INEXACT)
    .memoryCacheKey(Pictures.key(id, PSize.MEDIUM)).placeholderMemoryCacheKey(Pictures.key(id, PSize.THUMB))
    .build()
