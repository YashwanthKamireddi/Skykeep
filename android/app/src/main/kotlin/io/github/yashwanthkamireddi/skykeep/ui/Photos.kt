package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.foundation.layout.height
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.text.format.DateFormat
import androidx.annotation.StringRes
import android.util.LruCache
import android.widget.VideoView
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.FileProvider
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.SendToIphone
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.shell.AccountButton
import io.github.yashwanthkamireddi.skykeep.ui.shell.AppAttention
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.ambient
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.mark
import java.io.File
import java.time.Instant
import java.time.YearMonth
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.Account
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.EngineException
import uniffi.quince_mobile.PAlbum
import uniffi.quince_mobile.PFlag
import uniffi.quince_mobile.PIndex
import uniffi.quince_mobile.PLibrary
import uniffi.quince_mobile.PLibraryChoice
import uniffi.quince_mobile.PSharedAlbum
import uniffi.quince_mobile.PSize
import uniffi.quince_mobile.PView

/**
 * A thumbnail as decoded: its picture, and whether that is the phone's copy at full size (there
 * is nothing sharper to decode, whatever the cell).
 */
private class Thumbnail(val picture: ImageBitmap, val full: Boolean) {
  /** Sharp in a square cell `px` wide: its short side covers it (the cell crops to a square). */
  fun fits(px: Int) = full || minOf(picture.width, picture.height) >= px
}

/**
 * Thumbnails decoded, the most recently shown kept: a grid scrolls back without decoding again.
 * A quarter of the app's heap allowance, between 32 and 96 MB: the phone's class decides how many
 * stay (an 8-column grid shows 150 at once), where a fixed 48 MB held too few on a big screen.
 */
private val thumbs = object : LruCache<String, Thumbnail>((Runtime.getRuntime().maxMemory() / 4).coerceIn(32L shl 20, 96L shl 20).toInt()) {
  override fun sizeOf(key: String, value: Thumbnail) = value.picture.width * value.picture.height * 4
}

/** A few pictures fetched at once: a grid flung fast asks for hundreds. */
private val fetching = Semaphore(6)

private fun syncPhotos(context: Context) {
  phoneAccount(context)?.let {
    ContentResolver.requestSync(it, PHOTOS_AUTHORITY, Bundle().apply {
      putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
      putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
    })
  }
}

/** Where a photo's picture of a size is kept on the phone. */
private fun cached(context: Context, id: String, size: String): File =
  File(context.cacheDir, "photos/$size/${io.github.yashwanthkamireddi.skykeep.sync.DriveFiles.keyOf(id)}")

/**
 * A picture decoded at the smallest step down (halves, which the decoder does cheaply) that still
 * covers `px` on the side that counts: the long side for a picture fitted to the screen, the short
 * side for one `cropped` to a square cell. Answers the picture and the step (1: full size).
 */
private fun decodeSampled(file: File, px: Int, cropped: Boolean): Pair<ImageBitmap, Int>? {
  val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
  BitmapFactory.decodeFile(file.path, bounds)
  if (bounds.outWidth <= 0) return null
  val side = if (cropped) minOf(bounds.outWidth, bounds.outHeight) else maxOf(bounds.outWidth, bounds.outHeight)
  var sample = 1
  while (side / (sample * 2) >= px) sample *= 2
  val picture = BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = sample })?.asImageBitmap() ?: return null
  return picture to sample
}

/** A picture decoded no larger than needed for `long` pixels on its long side. */
private fun decode(file: File, long: Int): ImageBitmap? = decodeSampled(file, long, cropped = false)?.first

/**
 * A photo's thumbnail for a cell `px` wide: from memory if the one there is sharp enough for it,
 * else decoded at that size from the phone's copy, or fetched once from Apple. A grid pinched to
 * fewer, bigger cells decodes again from the phone's copy; one pinched to more keeps the bigger.
 */
private suspend fun thumbnail(context: Context, engine: AccountInterface, id: String, px: Int): ImageBitmap? {
  thumbs.get(id)?.takeIf { it.fits(px) }?.let { return it.picture }
  return withContext(Dispatchers.IO) {
    fetching.withPermit {
      val file = cached(context, id, "thumb")
      runCatching {
        if (file.exists() || engine.photoFile(id, PSize.THUMB, file.path)) {
          decodeSampled(file, px.coerceAtLeast(120), cropped = true)?.let { (picture, sample) -> Thumbnail(picture, sample == 1) }
        } else null
      }.getOrNull()
    }
  }?.also { thumbs.put(id, it) }?.picture
}

/**
 * The places Photos has besides the library, as the desktop's sidebar lists them. A view is named
 * by Apple's word in the person's language ([res]); an album by its own [name], or [res] when it
 * has none.
 */
private data class PhotoPlace(val key: String, @StringRes val res: Int, val icon: Int, val view: PView, val name: String? = null)

@Composable
private fun PhotoPlace.title(): String = name ?: stringResource(res)

private val PLACES = listOf(
  PhotoPlace("library", R.string.photos_library, R.drawable.ic_photos, PView.Library),
  PhotoPlace("favorites", R.string.photos_favorites, R.drawable.ic_heart, PView.Favorites),
  PhotoPlace("recents", R.string.photos_recents, R.drawable.ic_clock, PView.Recents),
  PhotoPlace("videos", R.string.photos_videos, R.drawable.ic_video, PView.Videos),
  PhotoPlace("screenshots", R.string.photos_screenshots, R.drawable.ic_screenshot, PView.Screenshots),
  PhotoPlace("panoramas", R.string.photos_panoramas, R.drawable.ic_panorama, PView.Panoramas),
  PhotoPlace("portrait", R.string.photos_portrait, R.drawable.ic_portrait, PView.Portrait),
  PhotoPlace("hidden", R.string.photos_hidden, R.drawable.ic_eye_off, PView.Hidden),
  PhotoPlace("deleted", R.string.recently_deleted, R.drawable.ic_trash, PView.RecentlyDeleted),
)

private fun placeOf(key: String, albums: List<PAlbum>, shared: List<PSharedAlbum>): PhotoPlace =
  PLACES.firstOrNull { it.key == key }
    ?: if (key.startsWith(SHARED)) key.removePrefix(SHARED).let { zone ->
      PhotoPlace(key, R.string.photos_shared_album, R.drawable.ic_albums, PView.Shared(zone), shared.firstOrNull { it.zone == zone }?.title)
    } else key.removePrefix("album:").let { id -> PhotoPlace(key, R.string.photos_album, R.drawable.ic_albums, PView.Album(id), albums.firstOrNull { it.id == id }?.name) }

/** A shared album's key: other people's photos too, looked at and shared from here, never changed. */
private const val SHARED = "shared:"

/** The library switcher's choices, in the desktop's words. */
private val LIBRARIES = listOf(PLibrary.BOTH to R.string.photos_both_libraries, PLibrary.PERSONAL to R.string.photos_personal_library, PLibrary.SHARED to R.string.photos_shared_library)

/** One row of the grid: a month's heading, or a photo by its place in the index. */
@Immutable
private sealed interface Cell {
  data class Month(val label: String, val first: Int) : Cell
  data class Photo(val at: Int) : Cell
}

/**
 * A place's index as the grid shows it: the place it is of, the index, and its rows (months and
 * photos), laid out off the main thread, where a library of tens of thousands took frames.
 */
@Immutable
private class Shown(val key: String, val idx: PIndex, val rows: List<Cell>)

/**
 * The same photos in the same order with the same marks. Every sync's outcome reads the index
 * again; one that changed nothing keeps the index held, so the grid isn't laid out anew (the
 * engine's record compares its marks by identity, so a new read never equalled the last).
 */
private fun PIndex.sameAs(other: PIndex) = ids == other.ids && taken == other.taken && marks.contentEquals(other.marks)

/** A month as the person's language writes it with its year: "October 2026", "Oktober 2026", "2026年10月". */
private fun monthYear(): DateTimeFormatter =
  DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), "MMMMy"), Locale.getDefault())

/** The grid's rows: each month's heading before its photos, in the index's order. */
private fun cells(idx: PIndex): List<Cell> {
  val zone = ZoneId.systemDefault()
  val format = monthYear()
  val out = ArrayList<Cell>(idx.ids.size + idx.ids.size / 20 + 1)
  var month: YearMonth? = null
  for (i in idx.ids.indices) {
    val m = YearMonth.from(Instant.ofEpochSecond(idx.taken[i]).atZone(zone))
    if (m != month) {
      month = m
      out += Cell.Month(m.format(format), i)
    }
    out += Cell.Photo(i)
  }
  return out
}

/**
 * "July – October 2026", the span a grid covers, as the desktop's header says it, in the
 * person's language; `range` is R.string.photos_span ("%1$s – %2$s").
 */
private fun span(idx: PIndex, range: String): String? {
  if (idx.taken.isEmpty()) return null
  val zone = ZoneId.systemDefault()
  val a = YearMonth.from(Instant.ofEpochSecond(idx.taken.min()).atZone(zone))
  val b = YearMonth.from(Instant.ofEpochSecond(idx.taken.max()).atZone(zone))
  val withYear = monthYear()
  val month = DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), "LLLL"), Locale.getDefault())
  return when {
    a == b -> a.format(withYear)
    a.year == b.year -> String.format(range, a.format(month), b.format(withYear))
    else -> String.format(range, a.format(withYear), b.format(withYear))
  }
}

/** The person proves it is them (fingerprint, face, or the phone's screen lock) before Hidden opens. */
private fun unlock(context: Context, noLock: () -> Unit, onOk: () -> Unit) {
  val prompt = BiometricPrompt.Builder(context).setTitle(context.getString(R.string.photos_show_hidden)).setSubtitle(context.getString(R.string.photos_show_hidden_detail))
  if (Build.VERSION.SDK_INT >= 30) {
    prompt.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG or BiometricManager.Authenticators.DEVICE_CREDENTIAL)
  } else {
    @Suppress("DEPRECATION")
    prompt.setDeviceCredentialAllowed(true)
  }
  // authenticate() throws (SecurityException without USE_BIOMETRIC, or IllegalArgumentException
  // when the phone has neither a strong biometric nor a device credential). Never let that
  // take down the app: Hidden stays locked, and the person is told why. A prompt dismissed says
  // nothing: that was their choice.
  runCatching {
    prompt.build().authenticate(CancellationSignal(), context.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
      override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult?) = onOk()
      override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
        if (errorCode in NO_LOCK) noLock()
      }
    })
  }.onFailure { noLock() }
}

/** What a prompt answers on a phone with nothing to unlock with. */
private val NO_LOCK = setOf(
  BiometricPrompt.BIOMETRIC_ERROR_HW_NOT_PRESENT,
  BiometricPrompt.BIOMETRIC_ERROR_HW_UNAVAILABLE,
  BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS,
  BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL,
)

/** Photos handed to another app: each fetched at the viewer's size and shared as one copy. */
private suspend fun share(context: Context, engine: AccountInterface, ids: List<String>) {
  val uris = withContext(Dispatchers.IO) {
    // Copies shared before stay a day (the app they went to may still be reading), then go.
    val dayAgo = System.currentTimeMillis() - 86_400_000
    File(context.cacheDir, "share").listFiles()?.filter { it.lastModified() < dayAgo }?.forEach { it.deleteRecursively() }
    ids.mapNotNull { id ->
      val item = runCatching { engine.photoItem(id) }.getOrNull() ?: return@mapNotNull null
      val base = item.filename?.substringBeforeLast('.') ?: "photo"
      val name = if (item.video) "$base.mp4" else "$base.jpg"
      val file = File(context.cacheDir, "share/${io.github.yashwanthkamireddi.skykeep.sync.DriveFiles.keyOf(id)}/${io.github.yashwanthkamireddi.skykeep.sync.DriveFiles.safeName(name)}").also { it.parentFile?.mkdirs() }
      val size = if (item.video) PSize.VIDEO else PSize.MEDIUM
      if (!file.exists() && !runCatching { engine.photoFile(id, size, file.path) }.getOrDefault(false)) return@mapNotNull null
      FileProvider.getUriForFile(context, "${context.packageName}.share", file)
    }
  }
  if (uris.isEmpty()) return
  val send = if (uris.size == 1) Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0]).setType("*/*")
  else Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris)).setType("*/*")
  send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
  context.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

/**
 * Photos, as the desktop's Photos app has it: the library newest first, month by month, from one
 * compact index (a library of any size opens at once); pinch for more or fewer photos a row; a
 * date scrubber for a long library; Collections for Favorites, Recents, Videos and the rest,
 * Hidden behind the phone's own lock, Recently Deleted and the albums. Hold a photo to select;
 * Favorite, Hide, Delete (with Undo) and Share are shown at once and sent behind. Thumbnails are
 * fetched once as they come into view and kept.
 */
@Composable
fun PhotosPage(engine: AccountInterface, key: Key, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val here = (key as? Key.PhotosPlace)?.key ?: "library"
  val root = here == "library"
  // Hidden never opens without the person proving it is them in this sitting (the shell locks it
  // again when Photos or Skykeep is left, and after a rotation); without that it closes itself.
  val hiddenOpen = LocalShell.current?.hiddenOpen?.value ?: false
  if (here == "hidden" && !hiddenOpen) {
    LaunchedEffect(Unit) { nav.back() }
    return
  }
  // Kept while another tab is shown (Kept.kt): back on Photos, the grid is there in the first
  // frame, at the row it was left at. Hidden's index never is: it lives only while Hidden is open.
  var albums by rememberKept("photos.albums") { emptyList<PAlbum>() }
  var shared by rememberKept("photos.shared") { emptyList<PSharedAlbum>() }
  val indexedState = if (here == "hidden") remember { mutableStateOf<Shown?>(null) } else rememberKept<Shown?>("photos.index.$here") { null }
  var indexed by indexedState
  var open by rememberSaveable { mutableStateOf<Int?>(null) }
  var columns by rememberSaveable { mutableIntStateOf(4) }
  var selected by remember { mutableStateOf<Set<String>>(emptySet()) }
  var generation by remember { mutableIntStateOf(0) }
  val snackbar = remember { SnackbarHostState() }
  val shown = indexed?.takeIf { it.key == here }
  val index = shown?.idx
  val place = placeOf(here, albums, shared)
  val readOnly = here.startsWith(SHARED)

  // Hidden, and Recently Deleted (which can hold hidden photos), stay out of the Recents
  // thumbnail and of screenshots while shown, a photo opened from them included.
  val window = remember(context) {
    generateSequence(context) { (it as? android.content.ContextWrapper)?.baseContext }
      .filterIsInstance<android.app.Activity>().firstOrNull()?.window
  }
  val sensitive = here == "hidden" || here == "deleted"
  if (sensitive) DisposableEffect(window) {
    window?.addFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
    onDispose { window?.clearFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE) }
  }

  // No sync on opening Photos: it reads the phone's library, which syncIfStale (on coming to the
  // screen), a pull on the library, the interval and every change made here keep current.
  DisposableEffect(Unit) {
    val stop = Outcome.watch(context) { generation++ }
    onDispose { stop() }
  }
  LaunchedEffect(generation) {
    withContext(Dispatchers.IO) {
      runCatching { engine.photoIndex(place.view) }.getOrNull()?.let { fresh ->
        val held = indexed
        if (held == null || held.key != here || !held.idx.sameAs(fresh)) indexed = Shown(here, fresh, cells(fresh))
      }
      runCatching { engine.photoAlbums() }.getOrNull()?.let { albums = it.filter { a -> !a.folder } }
      runCatching { engine.photoSharedAlbums() }.getOrNull()?.let { shared = it }
    }
  }

  // Uploads from the Upload button, read from their own folders (so they are right after the
  // app was closed mid-way): each second while one goes, every few seconds otherwise. One that
  // ended with everything gone is said once and let go of; one with failures stays until OK.
  var uploads by remember { mutableStateOf<List<SendToIphone.Upload>>(emptyList()) }
  if (root) LaunchedEffect(Unit) {
    var ended = emptySet<String>()
    while (true) {
      val now = withContext(Dispatchers.IO) { SendToIphone.uploads(context) }
      val through = now.filter { it.ended && it.tally.failed.isEmpty() }
      // Just ended with photos in iCloud: the library read again, so they appear.
      if (now.any { it.ended && it.batch.name !in ended && it.tally.uploaded > 0 }) syncPhotos(context)
      ended = now.filter { it.ended }.map { it.batch.name }.toSet()
      through.forEach { withContext(Dispatchers.IO) { SendToIphone.dismiss(it.batch) } }
      uploads = now - through.toSet()
      through.sumOf { it.tally.uploaded }.takeIf { it > 0 }?.let { n ->
        launch { snackbar.showSnackbar(context.resources.getQuantityString(R.plurals.photos_items_uploaded, n, n)) }
      }
      delay(if (uploads.any { !it.ended }) 1_000 else 4_000)
    }
  }
  // Photo access, as Photo Backup asks for it: with it, what is picked goes with its own name and
  // where it was taken (PickedMedia); without it, as the picker hands it over.
  val access = (if (Build.VERSION.SDK_INT >= 33) arrayOf(android.Manifest.permission.READ_MEDIA_IMAGES, android.Manifest.permission.READ_MEDIA_VIDEO)
  else arrayOf(android.Manifest.permission.READ_EXTERNAL_STORAGE)) + android.Manifest.permission.ACCESS_MEDIA_LOCATION
  val allow = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { }
  // Android's photo picker: the person chooses what goes, and it works with no photo access too.
  val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { uris ->
    if (uris.isEmpty()) return@rememberLauncherForActivityResult
    scope.launch {
      val staged = withContext(Dispatchers.IO) { SendToIphone.upload(context, uris) }
      if (staged == null) {
        snackbar.showSnackbar(context.getString(R.string.photos_upload_unreadable))
        return@launch
      }
      uploads = withContext(Dispatchers.IO) { SendToIphone.uploads(context) }
      // Said once, calmly, when the picker's copies had to go as they are; Allow is for next time.
      val without = when {
        staged.unnamed > 0 -> R.string.photos_upload_without_names
        staged.unlocated > 0 -> R.string.photos_upload_without_places
        else -> null
      } ?: return@launch
      val answer = snackbar.showSnackbar(context.getString(without), actionLabel = context.getString(R.string.action_allow), duration = SnackbarDuration.Long)
      if (answer == SnackbarResult.ActionPerformed) allow.launch(access)
    }
  }

  /**
   * A flag on photos: recorded and shown at once (the index is read again), then sent by a
   * Photos sync, which sends what waits before it reads. Asked for once the Undo has had its
   * moment: a change undone before it went is taken off the queue, and Apple hears nothing.
   */
  fun flag(ids: List<String>, f: PFlag, on: Boolean, @StringRes undo: Int? = null) = scope.launch {
    selected = emptySet()
    val result = runCatching { withContext(Dispatchers.IO) { engine.photosSetFlag(ids, f, on) } }
    generation++
    result.exceptionOrNull()?.let { snackbar.showSnackbar((it as? EngineException.Failed)?.reason ?: context.getString(R.string.photos_not_changed)) }
    if (result.isSuccess && undo != null) {
      val back = snackbar.showSnackbar(context.getString(undo), actionLabel = context.getString(R.string.action_undo), duration = SnackbarDuration.Short)
      if (back == SnackbarResult.ActionPerformed) {
        runCatching { withContext(Dispatchers.IO) { engine.photosSetFlag(ids, f, !on) } }
        generation++
      }
    }
    if (result.isSuccess) syncPhotos(context)
  }

  // A selection is the one thing Back clears here before it leaves the page.
  BackHandler(enabled = selected.isNotEmpty()) { selected = emptySet() }

  // Where the grid is scrolled, kept with the page, so closing a photo comes back to the same row.
  val grid = rememberLazyGridState()
  // The tab tapped again at the library: back to its top.
  if (root) OnTopTap { grid.animateScrollToItem(0) }

  val idx = index
  open?.let { at ->
    if (idx != null && at in idx.ids.indices) {
      Viewer(engine, idx, at, readOnly, onClose = { open = null }, onFlag = { id, f, on, undo -> flag(listOf(id), f, on, undo) })
      return
    }
  }

  // The library's one banner (sign in, an approval, …), then the uploads under way, above the grid.
  val header: @Composable () -> Unit = {
    Column {
      if (selected.isEmpty() && root) {
        AppAttention(PHOTOS_AUTHORITY, "photos", Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3))
        uploads.forEach { up ->
          Box(Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3)) {
            UploadPanel(
              up,
              onTryAgain = {
                scope.launch {
                  withContext(Dispatchers.IO) { SendToIphone.tryAgain(context, up.batch) }
                  uploads = withContext(Dispatchers.IO) { SendToIphone.uploads(context) }
                }
              },
              onDismiss = {
                uploads = uploads - up
                scope.launch(Dispatchers.IO) { SendToIphone.dismiss(up.batch) }
              },
            )
          }
        }
      }
    }
  }
  val picking = selected.isNotEmpty()
  // Passing trouble (offline, will try again, an approval) said under the library's name in place
  // of its span; otherwise the span and how many.
  val ambient = if (root) ambient(PHOTOS_AUTHORITY)?.takeIf { it.second != Tone.Calm } else null
  // The library pulls down to fetch Photos from iCloud now.
  PullToSync(if (root) PHOTOS_AUTHORITY else null) {
    TitledPage(
      title = if (picking) pluralStringResource(R.plurals.photos_selected, selected.size, selected.size) else place.title(),
      status = if (picking) null else ambient?.first ?: idx?.let { i ->
        val n = i.ids.size
        listOfNotNull(span(i, stringResource(R.string.photos_span)), pluralStringResource(R.plurals.photos_items, n, n)).joinToString(" · ")
      },
      statusTone = ambient?.second ?: Tone.Calm,
      // A selection is left with its close mark, as Photos cancels one; a place goes back to Collections.
      onBack = when {
        picking -> ({ selected = emptySet() })
        !root -> nav::back
        else -> null
      },
      backIcon = if (picking) R.drawable.ic_close else R.drawable.ic_back,
      backLabel = if (picking) stringResource(R.string.photos_cancel_selection) else null,
      actions = {
        if (!picking && root) {
          // Upload, the library's one create action: what is picked goes to the library (not to an album).
          BarButton(R.drawable.ic_add, stringResource(R.string.photos_upload), { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) }, tint = mark(Palette.App.Photos))
          BarButton(R.drawable.ic_albums, stringResource(R.string.photos_collections), { nav.push(Key.PhotosCollections) }, tint = mark(Palette.App.Photos))
          AccountButton()
        }
      },
      footer = {
        if (picking) SelectionBar(
          here, selected.size, readOnly, Modifier.align(Alignment.BottomCenter),
          onShare = { val ids = selected.toList(); selected = emptySet(); scope.launch { share(context, engine, ids) } },
          onFavorite = { flag(selected.toList(), PFlag.FAVORITE, true) },
          onHide = { flag(selected.toList(), PFlag.HIDDEN, here != "hidden", if (here != "hidden") R.string.photos_hidden else R.string.photos_shown_again) },
          onDelete = {
            if (here == "deleted") flag(selected.toList(), PFlag.EXPUNGED, true)
            else flag(selected.toList(), PFlag.DELETED, true, R.string.photos_moved_to_deleted)
          },
          onRecover = { flag(selected.toList(), PFlag.DELETED, false) },
        )
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = LocalBottomBar.current + if (picking) 72.dp else Space.x2))
      },
    ) { inner ->
      val top = inner.calculateTopPadding()
      when {
        idx == null -> Column(Modifier.padding(top = top)) { header(); Loading() }
        idx.ids.isEmpty() -> Column(Modifier.padding(top = top)) {
          header()
          EmptyState(
            if (here == "deleted") R.drawable.ic_trash else if (here == "favorites") R.drawable.ic_heart else R.drawable.ic_photos,
            stringResource(when (here) { "deleted" -> R.string.photos_empty_deleted; "favorites" -> R.string.photos_empty_favorites; else -> R.string.photos_empty }),
            tint = mark(Palette.App.Photos),
          )
        }
        else -> Grid(
          engine, idx, shown?.rows ?: emptyList(), columns, selected, grid, header, top,
          onColumns = { columns = it },
          onTap = { i ->
            val id = idx.ids[i]
            if (selected.isNotEmpty()) selected = if (id in selected) selected - id else selected + id else open = i
          },
          onHold = { i -> selected = selected + idx.ids[i] },
          modifier = Modifier.fillMaxSize(),
        )
      }
    }
  }
}

/**
 * Collections, pushed over the library: the places, the albums and the shared albums. Hidden asks
 * for the phone's lock first, every sitting. With a Shared Library, which library the views show
 * is chosen here.
 */
@Composable
fun PhotosCollectionsPage(engine: AccountInterface, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val shell = LocalShell.current
  var albums by rememberKept("photos.albums") { emptyList<PAlbum>() }
  var shared by rememberKept("photos.shared") { emptyList<PSharedAlbum>() }
  var library by rememberKept<PLibraryChoice?>("photos.library") { null }
  var generation by remember { mutableIntStateOf(0) }
  val snackbar = remember { SnackbarHostState() }
  LaunchedEffect(generation) {
    withContext(Dispatchers.IO) {
      runCatching { engine.photoAlbums() }.getOrNull()?.let { albums = it.filter { a -> !a.folder } }
      runCatching { engine.photoSharedAlbums() }.getOrNull()?.let { shared = it }
      runCatching { engine.photoLibrary() }.getOrNull()?.let { library = it }
    }
  }
  fun go(to: String) {
    if (to == "hidden") {
      unlock(context, noLock = { scope.launch { snackbar.showSnackbar(context.getString(R.string.photos_hidden_needs_lock)) } }) {
        shell?.hiddenOpen?.value = true
        nav.push(Key.PhotosPlace("hidden"))
      }
    } else nav.push(Key.PhotosPlace(to))
  }
  Box(Modifier.fillMaxSize()) {
    Collections(
      engine, albums, shared, library, onBack = nav::back, onOpen = ::go,
      onLibrary = { which ->
        scope.launch {
          withContext(Dispatchers.IO) { runCatching { engine.photoSetLibrary(which) } }
          generation++
        }
      },
    )
    SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).padding(bottom = LocalBottomBar.current + Space.x2))
  }
}

/**
 * An upload from the Upload button as it stands: "Uploading 2 of 5" with a bar while it goes;
 * once through with some that couldn't go, which and why, with Try Again for those that may go
 * yet, until the person says OK.
 */
@Composable
private fun UploadPanel(up: SendToIphone.Upload, onTryAgain: () -> Unit, onDismiss: () -> Unit) {
  val t = up.tally
  Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large, modifier = Modifier.fillMaxWidth()) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
      if (!up.ended) {
        Text(
          if (t.total <= 1) stringResource(R.string.photos_uploading_one) else stringResource(R.string.photos_uploading_progress, minOf(t.through + 1, t.total), t.total),
          style = MaterialTheme.typography.bodyLarge,
        )
        LinearProgressIndicator(
          progress = { if (t.total == 0) 0f else t.through / t.total.toFloat() }, modifier = Modifier.fillMaxWidth(),
          color = mark(Palette.App.Photos), trackColor = MaterialTheme.colorScheme.surfaceContainerHighest, drawStopIndicator = {},
        )
      } else {
        val n = t.failed.size
        val notUploaded = pluralStringResource(R.plurals.photos_not_uploaded, n, n)
        Text(
          if (t.uploaded > 0) stringResource(R.string.photos_upload_result, pluralStringResource(R.plurals.photos_uploaded, t.uploaded, t.uploaded), notUploaded)
          else notUploaded,
          style = MaterialTheme.typography.bodyLarge,
        )
        for (why in t.failed.take(3)) {
          Text(why, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
        }
        if (n > 3) Text(pluralStringResource(R.plurals.photos_and_more, n - 3, n - 3), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Row(Modifier.align(Alignment.End)) {
          TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_ok)) }
          if (t.again > 0) TextButton(onClick = onTryAgain) { Text(stringResource(R.string.action_try_again)) }
        }
      }
    }
  }
}

/**
 * The grid: months headed, photos square and edge to edge with a hairline between, as the
 * desktop draws them. Two fingers change how many a row holds (3 to 8); a long library gets a
 * scrubber on the right edge that names the month under the thumb.
 */
@Composable
private fun Grid(
  engine: AccountInterface, idx: PIndex, rows: List<Cell>, columns: Int, selected: Set<String>,
  state: androidx.compose.foundation.lazy.grid.LazyGridState, header: @Composable () -> Unit, top: androidx.compose.ui.unit.Dp,
  onColumns: (Int) -> Unit, onTap: (Int) -> Unit, onHold: (Int) -> Unit, modifier: Modifier,
) {
  val months = remember(rows) { rows.withIndex().filter { it.value is Cell.Month }.map { it.index to (it.value as Cell.Month).label } }
  val scope = rememberCoroutineScope()
  var scrubbing by remember { mutableStateOf<String?>(null) }
  var scrubY by remember { mutableFloatStateOf(0f) }
  val density = LocalDensity.current
  val scrollLabel = stringResource(R.string.photos_scroll_by_date)
  BoxWithConstraints(modifier.fillMaxWidth()) {
    val px = with(density) { (maxWidth / columns).roundToPx() }
    LazyVerticalGrid(
      GridCells.Fixed(columns), state = state,
      horizontalArrangement = Arrangement.spacedBy(2.dp), verticalArrangement = Arrangement.spacedBy(2.dp),
      contentPadding = PaddingValues(top = top, bottom = LocalBottomBar.current + Space.x4),
      modifier = Modifier.fillMaxSize().pointerInput(columns) {
        // Two fingers only: one finger still scrolls the grid.
        awaitEachGesture {
          awaitFirstDown(requireUnconsumed = false)
          var zoom = 1f
          while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (event.changes.none { it.pressed }) break
            if (event.changes.count { it.pressed } >= 2) {
              zoom *= event.calculateZoom()
              event.changes.forEach { it.consume() }
            }
          }
          val next = when {
            zoom > 1.25f -> (columns - if (columns > 5) 2 else 1).coerceAtLeast(3)
            zoom < 0.8f -> (columns + if (columns >= 5) 2 else 1).coerceAtMost(8)
            else -> columns
          }
          if (next != columns) onColumns(next)
        }
      },
    ) {
      item(key = "header", span = { GridItemSpan(maxLineSpan) }, contentType = "header") { header() }
      items(
        rows.size,
        key = { i -> when (val c = rows[i]) { is Cell.Month -> "m${c.first}"; is Cell.Photo -> idx.ids[c.at] } },
        span = { i -> if (rows[i] is Cell.Month) GridItemSpan(maxLineSpan) else GridItemSpan(1) },
        contentType = { i -> if (rows[i] is Cell.Month) 0 else 1 },
      ) { i ->
        when (val c = rows[i]) {
          is Cell.Month -> Text(
            c.label, style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(start = Space.inset, top = if (c.first == 0) 4.dp else 24.dp, bottom = 10.dp),
          )
          is Cell.Photo -> {
            val id = idx.ids[c.at]
            val m = idx.marks[c.at].toInt()
            Thumb(engine, id, px, video = (m and 3) == 1, favorite = (m and 4) != 0, picked = id in selected, onTap = { onTap(c.at) }, onHold = { onHold(c.at) })
          }
        }
      }
    }
    if (idx.ids.size > 300) {
      // The scrubber: drag the right edge to move through the years; the month shows beside it.
      Box(
        Modifier.align(Alignment.CenterEnd).width(36.dp).fillMaxHeight()
          .semantics { contentDescription = scrollLabel }
          .pointerInput(rows) {
            detectVerticalDragGestures(
              onDragStart = { scrubY = it.y },
              onDragEnd = { scrubbing = null },
              onDragCancel = { scrubbing = null },
            ) { change, _ ->
              scrubY = change.position.y.coerceIn(0f, size.height.toFloat())
              val target = ((scrubY / size.height) * (rows.size - 1)).roundToInt()
              scrubbing = months.lastOrNull { it.first <= target }?.second
              scope.launch { state.scrollToItem(target + 1) }
            }
          },
      )
      scrubbing?.let { label ->
        Surface(
          color = MaterialTheme.colorScheme.inverseSurface, contentColor = MaterialTheme.colorScheme.inverseOnSurface,
          shape = MaterialTheme.shapes.medium,
          modifier = Modifier.align(Alignment.TopEnd).offset { IntOffset(-with(density) { 48.dp.roundToPx() }, scrubY.roundToInt() - 40) },
        ) { Text(label, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) }
      }
    }
  }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Thumb(engine: AccountInterface, id: String, px: Int, video: Boolean, favorite: Boolean, picked: Boolean, onTap: () -> Unit, onHold: () -> Unit) {
  val context = LocalContext.current
  // The picture held for it shows at once, even one decoded for a smaller cell (a pinch never
  // blanks the grid); a sharper one replaces it if the cell grew.
  val picture by produceState(thumbs.get(id)?.picture, id, px) {
    if (thumbs.get(id)?.fits(px) != true) thumbnail(context, engine, id, px)?.let { value = it }
  }
  Box(
    Modifier.aspectRatio(1f).background(MaterialTheme.colorScheme.surfaceContainerHigh)
      .combinedClickable(onClick = onTap, onLongClick = onHold, onLongClickLabel = stringResource(R.string.photos_select)),
  ) {
    picture?.let { Image(it, contentDescription = stringResource(if (video) R.string.photos_video else R.string.photos_photo), contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
    if (favorite) Icon(painterResource(R.drawable.ic_heart_fill), contentDescription = stringResource(R.string.photos_favorite), tint = Color.White, modifier = Modifier.align(Alignment.BottomStart).padding(5.dp).size(14.dp))
    if (video) Icon(painterResource(R.drawable.ic_play), contentDescription = null, tint = Color.White, modifier = Modifier.align(Alignment.BottomEnd).padding(5.dp).size(14.dp))
    if (picked) {
      Box(Modifier.fillMaxSize().background(Color.White.copy(alpha = 0.18f)))
      Box(
        Modifier.align(Alignment.BottomEnd).padding(6.dp).size(22.dp).background(MaterialTheme.colorScheme.primary, CircleShape).border(1.5.dp, Color.White, CircleShape),
        contentAlignment = Alignment.Center,
      ) { Icon(painterResource(R.drawable.ic_check), contentDescription = stringResource(R.string.photos_selected_mark), tint = MaterialTheme.colorScheme.onPrimary, modifier = Modifier.size(14.dp)) }
    }
  }
}

/** What a selection can do, at the bottom: Share, Favorite, Hide (Show), Delete; Recover in Recently Deleted. */
@Composable
private fun SelectionBar(key: String, n: Int, readOnly: Boolean, modifier: Modifier, onShare: () -> Unit, onFavorite: () -> Unit, onHide: () -> Unit, onDelete: () -> Unit, onRecover: () -> Unit) {
  val shape = CircleShape
  Box(modifier.padding(horizontal = 14.dp).padding(bottom = LocalBottomBar.current + 4.dp).fillMaxWidth().frost(shape, io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras.current)) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
      if (readOnly) {
        // A shared album's photos are shared from here, never changed.
        IconButton(onClick = onShare) { Icon(painterResource(R.drawable.ic_share), contentDescription = stringResource(R.string.action_share)) }
      } else if (key == "deleted") {
        TextButton(onClick = onRecover) { Text(stringResource(R.string.photos_recover)) }
        TextButton(onClick = onDelete) {
          Text(if (n == 1) stringResource(R.string.photos_delete_now) else pluralStringResource(R.plurals.photos_delete_n_now, n, n), color = MaterialTheme.colorScheme.error)
        }
      } else {
        IconButton(onClick = onShare) { Icon(painterResource(R.drawable.ic_share), contentDescription = stringResource(R.string.action_share)) }
        IconButton(onClick = onFavorite) { Icon(painterResource(R.drawable.ic_heart), contentDescription = stringResource(R.string.photos_favorite)) }
        IconButton(onClick = onHide) { Icon(painterResource(R.drawable.ic_eye_off), contentDescription = stringResource(if (key == "hidden") R.string.photos_show else R.string.photos_hide)) }
        IconButton(onClick = onDelete) { Icon(painterResource(R.drawable.ic_trash), contentDescription = stringResource(R.string.action_delete), tint = MaterialTheme.colorScheme.error) }
      }
    }
  }
}

/**
 * Collections: the places the desktop's sidebar lists, then the albums and the shared albums, each
 * with its newest photo. With a Shared Library, which library the views show is chosen here, as
 * the desktop's switcher chooses it.
 */
@Composable
private fun Collections(
  engine: AccountInterface, albums: List<PAlbum>, shared: List<PSharedAlbum>, library: PLibraryChoice?,
  onBack: () -> Unit, onOpen: (String) -> Unit, onLibrary: (PLibrary) -> Unit,
) {
  val pairs = albums.chunked(2)
  val sharedPairs = shared.chunked(2)
  TitledList(stringResource(R.string.photos_collections), onBack = onBack) {
    if (library?.hasShared == true) item {
      SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = Space.page).padding(bottom = 16.dp)) {
        LIBRARIES.forEachIndexed { i, (which, label) ->
          SegmentedButton(
            selected = library.showing == which, onClick = { onLibrary(which) },
            shape = SegmentedButtonDefaults.itemShape(i, LIBRARIES.size),
          ) { Text(stringResource(label), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
      }
    }
    item {
      ContentGroup(PLACES.drop(1), inset = 56.dp, modifier = Modifier.padding(horizontal = Space.page)) { p ->
        ListRow(
          p.title(), chevron = true, onClick = { onOpen(p.key) },
          leading = { Icon(painterResource(p.icon), contentDescription = null, tint = mark(Palette.App.Photos), modifier = Modifier.size(24.dp)) },
          trailing = if (p.key == "hidden") ({ Icon(painterResource(R.drawable.ic_lock), contentDescription = stringResource(R.string.photos_locked), tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(16.dp)) }) else null,
        )
      }
    }
    if (albums.isNotEmpty()) {
      item { SectionHeader(stringResource(R.string.photos_albums)) }
      items(pairs.size) { r ->
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(horizontal = Space.page).padding(bottom = 16.dp)) {
          for (a in pairs[r]) AlbumTile(engine, a, Modifier.weight(1f)) { onOpen("album:${a.id}") }
          if (pairs[r].size == 1) Spacer(Modifier.weight(1f))
        }
      }
    }
    if (shared.isNotEmpty()) {
      item { SectionHeader(stringResource(R.string.photos_shared_albums)) }
      items(sharedPairs.size) { r ->
        Row(horizontalArrangement = Arrangement.spacedBy(14.dp), modifier = Modifier.padding(horizontal = Space.page).padding(bottom = 16.dp)) {
          for (a in sharedPairs[r]) SharedAlbumTile(engine, a, Modifier.weight(1f)) { onOpen("$SHARED${a.zone}") }
          if (sharedPairs[r].size == 1) Spacer(Modifier.weight(1f))
        }
      }
    }
  }
}

/** A shared album: its newest photo, its name and how many it holds, as icloud.com lists them. */
@Composable
private fun SharedAlbumTile(engine: AccountInterface, a: PSharedAlbum, modifier: Modifier, onClick: () -> Unit) {
  val context = LocalContext.current
  val cover by produceState<ImageBitmap?>(null, a.zone, a.cover) { value = a.cover?.let { thumbnail(context, engine, it, 360) } }
  Column(modifier.clickable(onClick = onClick).semantics(mergeDescendants = true) {}) {
    Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(MaterialTheme.shapes.medium).background(MaterialTheme.colorScheme.surfaceContainerHigh)) {
      cover?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
    }
    Text(a.title ?: stringResource(R.string.photos_shared_album), style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
    Text(
      pluralStringResource(R.plurals.photos_items, a.count.toInt(), a.count.toInt()),
      style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
  }
}

@Composable
private fun AlbumTile(engine: AccountInterface, a: PAlbum, modifier: Modifier, onClick: () -> Unit) {
  val context = LocalContext.current
  val cover by produceState<Pair<ImageBitmap?, Int>>(null to -1, a.id) {
    val idx = withContext(Dispatchers.IO) { runCatching { engine.photoIndex(PView.Album(a.id)) }.getOrNull() }
    value = (idx?.ids?.firstOrNull()?.let { thumbnail(context, engine, it, 360) }) to (idx?.ids?.size ?: 0)
  }
  Column(modifier.clickable(onClick = onClick).semantics(mergeDescendants = true) {}) {
    Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(MaterialTheme.shapes.medium).background(MaterialTheme.colorScheme.surfaceContainerHigh)) {
      cover.first?.let { Image(it, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
    }
    Text(a.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 8.dp))
    if (cover.second >= 0) Text("${cover.second}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
  }
}

/**
 * A photo full screen: swipe for the next, pinch or double-tap to zoom, tap to show or hide the
 * bars; Share, Favorite and Delete (with Undo) at the bottom; a film plays where it is.
 */
@Composable
private fun Viewer(engine: AccountInterface, idx: PIndex, start: Int, readOnly: Boolean, onClose: () -> Unit, onFlag: (String, PFlag, Boolean, Int?) -> Unit) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  BackHandler(onBack = onClose)
  FullScreen()
  val pager = rememberPagerState(initialPage = start) { idx.ids.size }
  var bars by remember { mutableStateOf(true) }
  Box(Modifier.fillMaxSize().background(Color(Palette.VIEWER))) {
    HorizontalPager(pager, key = { idx.ids[it] }, beyondViewportPageCount = 1) { page ->
      Page(engine, idx.ids[page], video = (idx.marks[page].toInt() and 3) == 1, current = pager.currentPage == page) { bars = !bars }
    }
    val at = pager.currentPage
    val id = idx.ids[at]
    val favorite = (idx.marks[at].toInt() and 4) != 0
    AnimatedVisibility(bars, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.TopStart)) {
      Row(Modifier.fillMaxWidth().background(androidx.compose.ui.graphics.Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.55f), Color.Transparent))).statusBarsPadding().padding(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 24.dp), verticalAlignment = Alignment.CenterVertically) {
        ViewerButton(R.drawable.ic_back, stringResource(R.string.action_back), onClose)
        Spacer(Modifier.width(8.dp))
        Text(
          Instant.ofEpochSecond(idx.taken[at]).atZone(ZoneId.systemDefault()).format(Clock.dateAndTime(LocalContext.current, "yMMMd")),
          style = MaterialTheme.typography.titleSmall, color = Color.White,
        )
      }
    }
    AnimatedVisibility(bars, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.BottomCenter)) {
      Row(
        Modifier.fillMaxWidth().background(androidx.compose.ui.graphics.Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.55f)))).navigationBarsPadding().padding(start = 24.dp, end = 24.dp, top = 28.dp, bottom = 10.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
      ) {
        ViewerButton(R.drawable.ic_share, stringResource(R.string.action_share), { scope.launch { share(context, engine, listOf(id)) } })
        // A shared album's photo is looked at and shared, never changed from here.
        if (!readOnly) {
          ViewerButton(if (favorite) R.drawable.ic_heart_fill else R.drawable.ic_heart, stringResource(if (favorite) R.string.photos_unfavorite else R.string.photos_favorite), { onFlag(id, PFlag.FAVORITE, !favorite, null) })
          ViewerButton(R.drawable.ic_trash, stringResource(R.string.action_delete), { onFlag(id, PFlag.DELETED, true, R.string.photos_moved_to_deleted); if (idx.ids.size <= 1) onClose() })
        }
      }
    }
  }
}

@Composable
private fun Page(engine: AccountInterface, id: String, video: Boolean, current: Boolean, onTap: () -> Unit) {
  val context = LocalContext.current
  val picture by produceState<ImageBitmap?>(thumbs.get(id)?.picture, id) {
    val big = withContext(Dispatchers.IO) {
      val file = cached(context, id, "medium")
      runCatching { if (file.exists() || engine.photoFile(id, PSize.MEDIUM, file.path)) decode(file, 2048) else null }.getOrNull()
    }
    if (big != null) value = big
  }
  var film by remember { mutableStateOf<File?>(null) }
  var playing by remember { mutableStateOf(false) }
  LaunchedEffect(current) { if (!current) playing = false }
  LaunchedEffect(playing) {
    if (playing && film == null) film = withContext(Dispatchers.IO) {
      val file = cached(context, id, "video")
      runCatching { if (file.exists() || engine.photoFile(id, PSize.VIDEO, file.path)) file else null }.getOrNull()
    }
  }
  var scale by remember { mutableFloatStateOf(1f) }
  var offset by remember { mutableStateOf(Offset.Zero) }
  LaunchedEffect(current) { if (!current) { scale = 1f; offset = Offset.Zero } }
  Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
    val f = film
    if (playing && f != null) {
      AndroidView({ c -> VideoView(c).apply { setVideoPath(f.path); setOnPreparedListener { it.isLooping = false; start() } } }, Modifier.fillMaxSize())
    } else {
      picture?.let {
        Image(
          it, contentDescription = stringResource(if (video) R.string.photos_video else R.string.photos_photo), contentScale = ContentScale.Fit,
          modifier = Modifier.fillMaxSize()
            .pointerInput(id) {
              detectTapGestures(
                onTap = { onTap() },
                onDoubleTap = { if (scale > 1f) { scale = 1f; offset = Offset.Zero } else scale = 2.5f },
              )
            }
            .pointerInput(id, scale > 1f) {
              // Pinch zooms; once zoomed a drag pans. At 1x a swipe still turns the page.
              if (scale > 1f) detectTransformGestures { _, pan, zoom, _ ->
                scale = (scale * zoom).coerceIn(1f, 5f)
                offset = if (scale > 1f) offset + pan else Offset.Zero
              } else awaitEachGesture {
                awaitFirstDown(requireUnconsumed = false)
                var zoom = 1f
                while (true) {
                  val event = awaitPointerEvent()
                  if (event.changes.none { it.pressed }) break
                  if (event.changes.count { it.pressed } >= 2) {
                    zoom *= event.calculateZoom()
                    scale = zoom.coerceIn(1f, 5f)
                    event.changes.forEach { it.consume() }
                  }
                }
              }
            }
            .graphicsLayer { scaleX = scale; scaleY = scale; translationX = offset.x; translationY = offset.y },
        )
      }
      if (video) IconButton(onClick = { playing = true }, modifier = Modifier.size(72.dp).background(Color.Black.copy(alpha = 0.4f), CircleShape)) {
        Icon(painterResource(R.drawable.ic_play), contentDescription = stringResource(R.string.photos_play), tint = Color.White, modifier = Modifier.size(36.dp))
      }
    }
  }
}

/** A control over a photo: a white glyph on a sheer dark disc, legible on any picture. */
@Composable
private fun ViewerButton(icon: Int, label: String, onClick: () -> Unit) {
  Box(
    Modifier.size(48.dp).clip(CircleShape).clickable(onClick = onClick, role = androidx.compose.ui.semantics.Role.Button).semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
  ) {
    Box(Modifier.size(42.dp).background(Color.Black.copy(alpha = 0.32f), CircleShape).border(1.dp, Color.White.copy(alpha = 0.18f), CircleShape), contentAlignment = Alignment.Center) {
      Icon(painterResource(icon), contentDescription = null, tint = Color.White, modifier = Modifier.size(21.dp))
    }
  }
}
