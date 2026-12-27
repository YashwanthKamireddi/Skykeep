package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.content.Context
import android.provider.CalendarContract
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.AttentionBanner
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.CreateFab
import io.github.yashwanthkamireddi.skykeep.ui.kit.EmptyState
import io.github.yashwanthkamireddi.skykeep.ui.kit.FAB_SPACE
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupLabel
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalUndo
import io.github.yashwanthkamireddi.skykeep.ui.kit.OnTopTap
import io.github.yashwanthkamireddi.skykeep.ui.kit.PullToSync
import io.github.yashwanthkamireddi.skykeep.ui.kit.SecondaryButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.SkySheet
import io.github.yashwanthkamireddi.skykeep.ui.kit.StatusLine
import io.github.yashwanthkamireddi.skykeep.ui.rememberKept
import io.github.yashwanthkamireddi.skykeep.ui.shell.AccountButton
import io.github.yashwanthkamireddi.skykeep.ui.shell.AppAttention
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalOpenBeside
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.ambient
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.moving
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface

/** The ways Calendar shows time, in the order its View menu lists them. */
enum class CalView(val label: Int, val icon: Int) {
  Month(R.string.calendar_month, R.drawable.ic_calendar),
  List(R.string.calendar_list, R.drawable.ic_list),
  Week(R.string.calendar_week, R.drawable.ic_view_week),
  Three(R.string.calendar_three_days, R.drawable.ic_view_days),
  Day(R.string.calendar_day, R.drawable.ic_view_day),
  Year(R.string.calendar_year, R.drawable.ic_view_year),
}

/** The page a pager opens on: the period that holds today, with room either side for years. */
private const val CENTER = 5_000

/** Calendar's pages: the calendar itself, an event, an event being edited or made. */
@Composable
fun CalendarPage(engine: AccountInterface, key: Key, nav: Nav) {
  val context = LocalContext.current
  val shell = LocalShell.current
  val given = LocalCalendarSource.current
  val source = given ?: remember(shell?.account) { PhoneCalendar(context, shell?.account, engine) }
  // Android refuses every read without the access (it can be taken back in Settings at any time).
  val allowed = given != null || CalendarContract.AUTHORITY in (shell?.access?.granted ?: emptySet())
  when (key) {
    is Key.CalendarEvent -> if (allowed) EventPage(engine, source, key, nav) else LaunchedEffect(Unit) { nav.back() }
    is Key.EventEdit -> if (allowed) EventEditor(engine, source, key, nav) else LaunchedEffect(Unit) { nav.back() }
    else -> CalendarHome(source, allowed, nav)
  }
}

/** Reads again whenever the phone's calendars change (a sync, an edit here or in another app). */
@Composable
internal fun rememberGeneration(source: CalendarSource, allowed: Boolean): Int {
  var generation by remember { mutableIntStateOf(0) }
  DisposableEffect(source, allowed) {
    val stop = if (allowed) source.watch { generation++ } else ({})
    onDispose { stop() }
  }
  return generation
}

private inline fun <reified T : Enum<T>> kept(context: Context, key: String, other: T): T =
  context.getSharedPreferences("calendar", Context.MODE_PRIVATE).getString(key, null)?.let { n -> enumValues<T>().firstOrNull { it.name == n } } ?: other

/** An event let go of at a new time, waiting to be told which of its series it is for. */
private class Move(val event: EventDetail, val by: java.time.Duration, val back: () -> Unit)

/** An event's form with its times [by] later. */
private fun moved(d: EventDetail, by: java.time.Duration, zone: ZoneId): EventForm {
  val (s, e) = shownSpan(d.allDay, d.start, d.end, zone)
  return EventForm(d.title, d.location.orEmpty(), d.allDay, s.plus(by), e.plus(by), d.calendarId, d.rule, d.alerts, d.notes.orEmpty())
}

/**
 * Calendar: the month filling the page with its events' names, folding to dots over the chosen
 * day's events and to a single week as it is pushed up; or a list, a week, three days, a day or
 * the year, from the View menu (as last left). Swipe for the next or last; Today back to now.
 * Everything is read from the phone's Calendar, so it opens at once and works offline; a change
 * shows at once and is sent behind.
 */
@Composable
private fun CalendarHome(source: CalendarSource, allowed: Boolean, nav: Nav) {
  val context = LocalContext.current
  val shell = LocalShell.current
  val undo = LocalUndo.current
  val scope = rememberCoroutineScope()
  val locale = LocalConfiguration.current.locales[0]
  val zone = ZoneId.systemDefault()
  // Now, moving on with the minute: the red line, and today at midnight.
  val now by produceState(java.time.LocalDateTime.now(zone)) {
    while (true) { delay(60_000 - System.currentTimeMillis() % 60_000); value = java.time.LocalDateTime.now(zone) }
  }
  val today = now.toLocalDate()
  val anchor = remember { LocalDate.now(zone) }
  val first = remember { firstDayOfWeek() }
  val prefs = remember { context.getSharedPreferences("calendar", Context.MODE_PRIVATE) }
  var view by rememberSaveable { mutableStateOf(kept(context, "view", CalView.Month)) }
  LaunchedEffect(view) { prefs.edit().putString("view", view.name).apply() }
  var selectedDay by rememberSaveable { mutableLongStateOf(anchor.toEpochDay()) }
  val selected = LocalDate.ofEpochDay(selectedDay)
  fun pick(d: LocalDate) { selectedDay = d.toEpochDay() }
  // Today pressed: the list goes back to it, which the chosen day alone wouldn't say.
  var jump by remember { mutableIntStateOf(0) }
  // Read again too once a reminder ticked here has had its moment.
  var changes by remember { mutableIntStateOf(0) }
  val generation = rememberGeneration(source, allowed) + changes
  // The months a sync doesn't reach, brought from iCloud once one stays on screen.
  LaunchedEffect(YearMonth.from(selected), generation, allowed) {
    if (!allowed) return@LaunchedEffect
    delay(400)
    val month = YearMonth.from(LocalDate.ofEpochDay(selectedDay))
    try {
      runInterruptible(Dispatchers.IO) { source.bring(month.atDay(1).minusDays(6), month.atEndOfMonth().plusDays(if (view == CalView.List) 31 else 6)) }
    } catch (x: CancellationException) { throw x } catch (_: Exception) {}
  }
  var calendars by rememberKept("calendar.calendars") { emptyList<CalendarInfo>() }
  LaunchedEffect(generation, allowed) {
    if (allowed) calendars = withContext(Dispatchers.IO) { runCatching { source.calendars() }.getOrDefault(emptyList()) }
  }
  val shown = remember(calendars) { calendars.filter { it.shown }.map { it.id }.toSet() }
  val writable = remember(calendars) { calendars.filter { it.writable }.map { it.id }.toSet() }
  var choosing by remember { mutableStateOf(false) }
  var asking by remember { mutableStateOf<Move?>(null) }
  val opened = LocalOpenBeside.current
  fun open(o: Occurrence) = when (o.kind) {
    Kind.Event -> nav.push(Key.CalendarEvent(o.eventId, o.begin, o.end))
    Kind.Birthday -> nav.push(Key.Contact(o.ref!!.toLong()))
    Kind.Reminder -> nav.push(Key.RemindersList("scheduled", open = o.ref, ask = System.nanoTime()))
    // Nothing more to say than its name, whole on its day.
    Kind.Holiday -> { pick(o.firstDay); view = if (view == CalView.Month) view else CalView.Day }
  }
  // Ticked here: kept a moment, so the tick is seen and can be taken back, then gone.
  var ticked by remember { mutableStateOf(emptySet<String>()) }
  val cards = Cards(
    isOpen = { it.kind == Kind.Event && opened == Key.CalendarEvent(it.eventId, it.begin, it.end) },
    open = ::open,
    ticked = { it.ref in ticked },
    tick = { o ->
      val guid = o.ref!!
      val done = guid !in ticked
      ticked = if (done) ticked + guid else ticked - guid
      scope.launch {
        val kept = withContext(NonCancellable + Dispatchers.IO) { runCatching { source.tick(guid, done) }.isSuccess }
        if (!kept) { ticked = if (done) ticked - guid else ticked + guid; return@launch }
        delay(1_500)
        if (done && guid in ticked) { changes++; delay(500); ticked = ticked - guid }
      }
    },
  )
  fun create(day: LocalDate, from: Int? = null, to: Int? = null) = nav.push(Key.EventEdit(day = day.toEpochDay(), from = from, to = to, ask = System.nanoTime()))
  fun toToday() { pick(LocalDate.now(zone)); jump++ }

  /** An event moved by [m], written to the phone's Calendar, with Undo where it is one event. */
  fun save(m: Move, which: Scope) {
    val message = context.getString(R.string.calendar_moved)
    val word = context.getString(R.string.action_undo)
    scope.launch {
      val done = withContext(Dispatchers.IO) { runCatching { source.update(m.event, moved(m.event, m.by, zone), which, alertsChanged = false, repeatChanged = false) }.isSuccess }
      if (!done) { m.back(); return@launch }
      if (which == Scope.This) undo?.offer(message, word, undo = {
        source.event(m.event.id)?.let { d -> source.update(d, moved(d, m.by.negated(), zone), which, alertsChanged = false, repeatChanged = false) }
      })
    }
  }
  val actions = TimeActions(
    open = ::open,
    create = if (writable.isEmpty()) null else ({ d, from, to -> create(d, from, to) }),
    movable = { it.calendarId in writable },
    move = { o, days, minutes, back ->
      scope.launch {
        val d = withContext(Dispatchers.IO) { runCatching { source.event(o.eventId) }.getOrNull() }
        // A series made here has no occurrences of its own until iCloud answers.
        if (d == null || !d.writable || d.rule != null) { back(); return@launch }
        val m = Move(d, java.time.Duration.ofDays(days.toLong()).plusMinutes(minutes.toLong()), back)
        if (d.occurrence) asking = m else save(m, Scope.This)
      }
    },
  )

  // The pagers, each period a page counted from the one that holds today.
  fun monthPage(d: LocalDate) = CENTER + ChronoUnit.MONTHS.between(YearMonth.from(anchor), YearMonth.from(d)).toInt()
  fun weekPage(d: LocalDate) = CENTER + ChronoUnit.WEEKS.between(weekStart(anchor, first), weekStart(d, first)).toInt()
  fun dayPage(d: LocalDate) = CENTER + ChronoUnit.DAYS.between(anchor, d).toInt()
  fun threePage(d: LocalDate) = CENTER + Math.floorDiv(ChronoUnit.DAYS.between(anchor, d), 3L).toInt()
  fun monthOf(page: Int) = YearMonth.from(anchor).plusMonths((page - CENTER).toLong())
  fun weekOf(page: Int) = weekStart(anchor, first).plusWeeks((page - CENTER).toLong())
  fun dayOf(page: Int) = anchor.plusDays((page - CENTER).toLong())
  fun threeOf(page: Int) = anchor.plusDays((page - CENTER) * 3L)
  val monthPager = rememberPagerState(monthPage(selected)) { CENTER * 2 }
  val weekPager = rememberPagerState(weekPage(selected)) { CENTER * 2 }
  val dayPager = rememberPagerState(dayPage(selected)) { CENTER * 2 }
  val threePager = rememberPagerState(threePage(selected)) { CENTER * 2 }

  // The chosen day leads; each pager follows it, and a swipe to another period chooses in it (the
  // month's first day, or today in today's month; the same weekday a week on).
  LaunchedEffect(selectedDay, view) {
    suspend fun follow(p: PagerState, page: Int) {
      if (p.currentPage == page) return
      if (kotlin.math.abs(p.currentPage - page) > 2) p.scrollToPage(page) else p.animateScrollToPage(page)
    }
    coroutineScope {
      when (view) {
        CalView.Month -> { launch { follow(monthPager, monthPage(selected)) }; launch { follow(weekPager, weekPage(selected)) }; launch { follow(dayPager, dayPage(selected)) } }
        CalView.Week -> follow(weekPager, weekPage(selected))
        CalView.Three -> follow(threePager, threePage(selected))
        CalView.Day -> { launch { follow(dayPager, dayPage(selected)) }; launch { follow(weekPager, weekPage(selected)) } }
        CalView.List, CalView.Year -> {}
      }
    }
  }
  /** Only a pager moved by a finger chooses: one following the chosen day must not choose again on its way. */
  @Composable
  fun Chooses(p: PagerState, choose: (Int, LocalDate) -> LocalDate?) {
    var dragged by remember { mutableStateOf(false) }
    LaunchedEffect(p) { p.interactionSource.interactions.collect { if (it is DragInteraction.Start) dragged = true } }
    LaunchedEffect(p) {
      snapshotFlow { p.settledPage }.distinctUntilChanged().drop(1).collect { page ->
        if (dragged) { dragged = false; choose(page, LocalDate.ofEpochDay(selectedDay))?.let(::pick) }
      }
    }
  }
  Chooses(monthPager) { page, d ->
    val m = monthOf(page); val t = LocalDate.now(zone)
    if (YearMonth.from(d) == m) null else if (YearMonth.from(t) == m) t else m.atDay(1)
  }
  Chooses(weekPager) { page, d -> weekOf(page).plusDays(ChronoUnit.DAYS.between(weekStart(d, first), d)).takeIf { it != d } }
  Chooses(dayPager) { page, _ -> dayOf(page) }
  Chooses(threePager) { page, _ -> threeOf(page) }
  OnTopTap { toToday() }

  val density = LocalDensity.current
  val scroll = rememberScrollState(with(density) { ((now.hour - 1).coerceIn(0, 16) * prefs.getFloat("hour", Hours.START).dp.toPx()).toInt() })
  val hours = remember { Hours(prefs.getFloat("hour", Hours.START), scroll) { prefs.edit().putFloat("hour", it).apply() } }
  val foldSpec = moving(Motion.spatialDefault<Float>())
  val fold = remember { MonthFold(kept(context, "fold", Fold.Full), scope, foldSpec) }
  LaunchedEffect(fold.settled) { prefs.edit().putString("fold", fold.settled.name).apply() }

  /** Hours over [days]: their heads, all-day events, then the day itself. */
  @Composable
  fun HoursPage(days: List<LocalDate>, heads: Boolean) {
    val occ = rememberOccurrences(source, days.first(), days.last(), shown, generation)
    Column(Modifier.fillMaxSize()) {
      if (heads) DayHeads(days, null, today, Modifier.padding(start = timeGutter())) { pick(it); view = CalView.Day }
      AllDayRow(days, occ, ::open)
      HorizontalDivider(color = LocalExtras.current.separator)
      Timeline(days, occ, today, now.toLocalTime(), hours, actions, foot = LocalBottomBar.current + FAB_SPACE)
    }
  }

  val ambient = ambient(CalendarContract.AUTHORITY)
  Box(Modifier.fillMaxSize()) {
    Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))) {
      // The period's name large at the top, as iPhone's Calendar heads it, with the sync's line.
      Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(start = Space.x3, end = Space.x1), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).clip(MaterialTheme.shapes.small).clickable(enabled = view != CalView.Year, role = Role.Button) { view = CalView.Year }.padding(horizontal = Space.x2)) {
          val month = YearMonth.from(selected)
          // The month alone in this year; with its year in another.
          val title = when {
            view == CalView.Year -> stringResource(R.string.app_calendar)
            month.year == today.year -> month.month.getDisplayName(java.time.format.TextStyle.FULL_STANDALONE, locale).replaceFirstChar { it.titlecase() }
            else -> monthTitle(month)
          }
          BasicText(
            title, maxLines = 1, modifier = Modifier.semantics { heading() },
            style = MaterialTheme.typography.headlineLarge.copy(color = MaterialTheme.colorScheme.onSurface),
            autoSize = TextAutoSize.StepBased(minFontSize = MaterialTheme.typography.titleLarge.fontSize, maxFontSize = MaterialTheme.typography.headlineLarge.fontSize),
          )
          ambient?.let { StatusLine(it.first, tone = it.second, maxLines = 1) }
        }
        TodayButton(today, ::toToday)
        ViewMenu(view, onView = { view = it }, onCalendars = { choosing = true })
        AccountButton()
      }
      if (!allowed) {
        AttentionBanner(stringResource(R.string.main_allow_access), Modifier.padding(Space.page)) {
          shell?.let { SecondaryButton(stringResource(R.string.action_allow), it.access.ask) }
        }
        return@Column
      }
      AppAttention(CalendarContract.AUTHORITY, "calendar", Modifier.padding(horizontal = Space.page).padding(bottom = Space.x2))
      when (view) {
        CalView.Month -> {
          WeekdayHeader(first, Modifier.padding(vertical = Space.x1))
          FoldingMonth(
            fold, first, selected, today, monthPager, weekPager, ::monthOf, ::weekOf,
            events = { from, to -> rememberOccurrences(source, from, to, shown, generation) },
            onPick = { d ->
              // The day chosen again, or with the month at its fullest: its events come up under it.
              pick(d)
              if (fold.settled == Fold.Full) fold.go(Fold.Half)
            },
            onHold = if (writable.isEmpty()) null else ({ d -> create(d) }),
          ) {
            HorizontalPager(dayPager, Modifier.fillMaxSize(), key = { it }) { page ->
              val day = dayOf(page)
              val events = rememberOccurrences(source, day, day, shown, generation)
              DayEvents(day, remember(events, day) { events.of(day) }, now, cards)
            }
          }
        }
        CalView.List -> PullToSync(CalendarContract.AUTHORITY) {
          Agenda(source, shown, generation, selected, now, jump, cards, onCreate = { if (writable.isNotEmpty()) create(it) }, onDay = ::pick)
        }
        CalView.Week -> HorizontalPager(weekPager, Modifier.fillMaxSize(), key = { it }) { page -> val w = weekOf(page); HoursPage(remember(w) { (0L until 7L).map(w::plusDays) }, heads = true) }
        CalView.Three -> HorizontalPager(threePager, Modifier.fillMaxSize(), key = { it }) { page -> val d = threeOf(page); HoursPage(remember(d) { (0L until 3L).map(d::plusDays) }, heads = true) }
        CalView.Day -> {
          HorizontalPager(weekPager, Modifier.fillMaxWidth(), key = { it }) { page -> DayHeads((0L until 7L).map(weekOf(page)::plusDays), selected, today, onPick = ::pick) }
          Text(
            selected.format(pattern("yMMMMEEEEd", locale)), style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(vertical = Space.x1).semantics { heading() },
          )
          HorizontalPager(dayPager, Modifier.fillMaxSize(), key = { it }) { page -> HoursPage(listOf(dayOf(page)), heads = false) }
        }
        CalView.Year -> Years(
          selected.year, first, today,
          onYear = { y -> if (y != selected.year) pick(if (y == today.year) today else LocalDate.of(y, 1, 1)) },
          onMonth = { m -> pick(if (YearMonth.from(today) == m) today else m.atDay(1)); view = CalView.Month },
        )
      }
    }
    if (allowed && writable.isNotEmpty() && view != CalView.Year && opened !is Key.EventEdit) {
      CreateFab(R.drawable.ic_add, stringResource(R.string.calendar_new_event), { create(selected) }, Modifier.align(Alignment.BottomEnd))
    }
  }

  asking?.let { m ->
    AlertDialog(
      onDismissRequest = { asking = null; m.back() },
      text = { Text(stringResource(R.string.calendar_repeating)) },
      confirmButton = {
        Column(horizontalAlignment = Alignment.End) {
          TextButton(onClick = { asking = null; save(m, Scope.This) }) { Text(stringResource(R.string.calendar_save_this)) }
          TextButton(onClick = { asking = null; save(m, Scope.Future) }) { Text(stringResource(R.string.calendar_save_future)) }
          TextButton(onClick = { asking = null; m.back() }) { Text(stringResource(R.string.action_cancel)) }
        }
      },
    )
  }
  if (choosing) CalendarsSheet(calendars, onDismiss = { choosing = false }) { c, on ->
    calendars = calendars.map { if (it.id == c.id) it.copy(shown = on) else it }
    scope.launch(Dispatchers.IO) { runCatching { source.show(c, on) } }
  }
}

/** The month over [under], the chosen day's events, its height between the three [Fold]s. */
@Composable
private fun ColumnScope.FoldingMonth(
  fold: MonthFold, first: DayOfWeek, selected: LocalDate, today: LocalDate, months: PagerState, weeks: PagerState,
  monthOf: (Int) -> YearMonth, weekOf: (Int) -> LocalDate, events: @Composable (LocalDate, LocalDate) -> List<Occurrence>,
  onPick: (LocalDate) -> Unit, onHold: ((LocalDate) -> Unit)?, under: @Composable () -> Unit,
) {
  BoxWithConstraints(Modifier.fillMaxWidth().weight(1f)) {
    val density = LocalDensity.current
    val handle = 24.dp
    val scale = density.fontScale.coerceIn(1f, 1.4f)
    val room = maxHeight - handle - LocalBottomBar.current
    val week = 50.dp * scale
    val half = minOf(300.dp * scale, room * 0.62f).coerceAtLeast(week)
    with(density) { fold.room(maxOf(room, half).toPx(), half.toPx(), week.toPx()) }
    Column(Modifier.fillMaxSize()) {
      Column(Modifier.draggable(rememberDraggableState { fold.drag(it) }, Orientation.Vertical, onDragStopped = { fold.rest(it) })) {
        val tall = Modifier.fillMaxWidth().clipToBounds().layout { m, c ->
          val h = fold.height.roundToInt()
          val p = m.measure(c.copy(minHeight = h, maxHeight = h))
          layout(p.width, h) { p.place(0, 0) }
        }
        if (fold.folded) HorizontalPager(weeks, tall, key = { it }) { page ->
          val w = weekOf(page)
          DaysGrid(listOf(w), null, selected, today, events(w, w.plusDays(6)), { fold.week }, { 0f }, onPick, onHold)
        } else HorizontalPager(months, tall, key = { it }) { page ->
          val month = monthOf(page)
          val rows = remember(month) { weeksOf(month, first) }
          val at = rows.indexOfLast { it <= selected }.coerceAtLeast(0)
          // From half to one week, every row takes a week's height and the chosen one slides to the top.
          // Dots at half, titles well before full: the two never read over each other.
          val titles = { ((fold.opening - 0.35f) / 0.4f).coerceIn(0f, 1f) }
          fun row() = fold.folding.let { t -> if (t == 0f) fold.height / rows.size else fold.half / rows.size * (1 - t) + fold.week * t }
          Box(Modifier.fillMaxSize().clipToBounds()) {
            DaysGrid(rows, month, selected, today, events(rows.first(), rows.last().plusDays(6)), ::row, titles, onPick, onHold, Modifier.layout { m, c ->
              val p = m.measure(Constraints.fixed(c.maxWidth, (row() * rows.size).roundToInt()))
              layout(c.maxWidth, c.maxHeight) { p.place(0, (-at * row() * fold.folding).roundToInt()) }
            })
          }
        }
        val next = stringResource(if (fold.settled == Fold.Full) R.string.calendar_week else R.string.calendar_month)
        Box(
          Modifier.fillMaxWidth().height(handle).clickable(interactionSource = null, indication = null, role = Role.Button) { fold.go(if (fold.settled == Fold.Full) Fold.Half else Fold.Full) }
            .semantics { contentDescription = next },
          contentAlignment = Alignment.Center,
        ) { Box(Modifier.width(36.dp).height(4.dp).background(MaterialTheme.colorScheme.outlineVariant, CircleShape)) }
      }
      Box(Modifier.fillMaxWidth().weight(1f).nestedScroll(fold.nested).graphicsLayer { alpha = 1f - ((fold.opening - 0.6f) / 0.4f).coerceIn(0f, 1f) }) { if (!fold.filled) under() }
    }
  }
}

/** Today, as the date itself on a calendar's leaf. */
@Composable
private fun TodayButton(today: LocalDate, onClick: () -> Unit) {
  val ink = MaterialTheme.colorScheme.onSurface
  val scale = LocalDensity.current.fontScale
  val label = stringResource(R.string.day_today)
  IconButton(onClick = onClick, modifier = Modifier.semantics { contentDescription = label }) {
    Box(Modifier.size(22.dp).border(2.dp, ink, MaterialTheme.shapes.extraSmall), contentAlignment = Alignment.Center) {
      Text(
        today.dayOfMonth.toString(), color = ink, maxLines = 1, modifier = Modifier.clearAndSetSemantics {},
        style = MaterialTheme.typography.labelSmall.tabular.let { it.copy(fontSize = 11.sp / scale, lineHeight = 12.sp / scale, fontWeight = FontWeight.Bold, letterSpacing = 0.sp) },
      )
    }
  }
}

/** How Calendar shows time, and which calendars, behind the current view's own mark. */
@Composable
private fun ViewMenu(view: CalView, onView: (CalView) -> Unit, onCalendars: () -> Unit) {
  var open by remember { mutableStateOf(false) }
  Box {
    BarButton(view.icon, stringResource(R.string.calendar_view), { open = true })
    DropdownMenu(open, { open = false }, shape = MaterialTheme.shapes.large) {
      for (v in CalView.entries) DropdownMenuItem(
        text = { Text(stringResource(v.label), fontWeight = if (v == view) FontWeight.SemiBold else null) },
        leadingIcon = { Icon(painterResource(v.icon), null, Modifier.size(Marks.icon)) },
        trailingIcon = if (v == view) ({ Icon(painterResource(R.drawable.ic_check), null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.primary) }) else null,
        modifier = Modifier.semantics { this.selected = v == view },
        onClick = { open = false; onView(v) },
      )
      HorizontalDivider(Modifier.padding(vertical = Space.x1), color = LocalExtras.current.separator)
      DropdownMenuItem(
        text = { Text(stringResource(R.string.calendar_calendars)) },
        leadingIcon = { Icon(painterResource(R.drawable.ic_list_checks), null, Modifier.size(Marks.icon)) },
        onClick = { open = false; onCalendars() },
      )
    }
  }
}

/**
 * Which calendars show, as iPhone's Calendars sheet lists them: iCloud's (Skykeep's own) first,
 * then each of the phone's other accounts, by account. A tick each; iCloud's shown at first.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun CalendarsSheet(calendars: List<CalendarInfo>, onDismiss: () -> Unit, onShow: (CalendarInfo, Boolean) -> Unit) {
  SkySheet(onDismissRequest = onDismiss) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = Space.x8)) {
      Text(
        stringResource(R.string.calendar_calendars), style = MaterialTheme.typography.titleLarge,
        modifier = Modifier.padding(horizontal = Space.inset).padding(bottom = Space.x2).semantics { heading() },
      )
      if (calendars.isEmpty()) EmptyState(R.drawable.ic_calendar, stringResource(R.string.calendar_none))
      for ((account, group) in calendars.groupBy { if (it.ours) "iCloud" else if (it.id in MADE) stringResource(R.string.calendar_other) else it.account }) {
        GroupLabel(account)
        InsetGroup {
          for (c in group) row {
            ListRow(
              c.name,
              leading = { Box(Modifier.size(Space.x3).background(Color(c.colour), CircleShape)) },
              modifier = Modifier.toggleable(c.shown, role = Role.Checkbox) { onShow(c, it) },
            ) { Checkbox(checked = c.shown, onCheckedChange = null) }
          }
        }
      }
      Spacer(Modifier.height(Space.x4))
    }
  }
}
