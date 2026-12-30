package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.saveable.rememberSaveable
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.ambient
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import android.content.ContentResolver
import android.content.Context
import android.os.Bundle
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.AlertDialog
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.Dispatchers
import org.json.JSONArray
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.sync.withLock
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.NDoc
import uniffi.quince_mobile.NAttachment
import uniffi.quince_mobile.NFolder
import uniffi.quince_mobile.NItem
import uniffi.quince_mobile.NSpan
import uniffi.quince_mobile.NFormat
import uniffi.quince_mobile.NPart
import uniffi.quince_mobile.NSet
import io.github.yashwanthkamireddi.skykeep.ui.notes.FormatBar
import io.github.yashwanthkamireddi.skykeep.ui.notes.Para
import io.github.yashwanthkamireddi.skykeep.ui.notes.Paste
import io.github.yashwanthkamireddi.skykeep.ui.notes.RichSpans
import io.github.yashwanthkamireddi.skykeep.ui.notes.Typing
import kotlinx.coroutines.CoroutineStart
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.isImeVisible
import uniffi.quince_mobile.NUnlock
import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import io.github.yashwanthkamireddi.skykeep.ui.notes.NoteActions
import io.github.yashwanthkamireddi.skykeep.ui.notes.NoteWrites

/** Apple's id for Recently Deleted (quince-core's TRASH_FOLDER). */
private const val TRASH = "TrashFolder-CloudKit"

/** Notes' own yellow, as the iCloud Notes app has it. */
private val NotesYellow = Color(Palette.NOTES)

private fun syncNotes(context: android.content.Context) {
  phoneAccount(context)?.let {
    ContentResolver.requestSync(it, NOTES_AUTHORITY, Bundle().apply {
      putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
      putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
    })
  }
}

/**
 * Notes, read from the phone's library: the folders with their counts, a folder's notes (pinned
 * first, then the latest), search, and a note open to read and edit, each a page on Notes' own
 * back stack ([key]). Every change shows at once and is sent behind; a note's formatting is kept
 * by the engine whatever is typed.
 */
@Composable
fun NotesPage(engine: AccountInterface, key: Key, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  // Kept while another tab is shown (Kept.kt) and shared by Notes' pages: back on Notes, the list
  // is there in the first frame and the folder opens at the row it was left at.
  var folders by rememberKept("notes.folders") { emptyList<NFolder>() }
  // A change refused, kept until a change goes through (so the read after it can't hide it), and
  // said on whichever of Notes' pages is shown next.
  var problem by rememberKept<String?>("notes.problem") { null }
  // Bumped when a change made on one page has landed, so the page under it reads again.
  var changes by rememberKept("notes.changes") { 0 }
  if (key is Key.Note) {
    // Opened straight from outside (a shortcut): the folders to move to read here.
    LaunchedEffect(Unit) {
      if (folders.isEmpty()) runCatching { withContext(Dispatchers.IO) { engine.noteFolders() } }.onSuccess { folders = it }
    }
    NoteScreen(engine, key.guid, key.folderGuid, folders, problem, onBack = nav::back, onProblem = { problem = it }, onSaved = { changes++ })
    return
  }
  val folder = key as? Key.NotesFolder
  var notes by rememberKept("notes.notes.${if (folder == null) "home" else folder.guid ?: "all"}") { emptyList<NItem>() }
  var query by rememberSaveable { mutableStateOf("") }
  // The library unreadable (cleared by the next read that works): shown apart from a refusal.
  var unreadable by remember { mutableStateOf<String?>(null) }
  var generation by remember { mutableIntStateOf(0) }
  var newFolder by rememberSaveable { mutableStateOf(false) }
  var renaming by remember { mutableStateOf<NFolder?>(null) }
  var dropping by remember { mutableStateOf<NFolder?>(null) }
  /** The subtrees folded away on this phone, kept across tabs and restarts. */
  var folded by rememberKept("notes.folded") { foldedFolders(context) }
  // A note's Move to Folder (its swipe or long-press menu), and one in Recently Deleted to delete for good.
  var movingNote by remember { mutableStateOf<NItem?>(null) }
  var purging by remember { mutableStateOf<NItem?>(null) }
  val undo = LocalUndo.current

  fun reason(t: Throwable) = (t as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: context.getString(R.string.notes_unreadable)

  // The read in flight: a new one cancels it, so a search typed fast never shows an older
  // query's answer arriving after a newer one's.
  val reading = remember { arrayOfNulls<kotlinx.coroutines.Job>(1) }
  fun reload(): kotlinx.coroutines.Job {
    reading[0]?.cancel()
    return scope.launch {
      try {
        val (f, n) = withContext(Dispatchers.IO) {
          val f = engine.noteFolders()
          val n = when {
            query.isNotBlank() -> engine.searchNotes(query)
            folder != null -> engine.notes(folder.guid)
            else -> emptyList()
          }
          f to n
        }
        folders = f; notes = n; unreadable = null
      } catch (e: kotlinx.coroutines.CancellationException) {
        throw e
      } catch (t: Throwable) {
        unreadable = reason(t)
      }
    }.also { reading[0] = it }
  }

  /**
   * A folder made, renamed or deleted at Apple, then everything read again; `failed` says which,
   * if it didn't reach iCloud. On the app's scope: a deleted folder's page closes at once, and the
   * delete still lands and is said.
   */
  fun folderChange(failed: String, write: () -> Unit) = io.github.yashwanthkamireddi.skykeep.sync.Work.scope.launch {
    problem = null
    runCatching { withContext(Dispatchers.IO) { write() } }.onFailure {
      if (it is kotlinx.coroutines.CancellationException) throw it
      problem = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: failed
    }
    withContext(Dispatchers.Main) { changes++ }
  }

  /** A note pinned, moved, recovered or deleted for good: shown at once, then sent. */
  fun noteChange(write: () -> Unit) = io.github.yashwanthkamireddi.skykeep.sync.Work.scope.launch {
    problem = null
    runCatching { write() }.onFailure {
      if (it is kotlinx.coroutines.CancellationException) throw it
      problem = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: context.getString(R.string.notes_not_saved)
    }
    withContext(Dispatchers.Main) { changes++ }
    syncNotes(context)
  }
  val acts = NoteRowActions(
    pin = { n -> noteChange { engine.notePin(n.guid, !n.pinned) } },
    move = { n -> movingNote = n },
    delete = { n ->
      if (n.folderGuid == TRASH) purging = n
      else deleteNote(context, engine, undo, n.guid, n.folderGuid, onChanged = { changes++ }, onProblem = { problem = it })
    },
    recover = { n -> noteChange { engine.noteMove(n.guid, null) } },
  )

  // No sync on opening Notes: it reads the phone's library, which syncIfStale (on coming to the
  // screen), a pull on the folders, the interval and every change made here keep current.
  DisposableEffect(Unit) {
    val stop = Outcome.watch(context) { generation++ }
    onDispose { stop() }
  }
  LaunchedEffect(query, generation, changes) { reload() }

  val res = context.resources
  val timeFormat = Clock.time(context)
  val trash = folder != null && folders.firstOrNull { it.guid == folder.guid }?.trash == true
  // All iCloud and Recently Deleted by their names in the phone's language, the person's folders by theirs.
  val title = when {
    folder == null -> stringResource(R.string.app_notes)
    folder.guid == null -> stringResource(R.string.notes_all_icloud)
    trash -> stringResource(R.string.recently_deleted)
    else -> folders.firstOrNull { it.guid == folder.guid }?.title ?: folder.title
  }
  // A folder of the person's own (not All iCloud, Notes' own, or Recently Deleted): Rename, Delete.
  val own = folders.firstOrNull { it.guid == folder?.guid && !it.trash }
  // New Note, the tab's one create action: in the folder shown, or Notes' own folder from the
  // folders, as on iPhone. Nothing is made yet: a new note is made in iCloud when something is
  // typed in it, so one opened and left empty leaves nothing behind, as in Notes.
  // Beside a folder or a note it opened (a wide window), the folders leave New Note to that pane.
  val opened = io.github.yashwanthkamireddi.skykeep.ui.shell.LocalOpenBeside.current
  val creates = !trash && (folder != null || opened == null)
  val ambient = if (folder == null) ambient(NOTES_AUTHORITY) else null
  // The folders pull down to fetch Notes from iCloud now.
  PullToSync(if (folder == null) NOTES_AUTHORITY else null) {
    TitledList(
      title = title,
      status = if (folder != null && query.isBlank()) pluralStringResource(R.plurals.notes_count, notes.size, notes.size) else ambient?.first,
      statusTone = ambient?.second ?: Tone.Calm,
      statusAction = if (folder == null) io.github.yashwanthkamireddi.skykeep.ui.shell.turnOn(NOTES_AUTHORITY) else null,
      onBack = if (folder != null) nav::back else null,
      bottomExtra = if (creates) FAB_SPACE else 0.dp,
      actions = {
        if (folder == null) BarButton(R.drawable.ic_folder_plus, stringResource(R.string.new_folder), { newFolder = true }, tint = MaterialTheme.colorScheme.primary)
        if (own != null) {
          var menu by remember { mutableStateOf(false) }
          Box {
            BarButton(R.drawable.ic_more, stringResource(R.string.notes_folder_options), { menu = true })
            DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
              DropdownMenuItem(text = { Text(stringResource(R.string.notes_rename_folder)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_edit), null, Modifier.size(20.dp)) }, onClick = { menu = false; renaming = own })
              DropdownMenuItem(text = { Text(stringResource(R.string.notes_delete_folder), color = MaterialTheme.colorScheme.error) }, leadingIcon = { Icon(painterResource(R.drawable.ic_trash), null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.error) }, onClick = { menu = false; dropping = own })
            }
          }
        }
        if (folder == null) io.github.yashwanthkamireddi.skykeep.ui.shell.AccountButton()
      },
      footer = {
        if (creates) CreateFab(R.drawable.ic_edit, stringResource(R.string.notes_new_note), {
          nav.push(Key.Note(null, folder?.guid, ask = System.nanoTime()))
        }, Modifier.align(Alignment.BottomEnd))
      },
    ) {
      if (folder == null) item(key = "attention") {
        io.github.yashwanthkamireddi.skykeep.ui.shell.AppAttention(NOTES_AUTHORITY, "notes", Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3))
      }
      item(key = "search") {
        SearchField(query, { query = it }, Modifier.padding(horizontal = Space.page).padding(bottom = Space.x2), cursor = MaterialTheme.colorScheme.primary)
      }
      (problem ?: unreadable)?.let { item(key = "problem") { ProblemLine(it) } }
      if (folder == null && query.isBlank()) {
        folderRows(folders, opened as? Key.NotesFolder, folded, onFold = { guid ->
          folded = if (guid in folded) folded - guid else folded + guid
          keepFolded(context, folded)
        }) { nav.push(it) }
      } else {
        // Where every folder's notes are together, each says its own, as on iPhone.
        val names = if (folder?.guid == null) folders.associate { it.guid to it.title } else emptyMap()
        noteRows(notes, grouped = query.isBlank(), res, timeFormat, acts, (opened as? Key.Note)?.guid, names) { n -> nav.push(Key.Note(n.guid, folder?.guid)) }
      }
    }
  }
  if (newFolder) NameDialog(stringResource(R.string.new_folder), "", onDismiss = { newFolder = false }) { name ->
    newFolder = false
    folderChange(context.getString(R.string.notes_folder_make_failed, name)) { engine.noteFolderCreate(name) }
  }
  renaming?.let { f ->
    NameDialog(stringResource(R.string.notes_rename_folder), f.title, onDismiss = { renaming = null }) { name ->
      renaming = null
      if (name != f.title) {
        // The header shows the new name once the library has it, a moment later.
        folderChange(context.getString(R.string.notes_folder_rename_failed, f.title)) { engine.noteFolderRename(f.guid, name) }
      }
    }
  }
  movingNote?.let { n ->
    MoveDialog(folders, n.folderGuid, onDismiss = { movingNote = null }) { to ->
      movingNote = null
      if (to != n.folderGuid) noteChange { engine.noteMove(n.guid, to) }
    }
  }
  purging?.let { n -> PurgeDialog(n.title, onDismiss = { purging = null }) { purging = null; noteChange { engine.noteDelete(n.guid, n.folderGuid) } } }
  dropping?.let { f ->
    AlertDialog(
      onDismissRequest = { dropping = null },
      title = { Text(stringResource(R.string.notes_delete_named, f.title)) },
      text = { Text(stringResource(R.string.notes_delete_folder_body)) },
      confirmButton = {
        TextButton(onClick = {
          dropping = null; nav.back()
          folderChange(context.getString(R.string.notes_folder_delete_failed, f.title)) { engine.noteFolderDelete(f.guid) }
        }) { Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error) }
      },
      dismissButton = { TextButton(onClick = { dropping = null }) { Text(stringResource(R.string.action_cancel)) } },
    )
  }
}

/** Which subtrees are folded away, by guid: the desktop's own key, so a tree folded on one is
 *  folded on the other. */
private const val FOLDED_KEY = "skykeep.notes.closedFolders"

/** The folders folded away on this phone, as the desktop stores them: a JSON list of guids. */
private fun foldedFolders(context: Context): Set<String> {
  val raw = context.getSharedPreferences("settings", Context.MODE_PRIVATE).getString(FOLDED_KEY, null) ?: return emptySet()
  return try {
    val list = JSONArray(raw)
    (0 until list.length()).mapTo(HashSet()) { list.getString(it) }
  } catch (e: org.json.JSONException) {
    emptySet()
  }
}

private fun keepFolded(context: Context, folded: Set<String>) {
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit()
    .putString(FOLDED_KEY, JSONArray(folded.toList()).toString()).apply()
}

/**
 * The folders in the order they are filed, each with how deep it sits: a child under its parent,
 * as Notes nests them, rather than every level in one list. A folder whose parent is gone
 * (deleted on another device) is shown at the top: it still holds notes.
 */
internal fun folderTree(folders: List<NFolder>): List<Pair<NFolder, Int>> {
  val known = folders.map { it.guid }.toSet()
  val byParent = folders.groupBy { it.parentGuid?.takeIf { p -> p in known } }
  val out = mutableListOf<Pair<NFolder, Int>>()
  val seen = HashSet<String>()
  fun walk(parent: String?, depth: Int) {
    for (f in byParent[parent].orEmpty()) {
      // A folder cannot be its own ancestor, but nothing in the data promises that, and a cycle
      // here would hang the screen rather than draw a wrong tree.
      if (!seen.add(f.guid)) continue
      out += f to depth
      walk(f.guid, depth + 1)
    }
  }
  walk(null, 0)
  for (f in folders) if (f.guid !in seen) out += f to 0
  return out
}

/** The count's column and the chevron's cell, in dp. The count is end-aligned in a fixed width,
 *  so a row of "135" and a row of "0" put their chevron at the same x. */
private val FolderCountWidth = 44.dp
private val FolderChevronCell = 40.dp

/**
 * A row's right-hand pair: the count in its own column, end-aligned, then the chevron in a fixed
 * square cell centred on the row. The cell is the touch target, so a parent folder's chevron can
 * be tapped to fold it while a leaf's still reads as the row opening something; `onToggle` null
 * is a leaf.
 */
@Composable
private fun RowScope.FolderTrail(count: Int, open: Boolean, name: String?, onToggle: (() -> Unit)?) {
  Text(
    "$count",
    style = MaterialTheme.typography.bodyLarge.tabular,
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    textAlign = TextAlign.End,
    maxLines = 1,
    modifier = Modifier.width(FolderCountWidth).align(Alignment.CenterVertically),
  )
  Box(
    Modifier.align(Alignment.CenterVertically).size(FolderChevronCell)
      .then(if (onToggle != null) Modifier.clip(CircleShape).clickable(onClick = onToggle) else Modifier),
    contentAlignment = Alignment.Center,
  ) {
    Icon(
      painterResource(R.drawable.ic_chevron_right),
      // A parent says what its chevron folds; a leaf's only says the row opens, which the row's
      // own click already says to TalkBack.
      contentDescription = name?.let { stringResource(if (open) R.string.notes_collapse_folder else R.string.notes_expand_folder, it) },
      tint = MaterialTheme.colorScheme.outline,
      // Turned only for a folder that folds: a leaf's chevron only says the row opens.
      modifier = Modifier.size(18.dp).rotate(if (onToggle != null && open) 90f else 0f),
    )
  }
}

/**
 * The folders, as Notes lists them: All iCloud, the folders as a tree (a child indented under its
 * parent, its chevron folding the subtree away), Recently Deleted, in one inset group; the one
 * [opened] beside them marked.
 */
private fun androidx.compose.foundation.lazy.LazyListScope.folderRows(
  folders: List<NFolder>,
  opened: Key.NotesFolder?,
  folded: Set<String>,
  onFold: (String) -> Unit,
  open: (Key.NotesFolder) -> Unit,
) {
  item(key = "folders") {
    val all = folders.filter { !it.trash }.sumOf { it.count.toInt() }
    val children = folders.groupBy { it.parentGuid }
    // Everything under a folded folder, kept off the list.
    val hidden = HashSet<String>()
    fun bury(guid: String) { for (c in children[guid].orEmpty()) if (hidden.add(c.guid)) bury(c.guid) }
    for (guid in folded) bury(guid)
    data class Row(val folder: NFolder?, val title: String, val count: Int, val icon: Int, val place: Key.NotesFolder, val depth: Int)
    val rows = buildList {
      add(Row(null, stringResource(R.string.notes_all_icloud), all, R.drawable.ic_folder, Key.NotesFolder(null, ""), 0))
      // Apple's own "Notes" folder is the one with no folder: notes not filed anywhere.
      for ((f, depth) in folderTree(folders.filter { !it.trash })) {
        if (f.guid !in hidden) add(Row(f, f.title, f.count.toInt(), R.drawable.ic_folder, Key.NotesFolder(f.guid, f.title), depth))
      }
      folders.firstOrNull { it.trash }?.let { add(Row(it, stringResource(R.string.recently_deleted), it.count.toInt(), R.drawable.ic_trash, Key.NotesFolder(it.guid, ""), 0)) }
    }
    ContentGroup(rows, inset = 54.dp, modifier = Modifier.padding(horizontal = Space.page).padding(top = Space.x2)) { r ->
      val f = r.folder
      val isOpen = f == null || f.guid !in folded
      // A parent folds its subtree with its chevron; a folder with none keeps the chevron that
      // says the row opens. The row opens the folder either way.
      val parent = f != null && children[f.guid].orEmpty().isNotEmpty()
      ListRow(
        r.title, onClick = { open(r.place) },
        modifier = Modifier.chosen(opened != null && opened.guid == r.place.guid),
        leading = {
          // A level of nesting, one indent: the desktop's 16, and no wider on a phone. Only the
          // icon column moves; the count and the chevron stay in their columns.
          Box(Modifier.padding(start = (r.depth * 16).dp)) {
            Icon(painterResource(r.icon), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Marks.icon))
          }
        },
        trailing = { FolderTrail(r.count, isOpen, f?.takeIf { parent }?.title, f?.takeIf { parent }?.let { folder -> { onFold(folder.guid) } }) },
      )
    }
  }
}

private val dayFormat: DateTimeFormatter = DateTimeFormatter.ofLocalizedDate(FormatStyle.SHORT)

/** When a note was changed, as Notes says it: the time today (on the phone's clock), Yesterday,
 *  the weekday this week, else the date. */
private fun changed(res: android.content.res.Resources, timeFormat: DateTimeFormatter, at: Long?): String {
  at ?: return ""
  val z = Instant.ofEpochSecond(at).atZone(ZoneId.systemDefault())
  val today = LocalDate.now()
  val d = z.toLocalDate()
  return when {
    d == today -> z.toLocalTime().format(timeFormat)
    d == today.minusDays(1) -> res.getString(R.string.day_yesterday)
    d.isAfter(today.minusDays(7)) -> d.dayOfWeek.getDisplayName(java.time.format.TextStyle.FULL, java.util.Locale.getDefault())
    else -> d.format(dayFormat)
  }
}

/** Which section a note's last change puts it in, as Notes groups them. */
private fun bucket(res: android.content.res.Resources, n: NItem, today: LocalDate): String {
  if (n.pinned) return res.getString(R.string.notes_pinned)
  val d = n.modifiedAt?.let { Instant.ofEpochSecond(it).atZone(ZoneId.systemDefault()).toLocalDate() } ?: return res.getString(R.string.notes_earlier)
  return when {
    d == today -> res.getString(R.string.day_today)
    d == today.minusDays(1) -> res.getString(R.string.day_yesterday)
    d.isAfter(today.minusDays(7)) -> res.getString(R.string.notes_previous_7_days)
    d.isAfter(today.minusDays(30)) -> res.getString(R.string.notes_previous_30_days)
    // The month standing alone ("Oktober", "十月"), as a heading names it.
    d.year == today.year -> d.month.getDisplayName(java.time.format.TextStyle.FULL_STANDALONE, java.util.Locale.getDefault())
    else -> d.year.toString()
  }
}

/** What a note's row offers by swipe and long press, as Notes' rows do. */
private class NoteRowActions(val pin: (NItem) -> Unit, val move: (NItem) -> Unit, val delete: (NItem) -> Unit, val recover: (NItem) -> Unit)

/**
 * Notes as Notes lists them: grouped by when they changed (Pinned first), each section one inset
 * group under its bold heading, each note its title in bold over its time and first line.
 * Search results are one group. The note [opened] beside the list is marked.
 */
private fun androidx.compose.foundation.lazy.LazyListScope.noteRows(
  notes: List<NItem>, grouped: Boolean, res: android.content.res.Resources, timeFormat: DateTimeFormatter, acts: NoteRowActions, opened: String?, names: Map<String, String>, open: (NItem) -> Unit,
) {
  val today = LocalDate.now()
  val sections = if (grouped) notes.groupBy { bucket(res, it, today) }.toList() else listOf("" to notes)
  if (notes.isEmpty()) item(key = "empty") { EmptyState(R.drawable.ic_notes, stringResource(R.string.notes_none)) }
  for ((name, list) in sections) {
    if (name.isNotEmpty()) item(key = "h-$name") { SectionHeader(name) }
    contentItems(list, key = { "n-${it.guid}" }, inset = Space.x4, modifier = Modifier.padding(horizontal = Space.page)) { n ->
      NoteRow(n, res, timeFormat, acts, chosen = n.guid == opened, folder = names[n.folderGuid]) { open(n) }
    }
  }
}

/**
 * One note in a list. Swiped from the start it pins (or unpins); from the end it deletes, with
 * Undo, as Notes' rows swipe. Long-pressed, the same acts and Move to Folder in a menu. In
 * Recently Deleted: delete for good (asked first) or Recover.
 */
@Composable
private fun NoteRow(n: NItem, res: android.content.res.Resources, timeFormat: DateTimeFormatter, acts: NoteRowActions, chosen: Boolean, folder: String?, open: () -> Unit) {
  var menu by remember { mutableStateOf(false) }
  val trash = n.folderGuid == TRASH
  val pinLabel = stringResource(if (n.pinned) R.string.notes_unpin else R.string.notes_pin)
  val deleteLabel = stringResource(if (trash) R.string.notes_delete_now else R.string.action_delete)
  val error = MaterialTheme.colorScheme.error
  SwipeRow(
    leading = if (trash) null else SwipeAction(R.drawable.ic_pin, pinLabel, NotesYellow) { acts.pin(n) },
    trailing = SwipeAction(R.drawable.ic_trash, deleteLabel, error, removes = !trash) { acts.delete(n) },
  ) {
    Box {
      Column(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainer).chosen(chosen)
          .combinedClickable(onClick = open, onLongClick = { menu = true })
          .padding(horizontal = Space.x4, vertical = Space.x3),
      ) {
        Text(n.title.ifBlank { stringResource(R.string.notes_new_note) }, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Row(Modifier.padding(top = 2.dp)) {
          Text(changed(res, timeFormat, n.modifiedAt), style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurface)
          Spacer(Modifier.width(8.dp))
          if (n.locked) Icon(painterResource(R.drawable.ic_lock), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 3.dp, end = 4.dp).size(14.dp))
          Text(
            if (n.locked) stringResource(R.string.notes_locked) else n.snippet?.lineSequence()?.firstOrNull { it.isNotBlank() } ?: stringResource(R.string.notes_no_additional_text),
            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
          )
        }
        folder?.let {
          Row(Modifier.padding(top = 2.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_folder), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(end = 5.dp).size(14.dp))
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
          }
        }
      }
      DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
        if (trash) {
          DropdownMenuItem(text = { Text(stringResource(R.string.notes_recover)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_undo), null, Modifier.size(20.dp)) }, onClick = { menu = false; acts.recover(n) })
        } else {
          DropdownMenuItem(text = { Text(pinLabel) }, leadingIcon = { Icon(painterResource(R.drawable.ic_pin), null, Modifier.size(20.dp)) }, onClick = { menu = false; acts.pin(n) })
          DropdownMenuItem(text = { Text(stringResource(R.string.notes_move_to_folder)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_folder), null, Modifier.size(20.dp)) }, onClick = { menu = false; acts.move(n) })
        }
        DropdownMenuItem(text = { Text(deleteLabel, color = error) }, leadingIcon = { Icon(painterResource(R.drawable.ic_trash), null, Modifier.size(20.dp), tint = error) }, onClick = { menu = false; acts.delete(n) })
      }
    }
  }
}

/**
 * One note's text written to the engine, one write at a time across the whole app: a draft (a
 * new note being typed) is made once, under its id, however many saves race to make it: the
 * pause after typing, leaving the note, the app going to the background, a rotation in between.
 * Returns the note's guid, or null for a new note still empty (never made).
 */
internal object NoteDrafts {
  private val lock = kotlinx.coroutines.sync.Mutex()
  private val made = HashMap<String, String>()

  suspend fun persist(engine: NoteWriter, draft: String, guid: String?, folder: String?, base: String?, text: String): String? =
    lock.withLock {
      withContext(Dispatchers.IO) {
        val g = guid ?: made[draft]
        when {
          // Typed over [base]; a draft made a moment ago holds nothing but what was typed here.
          g != null -> { engine.noteSave(g, base.takeIf { guid != null }, text); g }
          text.isBlank() -> null
          else -> engine.noteCreate(folder, text).also { made[draft] = it }
        }
      }
    }

  /**
   * [text] saved with [parts] of it set (the format bar, a paste), in turn with every save:
   * a draft is made first, under its id, as [persist] makes it. Returns the note's guid and how
   * its text is now set, or null for a new note still empty (never made).
   */
  suspend fun format(engine: NoteWriter, draft: String, guid: String?, folder: String?, base: String?, text: String, parts: List<NSet>): Pair<String, List<NSpan>>? =
    lock.withLock {
      withContext(Dispatchers.IO) {
        val g = guid ?: made[draft] ?: if (text.isBlank()) return@withContext null else engine.noteCreate(folder, text).also { made[draft] = it }
        g to engine.noteFormat(g, base.takeIf { guid != null }, text, parts)
      }
    }
}

/** The engine calls a note's text needs; the engine's account is one, a test another. */
internal interface NoteWriter {
  fun noteSave(guid: String, base: String?, text: String)
  fun noteCreate(folder: String?, text: String): String
  fun noteFormat(guid: String, base: String?, text: String, parts: List<NSet>): List<NSpan>
}

/** The engine's own account as a [NoteWriter]. */
private fun AccountInterface.writer() = object : NoteWriter {
  override fun noteSave(guid: String, base: String?, text: String) = this@writer.noteSave(guid, base, text)
  override fun noteCreate(folder: String?, text: String) = this@writer.noteCreate(folder, text)
  override fun noteFormat(guid: String, base: String?, text: String, parts: List<NSet>) = this@writer.noteFormat(guid, base, text, parts)
}

/** The colours of Notes' coloured text: 1 purple, 2 pink, 3 orange, 4 mint, 5 blue. */
internal fun emphasisColour(e: UInt?): Color? = when (e?.toInt()) {
  1 -> Color(0xFFAF52DE); 2 -> Color(0xFFFF2D55); 3 -> Color(0xFFFF9500); 4 -> Color(0xFF00C7BE); 5 -> Color(0xFF007AFF)
  else -> null
}

/**
 * A note open, as Notes opens one: ready to read and to type in at once, its headings, lists,
 * checklists and formatting showing while typing ([NoteEditor]); checklist items tick in place.
 * What is typed is saved a moment after it stops; the engine carries every heading, list, link
 * and attachment over to the new text, so nothing the phone doesn't draw is lost. A note in
 * Recently Deleted, or one only shared to read, opens to read. A locked note asks for the Notes
 * password and opens read only (see [LockedNote]).
 */
@OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
@Composable
private fun NoteScreen(engine: AccountInterface, opened: String?, folderGuid: String?, folders: List<NFolder>, problem: String?, onBack: () -> Unit, onProblem: (String?) -> Unit, onSaved: () -> Unit) {
  var moving by remember { mutableStateOf(false) }
  var purging by remember { mutableStateOf(false) }
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val undo = LocalUndo.current
  // Kept through a rotation, a theme switch or the process being let go: what is typed is the
  // person's (one copy of it), and a draft keeps its id so its note is made once, however often
  // it is saved.
  val draft = rememberSaveable { java.util.UUID.randomUUID().toString() }
  var guid by rememberSaveable { mutableStateOf(opened) }
  var doc by remember { mutableStateOf<NDoc?>(null) }
  var value by rememberSaveable(stateSaver = TextFieldValue.Saver) { mutableStateOf(TextFieldValue("")) }
  // The text the library has, once read (a new note's is empty); what is typed is saved when it differs.
  // Kept with the text through the process being let go (once, when they are the same): it is what
  // the typing began from, which is how the engine tells another device's edit from one made here.
  var saved by rememberSaveable(
    stateSaver = androidx.compose.runtime.saveable.Saver<String?, String>(
      save = { s -> s?.let { if (it == value.text) "=" else "+$it" } ?: "-" },
      restore = { s -> when (s.first()) { '=' -> value.text; '+' -> s.drop(1); else -> null } },
    ),
  ) { mutableStateOf<String?>(if (opened == null) "" else null) }
  // The last text given to the engine to save, whether or not it has answered: what the next is typed over.
  var handed by remember { mutableStateOf<String?>(null) }
  // How the text is set, carried through every keystroke as the engine will carry it.
  var runs by remember { mutableStateOf(emptyList<NSpan>()) }
  var typing by remember { mutableStateOf(false) }
  // What is typed next takes (B, I, U, S tapped with nothing selected; a style on the empty last
  // line), let go of when the cursor moves; and whether Aa's panel is open.
  var pending by remember { mutableStateOf(Typing()) }
  var formatting by rememberSaveable { mutableStateOf(false) }
  // A locked note opened: in this screen's memory only, never saved state (which Android may
  // write to disk), and let go of when the app leaves the screen or Lock Now is tapped.
  var unlocked by remember(guid) { mutableStateOf<NDoc?>(null) }
  val focus = remember { FocusRequester() }
  val focusManager = androidx.compose.ui.platform.LocalFocusManager.current

  fun reason(t: Throwable) = (t as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: context.getString(R.string.notes_not_saved)
  fun load() = scope.launch {
    val g = guid ?: return@launch
    runCatching { withContext(Dispatchers.IO) { engine.note(g) } }
      .onSuccess { d ->
        doc = d
        val typed = value.text
        val was = saved
        when {
          // Opened: the note as the library has it.
          was == null && (typed.isEmpty() || typed == d.text) -> {
            value = TextFieldValue(d.text, TextRange(value.selection.start.coerceAtMost(d.text.length)))
            saved = d.text; handed = null; runs = d.spans
          }
          // Saved as typed: the engine's own setting of it.
          typed == d.text -> { saved = d.text; handed = null; runs = d.spans }
          // Typing kept through the process being let go: kept, set as the engine will set it.
          was == null -> { saved = d.text; runs = io.github.yashwanthkamireddi.skykeep.ui.notes.RichSpans.carry(d.text, d.spans, typed) }
          // Nothing typed since the last save: the note as it is now.
          typed == was -> {
            value = value.copy(text = d.text, selection = TextRange(value.selection.start.coerceAtMost(d.text.length)))
            saved = d.text; handed = null; runs = d.spans
          }
          // Typing not saved yet, back after the process was let go: set as the engine will set it.
          runs.isEmpty() -> runs = io.github.yashwanthkamireddi.skykeep.ui.notes.RichSpans.carry(d.text, d.spans, typed)
        }
      }
      .onFailure { onProblem(reason(it)) }
  }
  // Saved on the app's own scope, never the screen's: leaving the note (back, a tab, a rotation)
  // used to cancel the save still waiting, and up to 800 ms of typing was lost.
  fun save(then: () -> Unit = {}) {
    val typed = value.text
    val was = handed ?: saved
    if (was == null || typed == was) { then(); return }
    val g = guid
    handed = typed
    // Started at once, in order: a save and a format waiting their turn go to the engine in the
    // order they were asked, so an older text never lands after a newer one.
    io.github.yashwanthkamireddi.skykeep.sync.Work.scope.launch(start = CoroutineStart.UNDISPATCHED) {
      val result = runCatching { NoteDrafts.persist(engine.writer(), draft, g, folderGuid, was, typed) }
      withContext(Dispatchers.Main) {
        result.onSuccess { made ->
          saved = typed
          if (made != null && guid == null) guid = made
          // Read back for the engine's own setting of what was typed (a new note's first, by its guid).
          else if (made != null && value.text == typed) load()
          // Saved: a "not saved" said about an earlier try is over; the folder under it reads again.
          onProblem(null)
          onSaved()
          syncNotes(context)
        }.onFailure { if (handed == typed) handed = null; onProblem(reason(it)) }
        then()
      }
    }
  }

  // Formatting set over parts of [text]: shown at once, as the engine will set it, then
  // saved with the text (made first, for a new note) and the engine's own setting read back.
  fun formatNow(text: String, parts: List<NSet>) {
    for (p in parts) RichSpans.format(text, runs, p.start.toInt(), p.end.toInt(), p.formats)?.let { runs = it }
    val g = guid
    val was = handed ?: saved
    handed = text
    io.github.yashwanthkamireddi.skykeep.sync.Work.scope.launch(start = CoroutineStart.UNDISPATCHED) {
      val result = runCatching { NoteDrafts.format(engine.writer(), draft, g, folderGuid, was, text, parts) }
      withContext(Dispatchers.Main) {
        result.onSuccess { r ->
          val (made, spans) = r ?: return@onSuccess
          saved = text
          if (guid == null) guid = made
          if (value.text == text) runs = spans
          else RichSpans.carry(text, spans, value.text).takeIf { it.isNotEmpty() }?.let { runs = it }
          onProblem(null)
          onSaved()
          syncNotes(context)
        }.onFailure { if (handed == text) handed = null; onProblem(reason(it)); load() }
      }
    }
  }
  // A format bar change: on what is selected, or the line the cursor is in. With nothing
  // selected a mark is kept for what is typed next, as is a style on the empty last line.
  fun format(f: NFormat) {
    val text = value.text
    val start = value.selection.min
    val end = value.selection.max
    when {
      f is NFormat.Mark && start == end -> pending = pending.copy(marks = pending.marks + (f.mark to f.on))
      f !is NFormat.Mark && RichSpans.onEmptyLastLine(text, start, end) -> pending = pending.copy(para = pending.para + f)
      else -> formatNow(text, listOf(NSet(start.toUInt(), end.toUInt(), listOf(f))))
    }
  }
  // A list or checklist button: the lines it touches made that list, or, when they all are, body again.
  fun toggleList(style: Int) {
    val tail = RichSpans.tail(value.text, runs, pending)
    val all = RichSpans.linesTouched(value.text, runs, value.selection.min, value.selection.max, tail).all { it.para?.style?.toInt() == style }
    format(NFormat.Style(if (all) null else style.toUInt()))
  }

  LaunchedEffect(guid) { load() }
  // Typing is saved a moment after it stops, as Notes saves: never lost, never a save per key.
  LaunchedEffect(value.text) {
    val was = saved
    if (was != null && value.text != was) { delay(800); save() }
  }
  // And at once when the note goes away or the app goes to the background, where the process may
  // be let go before the moment passes.
  val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
  DisposableEffect(lifecycle) {
    val stop = androidx.lifecycle.LifecycleEventObserver { _, e ->
      if (e == androidx.lifecycle.Lifecycle.Event.ON_STOP) { save(); unlocked = null }
      // Back to the note: what another device changed while the app was away is shown.
      if (e == androidx.lifecycle.Lifecycle.Event.ON_START && saved != null) load()
    }
    lifecycle.addObserver(stop)
    onDispose { lifecycle.removeObserver(stop); save() }
  }
  // Back (the bar's, the system's, a swipe that peeks) leaves at once: the note is saved as it goes (above).
  // An opened locked note is kept out of the Recents picture, as its words are out of storage.
  if (unlocked != null) {
    // The activity under whatever the context wraps it in (a theme, a locale).
    val activity = remember(context) {
      generateSequence(context) { (it as? android.content.ContextWrapper)?.baseContext }
        .filterIsInstance<android.app.Activity>().firstOrNull()
    }
    DisposableEffect(activity) {
      // Android 13 keeps just Recents' picture out; before it, the window is marked secure,
      // which keeps out screenshots too: the only way to keep the opened note off Recents there.
      if (android.os.Build.VERSION.SDK_INT >= 33) activity?.setRecentsScreenshotEnabled(false)
      else activity?.window?.addFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
      onDispose {
        if (android.os.Build.VERSION.SDK_INT >= 33) activity?.setRecentsScreenshotEnabled(true)
        else activity?.window?.clearFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
      }
    }
  }

  // A new note has no document yet: it is an empty one being typed; and, once made, until it is
  // read back, so the editor (and the keyboard's hold on it) stays while the first save lands.
  // Leaving the screen for that moment lost a key typed in it.
  val d = doc ?: NDoc(guid ?: "", folderGuid, "", value.text, emptyList(), pinned = false, locked = false, editable = true, modifiedAt = null).takeIf { guid == null || opened == null } ?: return
  // In Recently Deleted a note is recovered or deleted for good, as in Notes; not pinned or edited.
  val trashed = d.folderGuid == TRASH
  val writable = !d.locked && d.editable && !trashed
  // A new note comes up ready to type, the keyboard with it, as in Notes; one opened waits for a tap.
  if (opened == null) LaunchedEffect(Unit) { runCatching { focus.requestFocus() } }
  Column(Modifier.fillMaxSize()) {
    // The desktop's note toolbar as phone actions: back; pin, move, delete (Undo; recover in
    // Recently Deleted); Done while typing. Each a mark in Notes' colour, named for TalkBack.
    val accent = MaterialTheme.colorScheme.primary
    PushedTopBar("", onBack = { save { onBack() } }) {
      val g = guid
      if (!d.locked && g != null) {
        if (trashed) {
          TextButton(onClick = { scope.launch { withContext(Dispatchers.IO) { runCatching { engine.noteMove(g, null) } }; syncNotes(context); onBack() } }) {
            Text(stringResource(R.string.notes_recover))
          }
        } else {
          BarButton(R.drawable.ic_pin, stringResource(if (d.pinned) R.string.notes_unpin else R.string.notes_pin), { scope.launch { withContext(Dispatchers.IO) { runCatching { engine.notePin(g, !d.pinned) } }; syncNotes(context); load() } }, tint = if (d.pinned) accent else MaterialTheme.colorScheme.onSurfaceVariant)
          BarButton(R.drawable.ic_folder, stringResource(R.string.notes_move_to_folder), { moving = true }, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (trashed) {
          TextButton(onClick = { purging = true }) {
            Text(stringResource(R.string.notes_delete_now), color = MaterialTheme.colorScheme.error)
          }
        } else {
          // Its words, as they are on screen, for any other app.
          BarButton(R.drawable.ic_share, stringResource(R.string.action_share), {
            val send = android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain")
              .putExtra(android.content.Intent.EXTRA_TITLE, d.title).putExtra(android.content.Intent.EXTRA_TEXT, value.text.replace("\uFFFC", "").trim())
            context.startActivity(android.content.Intent.createChooser(send, null))
          }, tint = MaterialTheme.colorScheme.onSurfaceVariant)
          // Deleted with Undo, offered on the folder the note goes back to.
          BarButton(R.drawable.ic_trash, stringResource(R.string.action_delete), {
            save { deleteNote(context, engine, undo, g, d.folderGuid, onChanged = onSaved, onProblem = onProblem); onBack() }
          }, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
      }
      // Done, while the keyboard is up, as on iOS: the keyboard goes and the note is saved.
      if (writable && typing) BarText(stringResource(R.string.action_done), { focusManager.clearFocus(); save() })
      // Lock Now, as Notes has it on an open locked note: every note this session opened is locked again.
      if (d.locked && unlocked != null) BarButton(R.drawable.ic_lock, stringResource(R.string.notes_lock_now), { engine.notesLockNow(); unlocked = null }, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    problem?.let { ProblemLine(it) }
    // When it last changed, small and centred above the note, as the desktop shows it.
    d.modifiedAt?.let { at ->
      Text(
        Instant.ofEpochSecond(at).atZone(ZoneId.systemDefault()).format(Clock.dateAndTime(LocalContext.current, "yMMMMd")),
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.fillMaxWidth().padding(bottom = 4.dp), textAlign = TextAlign.Center,
      )
    }
    when {
      d.locked -> {
        val u = unlocked
        if (u != null) RichNote(u, engine, Modifier.fillMaxSize(), sealed = true) { _, _ -> }
        else LockedNote(engine, d.guid) { unlocked = it }
      }
      writable -> Column(Modifier.fillMaxSize().imePadding()) {
        val tail = RichSpans.tail(value.text, runs, pending)
        NoteEditor(
          value = value, runs = runs, tail = tail, engine = engine, focus = focus,
          onValueChange = { v ->
            val was = value
            // Something pasted: what it was copied with is kept, over the plain text the field put in.
            val at = was.selection.min
            val put = v.text.length - (was.text.length - was.selection.length)
            val rich = if (put > 1 && v.selection.end == at + put && v.text.startsWith(was.text.substring(0, at)) && v.text.endsWith(was.text.substring(was.selection.max))) {
              Paste.pasted(context, v.text.substring(at, at + put))
            } else null
            if (rich != null) {
              pending = Typing()
              val text = was.text.replaceRange(at, was.selection.max, rich.text)
              runs = RichSpans.carry(was.text, runs, text)
              value = TextFieldValue(text, TextRange(at + rich.text.length))
              formatNow(text, Paste.placed(rich, text, at))
            } else if (v.text != was.text) {
              runs = RichSpans.carry(was.text, runs, v.text)
              value = v
              // What was kept for the next typed text is set on it, and saved with it.
              val kept = pending
              if (!kept.isEmpty) {
                pending = Typing()
                val (at, _, inserted) = RichSpans.change(was.text, v.text)
                if (inserted > 0) formatNow(v.text, listOf(NSet(at.toUInt(), (at + inserted).toUInt(), kept.formats)))
              }
            } else {
              if (v.selection != was.selection) pending = Typing()
              value = v
            }
          },
          onFocus = { typing = it; if (!it) { formatting = false; pending = Typing() } },
          onCheck = { at, checked ->
            val g = guid ?: return@NoteEditor
            // Ticked at once on screen; written once what is typed is saved, so the tick lands on the text the library has.
            runs = RichSpans.tick(value.text, runs, at, checked)
            save {
              scope.launch {
                runCatching { withContext(Dispatchers.IO) { engine.noteCheck(g, at.toUInt(), checked) } }.onFailure { onProblem(reason(it)) }
                syncNotes(context); load()
              }
            }
          },
          modifier = Modifier.weight(1f).fillMaxWidth(),
        )
        if (typing) {
          val at = remember(value.text, value.selection, runs, pending) {
            RichSpans.formatAt(value.text, runs, value.selection.min, value.selection.max, pending)
          }
          FormatBar(
            at = at, open = formatting, onOpen = { formatting = it },
            onStyle = { format(NFormat.Style(it?.toUInt())) },
            onList = ::toggleList,
            onChecklist = { toggleList(Para.CHECK) },
            onMark = { format(NFormat.Mark(it, !at.has(it))) },
            onIndent = { format(NFormat.Indent(it)) },
            // Over the floating bar when no keyboard is up (a keyboard plugged in); on the keyboard otherwise.
            modifier = Modifier.padding(bottom = if (WindowInsets.isImeVisible) 0.dp else LocalBottomBar.current),
          )
        }
      }
      else -> RichNote(d, engine, Modifier.fillMaxSize()) { at, checked ->
        val g = guid ?: return@RichNote
        scope.launch {
          runCatching { withContext(Dispatchers.IO) { engine.noteCheck(g, at, checked) } }.onFailure { onProblem(reason(it)) }
          syncNotes(context); load()
        }
      }
    }
  }
  if (purging) PurgeDialog(d.title, onDismiss = { purging = false }) {
    purging = false
    val g = guid
    if (g != null) scope.launch {
      withContext(Dispatchers.IO) { runCatching { engine.noteDelete(g, d.folderGuid) } }.onSuccess { syncNotes(context); onBack() }.onFailure { onProblem(reason(it)) }
    }
  }
  if (moving) {
    val g = guid
    MoveDialog(folders, d.folderGuid, onDismiss = { moving = false }) { to ->
      moving = false
      if (g != null && to != d.folderGuid) scope.launch {
        runCatching { withContext(Dispatchers.IO) { engine.noteMove(g, to) } }.onFailure { onProblem(reason(it)) }
        syncNotes(context); load()
      }
    }
  }
}

/** Deleting from Recently Deleted can't be undone, so it is asked first, in the list and in the note, as in Notes. */
@Composable
private fun PurgeDialog(title: String, onDismiss: () -> Unit, onDelete: () -> Unit) = AlertDialog(
  onDismissRequest = onDismiss,
  title = { Text(stringResource(R.string.notes_delete_named, title.ifBlank { stringResource(R.string.notes_new_note) })) },
  text = { Text(stringResource(R.string.notes_delete_now_body)) },
  confirmButton = { TextButton(onClick = onDelete) { Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error) } },
  dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
)

/** Move to Folder, as Notes offers it: Notes' own folder first, then the person's, the current one ticked. */
@Composable
private fun MoveDialog(folders: List<NFolder>, current: String?, onDismiss: () -> Unit, onPick: (String?) -> Unit) {
  AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(stringResource(R.string.notes_move_to_folder)) },
    text = {
      Column {
        // Notes' own folder (no folder) first, then the person's; Recently Deleted is not a place to move to.
        val choices = listOf<Pair<String?, String>>(null to stringResource(R.string.app_notes)) + folders.filter { !it.trash }.map { it.guid to it.title }
        for ((to, title) in choices) {
          Row(
            Modifier.fillMaxWidth().clickable { onPick(to) }.padding(vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Icon(painterResource(R.drawable.ic_folder), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(14.dp))
            Text(title, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            if (to == current) Icon(painterResource(R.drawable.ic_check), contentDescription = stringResource(R.string.notes_here_now), tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp))
          }
        }
      }
    },
    confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.action_cancel)) } },
  )
}

/** The engine's account as the writes a note's swipe and menu acts make. */
private fun noteWrites(engine: AccountInterface) = object : NoteWrites {
  override fun delete(guid: String, shownIn: String?) = engine.noteDelete(guid, shownIn)
  override fun undelete(guid: String, folder: String?) = engine.noteUndelete(guid, folder)
}

/**
 * A note deleted (to Recently Deleted), shown at once, with Undo over the bar for a moment;
 * the sync that sends it is asked for once that moment is over. On the app's scope, so a delete
 * from the editor still lands and offers Undo after the editor has closed. [onChanged]: the
 * lists read again (after the delete and after an Undo).
 */
private fun deleteNote(context: android.content.Context, engine: AccountInterface, undo: UndoCenter?, guid: String, folder: String?, onChanged: () -> Unit, onProblem: (String?) -> Unit) {
  fun reason(t: Throwable) = (t as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: context.getString(R.string.notes_not_deleted)
  io.github.yashwanthkamireddi.skykeep.sync.Work.scope.launch {
    val result = runCatching { NoteActions.delete(noteWrites(engine), guid, folder) }
    withContext(Dispatchers.Main) {
      onChanged()
      result.exceptionOrNull()?.let { onProblem(reason(it)); return@withContext }
      val back = result.getOrNull()
      if (back == null || undo == null) { syncNotes(context); return@withContext }
      undo.offer(
        context.getString(R.string.notes_deleted), context.getString(R.string.action_undo),
        undo = {
          runCatching { back() }.onFailure { withContext(Dispatchers.Main) { onProblem(reason(it)) } }
          withContext(Dispatchers.Main) { onChanged() }
        },
        settled = { syncNotes(context) },
      )
    }
  }
}

/** One line of a note, laid out once: where it starts, its text, its paragraph and the spans on it. */
private class NoteLine(val start: Int, val text: String, val para: NSpan?, val spans: List<NSpan>, val number: Int)

/**
 * A note's lines with the spans on each, found in one pass (each span placed on the lines it
 * covers by binary search), so a note of thousands of lines and spans lays out in milliseconds.
 */
private fun lay(d: NDoc): List<NoteLine> {
  val texts = d.text.split('\n')
  val starts = IntArray(texts.size)
  var at = 0
  texts.forEachIndexed { i, s -> starts[i] = at; at += s.length + 1 }
  val on = Array(texts.size) { mutableListOf<NSpan>() }
  for (s in d.spans) {
    val from = s.start.toInt(); val to = (s.start + s.length).toInt()
    if (to <= from) continue
    var i = starts.binarySearch(from).let { if (it >= 0) it else -it - 2 }.coerceAtLeast(0)
    while (i < texts.size && starts[i] < to) { on[i].add(s); i++ }
  }
  var numbered = 0
  return texts.indices.map { i ->
    val para = on[i].firstOrNull { starts[i] >= it.start.toInt() && starts[i] < (it.start + it.length).toInt() }
    numbered = if (para?.style?.toInt() == 102) numbered + 1 else 0
    NoteLine(starts[i], texts[i], para, on[i], numbered)
  }
}

/**
 * A note drawn with its formatting, each line by its paragraph style, checklist items tickable;
 * lines composed only as they scroll into view.
 */
@Composable
private fun RichNote(d: NDoc, engine: AccountInterface, modifier: Modifier, sealed: Boolean = false, onCheck: (UInt, Boolean) -> Unit) {
  val lines = remember(d) { lay(d) }
  LazyColumn(modifier, contentPadding = PaddingValues(start = 22.dp, end = 22.dp, top = 8.dp, bottom = LocalBottomBar.current + 24.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
    items(lines.size) { i -> NoteLineView(lines[i], engine, sealed, onCheck) }
  }
}

@Composable
private fun NoteLineView(l: NoteLine, engine: AccountInterface, sealed: Boolean, onCheck: (UInt, Boolean) -> Unit) {
  val para = l.para
  // The attachments on this line, in order: each U+FFFC is one, named by the span over it.
  val attachments = remember(l) {
    l.text.indices.filter { l.text[it] == '\uFFFC' }.mapNotNull { i ->
      val at = l.start + i
      l.spans.firstOrNull { it.attachment != null && at >= it.start.toInt() && at < (it.start + it.length).toInt() }?.attachment
    }
  }
  val style = when (para?.style?.toInt()) {
    0 -> MaterialTheme.typography.headlineMedium.copy(fontWeight = FontWeight.Bold)
    1 -> MaterialTheme.typography.titleLarge.copy(fontWeight = FontWeight.Bold)
    2 -> MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.SemiBold)
    4 -> MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace)
    else -> MaterialTheme.typography.bodyLarge
  }
  val link = MaterialTheme.colorScheme.primary
  val styled = buildAnnotatedString {
    // Each attachment's character kept as one that draws nothing, so every style after it stays
    // on its own words; the attachment itself is drawn below the line's words.
    // A locked note's attachments are sealed with it: never fetched or cached here, each shown as 📎.
    append(if (sealed) l.text.replace("\uFFFC", "📎") else l.text.replace('\uFFFC', '\u200B'))
    // Character formatting, stretch by stretch, clipped to this line.
    for (s in l.spans) {
      val from = maxOf(s.start.toInt(), l.start) - l.start
      val to = minOf((s.start + s.length).toInt(), l.start + l.text.length) - l.start
      if (to <= from) continue
      addStyle(
        SpanStyle(
          fontWeight = if (s.bold) FontWeight.Bold else null,
          fontStyle = if (s.italic) FontStyle.Italic else null,
          textDecoration = when {
            s.underline && s.strike -> TextDecoration.combine(listOf(TextDecoration.Underline, TextDecoration.LineThrough))
            s.underline || s.link != null -> TextDecoration.Underline
            s.strike -> TextDecoration.LineThrough
            else -> null
          },
          color = emphasisColour(s.emphasis) ?: if (s.link != null) link else Color.Unspecified,
        ),
        from, to,
      )
    }
  }
  val indent = (para?.indent?.toInt() ?: 0) * 20
  // A line in Arabic or Hebrew starts at the right, its mark first, whatever the phone's language.
  val way = if (android.text.TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(l.text, 0, l.text.length)) LayoutDirection.Rtl else LayoutDirection.Ltr
  CompositionLocalProvider(LocalLayoutDirection provides way) { Row(Modifier.fillMaxWidth().padding(start = indent.dp), verticalAlignment = Alignment.Top) {
    when (para?.style?.toInt()) {
      103 -> {
        // Notes' checklist circle: hollow, or filled yellow with a check.
        val ticked = para.checked == true
        val accent = MaterialTheme.colorScheme.primaryContainer
        Box(
          Modifier.padding(top = 3.dp, end = 10.dp).size(20.dp)
            .border(1.75.dp, if (ticked) accent else MaterialTheme.colorScheme.outline, androidx.compose.foundation.shape.CircleShape)
            .background(if (ticked) accent else Color.Transparent, androidx.compose.foundation.shape.CircleShape)
            .toggleable(ticked, enabled = !sealed, role = Role.Checkbox) { onCheck(l.start.toUInt(), it) },
          contentAlignment = Alignment.Center,
        ) { if (ticked) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer, modifier = Modifier.size(13.dp)) }
      }
      100 -> Text("•  ", style = style)
      101 -> Text("–  ", style = style)
      102 -> Text("${l.number}.  ", style = style)
    }
    if (para?.quote == true) Box(Modifier.padding(end = 10.dp).size(3.dp, 22.dp).background(MaterialTheme.colorScheme.outline))
    // A line that is only its attachments shows them alone, without an empty line of text.
    if (sealed || attachments.isEmpty() || l.text.any { it != '\uFFFC' && !it.isWhitespace() }) {
      Text(styled, style = style.copy(lineHeight = (style.fontSize.value * 1.35f).sp))
    }
  } }
  if (!sealed) for (id in attachments) NoteAttachmentView(id, engine)
}

/**
 * A locked note, as Notes shows one: a lock, "This note is locked", the password field and
 * Unlock. A password that opened a note earlier this session opens it at once, unasked. After a
 * wrong password, the hint left with it, as Notes shows it. What is typed lives in this field
 * only until it is sent; the engine keeps the password in memory for the session only.
 */
@Composable
private fun LockedNote(engine: AccountInterface, guid: String, onOpen: (NDoc) -> Unit) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  var password by remember(guid) { mutableStateOf("") }
  var shown by remember(guid) { mutableStateOf(false) }
  // Trying the session's password first: the field shows only once that has answered.
  var busy by remember(guid) { mutableStateOf(true) }
  var problem by remember(guid) { mutableStateOf<String?>(null) }
  var hint by remember(guid) { mutableStateOf<String?>(null) }
  val focus = remember { FocusRequester() }

  fun open(typed: String?) = scope.launch {
    busy = true
    problem = null
    runCatching { withContext(Dispatchers.IO) { engine.noteUnlock(guid, typed) } }
      .onSuccess { r ->
        when (r) {
          is NUnlock.Opened -> onOpen(r.doc)
          is NUnlock.Password -> {
            if (typed != null) { problem = context.getString(R.string.notes_wrong_password); hint = r.hint }
            busy = false
          }
        }
      }
      .onFailure { problem = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: it.message; busy = false }
  }
  LaunchedEffect(guid) { open(null) }
  LaunchedEffect(busy) { if (!busy) runCatching { focus.requestFocus() } }
  fun submit() {
    if (password.isEmpty() || busy) return
    val typed = password
    // Out of the field the moment it is sent.
    password = ""
    open(typed)
  }

  Column(
    Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding().padding(horizontal = 32.dp).padding(top = 48.dp),
    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp),
  ) {
    Icon(painterResource(R.drawable.ic_lock), contentDescription = null, tint = NotesYellow, modifier = Modifier.size(40.dp))
    Text(stringResource(R.string.notes_locked_title), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold, textAlign = TextAlign.Center)
    Text(stringResource(R.string.notes_locked_lede), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    OutlinedTextField(
      value = password,
      onValueChange = { password = it; problem = null },
      label = { Text(stringResource(R.string.notes_password)) },
      singleLine = true,
      enabled = !busy,
      isError = problem != null,
      visualTransformation = if (shown) androidx.compose.ui.text.input.VisualTransformation.None else androidx.compose.ui.text.input.PasswordVisualTransformation(),
      trailingIcon = {
        TextButton(onClick = { shown = !shown }) { Text(stringResource(if (shown) R.string.signin_hide else R.string.signin_show)) }
      },
      keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(
        keyboardType = androidx.compose.ui.text.input.KeyboardType.Password,
        imeAction = androidx.compose.ui.text.input.ImeAction.Go,
        autoCorrectEnabled = false,
      ),
      keyboardActions = androidx.compose.foundation.text.KeyboardActions(onGo = { submit() }),
      modifier = Modifier.fillMaxWidth().focusRequester(focus),
    )
    problem?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center) }
    hint?.let { Text(stringResource(R.string.notes_hint, it), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center) }
    PrimaryButton(stringResource(if (busy) R.string.notes_unlocking else R.string.notes_unlock), { submit() }, enabled = password.isNotEmpty(), busy = busy)
  }
}

/**
 * One attachment in a note, as Notes shows it: a picture or drawing drawn in the note, a tag
 * or mention as its words, anything else (a PDF, a scan, a file) a card that opens in the app
 * the phone uses for it. Its kind is read once and kept by the engine; the picture is fetched
 * once into the cache.
 */
@Composable
internal fun NoteAttachmentView(id: String, engine: AccountInterface) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  var info by remember(id) { mutableStateOf<NAttachment?>(null) }
  var picture by remember(id) { mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null) }
  var problem by remember(id) { mutableStateOf<String?>(null) }
  val key = id.filter { it.isLetterOrDigit() }
  LaunchedEffect(id) {
    runCatching { withContext(Dispatchers.IO) { engine.noteAttachment(id) } }
      .onSuccess { a ->
        info = a
        if (a.kind == "image" || a.kind == "drawing" || a.hasPreview) {
          picture = runCatching {
            withContext(Dispatchers.IO) {
              val file = java.io.File(context.cacheDir, "note-pictures/$key")
              // Apple's picture of it; a photo just added has none yet (Apple makes it later),
              // and a photo's own file is its picture.
              val got = runCatching { engine.noteAttachmentFile(id, NPart.PICTURE, file.path) }
              if (got.isFailure && a.kind == "image") engine.noteAttachmentFile(id, NPart.FILE, file.path)
              else got.getOrThrow()
              decodeScaled(file, 1600)
            }
          }.getOrNull()
        }
      }
      .onFailure { problem = context.getString(R.string.notes_attachment_unreadable) }
  }
  fun open(a: NAttachment) = scope.launch {
    // A web page saved into the note opens in the browser: there is no file to fetch. The
    // engine hands over only http and https addresses.
    if (a.kind == "link") {
      val url = a.url ?: return@launch
      val view = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url))
        .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
      try {
        context.startActivity(view)
      } catch (_: android.content.ActivityNotFoundException) {
        problem = context.getString(R.string.notes_no_browser)
      }
      return@launch
    }
    runCatching {
      withContext(Dispatchers.IO) {
        // In the cache's share/ folder: the one place the app hands files to other apps from.
        val file = java.io.File(context.cacheDir, "share/note-files/$key/${a.name}")
        engine.noteAttachmentFile(id, NPart.FILE, file.path)
        file
      }
    }.onSuccess { file ->
      val uri = androidx.core.content.FileProvider.getUriForFile(context, "${context.packageName}.share", file)
      val type = android.webkit.MimeTypeMap.getSingleton()
        .getMimeTypeFromExtension(a.name.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"
      // An app someone attached is offered to save or share, never opened (DriveFiles.isProgram).
      val program = io.github.yashwanthkamireddi.skykeep.sync.DriveFiles.isProgram(a.name)
      val view = (if (program) android.content.Intent(android.content.Intent.ACTION_SEND).setType(type).putExtra(android.content.Intent.EXTRA_STREAM, uri)
      else android.content.Intent(android.content.Intent.ACTION_VIEW).setDataAndType(uri, type))
        .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
      try {
        context.startActivity(android.content.Intent.createChooser(view, a.name).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK))
      } catch (_: android.content.ActivityNotFoundException) {
        val ext = a.name.substringAfterLast('.', "")
        problem = if (ext.isEmpty()) context.getString(R.string.notes_no_app_kind) else context.getString(R.string.notes_no_app_ext, ext)
      }
    }.onFailure { problem = context.getString(R.string.notes_attachment_not_downloaded) }
  }
  val a = info
  val shape = MaterialTheme.shapes.medium
  Column(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
    when {
      a == null && problem == null -> Box(Modifier.fillMaxWidth().size(height = 56.dp, width = 0.dp).background(MaterialTheme.colorScheme.surfaceVariant, shape))
      a == null -> {}
      a.kind == "inline" -> Text(a.title ?: "", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.primary)
      (a.kind == "image" || a.kind == "drawing") && picture != null -> {
        val p = picture!!
        androidx.compose.foundation.Image(
          p, contentDescription = a.name,
          modifier = Modifier.fillMaxWidth().aspectRatio(p.width.toFloat() / p.height.coerceAtLeast(1))
            .clip(shape).clickable { open(a) },
          contentScale = androidx.compose.ui.layout.ContentScale.Fit,
        )
      }
      else -> Row(
        Modifier.fillMaxWidth().clip(shape).background(MaterialTheme.colorScheme.surfaceVariant)
          .clickable(enabled = a.kind != "table" && (a.kind != "link" || a.url != null)) { open(a) }.padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
      ) {
        val p = picture
        if (p != null) androidx.compose.foundation.Image(
          p, contentDescription = null,
          modifier = Modifier.size(44.dp).clip(MaterialTheme.shapes.small),
          contentScale = androidx.compose.ui.layout.ContentScale.Crop,
        ) else Icon(
          painterResource(attachmentIcon(a)), contentDescription = null,
          tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(28.dp),
        )
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
          // A link shows its page's title, and its site beneath, as Notes' link cards do.
          val host = a.url?.let { android.net.Uri.parse(it).host?.removePrefix("www.") }
          val title = when (a.kind) {
            "table" -> stringResource(R.string.notes_table)
            "link" -> a.title ?: host ?: a.name
            else -> a.name
          }
          Text(title, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
          val under = when {
            a.kind == "table" -> stringResource(R.string.notes_table_opens_elsewhere)
            a.kind == "link" -> host?.takeIf { it != title }
            else -> a.size?.let { android.text.format.Formatter.formatShortFileSize(context, it) }
          }
          if (under != null) Text(under, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
      }
    }
    problem?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 4.dp)) }
  }
}

/** The icon a file's card shows for what kind of file it is. */
private fun attachmentIcon(a: NAttachment): Int = when {
  a.kind == "link" -> R.drawable.ic_link
  a.kind == "audio" -> R.drawable.ic_file_audio
  a.kind == "video" -> R.drawable.ic_file_video
  a.kind == "image" || a.kind == "drawing" -> R.drawable.ic_file_image
  a.uti.contains("pdf") || a.kind == "document" -> R.drawable.ic_file_text
  a.uti.contains("spreadsheet") || a.uti.contains("numbers") -> R.drawable.ic_file_sheet
  a.uti.contains("presentation") || a.uti.contains("keynote") -> R.drawable.ic_file_slides
  else -> R.drawable.ic_file
}

/** A picture read at no more than `most` pixels a side, so a 48-megapixel photo never fills memory. */
private fun decodeScaled(file: java.io.File, most: Int): androidx.compose.ui.graphics.ImageBitmap? {
  val bounds = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
  android.graphics.BitmapFactory.decodeFile(file.path, bounds)
  var sample = 1
  while (bounds.outWidth / (sample * 2) >= most || bounds.outHeight / (sample * 2) >= most) sample *= 2
  val opts = android.graphics.BitmapFactory.Options().apply { inSampleSize = sample }
  return android.graphics.BitmapFactory.decodeFile(file.path, opts)?.asImageBitmap()
}
