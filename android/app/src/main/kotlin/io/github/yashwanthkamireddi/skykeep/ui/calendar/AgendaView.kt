package io.github.yashwanthkamireddi.skykeep.ui.calendar

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.FAB_SPACE
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.YearMonth
import java.time.ZoneId
import java.time.format.TextStyle
import kotlinx.coroutines.flow.distinctUntilChanged

/** A day's events in the order they are read: the all-day ones, then by time. */
internal fun List<Occurrence>.of(day: LocalDate) = filter { it.on(day) }.sortedWith(compareBy({ !it.allDay }, { it.begin }, { it.title }))

/** What the cards of a list answer to, and which of them is open or just ticked. */
internal class Cards(
  val isOpen: (Occurrence) -> Boolean,
  val open: (Occurrence) -> Unit,
  val ticked: (Occurrence) -> Boolean,
  val tick: (Occurrence) -> Unit,
)

/**
 * One event in a list: a card on its calendar's colour, its title first and its time and place
 * under it. One already over is quieter, so what is next stands out.
 */
@Composable
internal fun EventCard(o: Occurrence, day: LocalDate, now: LocalDateTime, cards: Cards) {
  val context = LocalContext.current
  val locale = LocalConfiguration.current.locales[0]
  val zone = ZoneId.systemDefault()
  val time = Clock.time(context, locale)
  val colour = Color(o.colour)
  val s = zoned(o.begin, zone).toLocalDateTime()
  val e = zoned(o.end, zone).toLocalDateTime()
  val whole = o.allDay || (s.toLocalDate() < day && e.toLocalDate() > day)
  val over = if (o.kind == Kind.Reminder) false else if (o.allDay) o.lastDay < now.toLocalDate() else e < now
  val times = when {
    whole -> if (o.kind == Kind.Event) stringResource(R.string.calendar_all_day) else null
    s == e -> s.format(time)
    // A night's event says only the end that falls on this day.
    s.toLocalDate() < day -> stringResource(R.string.calendar_to, e.format(time))
    e.toLocalDate() > day -> stringResource(R.string.calendar_from, s.format(time))
    else -> "${s.format(time)} – ${e.format(time)}"
  }
  Row(
    Modifier.fillMaxWidth().alpha(if (over) 0.6f else 1f).height(IntrinsicSize.Min).heightIn(min = Space.touch)
      .clip(MaterialTheme.shapes.medium).background(colour.copy(alpha = if (cards.isOpen(o)) 0.34f else 0.16f))
      .clickable(enabled = o.kind != Kind.Holiday, role = Role.Button) { cards.open(o) }
      .then(if (o.kind == Kind.Reminder) Modifier else Modifier.semantics(mergeDescendants = true) {}),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (o.kind == Kind.Reminder) Box(Modifier.padding(start = Space.x3)) { io.github.yashwanthkamireddi.skykeep.ui.TickCircle(cards.ticked(o), colour) { cards.tick(o) } }
    else Box(Modifier.width(4.dp).fillMaxHeight().background(colour))
    Column(Modifier.weight(1f).padding(horizontal = Space.x3, vertical = Space.x2), verticalArrangement = Arrangement.Center) {
      Text(o.title, style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.Medium), maxLines = 2, overflow = TextOverflow.Ellipsis)
      val under = listOfNotNull(times, o.location).joinToString(" · ")
      if (under.isNotEmpty()) Text(
        under, style = MaterialTheme.typography.bodyMedium.tabular,
        color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
      )
    }
  }
}

/** The chosen day's events, under the month. */
@Composable
internal fun DayEvents(day: LocalDate, events: List<Occurrence>, now: LocalDateTime, cards: Cards) {
  val locale = LocalConfiguration.current.locales[0]
  LazyColumn(
    Modifier.fillMaxSize(),
    contentPadding = PaddingValues(start = Space.page, end = Space.page, top = Space.x1, bottom = LocalBottomBar.current + FAB_SPACE + Space.x6),
    verticalArrangement = Arrangement.spacedBy(Space.x2),
  ) {
    item(key = "day") {
      Text(
        day.format(pattern("MMMMEEEEd", locale)), style = MaterialTheme.typography.titleMedium,
        modifier = Modifier.padding(start = Space.x1, bottom = Space.x1).semantics { heading() },
      )
    }
    if (events.isEmpty()) item(key = "none") {
      Text(stringResource(R.string.calendar_no_events), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = Space.x1))
    }
    for (o in events) item(key = o.key) { EventCard(o, day, now, cards) }
  }
}

private sealed interface Line {
  data class Month(val month: YearMonth) : Line
  data class Day(val day: LocalDate, val events: List<Occurrence>) : Line
}

/** The list opens a while back and well ahead, and reads on as either end comes near. */
private const val BACK = 60L
private const val AHEAD = 180L

/**
 * Everything coming up, day by day, as iPhone's list: each day's date at the side, its events
 * beside it, the months between them. Days with nothing are left out, but for today. [onDay] hears
 * the day at the top, so the page's title and the other views follow the list.
 */
@Composable
internal fun Agenda(
  source: CalendarSource,
  calendars: Set<Long>,
  generation: Int,
  start: LocalDate,
  now: LocalDateTime,
  jump: Int,
  cards: Cards,
  onCreate: (LocalDate) -> Unit,
  onDay: (LocalDate) -> Unit,
) {
  val today = now.toLocalDate()
  var from by rememberSaveable { mutableLongStateOf(start.minusDays(BACK).toEpochDay()) }
  var to by rememberSaveable { mutableLongStateOf(start.plusDays(AHEAD).toEpochDay()) }
  val occurrences = rememberOccurrences(source, LocalDate.ofEpochDay(from), LocalDate.ofEpochDay(to), calendars, generation)
  val lines = remember(occurrences, today) {
    val days = java.util.TreeMap<LocalDate, MutableList<Occurrence>>()
    days[today] = mutableListOf()
    for (o in occurrences) {
      var d = maxOf(o.firstDay, LocalDate.ofEpochDay(from))
      while (d <= minOf(o.lastDay, LocalDate.ofEpochDay(to))) { days.getOrPut(d) { mutableListOf() } += o; d = d.plusDays(1) }
    }
    buildList {
      var month: YearMonth? = null
      for ((day, events) in days) {
        YearMonth.from(day).let { if (it != month) { add(Line.Month(it)); month = it } }
        add(Line.Day(day, events.of(day)))
      }
    }
  }
  val list: LazyListState = rememberLazyListState()
  // On the chosen day (or the next with anything) when it opens, and again on Today. Held there
  // while the days fill in around it, until a finger moves the list.
  val target = remember(jump) { start }
  var moved by remember(jump) { mutableStateOf(false) }
  LaunchedEffect(jump) { list.interactionSource.interactions.collect { if (it is DragInteraction.Start) moved = true } }
  val opened = remember { intArrayOf(jump) }
  LaunchedEffect(jump, lines) {
    if (moved) return@LaunchedEffect
    val at = lines.indexOfFirst { it is Line.Day && it.day >= target }
    if (at < 0) return@LaunchedEffect
    if (opened[0] == jump) list.scrollToItem(at) else { opened[0] = jump; list.animateScrollToItem(at) }
  }
  LaunchedEffect(lines, moved) {
    if (!moved) return@LaunchedEffect
    snapshotFlow { list.firstVisibleItemIndex to (list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) }.distinctUntilChanged().collect { (top, bottom) ->
      (lines.getOrNull(top) ?: return@collect).let { onDay(if (it is Line.Day) it.day else (it as Line.Month).month.atDay(1)) }
      if (bottom > lines.size - 12) to += AHEAD
      if (top < 4) from -= BACK
    }
  }
  val locale = LocalConfiguration.current.locales[0]
  val side = 56.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.4f)
  LazyColumn(
    Modifier.fillMaxSize(), state = list,
    contentPadding = PaddingValues(end = Space.page, top = Space.x1, bottom = LocalBottomBar.current + FAB_SPACE + Space.x6),
  ) {
    for (line in lines) when (line) {
      is Line.Month -> item(key = line.month.toString(), contentType = "month") {
        Text(
          monthTitle(line.month), style = MaterialTheme.typography.titleLarge,
          modifier = Modifier.padding(start = Space.inset, top = Space.x5, bottom = Space.x2).semantics { heading() },
        )
      }
      is Line.Day -> item(key = line.day.toEpochDay(), contentType = "day") {
        val isToday = line.day == today
        Row(Modifier.fillMaxWidth().padding(vertical = 6.dp)) {
          Column(
            Modifier.width(side + Space.x2).clip(MaterialTheme.shapes.small).clickable(role = Role.Button) { onCreate(line.day) }
              .semantics(mergeDescendants = true) {},
            horizontalAlignment = Alignment.CenterHorizontally,
          ) {
            Text(
              line.day.dayOfWeek.getDisplayName(TextStyle.SHORT_STANDALONE, locale), style = MaterialTheme.typography.labelMedium, maxLines = 1,
              color = if (isToday) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Box(Modifier.size(dayCircle()).background(if (isToday) MaterialTheme.colorScheme.primary else Color.Transparent, CircleShape), contentAlignment = Alignment.Center) {
              Text(
                line.day.dayOfMonth.toString(), style = MaterialTheme.typography.titleMedium.tabular, maxLines = 1,
                color = if (isToday) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurface,
              )
            }
          }
          Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (line.events.isEmpty()) Box(Modifier.heightIn(min = Space.touch), contentAlignment = Alignment.CenterStart) {
              Text(stringResource(R.string.calendar_no_events), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            for (o in line.events) EventCard(o, line.day, now, cards)
          }
        }
      }
    }
  }
}
