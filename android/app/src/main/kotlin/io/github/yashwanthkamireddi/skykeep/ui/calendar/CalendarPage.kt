package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.content.Context
import android.provider.CalendarContract
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Checkbox
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.AttentionBanner
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.BarText
import io.github.yashwanthkamireddi.skykeep.ui.kit.CreateFab
import io.github.yashwanthkamireddi.skykeep.ui.kit.EmptyState
import io.github.yashwanthkamireddi.skykeep.ui.kit.FAB_SPACE
import io.github.yashwanthkamireddi.skykeep.ui.kit.GroupLabel
import io.github.yashwanthkamireddi.skykeep.ui.kit.InsetGroup
import io.github.yashwanthkamireddi.skykeep.ui.kit.ListRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.OnTopTap
import io.github.yashwanthkamireddi.skykeep.ui.kit.PullToSync
import io.github.yashwanthkamireddi.skykeep.ui.kit.RowDivider
import io.github.yashwanthkamireddi.skykeep.ui.kit.SecondaryButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.SkySheet
import io.github.yashwanthkamireddi.skykeep.ui.kit.StatusLine
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.rememberKept
import io.github.yashwanthkamireddi.skykeep.ui.shell.AccountButton
import io.github.yashwanthkamireddi.skykeep.ui.shell.AppAttention
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalOpenBeside
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.ambient
import io.github.yashwanthkamireddi.skykeep.ui.theme.GroupShape
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import java.time.LocalDate
import java.time.LocalTime
import java.time.YearMonth
import java.time.ZoneId
import java.time.temporal.ChronoUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface

/** The calendar's three ways of showing time, as the desktop's and iPad's segmented control has them. */
enum class CalView(val label: Int) { Day(R.string.calendar_day), Week(R.string.calendar_week), Month(R.string.calendar_month) }

/** The page a pager opens on: the period that holds today, with room either side for years. */
private const val CENTER = 5_000

/** Calendar's pages: the calendar itself, an event, an event being edited or made. */
@Composable
fun CalendarPage(engine: AccountInterface, key: Key, nav: Nav) {
  val context = LocalContext.current
  val shell = LocalShell.current
  val given = LocalCalendarSource.current
  val source = given ?: remember(shell?.account) { PhoneCalendar(context, shell?.account) }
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

private fun keptView(context: Context): CalView =
  context.getSharedPreferences("calendar", Context.MODE_PRIVATE).getString("view", null)
    ?.let { n -> CalView.entries.firstOrNull { it.name == n } } ?: CalView.Month

/**
 * Calendar, as iPhone's opens: the month, week or day (as last left), today marked in Calendar's
 * red; swipe for the next or last; Today back to now; the chosen day's events under the month.
 * Everything is read from the phone's Calendar, so it opens at once and works offline; a change
 * shows at once and is sent behind.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun CalendarHome(source: CalendarSource, allowed: Boolean, nav: Nav) {
  val context = LocalContext.current
  val shell = LocalShell.current
  val scope = rememberCoroutineScope()
  val zone = ZoneId.systemDefault()
  // Now, moving on with the minute: the red line, and today at midnight.
  val now by produceState(java.time.LocalDateTime.now(zone)) {
    while (true) { delay(60_000 - System.currentTimeMillis() % 60_000); value = java.time.LocalDateTime.now(zone) }
  }
  val today = now.toLocalDate()
  val anchor = remember { LocalDate.now(zone) }
  val first = remember { firstDayOfWeek() }
  var view by rememberSaveable { mutableStateOf(keptView(context)) }
  LaunchedEffect(view) { context.getSharedPreferences("calendar", Context.MODE_PRIVATE).edit().putString("view", view.name).apply() }
  var selectedDay by rememberSaveable { mutableLongStateOf(anchor.toEpochDay()) }
  val selected = LocalDate.ofEpochDay(selectedDay)
  fun pick(d: LocalDate) { selectedDay = d.toEpochDay() }
  val generation = rememberGeneration(source, allowed)
  var calendars by rememberKept("calendar.calendars") { emptyList<CalendarInfo>() }
  LaunchedEffect(generation, allowed) {
    if (allowed) calendars = withContext(Dispatchers.IO) { runCatching { source.calendars() }.getOrDefault(emptyList()) }
  }
  val shown = remember(calendars) { calendars.filter { it.shown }.map { it.id }.toSet() }
  var choosing by remember { mutableStateOf(false) }
  val writable = calendars.any { it.writable }
  val opened = LocalOpenBeside.current
  fun open(o: Occurrence) = nav.push(Key.CalendarEvent(o.eventId, o.begin, o.end))
  fun create(day: LocalDate, hour: Int? = null) = nav.push(Key.EventEdit(day = day.toEpochDay(), hour = hour, ask = System.nanoTime()))

  // The pagers, each period a page counted from the one that holds today.
  val monthPager = rememberPagerState(CENTER + ChronoUnit.MONTHS.between(YearMonth.from(anchor), YearMonth.from(selected)).toInt()) { CENTER * 2 }
  val weekPager = rememberPagerState(CENTER + ChronoUnit.WEEKS.between(weekStart(anchor, first), weekStart(selected, first)).toInt()) { CENTER * 2 }
  val dayPager = rememberPagerState(CENTER + ChronoUnit.DAYS.between(anchor, selected).toInt()) { CENTER * 2 }
  fun monthOf(page: Int) = YearMonth.from(anchor).plusMonths((page - CENTER).toLong())
  fun weekOf(page: Int) = weekStart(anchor, first).plusWeeks((page - CENTER).toLong())
  fun dayOf(page: Int) = anchor.plusDays((page - CENTER).toLong())
  fun monthPage(d: LocalDate) = CENTER + ChronoUnit.MONTHS.between(YearMonth.from(anchor), YearMonth.from(d)).toInt()
  fun weekPage(d: LocalDate) = CENTER + ChronoUnit.WEEKS.between(weekStart(anchor, first), weekStart(d, first)).toInt()
  fun dayPage(d: LocalDate) = CENTER + ChronoUnit.DAYS.between(anchor, d).toInt()

  // The chosen day leads; each pager follows it, and a swipe to another period chooses in it
  // (the month's first day, or today in today's month; the same weekday a week on).
  LaunchedEffect(selectedDay, view) {
    suspend fun follow(p: PagerState, page: Int) { if (p.currentPage != page) { if (kotlin.math.abs(p.currentPage - page) > 2) p.scrollToPage(page) else p.animateScrollToPage(page) } }
    when (view) {
      CalView.Month -> follow(monthPager, monthPage(selected))
      CalView.Week -> follow(weekPager, weekPage(selected))
      CalView.Day -> { follow(dayPager, dayPage(selected)); follow(weekPager, weekPage(selected)) }
    }
  }
  LaunchedEffect(monthPager) {
    snapshotFlow { monthPager.settledPage }.distinctUntilChanged().drop(1).collect { page ->
      val m = monthOf(page)
      if (YearMonth.from(LocalDate.ofEpochDay(selectedDay)) != m) pick(if (YearMonth.from(LocalDate.now(zone)) == m) LocalDate.now(zone) else m.atDay(1))
    }
  }
  LaunchedEffect(weekPager) {
    snapshotFlow { weekPager.settledPage }.distinctUntilChanged().drop(1).collect { page ->
      val w = weekOf(page)
      val d = LocalDate.ofEpochDay(selectedDay)
      if (weekStart(d, first) != w) pick(w.plusDays(ChronoUnit.DAYS.between(weekStart(d, first), d)))
    }
  }
  LaunchedEffect(dayPager) {
    snapshotFlow { dayPager.settledPage }.distinctUntilChanged().drop(1).collect { page ->
      if (dayOf(page) != LocalDate.ofEpochDay(selectedDay)) pick(dayOf(page))
    }
  }
  OnTopTap { pick(LocalDate.now(zone)) }

  val ambient = ambient(CalendarContract.AUTHORITY)
  Box(Modifier.fillMaxSize()) {
    PullToSync(if (view == CalView.Month) CalendarContract.AUTHORITY else null) {
      Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))) {
        // The period's name large at the top, as iPhone's Calendar heads it, with the sync's line.
        Row(Modifier.fillMaxWidth().heightIn(min = 64.dp).padding(start = Space.inset, end = Space.x1), verticalAlignment = Alignment.CenterVertically) {
          Column(Modifier.weight(1f)) {
            // The month alone in this year, as iPhone's Calendar heads it; with its year in another.
            val month = YearMonth.from(selected)
            Text(
              if (month.year == today.year) month.month.getDisplayName(java.time.format.TextStyle.FULL_STANDALONE, androidx.compose.ui.platform.LocalConfiguration.current.locales[0]).replaceFirstChar { it.titlecase() }
              else monthTitle(month),
              style = MaterialTheme.typography.headlineLarge, maxLines = 1,
              overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() },
            )
            ambient?.let { StatusLine(it.first, tone = it.second, maxLines = 1) }
          }
          BarText(stringResource(R.string.day_today), { pick(LocalDate.now(zone)) })
          AccountButton()
        }
        if (!allowed) {
          AttentionBanner(stringResource(R.string.main_allow_access), Modifier.padding(Space.page)) {
            shell?.let { SecondaryButton(stringResource(R.string.action_allow), it.access.ask) }
          }
          return@Column
        }
        AppAttention(CalendarContract.AUTHORITY, "calendar", Modifier.padding(horizontal = Space.page).padding(bottom = Space.x2))
        Row(Modifier.fillMaxWidth().padding(start = Space.page, end = Space.x1, top = Space.x2, bottom = Space.x2), verticalAlignment = Alignment.CenterVertically) {
        SingleChoiceSegmentedButtonRow(Modifier.weight(1f)) {
          CalView.entries.forEachIndexed { i, v ->
            SegmentedButton(
              selected = view == v, onClick = { view = v },
              shape = SegmentedButtonDefaults.itemShape(i, CalView.entries.size),
              icon = {},
            ) {
              val style = MaterialTheme.typography.labelLarge.copy(color = MaterialTheme.colorScheme.onSurface)
              androidx.compose.foundation.text.BasicText(
                stringResource(v.label), maxLines = 1, style = style,
                autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = style.fontSize * 0.6f, maxFontSize = style.fontSize),
              )
            }
          }
        }
          BarButton(R.drawable.ic_calendar, stringResource(R.string.calendar_calendars), { choosing = true })
        }
        when (view) {
          CalView.Month -> {
            WeekdayHeader(first, Modifier.padding(horizontal = Space.x2, vertical = Space.x1))
            HorizontalPager(monthPager, Modifier.fillMaxWidth(), key = { it }) { page ->
              val m = monthOf(page)
              val start = weekStart(m.atDay(1), first)
              val occ = rememberOccurrences(source, start, start.plusDays(41), shown, generation)
              MonthGrid(m, first, selected, today, occ, ::pick)
            }
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant, thickness = 1.dp)
            val dayEvents = rememberOccurrences(source, selected, selected, shown, generation)
              .filter { it.on(selected) }.sortedWith(compareBy({ !it.allDay }, { it.begin }))
            val dayName = selected.format(pattern("MMMMEEEEd", androidx.compose.ui.platform.LocalConfiguration.current.locales[0]))
            LazyColumn(
              Modifier.fillMaxSize(),
              contentPadding = PaddingValues(start = Space.page, end = Space.page, top = Space.x3, bottom = LocalBottomBar.current + FAB_SPACE + Space.x6),
            ) {
              item(key = "day") {
                Text(dayName, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(start = Space.x1, bottom = Space.x2).semantics { heading() })
              }
              if (dayEvents.isEmpty()) item(key = "none") {
                Text(
                  stringResource(R.string.calendar_no_events), style = MaterialTheme.typography.bodyLarge,
                  color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = Space.x1, top = Space.x2),
                )
              } else item(key = "events") {
                androidx.compose.material3.Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = GroupShape, modifier = Modifier.fillMaxWidth()) {
                  Column {
                    dayEvents.forEachIndexed { i, o ->
                      Box(Modifier.background(if (opened == Key.CalendarEvent(o.eventId, o.begin, o.end)) MaterialTheme.colorScheme.primary.copy(alpha = 0.16f) else Color.Transparent)) {
                        EventRow(o, selected, stringResource(R.string.calendar_all_day)) { open(o) }
                      }
                      if (i < dayEvents.lastIndex) RowDivider(Space.x4 + 88.dp)
                    }
                  }
                }
              }
            }
          }
          CalView.Week -> {
            HorizontalPager(weekPager, Modifier.fillMaxSize(), key = { it }) { page ->
              val start = weekOf(page)
              val days = (0L until 7L).map { start.plusDays(it) }
              val occ = rememberOccurrences(source, start, start.plusDays(6), shown, generation)
              Column(Modifier.fillMaxSize()) {
                WeekdayHeader(first, leading = timeGutter())
                WeekStrip(start, selected, today) { pick(it); view = CalView.Day }
                AllDayRow(days, occ, timeGutter(), ::open)
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant, thickness = 1.dp)
                Timeline(days, occ, today, now.toLocalTime(), ::open, { d, h -> if (writable) create(d, h) }, Modifier.padding(bottom = LocalBottomBar.current))
              }
            }
          }
          CalView.Day -> {
            WeekdayHeader(first, Modifier.padding(horizontal = Space.x2))
            HorizontalPager(weekPager, Modifier.fillMaxWidth(), key = { it }) { page -> WeekStrip(weekOf(page), selected, today, ::pick) }
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant, thickness = 1.dp)
            HorizontalPager(dayPager, Modifier.fillMaxSize(), key = { it }) { page ->
              val day = dayOf(page)
              val occ = rememberOccurrences(source, day, day, shown, generation).filter { it.on(day) }
              Column(Modifier.fillMaxSize()) {
                Text(
                  day.format(pattern("yMMMMEEEEd", androidx.compose.ui.platform.LocalConfiguration.current.locales[0])),
                  style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(horizontal = Space.inset, vertical = Space.x2).semantics { heading() },
                )
                AllDayRow(listOf(day), occ, timeGutter(), ::open)
                Timeline(listOf(day), occ, today, now.toLocalTime(), ::open, { d, h -> if (writable) create(d, h) }, Modifier.padding(bottom = LocalBottomBar.current))
              }
            }
          }
        }
      }
    }
    if (allowed && writable && opened !is Key.EventEdit) {
      CreateFab(R.drawable.ic_add, stringResource(R.string.calendar_new_event), { create(selected) }, Modifier.align(Alignment.BottomEnd))
    }
  }

  if (choosing) CalendarsSheet(calendars, onDismiss = { choosing = false }) { c, on ->
    calendars = calendars.map { if (it.id == c.id) it.copy(shown = on) else it }
    scope.launch(Dispatchers.IO) { runCatching { source.show(c, on) } }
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
      for ((account, group) in calendars.groupBy { if (it.ours) null else it.account }) {
        GroupLabel(account ?: "iCloud")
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
