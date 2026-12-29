package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.ui.graphics.toArgb
import androidx.compose.runtime.saveable.rememberSaveable
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import android.Manifest
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.AlertDialog
import androidx.compose.ui.graphics.luminance
import io.github.yashwanthkamireddi.skykeep.ui.theme.moving
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.ui.draw.scale
import androidx.compose.foundation.selection.toggleable
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.selected
import androidx.compose.material3.Surface
import android.content.ContentResolver
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.ReminderAlerts
import io.github.yashwanthkamireddi.skykeep.sync.Work
import io.github.yashwanthkamireddi.skykeep.ui.shell.AccountButton
import io.github.yashwanthkamireddi.skykeep.ui.shell.AppAttention
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.ambient
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.RCounts
import uniffi.quince_mobile.REdit
import uniffi.quince_mobile.RItem
import uniffi.quince_mobile.RList
import uniffi.quince_mobile.RView
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.material3.FilterChip
import io.github.yashwanthkamireddi.skykeep.ui.reminders.QuickDay
import io.github.yashwanthkamireddi.skykeep.ui.reminders.label
import io.github.yashwanthkamireddi.skykeep.ui.reminders.ReminderActions
import io.github.yashwanthkamireddi.skykeep.ui.reminders.ReminderWrites

/**
 * One of the overview's places: its title, its colour (Apple's), and how it is asked for. A smart
 * list (Today, Scheduled …) is named by `name`, a string of Skykeep's, so it reads in the phone's
 * language, even after the language changes; a person's list by its own `title`.
 */
private data class Place(val title: String, val colour: Color, val view: RView, val listGuid: String? = null, val icon: Int = R.drawable.ic_list, val name: Int = 0)

/** What a place is called on screen. */
@Composable
private fun Place.label(): String = if (name != 0) stringResource(name) else title

/** The smart lists by the key a back stack keeps (Key.RemindersList's kind), as the overview draws them. */
private fun smart(kind: String): Place = when (kind) {
  "scheduled" -> Place("", Color(Palette.Smart.SCHEDULED), RView.Scheduled, icon = R.drawable.ic_calendar, name = R.string.reminders_scheduled)
  "flagged" -> Place("", Color(Palette.Smart.FLAGGED), RView.Flagged, icon = R.drawable.ic_flag, name = R.string.reminders_flagged)
  "all" -> Place("", Color(Palette.Smart.ALL), RView.All, icon = R.drawable.ic_inbox, name = R.string.reminders_all)
  "completed" -> Place("", Color(Palette.Smart.COMPLETED), RView.Completed, icon = R.drawable.ic_check, name = R.string.reminders_completed)
  else -> Place("", Color(Palette.Smart.TODAY), RView.Today, icon = R.drawable.ic_today, name = R.string.day_today)
}

/** A place as its back stack keeps it. */
private fun Place.key(): Key.RemindersList = when (view) {
  is RView.List -> Key.RemindersList("list", listGuid, title, colour.toArgb())
  is RView.Scheduled -> Key.RemindersList("scheduled")
  is RView.Flagged -> Key.RemindersList("flagged")
  is RView.All -> Key.RemindersList("all")
  is RView.Completed -> Key.RemindersList("completed")
  is RView.Today -> Key.RemindersList("today")
}

/**
 * The place a key names: a smart list, or a person's list by what the library says of it now (its
 * name and colour change with List Info), else what the key was given (a widget's title).
 */
private fun placeOf(k: Key.RemindersList, lists: List<RList>, untitled: String): Place {
  if (k.kind != "list" || k.listGuid == null) return smart(k.kind)
  val matched = lists.firstOrNull { it.guid == k.listGuid }
  return Place(
    title = matched?.title ?: k.title.ifEmpty { untitled },
    colour = matched?.colour?.let { colourOf(it) } ?: k.colour?.let { Color(it) } ?: colourOf(null),
    view = RView.List(k.listGuid, false),
    listGuid = k.listGuid,
  )
}

/** Notifications are asked for once in each run of the app, the first time a reminder gets a date. */
internal var notifyAsked = false

/** Whether alerts need asking for now: Android 13 and later, not allowed yet, not asked this run. */
internal fun notifyNeeded(context: android.content.Context): Boolean =
  !notifyAsked && Build.VERSION.SDK_INT >= 33 &&
    ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED

private fun reminderAsk(context: android.content.Context) = context.getSharedPreferences("reminder-ask", android.content.Context.MODE_PRIVATE)

/** Alerts are being asked for now, without a date being set: once ever. */
internal fun askedForAlerts(context: android.content.Context) {
  notifyAsked = true
  reminderAsk(context).edit().putBoolean("asked", true).apply()
}

/** Whether a reminder made anywhere is still to ring in the year ahead. */
internal suspend fun reminderToRing(context: android.content.Context): Boolean = withContext(Dispatchers.IO) {
  val now = System.currentTimeMillis() / 1000
  runCatching { io.github.yashwanthkamireddi.skykeep.Engine.account(context).remindersDueBetween(now, now + 365 * 86_400L) }.getOrDefault(emptyList()).isNotEmpty()
}

/** The engine's account as the writes a reminder's swipe and menu acts make. */
private fun reminderWrites(engine: AccountInterface) = object : ReminderWrites {
  override fun delete(guid: String) = engine.reminderDelete(guid)
  override fun undelete(guid: String) = engine.reminderUndelete(guid)
  override fun edit(guid: String, edit: REdit) = engine.reminderEdit(guid, edit)
}

/**
 * Today, Tomorrow, This Weekend and Next Week, one tap each, as the iPhone's quick toolbar offers
 * them: [day] is the day set (or none), tapping the chip of the day set clears it.
 */
@Composable
private fun QuickDays(day: LocalDate?, modifier: Modifier = Modifier, onDay: (LocalDate?) -> Unit) {
  val today = LocalDate.now(ZoneId.systemDefault())
  Row(modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(Space.x2)) {
    for (q in QuickDay.entries) {
      val d = q.from(today)
      // Two choices that land on the same day (This Weekend, on a Saturday, is Today) show once.
      if (QuickDay.entries.takeWhile { it != q }.any { it.from(today) == d }) continue
      FilterChip(selected = day == d, onClick = { onDay(if (day == d) null else d) }, label = { Text(stringResource(q.label)) })
    }
  }
}

/**
 * A list's own iCloud colour. The engine gives `#RRGGBB`; a library written before it did may
 * still hold CloudKit's JSON (`{"daHexString":"#FFCC00",…}`) or Apple's name for the colour,
 * and each of those is read too, so a list is never drawn in a stand-in blue when its colour is
 * known. Apple's default (blue) for a list with none.
 */
internal fun colourOf(raw: String?, fallback: Color = Color(Palette.Smart.TODAY)): Color {
  val text = raw?.trim()?.takeIf { it.isNotEmpty() } ?: return fallback
  fun hex(h: String) = h.removePrefix("#").takeIf { it.length == 6 || it.length == 8 }?.take(6)?.toLongOrNull(16)?.let { Color(0xFF000000 or it) }
  hex(text)?.let { return it }
  LIST_COLOURS.firstOrNull { it.first.equals(text, ignoreCase = true) }?.let { return it.second }
  Regex(""""daHexString"\s*:\s*"(#[0-9A-Fa-f]{6})"""").find(text)?.let { m -> hex(m.groupValues[1])?.let { return it } }
  fun channel(name: String) = Regex(""""$name"\s*:\s*([0-9.]+)""").find(text)?.groupValues?.get(1)?.toFloatOrNull()?.coerceIn(0f, 1f)
  val r = channel("red"); val g = channel("green"); val b = channel("blue")
  return if (r != null && g != null && b != null) Color(r, g, b) else fallback
}

/** Asks for a Reminders sync now: what was changed here goes, and Apple's is read. */
/** A reminder changed outside Reminders' own screens: its alert, its widgets and its sync follow. */
internal fun remindersChanged(context: android.content.Context) {
  Work.scope.launch { ReminderAlerts.schedule(context); WidgetUpdates.reminders(context); syncReminders(context) }
}

private fun syncReminders(context: android.content.Context) {
  phoneAccount(context)?.let {
    ContentResolver.requestSync(it, REMINDERS_AUTHORITY, Bundle().apply {
      putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
      putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
    })
  }
}

/**
 * Reminders, as the iPhone's app lays them out: Today, Scheduled, All and Flagged, with how many
 * are in each; Completed; then the person's lists; each list a page on Reminders' own back stack
 * ([key]). Everything is read from the phone's library, so it opens at once and works offline;
 * every change shows at once and is sent behind.
 */
@Composable
fun RemindersPage(engine: AccountInterface, key: Key, nav: Nav) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val listKey = key as? Key.RemindersList
  // Kept while another tab is shown (Kept.kt): back on Reminders, the lists and the open list's
  // reminders are there in the first frame, at the row they were left at.
  var lists by rememberKept("reminders.lists") { emptyList<RList>() }
  var counts by rememberKept<RCounts?>("reminders.counts") { null }
  var items by rememberKept("reminders.items.${listKey?.let { it.listGuid ?: it.kind } ?: "home"}") { emptyList<RItem>() }
  // A change refused (kept until the next change, so a read straight after can't hide it), said on
  // whichever page of Reminders is shown next.
  var problem by rememberKept<String?>("reminders.problem") { null }
  /** Lists being deleted: hidden at once, while Apple takes the delete (it reads every reminder first). */
  var vanishing by rememberKept("reminders.vanishing") { emptySet<String>() }
  // Bumped when a change made on one page has landed, so the page under it reads again.
  var changes by rememberKept("reminders.changes") { 0 }
  val here = listKey?.let { placeOf(it, lists, stringResource(R.string.app_reminders)) }
  var showDone by rememberSaveable { mutableStateOf(false) }
  // Its sheet stays open, with what was changed in it, through a rotation; one on each page.
  var editing by rememberKept<RItem?>("reminders.editing.$listKey") { null }
  // A reminder to open with the list (a widget's or an alert's tap), until it has been found.
  var pendingEditGuid by rememberSaveable { mutableStateOf(listKey?.open) }
  var listInfo by rememberKept<RList?>("reminders.info.$listKey") { null }
  var newList by rememberSaveable { mutableStateOf(false) }
  var deleting by remember { mutableStateOf<RList?>(null) }
  // The library unreadable (cleared by the next read that works): shown apart from a refusal.
  var unreadable by remember { mutableStateOf<String?>(null) }
  var generation by remember { mutableIntStateOf(0) }
  // The read in flight: a newer one cancels it, so one begun before a change never lands after it.
  val reading = remember { arrayOfNulls<kotlinx.coroutines.Job>(1) }

  fun reload() = scope.launch {
    val p = here
    runCatching {
      withContext(Dispatchers.IO) {
        Triple(
          engine.reminderLists(),
          engine.reminderCounts(),
          p?.let { engine.reminders(if (it.listGuid != null) RView.List(it.listGuid, showDone) else it.view) },
        )
      }
    }.onSuccess { (l, c, i) ->
      lists = l; counts = c; items = i ?: emptyList(); unreadable = null
      pendingEditGuid?.let { guid ->
        if (i != null) {
          editing = i.firstOrNull { it.guid == guid }
          pendingEditGuid = null
        }
      }
    }.onFailure {
      if (it is kotlinx.coroutines.CancellationException) throw it
      unreadable = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: context.getString(R.string.reminders_unreadable)
    }
  }.also { reading[0]?.cancel(); reading[0] = it }

  /** A change made here: written to the library, shown, then sent and the alerts set again. */
  fun change(write: () -> Unit) = scope.launch {
    problem = null
    val ok = runCatching { withContext(Dispatchers.IO) { write() } }
    ok.exceptionOrNull()?.let {
      if (it is kotlinx.coroutines.CancellationException) throw it
      problem = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: it.message
    }
    reload()
    changes++
    // On the app's own scope: leaving the screen straight after a change still sets its alerts
    // and sends it now, not at the next periodic sync.
    Work.scope.launch {
      ReminderAlerts.schedule(context)
      WidgetUpdates.reminders(context)
      syncReminders(context)
    }
  }

  /**
   * A list made, renamed, recoloured or deleted at Apple, then everything read again; `failed`
   * says which, if it didn't reach iCloud. On the app's scope: a deleted list's page closes at
   * once, and the delete still lands and is said.
   */
  fun listChange(failed: String, write: () -> Unit) = Work.scope.launch {
    problem = null
    runCatching { withContext(Dispatchers.IO) { write() } }
      .onFailure {
        if (it is kotlinx.coroutines.CancellationException) throw it
        problem = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: failed
      }
    withContext(Dispatchers.Main) { changes++ }
    withContext(Dispatchers.IO) { WidgetUpdates.reminders(context) }
  }

  // Alerts need the permission on Android 13 and later: asked once a run, the first time a
  // reminder here gets a date, when an alert is what the person is setting up.
  // No sync here: Reminders reads the phone's library, which syncIfStale (on coming to the
  // screen), a pull on the overview, the interval and every change made here keep current.
  val notify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
  fun dated() { if (notifyNeeded(context)) { notifyAsked = true; notify.launch(Manifest.permission.POST_NOTIFICATIONS) } }
  // And once ever as Reminders opens on one still to ring: made on the iPhone, it needed no date
  // set here, so nothing asked, and it never rang on this phone.
  LaunchedEffect(Unit) {
    if (!notifyNeeded(context) || reminderAsk(context).getBoolean("asked", false)) return@LaunchedEffect
    if (reminderToRing(context)) { askedForAlerts(context); notify.launch(Manifest.permission.POST_NOTIFICATIONS) }
  }
  val undo = LocalUndo.current

  /**
   * A reminder deleted, its subtasks with it: gone at once, with Undo over the bar for a moment,
   * which brings it back as it was; the sync that sends the delete is asked for once that moment
   * is over, so one undone in time never reaches Apple at all.
   */
  fun delete(r: RItem) = Work.scope.launch {
    problem = null
    val result = runCatching { ReminderActions.delete(reminderWrites(engine), r.guid) }
    withContext(Dispatchers.Main) {
      changes++
      result.exceptionOrNull()?.let {
        problem = (it as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: it.message
        return@withContext
      }
      val back = result.getOrThrow()
      val settled = { Work.scope.launch { ReminderAlerts.schedule(context); WidgetUpdates.reminders(context); syncReminders(context) }; Unit }
      if (undo == null) { settled(); return@withContext }
      undo.offer(
        context.getString(R.string.reminders_deleted), context.getString(R.string.action_undo),
        undo = {
          runCatching { back() }.onFailure { e -> withContext(Dispatchers.Main) { problem = (e as? uniffi.quince_mobile.EngineException.Failed)?.reason ?: e.message } }
          withContext(Dispatchers.Main) { changes++ }
        },
        settled = settled,
      )
    }
  }

  // A reminder ticked off where completed ones are hidden stays a moment (as iOS lets you untick
  // it), then leaves: by guid, where it was and as it is now.
  var lingering by remember { mutableStateOf(emptyMap<String, Pair<Int, RItem>>()) }
  fun tick(r: RItem, at: Int) {
    val done = r.completedAt == null
    if (done && !showDone && here?.view !is RView.Completed) {
      lingering = lingering + (r.guid to (at to r.copy(completedAt = System.currentTimeMillis() / 1000)))
      scope.launch { kotlinx.coroutines.delay(1_500); lingering = lingering - r.guid }
    } else {
      lingering = lingering - r.guid
    }
    change { engine.reminderTick(r.guid, done) }
  }
  // Read again whenever a sync finishes (Android runs them; the outcome is written when done).
  DisposableEffect(Unit) {
    val stop = Outcome.watch(context) { generation++ }
    onDispose { stop() }
  }
  LaunchedEffect(here?.view, showDone, generation, changes) { reload() }
  // New Reminder, the overview's one create action: the quick-add sheet the widgets open, its
  // list the one last used; the overview reads again when it closes.
  val quickAdd = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { generation++ }

  Box(Modifier.fillMaxSize()) {
    if (here == null) {
      // The overview pulls down to fetch Reminders from iCloud now.
      PullToSync(REMINDERS_AUTHORITY) {
        Overview(
          counts, lists.filter { it.guid !in vanishing }, problem ?: unreadable, onAddList = { newList = true },
          onNew = { quickAdd.launch(android.content.Intent(context, io.github.yashwanthkamireddi.skykeep.widgets.QuickReminderActivity::class.java)) },
        ) { nav.push(it.key()) }
      }
    } else {
      // The list's name in its colour where that reads (3:1, large text); a person's own list
      // colour that doesn't is never changed: the name goes ink, beside the list's mark.
      val bg = MaterialTheme.colorScheme.background
      val readable = (maxOf(here.colour.luminance(), bg.luminance()) + 0.05f) / (minOf(here.colour.luminance(), bg.luminance()) + 0.05f) >= 3f
      val open = items.count { it.completedAt == null }
      // A new reminder goes in the list shown; in Reminders' own lists, into the first list.
      val into = here.listGuid ?: lists.firstOrNull()?.guid
      TitledList(
        title = here.label(),
        status = pluralStringResource(R.plurals.reminders_count, open, open),
        titleColor = if (readable) here.colour else MaterialTheme.colorScheme.onSurface,
        titleLeading = if (readable) null else ({ Glyph(here.icon, here.colour, 32) }),
        onBack = nav::back,
        bottomExtra = if (into != null) 72.dp else 0.dp,
        actions = {
          if (here.listGuid != null) {
            BarText(stringResource(if (showDone) R.string.reminders_hide_completed else R.string.reminders_show_completed), { showDone = !showDone })
            val list = lists.firstOrNull { it.guid == here.listGuid }
            if (list != null) {
              var menu by remember { mutableStateOf(false) }
              Box {
                BarButton(R.drawable.ic_more, stringResource(R.string.reminders_list_options), { menu = true })
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
                  DropdownMenuItem(text = { Text(stringResource(R.string.reminders_show_list_info)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_info), null, Modifier.size(20.dp)) }, onClick = { menu = false; listInfo = list })
                  DropdownMenuItem(text = { Text(stringResource(R.string.reminders_delete_list), color = MaterialTheme.colorScheme.error) }, leadingIcon = { Icon(painterResource(R.drawable.ic_trash), null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.error) }, onClick = { menu = false; deleting = list })
                }
              }
            }
          }
        },
        footer = {
          if (into != null) QuickAdd(here.colour, here.view is RView.Today, Modifier.align(Alignment.BottomCenter)) { title, day, flagged ->
            val due = day?.atStartOfDay(ZoneId.systemDefault())?.toEpochSecond()
            if (due != null) dated()
            change {
              val made = engine.reminderCreate(into, title, due, due != null)
              if (flagged) ReminderActions.flag(reminderWrites(engine), made, true)
            }
          }
        },
      ) {
        (problem ?: unreadable)?.let { item { ProblemLine(it) } }
        if (items.isEmpty()) {
          item {
            EmptyState(
              R.drawable.ic_check_circle,
              stringResource(if (here.listGuid != null) R.string.reminders_none else R.string.reminders_nothing_here),
              tint = here.colour,
            )
          }
        }
        // Sub-tasks under their reminder, set in, as the desktop shows them.
        // By set, not by searching the list for each row: a list of thousands was laid out in
        // quadratic time on every redraw.
        val listed = items.mapTo(HashSet(items.size)) { it.guid }
        val children = items.filter { it.parentGuid != null && it.parentGuid in listed }.groupBy { it.parentGuid }
        val listedRows = items.filter { it.parentGuid == null || it.parentGuid !in listed }
          .flatMap { listOf(it) + children[it.guid].orEmpty() }
        // Those just ticked off stay where they were for their moment.
        val shown = if (lingering.isEmpty()) listedRows else listedRows.toMutableList().apply {
          val present = mapTo(HashSet()) { it.guid }
          for ((at, r) in lingering.values.sortedBy { it.first }) if (r.guid !in present) add(at.coerceAtMost(size), r)
          for ((guid, pair) in lingering) { val i = indexOfFirst { it.guid == guid }; if (i >= 0) this[i] = pair.second }
        }
        itemsIndexed(shown, key = { _, r -> r.guid }) { at, r ->
          val sub = r.parentGuid != null && r.parentGuid in listed
          // Rows come and go on the spatial spring, fading on the fast effects one, as Material lists move.
          Column(Modifier.animateItem(fadeInSpec = fading(Motion.effectsFast()), placementSpec = moving(Motion.spatialDefault()), fadeOutSpec = fading(Motion.effectsFast()))) {
            ReminderRow(
              r, here.colour, sub,
              onTick = { tick(r, at) },
              onOpen = { editing = r },
              onFlag = { change { ReminderActions.flag(reminderWrites(engine), r.guid, !r.flagged) } },
              onDelete = { delete(r) },
            )
            RowDivider(Space.inset + if (sub) 76.dp else 40.dp)
          }
        }
      }
    }
  }

  if (newList) ListInfo(null, onDismiss = { newList = false }) { title, _ ->
    newList = false
    if (title.isNotEmpty()) listChange(context.getString(R.string.reminders_list_make_failed, title)) { engine.reminderListCreate(title) }
  }
  listInfo?.let { l ->
    ListInfo(l, onDismiss = { listInfo = null }) { title, colour ->
      listInfo = null
      // The header shows the new name and colour as the lists are read again, a moment later.
      listChange(context.getString(R.string.reminders_list_change_failed, l.title)) {
        if (title.isNotEmpty() && title != l.title) engine.reminderListRename(l.guid, title)
        if (colour != null) engine.reminderListColour(l.guid, colour)
      }
    }
  }
  deleting?.let { l ->
    AlertDialog(
      onDismissRequest = { deleting = null },
      title = { Text(stringResource(R.string.reminders_delete_named, l.title)) },
      text = { Text(stringResource(R.string.reminders_delete_list_body)) },
      confirmButton = {
        TextButton(onClick = {
          deleting = null; nav.back()
          vanishing = vanishing + l.guid
          listChange(context.getString(R.string.reminders_list_delete_failed, l.title)) { engine.reminderListDelete(l.guid) }
            .invokeOnCompletion { Work.scope.launch(Dispatchers.Main) { vanishing = vanishing - l.guid }; syncReminders(context) }
        }) { Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error) }
      },
      dismissButton = { TextButton(onClick = { deleting = null }) { Text(stringResource(R.string.action_cancel)) } },
    )
  }

  editing?.let { r ->
    EditSheet(r, lists, onDismiss = { editing = null }, onSave = { edit ->
      editing = null
      if (edit.dueAt != null) dated()
      change { engine.reminderEdit(r.guid, edit) }
    }, onDelete = {
      editing = null; delete(r)
    })
  }
}

/**
 * Reminders' overview, as the iPhone's app lays it out: the smart lists as tiles (mark, count,
 * name), Completed, then My Lists as one inset group, each list with its mark in its own colour
 * and how many are open; Add List at the foot.
 */
@Composable
private fun Overview(counts: RCounts?, lists: List<RList>, problem: String?, onAddList: () -> Unit, onNew: () -> Unit, open: (Place) -> Unit) {
  val ambient = ambient(REMINDERS_AUTHORITY)
  // The list open beside the overview (a wide window), marked here; it has its own New Reminder.
  val opened = io.github.yashwanthkamireddi.skykeep.ui.shell.LocalOpenBeside.current as? Key.RemindersList
  fun Place.isOpened() = opened != null && opened.kind == key().kind && opened.listGuid == listGuid
  TitledList(
    title = stringResource(R.string.app_reminders),
    status = ambient?.first, statusTone = ambient?.second ?: Tone.Calm,
    statusAction = io.github.yashwanthkamireddi.skykeep.ui.shell.turnOn(REMINDERS_AUTHORITY),
    actions = { AccountButton() },
    bottomExtra = if (opened == null) FAB_SPACE else 0.dp,
    footer = { if (opened == null) CreateFab(R.drawable.ic_add, stringResource(R.string.reminders_new_reminder), onNew, Modifier.align(Alignment.BottomEnd)) },
  ) {
    item(key = "attention") { AppAttention(REMINDERS_AUTHORITY, "reminders", Modifier.padding(horizontal = Space.page).padding(bottom = Space.x3)) }
    problem?.let { item { ProblemLine(it) } }
    item(key = "smart") {
      val smart = listOf(
        smart("today") to counts?.today, smart("scheduled") to counts?.scheduled, smart("all") to counts?.all,
        smart("flagged") to counts?.flagged, smart("completed") to counts?.completed,
      )
      androidx.compose.foundation.layout.BoxWithConstraints(Modifier.padding(horizontal = Space.page)) {
        // Two to a row while every name and count fits a tile whole; one to a row when larger text
        // would break a word, as iOS lays them out at the largest sizes.
        val measurer = androidx.compose.ui.text.rememberTextMeasurer()
        val labelStyle = MaterialTheme.typography.titleSmall
        val countStyle = MaterialTheme.typography.headlineMedium.tabular
        val labels = smart.map { it.first.label() }
        val inner = with(androidx.compose.ui.platform.LocalDensity.current) { ((maxWidth - 12.dp) / 2 - TILE_PADDING).toPx() }
        val glyph = with(androidx.compose.ui.platform.LocalDensity.current) { (TILE_GLYPH + 8).dp.toPx() }
        val columns = remember(labels, smart.map { it.second }, inner, labelStyle, countStyle) {
          val fits = labels.all { l -> l.split(' ').all { w -> measurer.measure(w, labelStyle).size.width <= inner } } &&
            smart.all { (_, n) -> glyph + measurer.measure(n?.toString() ?: "", countStyle).size.width <= inner }
          if (fits) 2 else 1
        }
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
          for (row in smart.chunked(columns)) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
              for ((p, n) in row) SmartTile(p, n?.toInt(), p.isOpened(), Modifier.weight(1f)) { open(p) }
              if (row.size < columns) Spacer(Modifier.weight((columns - row.size).toFloat()))
            }
          }
        }
      }
    }
    if (lists.isNotEmpty()) {
      item(key = "my-lists") {
        SectionHeader(stringResource(R.string.reminders_my_lists))
        ContentGroup(lists, inset = 60.dp, modifier = Modifier.padding(horizontal = Space.page)) { l ->
          val colour = colourOf(l.colour)
          ListRow(
            l.title, value = "${l.open}", chevron = true,
            modifier = Modifier.chosen(opened?.kind == "list" && opened.listGuid == l.guid),
            leading = { Glyph(R.drawable.ic_list, colour, Marks.tile.value.toInt()) },
            onClick = { open(Place(l.title, colour, RView.List(l.guid, false), l.guid)) },
          )
        }
      }
    }
    item(key = "add-list") {
      Row(
        Modifier.padding(horizontal = Space.page).padding(top = 12.dp).clip(CircleShape).clickable(onClick = onAddList)
          .heightIn(min = 48.dp).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
      ) {
        Icon(painterResource(R.drawable.ic_add), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
        Spacer(Modifier.width(8.dp))
        Text(stringResource(R.string.reminders_add_list), style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
      }
    }
  }
}

/**
 * A mark in a filled circle of [colour] with its glyph in white, as Apple's Reminders draws each
 * list; [inverse], white with the glyph in [colour] (on a tile filled with it).
 */
@Composable
private fun Glyph(icon: Int, colour: Color, size: Int, inverse: Boolean = false) {
  Box(Modifier.size(size.dp).background(if (inverse) Color.White else colour, CircleShape), contentAlignment = Alignment.Center) {
    Icon(painterResource(icon), contentDescription = null, tint = if (inverse) colour else Color.White, modifier = Modifier.size((size * 0.56f).dp))
  }
}

/**
 * One smart list as iOS draws it: its mark, the count large and bold, the name under it. Open
 * beside the overview ([chosen]), filled with its colour, its words white, as an iPad marks it.
 */
@Composable
private fun SmartTile(p: Place, n: Int?, chosen: Boolean, modifier: Modifier, onClick: () -> Unit) {
  Surface(
    onClick = onClick, color = if (chosen) p.colour else MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large,
    modifier = modifier.semantics(mergeDescendants = true) { selected = chosen },
  ) {
    Column(Modifier.padding(start = 12.dp, end = TILE_PADDING - 12.dp, top = 12.dp, bottom = 10.dp)) {
      Row(verticalAlignment = Alignment.CenterVertically) {
        Glyph(p.icon, p.colour, TILE_GLYPH, inverse = chosen)
        Spacer(Modifier.weight(1f))
        Text(n?.toString() ?: "", style = MaterialTheme.typography.headlineMedium.tabular, color = if (chosen) Color.White else Color.Unspecified)
      }
      Spacer(Modifier.height(6.dp))
      Text(p.label(), style = MaterialTheme.typography.titleSmall, color = if (chosen) Color.White else MaterialTheme.colorScheme.onSurfaceVariant)
    }
  }
}

/** A smart tile's padding either side, together, and its mark's size. */
private val TILE_PADDING = 26.dp
private const val TILE_GLYPH = 34

/** Apple's twelve list colours, in its picker's order, by the names Apple stores (the desktop's). */
private val LIST_COLOURS = listOf(
  "red" to Color(0xFFFF3B30), "orange" to Color(0xFFFF9500), "yellow" to Color(0xFFFFCC00),
  "green" to Color(0xFF34C759), "lightBlue" to Color(0xFF51AAF2), "blue" to Color(0xFF007AFF),
  "indigo" to Color(0xFF5856D6), "pink" to Color(0xFFEA426A), "purple" to Color(0xFFC077DB),
  "brown" to Color(0xFFA2845E), "gray" to Color(0xFF5B6770), "rose" to Color(0xFFD9A69F),
)

/** Each colour's name as TalkBack says it, in the phone's language (Apple stores the English id). */
private val COLOUR_NAMES = mapOf(
  "red" to R.string.reminders_colour_red, "orange" to R.string.reminders_colour_orange, "yellow" to R.string.reminders_colour_yellow,
  "green" to R.string.reminders_colour_green, "lightBlue" to R.string.reminders_colour_light_blue, "blue" to R.string.reminders_colour_blue,
  "indigo" to R.string.reminders_colour_indigo, "pink" to R.string.reminders_colour_pink, "purple" to R.string.reminders_colour_purple,
  "brown" to R.string.reminders_colour_brown, "gray" to R.string.reminders_colour_gray, "rose" to R.string.reminders_colour_rose,
)

/**
 * A list's name and colour, as Show List Info has them; with no list, a new one's name (Apple
 * gives it its first colour; List Info changes it after). Answers the name and, if picked, the
 * colour's name.
 */
@Composable
private fun ListInfo(list: RList?, onDismiss: () -> Unit, onDone: (String, String?) -> Unit) {
  var title by rememberSaveable { mutableStateOf(list?.title ?: "") }
  var colour by rememberSaveable { mutableStateOf<String?>(null) }
  val current = list?.colour?.let { colourOf(it) }
  val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
  AlertDialog(
    onDismissRequest = { keyboard?.hide(); onDismiss() },
    title = { Text(stringResource(if (list == null) R.string.reminders_new_list else R.string.reminders_list_info)) },
    text = {
      Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        OutlinedTextField(title, { title = it }, singleLine = true, label = { Text(stringResource(R.string.reminders_name)) }, modifier = Modifier.fillMaxWidth())
        if (list != null) {
          for (row in LIST_COLOURS.chunked(6)) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
              for ((name, c) in row) {
                val picked = colour == name || (colour == null && current == c)
                val said = stringResource(COLOUR_NAMES.getValue(name))
                val described = if (picked) stringResource(R.string.reminders_colour_chosen, said) else said
                Box(
                  Modifier.size(32.dp).clip(CircleShape).background(c)
                    .border(if (picked) 3.dp else 0.dp, MaterialTheme.colorScheme.onSurface, CircleShape)
                    .clickable { colour = name }
                    .semantics { contentDescription = described },
                )
              }
            }
          }
        }
      }
    },
    confirmButton = { TextButton(onClick = { keyboard?.hide(); onDone(title.trim(), colour) }, enabled = title.isNotBlank()) { Text(stringResource(R.string.action_done)) } },
    dismissButton = { TextButton(onClick = { keyboard?.hide(); onDismiss() }) { Text(stringResource(R.string.action_cancel)) } },
  )
}

private val dayFormat: DateTimeFormatter = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)

/** A due date as Reminders says it: Today, Tomorrow, or the date; with the time unless all day,
 *  on the phone's own clock (Clock.kt). */
private fun dueText(context: android.content.Context, r: RItem): String? {
  val res = context.resources
  val at = r.dueAt ?: return null
  val zone = ZoneId.systemDefault()
  val moment = Instant.ofEpochSecond(at).atZone(zone)
  val day = when (moment.toLocalDate()) {
    LocalDate.now(zone) -> res.getString(R.string.day_today)
    LocalDate.now(zone).plusDays(1) -> res.getString(R.string.day_tomorrow)
    LocalDate.now(zone).minusDays(1) -> res.getString(R.string.day_yesterday)
    else -> moment.toLocalDate().format(dayFormat)
  }
  return if (r.allDay) day else res.getString(R.string.reminders_due_at, day, moment.toLocalTime().format(Clock.time(context)))
}

/**
 * One reminder in a list. Swiped from the end it deletes, with Undo; from the start it flags (or
 * unflags). Long-pressed, the same acts and Details in a menu, as Reminders' rows offer them.
 */
@Composable
private fun ReminderRow(r: RItem, colour: Color, sub: Boolean, onTick: () -> Unit, onOpen: () -> Unit, onFlag: () -> Unit, onDelete: () -> Unit) {
  var menu by remember { mutableStateOf(false) }
  val flagLabel = stringResource(if (r.flagged) R.string.reminders_unflag else R.string.reminders_flag)
  val error = MaterialTheme.colorScheme.error
  SwipeRow(
    leading = SwipeAction(R.drawable.ic_flag, flagLabel, Color(Palette.Smart.FLAGGED), onCommit = onFlag),
    trailing = SwipeAction(R.drawable.ic_trash, stringResource(R.string.action_delete), error, removes = true, onCommit = onDelete),
  ) {
    Box(Modifier.background(MaterialTheme.colorScheme.background).padding(start = Space.inset)) {
      ReminderRowContent(r, colour, sub, onTick, onOpen, onLongPress = { menu = true })
      DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, shape = MaterialTheme.shapes.medium) {
        DropdownMenuItem(text = { Text(stringResource(R.string.reminders_details)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_info), null, Modifier.size(20.dp)) }, onClick = { menu = false; onOpen() })
        DropdownMenuItem(text = { Text(flagLabel) }, leadingIcon = { Icon(painterResource(R.drawable.ic_flag), null, Modifier.size(20.dp)) }, onClick = { menu = false; onFlag() })
        DropdownMenuItem(text = { Text(stringResource(R.string.action_delete), color = error) }, leadingIcon = { Icon(painterResource(R.drawable.ic_trash), null, Modifier.size(20.dp), tint = error) }, onClick = { menu = false; onDelete() })
      }
    }
  }
}

@Composable
private fun ReminderRowContent(r: RItem, colour: Color, sub: Boolean, onTick: () -> Unit, onOpen: () -> Unit, onLongPress: () -> Unit) {
  val done = r.completedAt != null
  val overdue = !done && (r.dueAt ?: Long.MAX_VALUE) < System.currentTimeMillis() / 1000 &&
    !(r.allDay && Instant.ofEpochSecond(r.dueAt ?: 0).atZone(ZoneId.systemDefault()).toLocalDate() == LocalDate.now())
  Row(
    Modifier.fillMaxWidth().combinedClickable(onClick = onOpen, onLongClick = onLongPress).padding(start = if (sub) 36.dp else 0.dp, end = Space.page, top = 12.dp, bottom = 12.dp),
    verticalAlignment = Alignment.Top,
  ) {
    TickCircle(done, colour, onTick)
    Spacer(Modifier.width(14.dp))
    Column(Modifier.weight(1f)) {
      // Priority as the desktop marks it: ! low, !! medium, !!! high, in the list's colour.
      val marks = when (r.priority) { 1L -> "!!! "; 5L -> "!! "; 9L -> "! "; else -> "" }
      Text(
        buildAnnotatedString {
          if (marks.isNotEmpty()) withStyle(SpanStyle(color = colour, fontWeight = FontWeight.SemiBold)) { append(marks) }
          append(r.title.ifBlank { stringResource(R.string.reminders_new_reminder) })
        },
        style = MaterialTheme.typography.bodyLarge,
        color = if (done) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
      )
      r.notes?.takeIf { it.isNotBlank() }?.let {
        Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2, overflow = TextOverflow.Ellipsis)
      }
      dueText(LocalContext.current, r)?.let {
        Text(
          if (r.repeats) stringResource(R.string.reminders_due_repeats, it) else it, style = MaterialTheme.typography.bodyMedium.tabular,
          color = if (overdue) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
      }
    }
    if (r.flagged) Icon(painterResource(R.drawable.ic_flag), contentDescription = stringResource(R.string.reminders_flagged), tint = Color(Palette.Smart.FLAGGED), modifier = Modifier.padding(start = 8.dp, top = 2.dp).size(18.dp))
  }
}

/**
 * The tick circle: hollow while open; ticked, it fills in the list's colour with a check, on
 * the one expressive spring Skykeep has (instant when animations are off). 24 dp drawn, 48 dp
 * to touch; TalkBack hears a checkbox.
 */
@Composable
internal fun TickCircle(done: Boolean, colour: Color, onTick: () -> Unit) {
  val fill by animateFloatAsState(if (done) 1f else 0f, moving(Motion.expressiveFast()), label = "tick")
  val said = stringResource(if (done) R.string.reminders_completed else R.string.reminders_not_completed)
  val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
  Box(
    Modifier.size(24.dp).toggleable(done, role = Role.Checkbox, onValueChange = {
      // The tick is felt as well as seen: a firm tap on, a light one off.
      haptics.performHapticFeedback(if (it) androidx.compose.ui.hapticfeedback.HapticFeedbackType.ToggleOn else androidx.compose.ui.hapticfeedback.HapticFeedbackType.ToggleOff)
      onTick()
    })
      .semantics { contentDescription = said },
    contentAlignment = Alignment.Center,
  ) {
    Box(Modifier.size(24.dp).border(1.75.dp, if (done) colour else MaterialTheme.colorScheme.outline, CircleShape))
    Box(Modifier.size(24.dp).scale(fill).background(colour, CircleShape), contentAlignment = Alignment.Center) {
      if (fill > 0.5f) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = glyphOn(colour), modifier = Modifier.size(14.dp))
    }
  }
}

/**
 * "New Reminder" floating at the foot of a list, over the tab bar and above the keyboard while
 * typing: typed, and Done on the keyboard adds it. While it is being typed, a row of chips above
 * it sets its day (Today, Tomorrow, This Weekend, Next Week) and its flag in one tap each, as
 * the iPhone's quick toolbar does. In Today, a new reminder is due today unless another day is set.
 */
@Composable
private fun QuickAdd(colour: Color, inToday: Boolean, modifier: Modifier, add: (String, LocalDate?, Boolean) -> Unit) {
  var text by remember { mutableStateOf("") }
  var focused by remember { mutableStateOf(false) }
  val today = LocalDate.now(ZoneId.systemDefault())
  var day by remember { mutableStateOf(if (inToday) today else null) }
  var flagged by remember { mutableStateOf(false) }
  val hint = stringResource(R.string.reminders_new_reminder)
  val extras = io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras.current
  val ime = androidx.compose.foundation.layout.WindowInsets.ime.asPaddingValues().calculateBottomPadding()
  val shape = CircleShape
  Column(modifier.padding(horizontal = 14.dp).padding(bottom = maxOf(LocalBottomBar.current, ime + 8.dp)).fillMaxWidth()) {
    if (focused) {
      Row(Modifier.fillMaxWidth().padding(bottom = Space.x2), verticalAlignment = Alignment.CenterVertically) {
        QuickDays(day, Modifier.weight(1f, fill = false)) { day = it }
        Spacer(Modifier.width(Space.x2))
        FilterChip(
          selected = flagged, onClick = { flagged = !flagged }, label = { Text(stringResource(R.string.reminders_flag)) },
          leadingIcon = { Icon(painterResource(R.drawable.ic_flag), contentDescription = null, tint = if (flagged) Color(Palette.Smart.FLAGGED) else MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(16.dp)) },
        )
      }
    }
    Row(
      Modifier.fillMaxWidth().heightIn(min = 52.dp).frost(shape, extras).padding(horizontal = 16.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Box(Modifier.size(26.dp).background(colour, CircleShape), contentAlignment = Alignment.Center) {
        Icon(painterResource(R.drawable.ic_add), contentDescription = null, tint = glyphOn(colour), modifier = Modifier.size(16.dp))
      }
      Spacer(Modifier.width(12.dp))
      BasicTextField(
        value = text, onValueChange = { text = it },
        singleLine = true,
        textStyle = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface),
        cursorBrush = SolidColor(colour),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done, capitalization = KeyboardCapitalization.Sentences),
        keyboardActions = KeyboardActions(onDone = {
          if (text.isNotBlank()) {
            add(text.trim(), day, flagged)
            // Ready for the next, as Reminders is: the list's own day again, no flag.
            text = ""; day = if (inToday) today else null; flagged = false
          }
        }),
        modifier = Modifier.weight(1f).semantics { contentDescription = hint }
          .onFocusChanged { focused = it.isFocused },
        decorationBox = { field ->
          if (text.isEmpty()) Text(hint, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
          field()
        },
      )
    }
  }
}

/** A field inside a form group: no outline, the hint in the quiet colour, as iOS's forms have it. */
@Composable
private fun FormField(value: String, onChange: (String) -> Unit, hint: String, style: androidx.compose.ui.text.TextStyle, minLines: Int = 1) {
  BasicTextField(
    value = value, onValueChange = onChange, minLines = minLines,
    textStyle = style.copy(color = MaterialTheme.colorScheme.onSurface),
    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
    modifier = Modifier.fillMaxWidth().heightIn(min = Space.row).padding(horizontal = 16.dp, vertical = 14.dp).semantics { contentDescription = hint },
    decorationBox = { field ->
      if (value.isEmpty()) Text(hint, style = style, color = MaterialTheme.colorScheme.onSurfaceVariant)
      field()
    },
  )
}

/** A form row that turns something on: a coloured tile, its name, the switch; the whole row toggles. */
@Composable
private fun ToggleRow(icon: Int, colour: Color, title: String, on: Boolean, onChange: (Boolean) -> Unit) {
  val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
  ListRow(
    title, leading = { IconTile(icon, colour) },
    modifier = Modifier.toggleable(on, role = Role.Switch) {
      haptics.performHapticFeedback(if (it) androidx.compose.ui.hapticfeedback.HapticFeedbackType.ToggleOn else androidx.compose.ui.hapticfeedback.HapticFeedbackType.ToggleOff)
      onChange(it)
    },
  ) { Switch(on, onCheckedChange = null) }
}

/**
 * A reminder's details, as the phone's own sheet has them: title, notes, date (with a time, or
 * all day), flag, priority, list; and Delete. Saved as it closes; only what changed is sent.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun EditSheet(r: RItem, lists: List<RList>, onDismiss: () -> Unit, onSave: (REdit) -> Unit, onDelete: () -> Unit) {
  val zone = ZoneId.systemDefault()
  var title by rememberSaveable(r.guid) { mutableStateOf(r.title) }
  var notes by rememberSaveable(r.guid) { mutableStateOf(r.notes ?: "") }
  var hasDate by rememberSaveable(r.guid) { mutableStateOf(r.dueAt != null) }
  var allDay by rememberSaveable(r.guid) { mutableStateOf(r.allDay || r.dueAt == null) }
  val start = r.dueAt?.let { Instant.ofEpochSecond(it).atZone(zone) }
  var day by rememberSaveable(r.guid) { mutableStateOf(start?.toLocalDate() ?: LocalDate.now(zone)) }
  var time by rememberSaveable(r.guid) { mutableStateOf(start?.toLocalTime()?.takeUnless { r.allDay } ?: LocalTime.of(9, 0)) }
  var flagged by rememberSaveable(r.guid) { mutableStateOf(r.flagged) }
  var priority by rememberSaveable(r.guid) { mutableStateOf(r.priority) }
  var listGuid by rememberSaveable(r.guid) { mutableStateOf(r.listGuid) }
  var pickDay by remember { mutableStateOf(false) }
  var pickTime by remember { mutableStateOf(false) }

  fun close() {
    val due = if (!hasDate) null else if (allDay) day.atStartOfDay(zone).toEpochSecond() else day.atTime(time).atZone(zone).toEpochSecond()
    val dueChanged = due != r.dueAt || (hasDate && allDay != r.allDay)
    val edit = REdit(
      title = title.trim().takeIf { it != r.title && it.isNotEmpty() },
      notes = notes.takeIf { it.isNotBlank() && it != (r.notes ?: "") },
      clearNotes = notes.isBlank() && !r.notes.isNullOrBlank(),
      dueAt = if (dueChanged) due else null,
      allDay = if (dueChanged && due != null) allDay else null,
      clearDue = dueChanged && due == null,
      flagged = flagged.takeIf { it != r.flagged },
      priority = priority.takeIf { it != r.priority },
      listGuid = listGuid.takeIf { it != r.listGuid },
    )
    val changed = edit.title != null || edit.notes != null || edit.clearNotes || edit.dueAt != null || edit.clearDue ||
      edit.flagged != null || edit.priority != null || edit.listGuid != null
    if (changed) onSave(edit) else onDismiss()
  }

  SkySheet(onDismissRequest = ::close) {
    Column(
      Modifier.verticalScroll(rememberScrollState()).padding(bottom = 32.dp),
      verticalArrangement = Arrangement.spacedBy(Space.group - 8.dp),
    ) {
      // As iOS's details sheet groups them: what it is; when; flag; priority; list; delete.
      InsetGroup {
        row { FormField(title, { title = it }, stringResource(R.string.reminders_title), MaterialTheme.typography.titleMedium) }
        row { FormField(notes, { notes = it }, stringResource(R.string.app_notes), MaterialTheme.typography.bodyLarge, minLines = 2) }
      }
      InsetGroup {
        row { ToggleRow(R.drawable.ic_calendar, Color(Palette.Smart.SCHEDULED), stringResource(R.string.reminders_date), hasDate) { hasDate = it } }
        // A day in one tap, as the iPhone's quick toolbar offers them; a chip again clears the date.
        row {
          QuickDays(if (hasDate) day else null, Modifier.fillMaxWidth().heightIn(min = Space.row).padding(start = 56.dp, end = Space.x4).padding(vertical = Space.x2)) {
            if (it == null) hasDate = false else { hasDate = true; day = it }
          }
        }
        if (hasDate) {
          row {
            // The time under the day where larger text leaves no room beside it.
            androidx.compose.foundation.layout.FlowRow(Modifier.fillMaxWidth().heightIn(min = Space.row).padding(start = 56.dp, end = Space.x4, top = Space.x2, bottom = Space.x2), horizontalArrangement = Arrangement.spacedBy(Space.x2), verticalArrangement = Arrangement.spacedBy(Space.x2), itemVerticalAlignment = Alignment.CenterVertically) {
              Chip(day.format(dayFormat)) { pickDay = true }
              if (!allDay) Chip(time.format(Clock.time(LocalContext.current))) { pickTime = true }
            }
          }
          row { ToggleRow(R.drawable.ic_clock, Color(Palette.Smart.TODAY), stringResource(R.string.reminders_all_day), allDay) { allDay = it } }
        }
      }
      InsetGroup {
        row { ToggleRow(R.drawable.ic_flag, Color(Palette.Smart.FLAGGED), stringResource(R.string.reminders_flag), flagged) { flagged = it } }
      }
      Column {
        GroupLabel(stringResource(R.string.reminders_priority), Modifier.padding(top = 0.dp))
        val levels = listOf(R.string.reminders_priority_none to 0L, R.string.reminders_priority_low to 9L, R.string.reminders_priority_medium to 5L, R.string.reminders_priority_high to 1L)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = Space.page)) {
          levels.forEachIndexed { i, (label, value) ->
            SegmentedButton(
              selected = priority == value, onClick = { priority = value },
              shape = SegmentedButtonDefaults.itemShape(i, levels.size),
            ) { Text(stringResource(label), maxLines = 1) }
          }
        }
      }
      if (lists.size > 1) {
        Column {
          GroupLabel(stringResource(R.string.reminders_list))
          InsetGroup {
            for (l in lists) row {
              ListRow(
                l.title,
                leading = { Box(Modifier.size(14.dp).background(colourOf(l.colour), CircleShape)) },
                modifier = Modifier.selectable(selected = l.guid == listGuid, role = Role.RadioButton) { listGuid = l.guid },
              ) {
                if (l.guid == listGuid) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Space.x5))
              }
            }
          }
        }
      }
      InsetGroup {
        row {
          Box(Modifier.fillMaxWidth().clickable(onClick = onDelete).heightIn(min = Space.row), contentAlignment = Alignment.Center) {
            Text(stringResource(R.string.reminders_delete_reminder), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.error)
          }
        }
      }
    }
  }

  if (pickDay) {
    val state = rememberDatePickerState(initialSelectedDateMillis = day.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli())
    DatePickerDialog(
      onDismissRequest = { pickDay = false },
      confirmButton = {
        TextButton(onClick = {
          state.selectedDateMillis?.let { day = Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate() }
          pickDay = false
        }) { Text(stringResource(R.string.action_done)) }
      },
      dismissButton = { TextButton(onClick = { pickDay = false }) { Text(stringResource(R.string.action_cancel)) } },
    ) { DatePicker(state) }
  }
  if (pickTime) {
    val state = rememberTimePickerState(time.hour, time.minute)
    DatePickerDialog(
      onDismissRequest = { pickTime = false },
      confirmButton = { TextButton(onClick = { time = LocalTime.of(state.hour, state.minute); pickTime = false }) { Text(stringResource(R.string.action_done)) } },
      dismissButton = { TextButton(onClick = { pickTime = false }) { Text(stringResource(R.string.action_cancel)) } },
    ) { Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) { TimePicker(state) } }
  }
}
