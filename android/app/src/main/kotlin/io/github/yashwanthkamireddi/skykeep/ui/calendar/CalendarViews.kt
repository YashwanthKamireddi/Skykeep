package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.content.Context
import android.text.format.DateFormat
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.YearMonth
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.time.temporal.TemporalAdjusters
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The week's first day as this phone is set: Android's regional preference (Settings › System ›
 * Regional preferences), else the language's own, read through ICU as the phone's Calendar does.
 */
fun firstDayOfWeek(): DayOfWeek {
  val icu = android.icu.util.Calendar.getInstance(android.icu.util.ULocale.getDefault()).firstDayOfWeek
  return DayOfWeek.of(((icu + 5) % 7) + 1)
}

fun weekStart(d: LocalDate, first: DayOfWeek): LocalDate = d.with(TemporalAdjusters.previousOrSame(first))

/** A pattern from Android's skeleton, in the language's own order. */
internal fun pattern(skeleton: String, locale: Locale = Locale.getDefault()): DateTimeFormatter =
  DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(locale, skeleton), locale)

/** "December 2026". */
@Composable
@ReadOnlyComposable
internal fun monthTitle(m: YearMonth): String = m.format(pattern("MMMMy", LocalConfiguration.current.locales[0]))

/** An occurrence's day-local start and end, in milliseconds. */
internal fun zoned(ms: Long, zone: ZoneId) = Instant.ofEpochMilli(ms).atZone(zone)

/** The occurrences of [from]..[to] in [calendars], read off the main thread, again on each [generation]. */
@Composable
internal fun rememberOccurrences(source: CalendarSource, from: LocalDate, to: LocalDate, calendars: Set<Long>, generation: Int): List<Occurrence> {
  val got by produceState(emptyList<Occurrence>(), source, from, to, calendars, generation) {
    value = withContext(Dispatchers.IO) { runCatching { source.occurrences(from, to, calendars) }.getOrDefault(emptyList()) }
  }
  return got
}

/**
 * How large a day's number is drawn in a month or a week: with the person's text size, up to
 * 140%, as iOS holds a calendar grid's numbers, so two digits always fit their seventh of the width.
 */
@Composable
@ReadOnlyComposable
internal fun dayNumber(): androidx.compose.ui.text.TextStyle {
  val style = MaterialTheme.typography.bodyLarge.tabular
  val scale = LocalDensity.current.fontScale
  return style.copy(fontSize = style.fontSize * (scale.coerceAtMost(1.4f) / scale))
}

/** The hours' column at a timeline's side, wide enough for "11 PM" at the text sizes it is drawn at. */
@Composable
@ReadOnlyComposable
internal fun timeGutter(): Dp = 56.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.4f)

/** The circle a day's number sits in, as large as the number it holds. */
@Composable
@ReadOnlyComposable
internal fun dayCircle(): Dp = 34.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.4f)

/** Whether [o] happens on [day] (a timed one ending at midnight belongs to the day before). */
internal fun Occurrence.on(day: LocalDate) = day >= firstDay && day <= lastDay

/**
 * A month as iPhone's Calendar draws it: the week's days across the top, each of the month's days
 * a number (today's in the app's red, the one chosen in a filled circle) over up to three dots in
 * its events' colours. Always six rows, so swiping between months never moves what is under it.
 */
@Composable
internal fun MonthGrid(
  month: YearMonth,
  first: DayOfWeek,
  selected: LocalDate,
  today: LocalDate,
  occurrences: List<Occurrence>,
  onPick: (LocalDate) -> Unit,
) {
  val start = weekStart(month.atDay(1), first)
  val accent = MaterialTheme.colorScheme.primary
  val ink = MaterialTheme.colorScheme.onSurface
  val dayLabel = pattern("yMMMMEEEEd", LocalConfiguration.current.locales[0])
  // Each day's colours, by day: built once for the month, not per cell.
  val dots = remember(occurrences, month) {
    val out = HashMap<LocalDate, MutableList<Int>>()
    for (o in occurrences) {
      var d = maxOf(o.firstDay, start)
      val last = minOf(o.lastDay, start.plusDays(41))
      while (d <= last) { out.getOrPut(d) { mutableListOf() }.let { if (it.size < 3) it += o.colour }; d = d.plusDays(1) }
    }
    out
  }
  Column(Modifier.fillMaxWidth().padding(horizontal = Space.x2)) {
    for (week in 0 until 6) {
      Row(Modifier.fillMaxWidth()) {
        for (i in 0 until 7) {
          val day = start.plusDays((week * 7 + i).toLong())
          val inMonth = YearMonth.from(day) == month
          Box(Modifier.weight(1f).heightIn(min = 52.dp), contentAlignment = Alignment.TopCenter) {
            if (inMonth) {
              val chosen = day == selected
              val isToday = day == today
              Column(
                Modifier.fillMaxWidth().clip(MaterialTheme.shapes.small)
                  .clickable(role = Role.Button) { onPick(day) }
                  .semantics { contentDescription = day.format(dayLabel); this.selected = chosen }
                  .padding(vertical = Space.x1),
                horizontalAlignment = Alignment.CenterHorizontally,
              ) {
                Box(
                  Modifier.size(dayCircle()).background(if (chosen) (if (isToday) accent else ink) else Color.Transparent, CircleShape),
                  contentAlignment = Alignment.Center,
                ) {
                  Text(
                    day.dayOfMonth.toString(),
                    style = dayNumber().copy(fontWeight = if (isToday || chosen) FontWeight.SemiBold else FontWeight.Normal),
                    color = when {
                      chosen -> MaterialTheme.colorScheme.surface
                      isToday -> accent
                      else -> ink
                    },
                    maxLines = 1,
                  )
                }
                Row(Modifier.height(8.dp).padding(top = 3.dp), horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                  for (c in dots[day].orEmpty()) Box(Modifier.size(5.dp).background(Color(c), CircleShape))
                }
              }
            }
          }
        }
      }
    }
  }
}

/** The week's day names over the columns, in the phone's language, from its first day. */
@Composable
internal fun WeekdayHeader(first: DayOfWeek, modifier: Modifier = Modifier, leading: Dp = 0.dp) {
  val locale = LocalConfiguration.current.locales[0]
  Row(modifier.fillMaxWidth().padding(start = leading)) {
    for (i in 0 until 7) {
      val d = first.plus(i.toLong())
      Text(
        d.getDisplayName(TextStyle.NARROW_STANDALONE, locale), textAlign = TextAlign.Center,
        style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.weight(1f).semantics { contentDescription = d.getDisplayName(TextStyle.FULL_STANDALONE, locale) },
      )
    }
  }
}

/**
 * A week of days as the day view's strip shows them: each day's number in a circle (today's red,
 * the chosen one filled), tapped to choose it.
 */
@Composable
internal fun WeekStrip(start: LocalDate, selected: LocalDate, today: LocalDate, onPick: (LocalDate) -> Unit) {
  val accent = MaterialTheme.colorScheme.primary
  val ink = MaterialTheme.colorScheme.onSurface
  val dayLabel = pattern("yMMMMEEEEd", LocalConfiguration.current.locales[0])
  Row(Modifier.fillMaxWidth().padding(horizontal = Space.x2)) {
    for (i in 0 until 7) {
      val day = start.plusDays(i.toLong())
      val chosen = day == selected
      val isToday = day == today
      Box(
        Modifier.weight(1f).heightIn(min = 44.dp).clip(MaterialTheme.shapes.small)
          .clickable(role = Role.Button) { onPick(day) }
          .semantics { contentDescription = day.format(dayLabel); this.selected = chosen },
        contentAlignment = Alignment.Center,
      ) {
        Box(Modifier.size(dayCircle()).background(if (chosen) (if (isToday) accent else ink) else Color.Transparent, CircleShape), contentAlignment = Alignment.Center) {
          Text(
            day.dayOfMonth.toString(), maxLines = 1,
            style = dayNumber().copy(fontWeight = if (isToday || chosen) FontWeight.SemiBold else FontWeight.Normal),
            color = if (chosen) MaterialTheme.colorScheme.surface else if (isToday) accent else ink,
          )
        }
      }
    }
  }
}

/** All-day events over a timeline's columns: a tinted chip each, in its calendar's colour. */
@Composable
internal fun AllDayRow(days: List<LocalDate>, occurrences: List<Occurrence>, leading: Dp, onOpen: (Occurrence) -> Unit) {
  val allDay = occurrences.filter { it.allDay }
  if (allDay.isEmpty()) return
  Row(Modifier.fillMaxWidth().padding(start = leading, end = Space.x1, bottom = Space.x1)) {
    for (day in days) {
      Column(Modifier.weight(1f).padding(horizontal = 1.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
        for (o in allDay.filter { it.on(day) }.take(3)) EventChip(o, onOpen, compact = days.size > 1)
      }
    }
  }
}

@Composable
private fun EventChip(o: Occurrence, onOpen: (Occurrence) -> Unit, compact: Boolean) {
  val c = Color(o.colour)
  Text(
    o.title, maxLines = 1, overflow = TextOverflow.Ellipsis,
    style = (if (compact) MaterialTheme.typography.labelSmall else MaterialTheme.typography.labelLarge).let { st ->
      val scale = LocalDensity.current.fontScale
      val k = if (compact) scale.coerceAtMost(1.3f) / scale else 1f
      st.copy(fontSize = st.fontSize * k, lineHeight = st.lineHeight * k)
    },
    color = MaterialTheme.colorScheme.onSurface,
    modifier = Modifier.fillMaxWidth().clip(MaterialTheme.shapes.extraSmall).background(c.copy(alpha = 0.22f))
      .clickable(role = Role.Button) { onOpen(o) }.padding(horizontal = 6.dp, vertical = 3.dp),
  )
}

/** An hour's label on the phone's clock: "09:00" on 24 hours, "9 AM" on 12. */
internal fun hourFormat(context: Context, locale: Locale): DateTimeFormatter =
  pattern(if (DateFormat.is24HourFormat(context)) "Hm" else "ha", locale)

/**
 * A day or a week of hours, as iPhone's Calendar lays a day out: the hours down the side on the
 * phone's clock, each timed event a tinted block in its calendar's colour from its start to its
 * end (events at the same time side by side), and now as a line in the app's red across today.
 * Opens near now (or at 8 AM on another day). A long press on an empty hour makes an event there.
 */
@Composable
internal fun Timeline(
  days: List<LocalDate>,
  occurrences: List<Occurrence>,
  today: LocalDate,
  now: LocalTime,
  onOpen: (Occurrence) -> Unit,
  onCreate: (LocalDate, Int) -> Unit,
  modifier: Modifier = Modifier,
) {
  val context = LocalContext.current
  val locale = LocalConfiguration.current.locales[0]
  val zone = ZoneId.systemDefault()
  val density = LocalDensity.current
  // Taller hours at larger text, so a block still holds its title.
  val hour = 52.dp * density.fontScale.coerceIn(1f, 1.6f)
  val hourPx = with(density) { hour.toPx() }
  val gutter = timeGutter()
  val startHour = if (today in days) (now.hour - 1).coerceIn(0, 16) else 8
  val scroll = rememberScrollState((startHour * hourPx).toInt())
  val line = LocalExtras.current.separator
  val accent = MaterialTheme.colorScheme.primary
  val hours = remember(locale) { hourFormat(context, locale) }
  val timed = occurrences.filter { !it.allDay }
  Box(modifier.fillMaxSize().verticalScroll(scroll)) {
    Box(Modifier.fillMaxWidth().height(hour * 24 + Space.x4)) {
      // The hours and their lines.
      Canvas(Modifier.fillMaxSize().padding(start = gutter)) {
        for (h in 0..24) drawLine(line, Offset(0f, h * hourPx + 8.dp.toPx()), Offset(size.width, h * hourPx + 8.dp.toPx()), 1f)
      }
      for (h in 1 until 24) {
        Text(
          LocalTime.of(h, 0).format(hours), style = MaterialTheme.typography.labelSmall.tabular.let { st -> st.copy(fontSize = st.fontSize * (density.fontScale.coerceAtMost(1.4f) / density.fontScale)) },
          color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.End, maxLines = 1,
          modifier = Modifier.width(gutter - Space.x2).offset { IntOffset(0, (h * hourPx).toInt()) },
        )
      }
      Row(Modifier.fillMaxSize().padding(start = gutter, top = 8.dp)) {
        for (day in days) {
          BoxWithConstraints(
            Modifier.weight(1f).fillMaxHeight().pointerInput(day) {
              detectTapGestures(onLongPress = { at -> onCreate(day, (at.y / hourPx).toInt().coerceIn(0, 23)) })
            },
          ) {
            val width = maxWidth
            val dayStart = day.atStartOfDay(zone).toInstant().toEpochMilli()
            val dayEnd = day.plusDays(1).atStartOfDay(zone).toInstant().toEpochMilli()
            val placed = remember(timed, day) { lanes(timed.filter { it.begin < dayEnd && it.end > dayStart }, dayStart, dayEnd) }
            for (p in placed) {
              val top = (p.from - dayStart) / 60_000f / 60f * hourPx
              val height = maxOf((p.to - p.from) / 60_000f / 60f * hourPx, with(density) { 22.dp.toPx() })
              val w = width / p.lanes
              EventBlock(
                p.o, compact = days.size > 1,
                modifier = Modifier.offset { IntOffset((w * p.lane).roundToPx(), top.toInt()) }
                  .width(w).height(with(density) { height.toDp() }).padding(end = 2.dp, bottom = 1.dp),
                times = "${zoned(p.o.begin, zone).toLocalTime().format(Clock.time(context, locale))}",
              ) { onOpen(p.o) }
            }
            if (day == today) {
              val y = now.toSecondOfDay() / 3600f * hourPx
              Canvas(Modifier.fillMaxWidth().height(10.dp).offset { IntOffset(0, (y - 5.dp.toPx()).toInt()) }) {
                val mid = size.height / 2
                drawLine(accent, Offset(0f, mid), Offset(size.width, mid), 2.dp.toPx())
                drawCircle(accent, 4.dp.toPx(), Offset(0f, mid))
              }
            }
          }
        }
      }
    }
  }
}

private class Placed(val o: Occurrence, val from: Long, val to: Long, var lane: Int = 0, var lanes: Int = 1)

/** Events at overlapping times side by side, each group as wide as it needs, as iOS lays them. */
private fun lanes(list: List<Occurrence>, dayStart: Long, dayEnd: Long): List<Placed> {
  val placed = list.map { Placed(it, maxOf(it.begin, dayStart), minOf(maxOf(it.end, it.begin + 15 * 60_000), dayEnd)) }
    .sortedWith(compareBy({ it.from }, { -it.to }))
  var group = ArrayList<Placed>()
  var groupEnd = Long.MIN_VALUE
  fun close() {
    val n = (group.maxOfOrNull { it.lane } ?: 0) + 1
    group.forEach { it.lanes = n }
    group = ArrayList()
  }
  for (p in placed) {
    if (p.from >= groupEnd && group.isNotEmpty()) close()
    val taken = group.filter { it.to > p.from }.map { it.lane }.toSet()
    p.lane = generateSequence(0) { it + 1 }.first { it !in taken }
    group += p
    groupEnd = maxOf(groupEnd, p.to)
  }
  if (group.isNotEmpty()) close()
  return placed
}

@Composable
private fun EventBlock(o: Occurrence, compact: Boolean, modifier: Modifier, times: String, onClick: () -> Unit) {
  val c = Color(o.colour)
  Box(modifier) {
    Row(
      Modifier.fillMaxSize().clip(MaterialTheme.shapes.extraSmall).background(c.copy(alpha = 0.2f)).clickable(role = Role.Button, onClick = onClick),
    ) {
      Box(Modifier.width(3.dp).fillMaxHeight().background(c))
      Column(Modifier.padding(horizontal = if (compact) 3.dp else 4.dp, vertical = 2.dp)) {
        Text(
          o.title,
          style = (if (compact) MaterialTheme.typography.labelSmall else MaterialTheme.typography.labelMedium).let { st ->
            // A week's narrow columns hold a title only up to 130% text, as iOS's week does.
            val scale = LocalDensity.current.fontScale
            val k = if (compact) scale.coerceAtMost(1.3f) / scale else 1f
            st.copy(fontWeight = FontWeight.SemiBold, fontSize = st.fontSize * k, lineHeight = st.lineHeight * k)
          },
          color = MaterialTheme.colorScheme.onSurface, maxLines = if (compact) 3 else 2, overflow = TextOverflow.Ellipsis,
        )
        if (!compact) {
          Text(
            listOfNotNull(times, o.location).joinToString(" · "), style = MaterialTheme.typography.labelSmall.tabular,
            color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
          )
        }
      }
    }
  }
}

/**
 * One event in a day's list (under the month): its times on the phone's clock (or all-day), a
 * bar in its calendar's colour, its name and place.
 */
@Composable
internal fun EventRow(o: Occurrence, day: LocalDate, allDayText: String, onClick: () -> Unit) {
  val context = LocalContext.current
  val locale = LocalConfiguration.current.locales[0]
  val zone = ZoneId.systemDefault()
  val time = Clock.time(context, locale)
  val (top, bottom) = when {
    o.allDay -> allDayText to null
    else -> {
      val s = zoned(o.begin, zone)
      val e = zoned(o.end, zone)
      (if (s.toLocalDate() < day) null else s.toLocalTime().format(time)) to (if (e.toLocalDate() > day) null else e.toLocalTime().format(time))
    }
  }
  Row(
    Modifier.fillMaxWidth().clickable(onClick = onClick).semantics(mergeDescendants = true) {}
      .heightIn(min = Space.row).padding(horizontal = Space.x4, vertical = 10.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Column(Modifier.width(72.dp * LocalDensity.current.fontScale.coerceIn(1f, 2f))) {
      Text(top ?: allDayText, style = MaterialTheme.typography.bodyMedium.tabular, maxLines = 1)
      bottom?.let { Text(it, style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1) }
    }
    Box(Modifier.width(4.dp).height(36.dp).background(Color(o.colour), MaterialTheme.shapes.extraSmall))
    Spacer(Modifier.width(Space.x3))
    Column(Modifier.weight(1f)) {
      Text(o.title, style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
      o.location?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis) }
    }
  }
}
