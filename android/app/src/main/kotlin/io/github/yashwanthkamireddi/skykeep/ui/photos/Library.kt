package io.github.yashwanthkamireddi.skykeep.ui.photos

import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.DriveFiles
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.SendToIphone
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.phoneAccount
import io.github.yashwanthkamireddi.skykeep.ui.rememberKept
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
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.EngineException
import uniffi.quince_mobile.PAlbum
import uniffi.quince_mobile.PFlag
import uniffi.quince_mobile.PIndex
import uniffi.quince_mobile.PSharedAlbum
import uniffi.quince_mobile.PSize
import uniffi.quince_mobile.PView

internal fun syncPhotos(context: Context) {
  phoneAccount(context)?.let {
    ContentResolver.requestSync(it, PHOTOS_AUTHORITY, Bundle().apply {
      putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
      putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
    })
  }
}

/**
 * The places Photos has besides the library, as the desktop's sidebar lists them. A view is named
 * by Apple's word in the person's language ([res]); an album by its own [name], or [res] when it
 * has none.
 */
internal data class PhotoPlace(val key: String, @StringRes val res: Int, val icon: Int, val view: PView, val name: String? = null)

@Composable
internal fun PhotoPlace.title(): String = name ?: stringResource(res)

internal val PLACES = listOf(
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
internal const val SHARED = "shared:"

/**
 * Apple's order: oldest at the top and the newest at the foot, where the view opens, as the
 * library is on an iPhone and a Mac (and the desktop's default). An album, a shared album and
 * Recently Deleted keep their own order (the engine's, newest first), as on the desktop.
 */
private fun oldestFirst(key: String) = key != "deleted" && !key.startsWith("album:") && !key.startsWith(SHARED)

/** One row of the grid: a month's heading, or a photo by its place in the index as shown. */
@Immutable
internal sealed interface Cell {
  data class Month(val label: String, val first: Int) : Cell
  data class Photo(val at: Int) : Cell
}

/**
 * A place's index as the grid shows it: the place it is of, the index as [read] (newest first),
 * the index in the order shown, its rows (months and photos) and each photo's row, laid out off
 * the main thread, where a library of tens of thousands took frames.
 */
@Immutable
internal class Shown(val key: String, val read: PIndex, val idx: PIndex, val rows: List<Cell>, val rowOf: IntArray, val oldestFirst: Boolean)

private fun shown(key: String, read: PIndex): Shown {
  val up = oldestFirst(key)
  val idx = if (up) PIndex(read.ids.asReversed(), read.taken.asReversed(), read.marks.reversedArray()) else read
  val (rows, rowOf) = cells(idx)
  return Shown(key, read, idx, rows, rowOf, up)
}

/**
 * The same photos in the same order with the same marks. Every sync's outcome reads the index
 * again; one that changed nothing keeps the index held, so the grid isn't laid out anew (the
 * engine's record compares its marks by identity, so a new read never equalled the last).
 */
private fun PIndex.sameAs(other: PIndex) = ids == other.ids && taken == other.taken && marks.contentEquals(other.marks)

/** A month as the person's language writes it with its year: "October 2026", "Oktober 2026", "2026年10月". */
internal fun monthYear(): DateTimeFormatter =
  DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(Locale.getDefault(), "MMMMy"), Locale.getDefault())

/** The grid's rows: each month's heading before its photos, in the index's order; and each photo's row. */
private fun cells(idx: PIndex): Pair<List<Cell>, IntArray> {
  val zone = ZoneId.systemDefault()
  val format = monthYear()
  val out = ArrayList<Cell>(idx.ids.size + idx.ids.size / 20 + 1)
  val rowOf = IntArray(idx.ids.size)
  var month: YearMonth? = null
  for (i in idx.ids.indices) {
    val m = YearMonth.from(Instant.ofEpochSecond(idx.taken[i]).atZone(zone))
    if (m != month) {
      month = m
      out += Cell.Month(m.format(format), i)
    }
    rowOf[i] = out.size
    out += Cell.Photo(i)
  }
  return out to rowOf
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

/** Photos handed to another app: each fetched at the viewer's size and shared as one copy; how many couldn't be is said. */
internal suspend fun share(context: Context, engine: AccountInterface, ids: List<String>) {
  val uris = withContext(Dispatchers.IO) {
    // Copies shared before stay a day (the app they went to may still be reading), then go.
    val dayAgo = System.currentTimeMillis() - 86_400_000
    File(context.cacheDir, "share").listFiles()?.filter { it.lastModified() < dayAgo }?.forEach { it.deleteRecursively() }
    ids.mapNotNull { id ->
      val item = runCatching { engine.photoItem(id) }.getOrNull() ?: return@mapNotNull null
      val base = item.filename?.substringBeforeLast('.') ?: "photo"
      val name = if (item.video) "$base.mp4" else "$base.jpg"
      val file = File(context.cacheDir, "share/${DriveFiles.keyOf(id)}/${DriveFiles.safeName(name)}").also { it.parentFile?.mkdirs() }
      val size = if (item.video) PSize.VIDEO else PSize.MEDIUM
      if (!file.exists() && !runCatching { engine.photoFile(id, size, file.path) }.getOrDefault(false)) return@mapNotNull null
      FileProvider.getUriForFile(context, "${context.packageName}.share", file)
    }
  }
  val missing = ids.size - uris.size
  if (missing > 0) android.widget.Toast.makeText(context, context.resources.getQuantityString(R.plurals.photos_not_fetched, missing, missing), android.widget.Toast.LENGTH_LONG).show()
  if (uris.isEmpty()) return
  val send = if (uris.size == 1) Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0]).setType("*/*")
  else Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris)).setType("*/*")
  send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
  context.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

/**
 * Photos, as on an iPhone: the library oldest at the top and newest at the foot, where it opens,
 * month by month, from one compact index (a library of any size opens at once); pinch for more or
 * fewer photos a row; a date scrubber for a long library; Collections for Favorites, Recents,
 * Videos and the rest, Hidden behind the phone's own lock, Recently Deleted and the albums. Hold a
 * photo to select, and drag on to select more; Favorite, Hide, Delete (with Undo) and Share are
 * shown at once and sent behind. A photo opens out of its cell and goes back into it.
 */
@Composable
fun PhotosPage(engine: AccountInterface, key: Key, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val here = (key as? Key.PhotosPlace)?.key ?: "library"
  // A photo a search found, opened over the library; closing it goes back to the search.
  val opening = (key as? Key.PhotosPlace)?.open
  val root = here == "library" && opening == null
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
  // The photo open (by its place as shown), and the cell it opened from, to grow out of.
  var open by rememberSaveable { mutableStateOf<Int?>(null) }
  var openedFrom by remember { mutableStateOf<Rect?>(null) }
  // The photo out of the grid while it is open (its cell left empty, as Photos does).
  val lifted = remember { mutableStateOf<String?>(null) }
  // The pinch's step, kept as a step so a window made wider or narrower keeps the same one.
  var level by rememberSaveable { mutableIntStateOf(1) }
  val levels = gridLevels()
  val columns = levels[level.coerceIn(levels.indices)]
  var selected by remember { mutableStateOf<Set<String>>(emptySet()) }
  var generation by remember { mutableIntStateOf(0) }
  val snackbar = remember { SnackbarHostState() }
  val shown = indexed?.takeIf { it.key == here }
  val index = shown?.idx
  val place = placeOf(here, albums, shared)
  val readOnly = here.startsWith(SHARED)
  var opened by rememberSaveable { mutableStateOf(false) }
  LaunchedEffect(index, opening) {
    if (opening == null || opened || index == null) return@LaunchedEffect
    opened = true
    val i = index.ids.indexOf(opening)
    if (i >= 0) open = i else nav.back()
  }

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
        if (held == null || held.key != here || !held.read.sameAs(fresh)) indexed = shown(here, fresh)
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
  // A view in Apple's order opens at its foot, on the newest (an index past the end is the last).
  val grid = rememberLazyGridState(initialFirstVisibleItemIndex = if (oldestFirst(here)) Int.MAX_VALUE / 2 else 0)
  val spot = remember(grid) { GridSpot(grid) }
  // The tab tapped again at the library: back to the newest, where it opens.
  if (root) OnTopTap { grid.animateScrollToItem(maxOf(0, grid.layoutInfo.totalItemsCount - 1)) }

  val idx = index
  // The library's one banner (sign in, an approval, …), then the uploads under way: at the foot
  // of a library in Apple's order, where it opens, as iOS puts its sync state.
  val notices: @Composable () -> Unit = {
    Column {
      if (selected.isEmpty() && root) {
        AppAttention(PHOTOS_AUTHORITY, "photos", Modifier.padding(horizontal = Space.page).padding(vertical = Space.x2))
        uploads.forEach { up ->
          Box(Modifier.padding(horizontal = Space.page).padding(vertical = Space.x2)) {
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
  // Passing trouble (offline, will try again, an approval), or Photos switched off, said under the
  // library's name in place of its span; otherwise the span and how many.
  val turnOn = if (root) io.github.yashwanthkamireddi.skykeep.ui.shell.turnOn(PHOTOS_AUTHORITY) else null
  val ambient = if (root) ambient(PHOTOS_AUTHORITY)?.takeIf { it.second != Tone.Calm || turnOn != null } else null
  Box(Modifier.fillMaxSize()) {
    // The library pulls down to fetch Photos from iCloud now.
    PullToSync(if (root) PHOTOS_AUTHORITY else null) {
      TitledPage(
        title = if (picking) pluralStringResource(R.plurals.photos_selected, selected.size, selected.size) else place.title(),
        status = if (picking) null else ambient?.first ?: idx?.let { i ->
          val n = i.ids.size
          listOfNotNull(span(i, stringResource(R.string.photos_span)), pluralStringResource(R.plurals.photos_items, n, n)).joinToString(" · ")
        },
        statusTone = ambient?.second ?: Tone.Calm,
        statusAction = if (picking) null else turnOn,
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
          if (picking) SelectionActions(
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
          idx == null -> Column(Modifier.padding(top = top)) { notices(); Loading() }
          idx.ids.isEmpty() -> Column(Modifier.padding(top = top)) {
            notices()
            EmptyState(
              if (here == "deleted") R.drawable.ic_trash else if (here == "favorites") R.drawable.ic_heart else R.drawable.ic_photos,
              stringResource(when (here) { "deleted" -> R.string.photos_empty_deleted; "favorites" -> R.string.photos_empty_favorites; else -> R.string.photos_empty }),
              tint = mark(Palette.App.Photos),
            )
          }
          else -> Grid(
            engine, shown, columns, levels, selected, spot, lifted, notices, top,
            onColumns = { c -> level = levels.indexOf(c).coerceAtLeast(0) },
            onTap = { i ->
              val id = idx.ids[i]
              if (selected.isNotEmpty()) selected = if (id in selected) selected - id else selected + id
              else {
                openedFrom = spot.cell(id)
                open = i
              }
            },
            onSelected = { selected = it },
            modifier = Modifier.fillMaxSize(),
          )
        }
      }
    }
    open?.let { at ->
      if (shown != null && idx != null && at in idx.ids.indices) {
        Viewer(
          engine, shown, at, openedFrom, readOnly, spot,
          onPage = { open = it },
          onLift = { lifted.value = it },
          onClosed = { open = null; openedFrom = null; lifted.value = null; if (opening != null) nav.back() },
          onFlag = { id, f, on, undo -> flag(listOf(id), f, on, undo) },
        )
      }
    }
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
