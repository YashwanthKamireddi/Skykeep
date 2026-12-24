package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import android.content.ContentResolver
import android.os.Bundle
import androidx.activity.compose.BackHandler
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
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.graphics.SolidColor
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
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.sync.withLock
import uniffi.quince_mobile.Account
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.NDoc
import uniffi.quince_mobile.NAttachment
import uniffi.quince_mobile.NFolder
import uniffi.quince_mobile.NItem
import uniffi.quince_mobile.NPart
import uniffi.quince_mobile.NSpan
import uniffi.quince_mobile.NUnlock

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

/** Where Notes is: the folders, one folder's notes (or all), or one note open. */
/** Where Notes is, kept through a rotation: kind, folder, folder title, note. */
private val NPlaceSaver = listSaver<NPlace, String>(
  save = { p ->
    when (p) {
      NPlace.Folders -> listOf("folders")
      is NPlace.Folder -> listOf("folder", p.guid ?: "", p.title)
      is NPlace.Open -> listOf("open", p.from.guid ?: "", p.from.title, p.guid ?: "")
    }
  },
  restore = { s ->
    when (s[0]) {
      "folder" -> NPlace.Folder(s[1].ifEmpty { null }, s[2])
      "open" -> NPlace.Open(s[3].ifEmpty { null }, NPlace.Folder(s[1].ifEmpty { null }, s[2]))
      else -> NPlace.Folders
    }
  },
)

private sealed interface NPlace {
  data object Folders : NPlace
  data class Folder(val guid: String?, val title: String) : NPlace
  /** A note open; `guid` null for a new one, made only once something is typed in it. */
  data class Open(val guid: String?, val from: Folder) : NPlace
}

/**
 * Notes, read from the phone's library: the folders with their counts, a folder's notes (pinned
 * first, then the latest), search, and a note open to read and edit. Every change shows at once
 * and is sent behind; a note's formatting is kept by the engine whatever is typed.
 */
@Composable
fun NotesPage(engine: AccountInterface, ask: NotesLaunch? = null, onAsked: () -> Unit = {}) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  var place by rememberSaveable(stateSaver = NPlaceSaver) { mutableStateOf<NPlace>(NPlace.Folders) }
  // Kept while another tab is shown (Kept.kt): back on Notes, the list is there in the first
  // frame and the folder opens at the row it was left at.
  var folders by rememberKept("notes.folders") { emptyList<NFolder>() }
  var notes by rememberKept("notes.notes") { emptyList<NItem>() }
  var query by rememberSaveable { mutableStateOf("") }
  // A change refused (kept until a change goes through, so the read after it can't hide it) and
  // the library unreadable (cleared by the next read that works): shown apart, the refusal first.
  var problem by remember { mutableStateOf<String?>(null) }
  var unreadable by remember { mutableStateOf<String?>(null) }
  var generation by remember { mutableIntStateOf(0) }
  var newFolder by remember { mutableStateOf(false) }
  var renaming by remember { mutableStateOf<NFolder?>(null) }
  var dropping by remember { mutableStateOf<NFolder?>(null) }

  fun reason(t: Throwable) = (t as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: context.getString(R.string.notes_unreadable)

  // The read in flight: a new one cancels it, so a search typed fast never shows an older
  // query's answer arriving after a newer one's.
  val reading = remember { arrayOfNulls<kotlinx.coroutines.Job>(1) }
  fun reload(): kotlinx.coroutines.Job {
    reading[0]?.cancel()
    return scope.launch {
      val p = place
      try {
        val (f, n) = withContext(Dispatchers.IO) {
          val f = engine.noteFolders()
          val n = when {
            query.isNotBlank() -> engine.searchNotes(query)
            p is NPlace.Folder -> engine.notes(p.guid)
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

  /** A folder made, renamed or deleted at Apple, then everything read again; `failed` says which, if it didn't reach iCloud. */
  fun folderChange(failed: String, write: () -> Unit) = scope.launch {
    problem = null
    runCatching { withContext(Dispatchers.IO) { write() } }.onFailure {
      if (it is kotlinx.coroutines.CancellationException) throw it
      problem = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: failed
    }
    generation++
  }

  // No sync on opening Notes: it reads the phone's library, which syncIfStale (on coming to the
  // screen), a pull on the folders, the interval and every change made here keep current.
  DisposableEffect(Unit) {
    val stop = Outcome.watch(context) { generation++ }
    onDispose { stop() }
  }
  LaunchedEffect(place, query, generation) { reload() }
  // A launcher shortcut: a new note open and typing (in Notes' own folder, as on iPhone), or the
  // search field ready with the keyboard up. A note being typed saves itself as it goes.
  val searchFocus = remember { FocusRequester() }
  var searching by remember { mutableStateOf(false) }
  LaunchedEffect(ask?.id) {
    when (ask?.ask ?: return@LaunchedEffect) {
      NotesAsk.NewNote -> place = NPlace.Open(null, NPlace.Folder(null, ""))
      NotesAsk.Search -> { query = ""; place = NPlace.Folders; searching = true }
    }
    onAsked()
  }
  // Back from a folder returns to the folders (the open note handles its own back: it saves).
  BackHandler(enabled = place is NPlace.Folder) { place = NPlace.Folders; query = "" }

  val res = context.resources
  val timeFormat = Clock.time(context)
  Pushed(place, depth = { when (it) { NPlace.Folders -> 0; is NPlace.Folder -> 1; is NPlace.Open -> 2 } }) { p ->
    when (p) {
      is NPlace.Open -> NoteScreen(engine, p.guid, p.from.guid, folders, problem ?: unreadable, onBack = { place = p.from; generation++ }, onProblem = { problem = it })
      else -> {
        val folder = p as? NPlace.Folder
        val trash = folder != null && folders.firstOrNull { it.guid == folder.guid }?.trash == true
        // All iCloud and Recently Deleted by their names in the phone's language, the person's folders by theirs.
        val title = when {
          folder == null -> stringResource(R.string.app_notes)
          folder.guid == null -> stringResource(R.string.notes_all_icloud)
          trash -> stringResource(R.string.recently_deleted)
          else -> folder.title
        }
        // A folder of the person's own (not All iCloud, Notes' own, or Recently Deleted): Rename, Delete.
        val own = folders.firstOrNull { it.guid == folder?.guid && !it.trash }
        // The folders pull down to fetch Notes from iCloud now.
        PullToSync(if (folder == null) NOTES_AUTHORITY else null) {
          TitledList(
            title = title,
            status = if (folder != null && query.isBlank()) pluralStringResource(R.plurals.notes_count, notes.size, notes.size) else null,
            onBack = folder?.let { { place = NPlace.Folders; query = "" } },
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
              if (folder != null && !trash) {
                // Nothing is made yet: a new note is made in iCloud when something is typed in it,
                // so one opened and left empty leaves nothing behind, as in Notes.
                BarButton(R.drawable.ic_edit, stringResource(R.string.notes_new_note), { place = NPlace.Open(null, folder) }, tint = MaterialTheme.colorScheme.primary)
              }
            },
          ) {
            item(key = "search") {
              SearchField(query, { query = it }, Modifier.padding(horizontal = Space.page).padding(bottom = Space.x2), cursor = MaterialTheme.colorScheme.primary, focus = searchFocus)
              if (searching && folder == null) LaunchedEffect(Unit) { runCatching { searchFocus.requestFocus() }; searching = false }
            }
            (problem ?: unreadable)?.let { item(key = "problem") { ProblemLine(it) } }
            if (folder == null && query.isBlank()) {
              folderRows(folders) { place = it }
            } else {
              noteRows(notes, grouped = query.isBlank(), res, timeFormat) { n -> place = NPlace.Open(n.guid, folder ?: NPlace.Folder(null, "")) }
            }
          }
        }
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
        place = NPlace.Folder(f.guid, name)
        folderChange(context.getString(R.string.notes_folder_rename_failed, f.title)) { engine.noteFolderRename(f.guid, name) }
      }
    }
  }
  dropping?.let { f ->
    AlertDialog(
      onDismissRequest = { dropping = null },
      title = { Text(stringResource(R.string.notes_delete_named, f.title)) },
      text = { Text(stringResource(R.string.notes_delete_folder_body)) },
      confirmButton = {
        TextButton(onClick = {
          dropping = null; place = NPlace.Folders
          folderChange(context.getString(R.string.notes_folder_delete_failed, f.title)) { engine.noteFolderDelete(f.guid) }
        }) { Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error) }
      },
      dismissButton = { TextButton(onClick = { dropping = null }) { Text(stringResource(R.string.action_cancel)) } },
    )
  }
}

/** The folders, as Notes lists them: All iCloud, each folder, Recently Deleted, in one inset group. */
private fun androidx.compose.foundation.lazy.LazyListScope.folderRows(folders: List<NFolder>, open: (NPlace.Folder) -> Unit) {
  item(key = "folders") {
    val all = folders.filter { !it.trash }.sumOf { it.count.toInt() }
    data class Row(val title: String, val count: Int, val icon: Int, val place: NPlace.Folder)
    val rows = buildList {
      add(Row(stringResource(R.string.notes_all_icloud), all, R.drawable.ic_folder, NPlace.Folder(null, "")))
      // Apple's own "Notes" folder is the one with no folder: notes not filed anywhere.
      folders.filter { !it.trash }.forEach { add(Row(it.title, it.count.toInt(), R.drawable.ic_folder, NPlace.Folder(it.guid, it.title))) }
      folders.firstOrNull { it.trash }?.let { add(Row(stringResource(R.string.recently_deleted), it.count.toInt(), R.drawable.ic_trash, NPlace.Folder(it.guid, ""))) }
    }
    ContentGroup(rows, inset = 54.dp, modifier = Modifier.padding(horizontal = Space.page).padding(top = Space.x2)) { r ->
      ListRow(
        r.title, value = "${r.count}", chevron = true, onClick = { open(r.place) },
        leading = { Icon(painterResource(r.icon), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Marks.icon)) },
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

/**
 * Notes as Notes lists them: grouped by when they changed (Pinned first), each section one inset
 * group under its bold heading, each note its title in bold over its time and first line.
 * Search results are one group.
 */
private fun androidx.compose.foundation.lazy.LazyListScope.noteRows(
  notes: List<NItem>, grouped: Boolean, res: android.content.res.Resources, timeFormat: DateTimeFormatter, open: (NItem) -> Unit,
) {
  val today = LocalDate.now()
  val sections = if (grouped) notes.groupBy { bucket(res, it, today) }.toList() else listOf("" to notes)
  if (notes.isEmpty()) item(key = "empty") { EmptyState(R.drawable.ic_notes, stringResource(R.string.notes_none)) }
  for ((name, list) in sections) {
    if (name.isNotEmpty()) item(key = "h-$name") { SectionHeader(name) }
    contentItems(list, key = { "n-${it.guid}" }, inset = Space.x4, modifier = Modifier.padding(horizontal = Space.page)) { n ->
      Column(Modifier.fillMaxWidth().clickable { open(n) }.padding(horizontal = Space.x4, vertical = Space.x3)) {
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

  suspend fun persist(engine: NoteWriter, draft: String, guid: String?, folder: String?, text: String): String? =
    lock.withLock {
      withContext(Dispatchers.IO) {
        val g = guid ?: made[draft]
        when {
          g != null -> { engine.noteSave(g, text); g }
          text.isBlank() -> null
          else -> engine.noteCreate(folder, text).also { made[draft] = it }
        }
      }
    }
}

/** The two engine calls a note's text needs; the engine's account is one, a test another. */
internal interface NoteWriter {
  fun noteSave(guid: String, text: String)
  fun noteCreate(folder: String?, text: String): String
}

/** The colours of Notes' coloured text: 1 purple, 2 pink, 3 orange, 4 mint, 5 blue. */
private fun emphasisColour(e: UInt?): Color? = when (e?.toInt()) {
  1 -> Color(0xFFAF52DE); 2 -> Color(0xFFFF2D55); 3 -> Color(0xFFFF9500); 4 -> Color(0xFF00C7BE); 5 -> Color(0xFF007AFF)
  else -> null
}

/**
 * A note open. Read: drawn with its formatting, checklist items tickable. Edit (tap the text):
 * plain text, saved as typed; the engine carries every heading, list, link and attachment over
 * to the new text, so nothing the phone doesn't draw is lost. A locked note asks for the Notes
 * password and opens read only (see [LockedNote]).
 */
@Composable
private fun NoteScreen(engine: AccountInterface, opened: String?, folderGuid: String?, folders: List<NFolder>, problem: String?, onBack: () -> Unit, onProblem: (String?) -> Unit) {
  var moving by remember { mutableStateOf(false) }
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  // Kept through a rotation, a theme switch or the process being let go: what is typed is the
  // person's, and a draft keeps its id so its note is made once, however often it is saved.
  val draft = rememberSaveable { java.util.UUID.randomUUID().toString() }
  var guid by rememberSaveable { mutableStateOf(opened) }
  var doc by remember { mutableStateOf<NDoc?>(null) }
  var editing by rememberSaveable { mutableStateOf(opened == null) }
  var text by rememberSaveable { mutableStateOf("") }
  var saved by rememberSaveable { mutableStateOf("") }
  // A locked note opened: in this screen's memory only, never saved state (which Android may
  // write to disk), and let go of when the app leaves the screen or Lock Now is tapped.
  var unlocked by remember(guid) { mutableStateOf<NDoc?>(null) }

  fun reason(t: Throwable) = (t as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: context.getString(R.string.notes_not_saved)
  fun load() = scope.launch {
    val g = guid ?: return@launch
    runCatching { withContext(Dispatchers.IO) { engine.note(g) } }
      .onSuccess { doc = it; if (!editing) { text = it.text; saved = it.text } }
      .onFailure { onProblem(reason(it)) }
  }
  // Saved on the app's own scope, never the screen's: leaving the note (back, a tab, a rotation)
  // used to cancel the save still waiting, and up to 800 ms of typing was lost.
  fun save(then: () -> Unit = {}) {
    val typed = text
    if (typed == saved) { then(); return }
    val g = guid
    io.github.yashwanthkamireddi.skykeep.sync.Work.scope.launch {
      val writer = object : NoteWriter {
        override fun noteSave(guid: String, text: String) = engine.noteSave(guid, text)
        override fun noteCreate(folder: String?, text: String) = engine.noteCreate(folder, text)
      }
      val result = runCatching { NoteDrafts.persist(writer, draft, g, folderGuid, typed) }
      withContext(Dispatchers.Main) {
        result.onSuccess { made ->
          if (made != null && guid == null) guid = made
          if (text == typed) saved = typed
          // Saved: a "not saved" said about an earlier try is over.
          onProblem(null)
          syncNotes(context)
        }.onFailure { onProblem(reason(it)) }
        then()
      }
    }
  }

  LaunchedEffect(guid) { load() }
  // Typing is saved a moment after it stops, as Notes saves: never lost, never a save per key.
  LaunchedEffect(text, editing) {
    if (editing && text != saved) { delay(800); save() }
  }
  // And at once when the note goes away or the app goes to the background, where the process may
  // be let go before the moment passes.
  val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
  DisposableEffect(lifecycle) {
    val stop = androidx.lifecycle.LifecycleEventObserver { _, e ->
      if (e == androidx.lifecycle.Lifecycle.Event.ON_STOP) { save(); unlocked = null }
    }
    lifecycle.addObserver(stop)
    onDispose { lifecycle.removeObserver(stop); save() }
  }
  BackHandler { save { onBack() } }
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

  // A new note has no document yet: it is an empty one being typed.
  val d = doc ?: NDoc(guid ?: "", folderGuid, "", text, emptyList(), pinned = false, locked = false, editable = true, modifiedAt = null).takeIf { guid == null } ?: return
  Column(Modifier.fillMaxSize()) {
    // The desktop's note toolbar as phone actions: back; pin, delete (recover in Recently
    // Deleted); Done while typing. Each a mark in Notes' colour, named for TalkBack.
    val accent = MaterialTheme.colorScheme.primary
    PushedTopBar("", onBack = { save { onBack() } }) {
      val g = guid
      // In Recently Deleted a note is recovered or deleted for good, as in Notes; not pinned or edited.
      val trashed = d.folderGuid == TRASH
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
          TextButton(onClick = { scope.launch { withContext(Dispatchers.IO) { runCatching { engine.noteDelete(g) } }; syncNotes(context); onBack() } }) {
            Text(stringResource(R.string.notes_delete_now), color = MaterialTheme.colorScheme.error)
          }
        } else {
          BarButton(R.drawable.ic_trash, stringResource(R.string.action_delete), { scope.launch { withContext(Dispatchers.IO) { runCatching { engine.noteDelete(g) } }; syncNotes(context); onBack() } }, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
      }
      if (!d.locked && editing) BarText(stringResource(R.string.action_done), { save { editing = false; load() } })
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
      editing -> {
        // The keyboard comes up with the editor, as Notes opens a new or tapped note ready to type.
        val focus = remember { FocusRequester() }
        LaunchedEffect(Unit) { focus.requestFocus() }
        BasicTextField(
          text, { text = it },
          // An attachment shows as 📎, not the font's dotted "OBJ" box (discussion #199).
          visualTransformation = AttachmentMarks,
          textStyle = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface),
          cursorBrush = SolidColor(NotesYellow),
          modifier = Modifier.fillMaxSize().imePadding().padding(horizontal = 22.dp).padding(top = 8.dp, bottom = LocalBottomBar.current).focusRequester(focus),
        )
      }
      else -> RichNote(
        d,
        engine,
        Modifier.fillMaxSize().clickable(enabled = d.editable && d.folderGuid != TRASH) { text = d.text; saved = d.text; editing = true },
      ) { at, checked ->
        val g = guid ?: return@RichNote
        scope.launch {
          runCatching { withContext(Dispatchers.IO) { engine.noteCheck(g, at, checked) } }.onFailure { onProblem(reason(it)) }
          syncNotes(context); load()
        }
      }
    }
  }
  if (moving) {
    val g = guid
    AlertDialog(
      onDismissRequest = { moving = false },
      title = { Text(stringResource(R.string.notes_move_to_folder)) },
      text = {
        Column {
          // Notes' own folder (no folder) first, then the person's; Recently Deleted is not a place to move to.
          val choices = listOf<Pair<String?, String>>(null to stringResource(R.string.app_notes)) + folders.filter { !it.trash }.map { it.guid to it.title }
          for ((to, title) in choices) {
            Row(
              Modifier.fillMaxWidth().clickable {
                moving = false
                if (g != null && to != d.folderGuid) scope.launch {
                  runCatching { withContext(Dispatchers.IO) { engine.noteMove(g, to) } }.onFailure { onProblem(reason(it)) }
                  syncNotes(context); load()
                }
              }.padding(vertical = 12.dp),
              verticalAlignment = Alignment.CenterVertically,
            ) {
              Icon(painterResource(R.drawable.ic_folder), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
              Spacer(Modifier.width(14.dp))
              Text(title, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
              if (to == d.folderGuid) Icon(painterResource(R.drawable.ic_check), contentDescription = stringResource(R.string.notes_here_now), tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp))
            }
          }
        }
      },
      confirmButton = { TextButton(onClick = { moving = false }) { Text(stringResource(R.string.action_cancel)) } },
    )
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
  Row(Modifier.padding(start = indent.dp), verticalAlignment = Alignment.Top) {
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
  }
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
private fun NoteAttachmentView(id: String, engine: AccountInterface) {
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
      val view = android.content.Intent(android.content.Intent.ACTION_VIEW).setDataAndType(uri, type)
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

/**
 * The editor's view of a note's text: each attachment's character (U+FFFC, drawn by most fonts
 * as a dotted "OBJ" box) shown as 📎, two characters for one, with every cursor position mapped
 * across, so what is typed and saved is the note's own text, attachments in place.
 */
internal object AttachmentMarks : androidx.compose.ui.text.input.VisualTransformation {
  private const val MARK = "\uD83D\uDCCE"
  override fun filter(text: androidx.compose.ui.text.AnnotatedString): androidx.compose.ui.text.input.TransformedText {
    val raw = text.text
    if ('\uFFFC' !in raw) return androidx.compose.ui.text.input.TransformedText(text, androidx.compose.ui.text.input.OffsetMapping.Identity)
    val marks = raw.indices.filter { raw[it] == '\uFFFC' }
    val shown = raw.replace("\uFFFC", MARK)
    val mapping = object : androidx.compose.ui.text.input.OffsetMapping {
      override fun originalToTransformed(offset: Int) = offset + marks.count { it < offset }
      override fun transformedToOriginal(offset: Int): Int {
        var extra = 0
        for ((k, m) in marks.withIndex()) {
          // The k-th mark is shown from m + k, two places wide; a place inside it is before it.
          val shownAt = m + k
          when {
            offset >= shownAt + 2 -> extra++
            offset == shownAt + 1 -> return m
            else -> break
          }
        }
        return (offset - extra).coerceIn(0, raw.length)
      }
    }
    return androidx.compose.ui.text.input.TransformedText(androidx.compose.ui.text.AnnotatedString(shown), mapping)
  }
}
