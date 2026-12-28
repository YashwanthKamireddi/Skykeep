package io.github.yashwanthkamireddi.skykeep.ui.drive

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.DriveFiles
import io.github.yashwanthkamireddi.skykeep.sync.DriveSpace
import io.github.yashwanthkamireddi.skykeep.sync.SendToIphone
import io.github.yashwanthkamireddi.skykeep.sync.Work
import io.github.yashwanthkamireddi.skykeep.ui.NameDialog
import io.github.yashwanthkamireddi.skykeep.ui.kit.AttentionBanner
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.EmptyState
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.Loading
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalUndo
import io.github.yashwanthkamireddi.skykeep.ui.kit.PullToRefresh
import io.github.yashwanthkamireddi.skykeep.ui.kit.SearchField
import io.github.yashwanthkamireddi.skykeep.ui.kit.StorageBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.SwipeAction
import io.github.yashwanthkamireddi.skykeep.ui.kit.SwipeRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.TitledList
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.kit.contentItems
import io.github.yashwanthkamireddi.skykeep.ui.kit.colour
import io.github.yashwanthkamireddi.skykeep.ui.kit.chosen
import io.github.yashwanthkamireddi.skykeep.ui.rememberKept
import io.github.yashwanthkamireddi.skykeep.ui.shell.AccountButton
import io.github.yashwanthkamireddi.skykeep.ui.shell.AppAttention
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.ambient
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import androidx.compose.ui.draw.clip
import io.github.yashwanthkamireddi.skykeep.ui.theme.mark
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.DItem
import uniffi.quince_mobile.EngineException

private fun reason(t: Throwable, fallback: String) = (t as? EngineException.Failed)?.reason ?: fallback

/** Tiles per row in Icons on a phone, as the Files app sets them; more as the pane widens. */
private const val ACROSS = 3

/** About how wide a tile in Icons is, as the Files app sizes them on an iPad. */
private val TILE = 120.dp

/**
 * iCloud Drive inside Skykeep, as the Files app shows it: a folder's items (from the phone's
 * library at once, then fresh from Apple) as a list or as icons with their pictures, in the order
 * chosen (folders first), search, and every file opened in the app the phone uses for its kind.
 * Swiped, an item is deleted with Undo; held, it offers Rename, Move, Share, Download and Delete.
 * Uploads are the Send to iPhone job's from the moment they are picked, so leaving Drive or the
 * process ending loses none: each shows in its folder until it is there. The same files are in
 * the Files app (DriveProvider) and every app's file picker.
 */
@Composable
fun DrivePage(engine: AccountInterface, key: Key, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val undo = LocalUndo.current
  // The folder shown: iCloud Drive's top, or a folder pushed on Drive's own back stack.
  val folder = key as? Key.DriveFolder
  val root = folder == null
  val hereId = folder?.id ?: remember { engine.driveRoot() }
  val title = folder?.name ?: stringResource(R.string.icloud_drive)
  // What was listed, kept while another tab is shown (Kept.kt).
  var items by rememberKept("drive.items.$hereId") { emptyList<DItem>() }
  var loaded by rememberKept("drive.loaded.$hereId") { false }
  var refreshing by remember { mutableStateOf(false) }
  var query by rememberSaveable { mutableStateOf("") }
  var results by remember { mutableStateOf(emptyList<DItem>()) }
  var problem by remember { mutableStateOf<String?>(null) }
  var naming by remember { mutableStateOf<DItem?>(null) }
  var moving by remember { mutableStateOf<DItem?>(null) }
  var newFolder by rememberSaveable { mutableStateOf(false) }
  var icons by remember { mutableStateOf(DriveView.icons(context)) }
  var sort by remember { mutableStateOf(DriveView.sort(context)) }
  // Deleted here, waiting out Undo before going to Apple: out of the list meanwhile.
  var hidden by remember { mutableStateOf(emptySet<String>()) }
  var downloading by remember { mutableStateOf(emptySet<String>()) }
  var uploads by remember { mutableStateOf(emptyList<SendToIphone.DriveUpload>()) }
  var generation by remember { mutableIntStateOf(0) }

  fun load(fresh: Boolean) = scope.launch {
    runCatching { withContext(Dispatchers.IO) { engine.driveChildren(hereId, fresh) } }
      .onSuccess { items = it; problem = null }
      .onFailure { problem = reason(it, context.getString(R.string.drive_unreadable)) }
    loaded = true
  }

  LaunchedEffect(generation) {
    load(false).join()
    load(true)
  }
  LaunchedEffect(query) {
    results = if (query.isBlank()) emptyList()
    else runCatching { withContext(Dispatchers.IO) { engine.driveSearch(query) } }.getOrDefault(emptyList())
  }
  // Uploads into this folder, read from the job's own folders: each second while one goes. The
  // folder is read again as each one lands.
  LaunchedEffect(hereId) {
    while (true) {
      val now = withContext(Dispatchers.IO) { SendToIphone.driveUploads(context, hereId) }
      if (now.size < uploads.count { it.reason == null }) load(false)
      uploads = now
      delay(if (now.any { it.reason == null }) 1_000 else 4_000)
    }
  }
  // iCloud's storage at the foot of the top: as last known at once, then as Apple says now.
  var space by remember { mutableStateOf<Pair<Long, Long>?>(null) }
  if (root) LaunchedEffect(Unit) {
    withContext(Dispatchers.IO) {
      val tag = runCatching { engine.accountTag() }.getOrNull()
      space = DriveSpace.known(context, tag)
      if (DriveSpace.refresh(context, engine)) space = DriveSpace.known(context, tag)
    }
  }
  // A search is cleared by Back before the folder is left.
  BackHandler(enabled = query.isNotEmpty()) { query = "" }

  /** A change sent to Apple; the folder is read again either way, and a refusal is said. */
  fun change(failed: String, write: () -> Unit) = scope.launch {
    runCatching { withContext(Dispatchers.IO) { write() } }.onFailure { problem = reason(it, failed) }
    load(false)
  }

  fun open(item: DItem) {
    if (item.folder) { query = ""; nav.push(Key.DriveFolder(item.id, item.name)); return }
    openDriveFile(context, item)?.let { problem = it }
  }

  /** Deleted with Undo: out of the list at once, to Apple's Recently Deleted once Undo has passed. */
  fun delete(item: DItem) {
    hidden = hidden + item.id
    var undone = false
    val gone = {
      Work.scope.launch {
        val failed = runCatching { engine.driveDelete(item.id) }.isFailure
        withContext(Dispatchers.Main) {
          if (failed) problem = context.getString(R.string.drive_delete_failed, item.name)
          hidden = hidden - item.id
          load(false)
        }
      }
      Unit
    }
    if (undo == null) { gone(); return }
    undo.offer(
      context.getString(R.string.notes_deleted), context.getString(R.string.action_undo),
      undo = { undone = true; withContext(Dispatchers.Main) { hidden = hidden - item.id } },
      settled = { if (!undone) gone() },
    )
  }

  fun download(item: DItem) {
    downloading = downloading + item.id
    Work.scope.launch {
      val copy = DriveFiles.copyOf(context, item)
      val failed = runCatching { engine.driveDownload(item.id, copy.path) }.isFailure
      withContext(Dispatchers.Main) {
        downloading = downloading - item.id
        if (failed) problem = context.getString(R.string.drive_download_failed, item.name)
      }
    }
  }

  val acts = ItemActs(
    open = ::open,
    rename = { naming = it },
    move = { moving = it },
    share = { shareDriveFile(context, it) },
    download = ::download,
    delete = ::delete,
  )

  val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris: List<Uri> ->
    if (uris.isEmpty()) return@rememberLauncherForActivityResult
    scope.launch {
      val staged = withContext(Dispatchers.IO) { SendToIphone.uploadToDrive(context, uris, hereId) }
      if (staged == null) problem = context.getString(R.string.photos_upload_unreadable)
      uploads = withContext(Dispatchers.IO) { SendToIphone.driveUploads(context, hereId) }
    }
  }

  val ambient = if (root) ambient(null) else null
  val searching = query.isNotBlank()
  val shown = if (searching) results else sort.order(items.filter { it.id !in hidden })
  // The folder open beside iCloud Drive's top (a wide window): marked here, and the view options
  // and + left to its pane, where they act on what is shown.
  val opened = (io.github.yashwanthkamireddi.skykeep.ui.shell.LocalOpenBeside.current as? Key.DriveFolder)?.id
  PullToRefresh(refreshing, onRefresh = { scope.launch { refreshing = true; load(true).join(); refreshing = false } }) {
    androidx.compose.foundation.layout.BoxWithConstraints {
      val across = ((maxWidth - Space.page * 2) / TILE).toInt().coerceAtLeast(ACROSS)
      TitledList(
        title = title,
        status = ambient?.first ?: if (!searching && loaded) pluralStringResource(R.plurals.drive_items, shown.size, shown.size) else null,
        statusTone = ambient?.second ?: Tone.Calm,
        onBack = if (root) null else nav::back,
        actions = {
          if (opened == null) {
            ViewOptions(icons, sort, onIcons = { icons = it; DriveView.setIcons(context, it) }, onSort = { sort = it; DriveView.setSort(context, it) })
            // Drive's one create action, as the Files app has it: Upload or New Folder, from one +.
            var menu by remember { mutableStateOf(false) }
            Box {
              BarButton(R.drawable.ic_add, stringResource(R.string.action_add), { menu = true }, tint = MaterialTheme.colorScheme.primary)
              DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
                DropdownMenuItem(text = { Text(stringResource(R.string.drive_upload)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_upload), null, Modifier.size(20.dp)) }, onClick = { menu = false; pick.launch(arrayOf("*/*")) })
                DropdownMenuItem(text = { Text(stringResource(R.string.new_folder)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_folder_plus), null, Modifier.size(20.dp)) }, onClick = { menu = false; newFolder = true })
              }
            }
          }
          if (root) AccountButton()
        },
      ) {
        if (root) item(key = "attention") { AppAttention(null, "drive", Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3)) }
        item(key = "search") { SearchField(query, { query = it }, Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3)) }
        problem?.let {
          item(key = "problem") {
            AttentionBanner(it, Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3), tone = Tone.Risk) { TextButton(onClick = { problem = null }) { Text(stringResource(R.string.action_ok)) } }
          }
        }
        val pending = if (searching) emptyList() else uploads
        if (pending.isNotEmpty()) {
          contentItems(pending, key = { "up:${it.batch.name}/${it.item.parentFile?.name}" }, inset = 62.dp, modifier = Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3)) { up ->
            UploadRow(up, onTryAgain = { scope.launch(Dispatchers.IO) { SendToIphone.tryAgain(context, up.batch) } }, onRemove = {
              scope.launch { withContext(Dispatchers.IO) { SendToIphone.letGo(up) }; uploads = uploads - up }
            })
          }
        }
        when {
          shown.isEmpty() && (loaded || searching) -> item(key = "empty") {
            if (pending.isEmpty()) EmptyState(
              if (searching) R.drawable.ic_search else R.drawable.ic_folder,
              if (searching) stringResource(R.string.search_no_results, query) else stringResource(R.string.drive_empty_folder),
              tint = mark(Palette.App.Drive),
            )
          }
          shown.isEmpty() -> item(key = "loading") { Loading() }
          icons && !searching -> iconRows(shown, downloading, acts, across, opened)
          else -> contentItems(shown, key = { it.id }, inset = 62.dp, modifier = Modifier.padding(horizontal = Space.page)) { item ->
            DriveRow(item, item.id in downloading, item.id == opened, acts)
          }
        }
        if (root && !searching) space?.let { (used, total) ->
          item(key = "storage") { StorageFoot(used, total) }
        }
      }
    }
  }

  naming?.let { item ->
    NameDialog(stringResource(R.string.action_rename), item.name, onDismiss = { naming = null }) { name ->
      naming = null
      if (name != item.name) {
        items = items.map { if (it.id == item.id) it.copy(name = name) else it }
        change(context.getString(R.string.drive_rename_failed, item.name)) { engine.driveRename(item.id, name) }
      }
    }
  }
  moving?.let { item ->
    MoveSheet(engine, item, onDismiss = { moving = null }) { to ->
      moving = null
      if (to != item.parentId) {
        hidden = hidden + item.id
        scope.launch {
          runCatching { withContext(Dispatchers.IO) { engine.driveMove(item.id, to) } }
            .onFailure { problem = reason(it, context.getString(R.string.drive_move_failed, item.name)) }
          hidden = hidden - item.id
          load(false)
        }
      }
    }
  }
  if (newFolder) NameDialog(stringResource(R.string.new_folder), "", onDismiss = { newFolder = false }) { name ->
    newFolder = false
    change(context.getString(R.string.drive_make_failed, name)) { engine.driveMkdir(hereId, name) }
  }
}

/** What can be done with an item, from its row's swipe and its long-press menu. */
private class ItemActs(
  val open: (DItem) -> Unit,
  val rename: (DItem) -> Unit,
  val move: (DItem) -> Unit,
  val share: (DItem) -> Unit,
  val download: (DItem) -> Unit,
  val delete: (DItem) -> Unit,
)

/** Held: Rename, Move, Share, Download (a file not whole on the phone), Delete, as the Files app's menu. */
@Composable
private fun ItemMenu(item: DItem, expanded: Boolean, acts: ItemActs, onDismiss: () -> Unit) {
  val context = LocalContext.current
  val error = MaterialTheme.colorScheme.error
  DropdownMenu(expanded = expanded, onDismissRequest = onDismiss, shape = MaterialTheme.shapes.medium) {
    @Composable fun entry(label: Int, icon: Int, act: (DItem) -> Unit) =
      DropdownMenuItem(text = { Text(stringResource(label)) }, leadingIcon = { Icon(painterResource(icon), null, Modifier.size(20.dp)) }, onClick = { onDismiss(); act(item) })
    entry(R.string.action_rename, R.drawable.ic_edit, acts.rename)
    entry(R.string.drive_move, R.drawable.ic_folder, acts.move)
    if (!item.folder) {
      entry(R.string.action_share, R.drawable.ic_share, acts.share)
      if (remember(item) { DriveFiles.stale(DriveFiles.copyOf(context, item), item) }) entry(R.string.drive_download, R.drawable.ic_download, acts.download)
    }
    DropdownMenuItem(
      text = { Text(stringResource(R.string.action_delete), color = error) },
      leadingIcon = { Icon(painterResource(R.drawable.ic_trash), null, Modifier.size(20.dp), tint = error) },
      onClick = { onDismiss(); acts.delete(item) },
    )
  }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DriveRow(item: DItem, downloading: Boolean, chosen: Boolean, acts: ItemActs) {
  val context = LocalContext.current
  var menu by remember { mutableStateOf(false) }
  SwipeRow(trailing = SwipeAction(R.drawable.ic_trash, stringResource(R.string.action_delete), MaterialTheme.colorScheme.error, removes = true) { acts.delete(item) }) {
    Box {
      Row(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainer).chosen(chosen)
          .combinedClickable(onClick = { acts.open(item) }, onLongClick = { menu = true })
          .semantics(mergeDescendants = true) {}
          .heightIn(min = Space.row).padding(start = 14.dp, end = Space.x4, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
      ) {
        DriveMark(item, 34.dp, 20.dp)
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
          Text(item.name, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
          detailOf(context, item)?.let { Text(it, style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        if (downloading) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
      }
      ItemMenu(item, menu, acts) { menu = false }
    }
  }
}

/**
 * Icons: the folder's items [across] to a row (three on a phone), each its picture or kind over
 * its name and one line; the folder [opened] beside the list marked.
 */
private fun LazyListScope.iconRows(items: List<DItem>, downloading: Set<String>, acts: ItemActs, across: Int, opened: String?) {
  val rows = items.chunked(across)
  items(rows.size, key = { i -> "icons:${rows[i].first().id}" }) { i ->
    Row(Modifier.fillMaxWidth().padding(horizontal = Space.page).padding(bottom = Space.x4), horizontalArrangement = Arrangement.spacedBy(Space.x3)) {
      for (item in rows[i]) Box(Modifier.weight(1f).clip(MaterialTheme.shapes.medium).chosen(item.id == opened)) { DriveTile(item, item.id in downloading, acts) }
      repeat(across - rows[i].size) { Spacer(Modifier.weight(1f)) }
    }
  }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun DriveTile(item: DItem, downloading: Boolean, acts: ItemActs) {
  val context = LocalContext.current
  var menu by remember { mutableStateOf(false) }
  Box {
    Column(
      Modifier.fillMaxWidth().combinedClickable(onClick = { acts.open(item) }, onLongClick = { menu = true }).semantics(mergeDescendants = true) {},
      horizontalAlignment = Alignment.CenterHorizontally,
    ) {
      Box(Modifier.fillMaxWidth().aspectRatio(1f).padding(Space.x2), contentAlignment = Alignment.Center) {
        DriveMark(item, 88.dp, 40.dp)
        if (downloading) CircularProgressIndicator(Modifier.size(18.dp).align(Alignment.BottomEnd), strokeWidth = 2.dp)
      }
      Text(item.name, style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
      // Its date and size each on a line, as the Files app's icons are captioned.
      for (line in detailOf(context, item)?.split(" · ").orEmpty()) {
        Text(line, style = MaterialTheme.typography.bodySmall.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center)
      }
    }
    ItemMenu(item, menu, acts) { menu = false }
  }
}

/** The view options, as the Files app's: List or Icons, then the order, the one in use ticked. */
@Composable
private fun ViewOptions(icons: Boolean, sort: DriveSort, onIcons: (Boolean) -> Unit, onSort: (DriveSort) -> Unit) {
  var menu by remember { mutableStateOf(false) }
  Box {
    BarButton(if (icons) R.drawable.ic_albums else R.drawable.ic_list, stringResource(R.string.drive_view_options), { menu = true })
    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
      @Composable fun choice(label: Int, on: Boolean, pick: () -> Unit) = DropdownMenuItem(
        text = { Text(stringResource(label)) },
        leadingIcon = { if (on) Icon(painterResource(R.drawable.ic_check), null, Modifier.size(20.dp)) else Spacer(Modifier.size(20.dp)) },
        onClick = { menu = false; pick() },
      )
      choice(R.string.drive_view_icons, icons) { onIcons(true) }
      choice(R.string.drive_view_list, !icons) { onIcons(false) }
      HorizontalDivider()
      for (s in DriveSort.entries) choice(s.label, s == sort) { onSort(s) }
    }
  }
}

/**
 * A file on its way into this folder: its name, and a spinner while it goes. One that couldn't go
 * says why, in the error tone; tapped, it is tried again; held, it can be let go of.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun UploadRow(up: SendToIphone.DriveUpload, onTryAgain: () -> Unit, onRemove: () -> Unit) {
  var menu by remember { mutableStateOf(false) }
  val failed = up.reason != null
  Box {
    ListRow(
      up.name,
      modifier = if (failed) Modifier.combinedClickable(onClick = onTryAgain, onLongClick = { menu = true }) else Modifier,
      detail = if (failed) up.reason?.takeIf { it.isNotBlank() }?.replaceFirstChar { it.uppercase() } ?: stringResource(R.string.drive_not_uploaded) else stringResource(R.string.drive_uploading),
      detailTone = if (failed) Tone.Risk else Tone.Calm,
      leading = { Box(Modifier.size(34.dp), contentAlignment = Alignment.Center) { Icon(painterResource(R.drawable.ic_upload), null, tint = if (failed) Tone.Risk.colour() else MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Marks.icon)) } },
    ) {
      if (failed) TextButton(onClick = onTryAgain) { Text(stringResource(R.string.action_try_again)) }
      else CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
    }
    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
      DropdownMenuItem(text = { Text(stringResource(R.string.action_remove)) }, onClick = { menu = false; onRemove() })
    }
  }
}

/** iCloud's storage, thin, at the foot of iCloud Drive's top. */
@Composable
private fun StorageFoot(used: Long, total: Long) {
  val context = LocalContext.current
  Column(Modifier.fillMaxWidth().padding(horizontal = Space.inset).padding(top = Space.x6), verticalArrangement = Arrangement.spacedBy(Space.x2)) {
    StorageBar((used.toDouble() / total).toFloat().coerceIn(0f, 1f), mark(Palette.App.Drive))
    Text(
      stringResource(R.string.drive_storage_used, android.text.format.Formatter.formatShortFileSize(context, used), android.text.format.Formatter.formatShortFileSize(context, total)),
      style = MaterialTheme.typography.bodySmall.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
  }
}
