package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.text.format.DateFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import java.time.DayOfWeek
import java.time.Instant
import java.time.LocalDate
import java.time.YearMonth
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.time.temporal.TemporalAdjusters
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.coroutines.runInterruptible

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

/** Tells one occurrence from another, in a list's keys and on the screen. */
internal val Occurrence.key get() = "$kind:${ref ?: eventId}:$begin"

/**
 * The occurrences of [from]..[to] in [calendars], read off the main thread, again on each
 * [generation]. Birthdays, holidays and reminders each come when they are ready: the first read
 * of the holidays waits on the network, and the events never wait for it.
 */
@Composable
internal fun rememberOccurrences(source: CalendarSource, from: LocalDate, to: LocalDate, calendars: Set<Long>, generation: Int): List<Occurrence> {
  val parts = remember(source) { mutableStateMapOf<Long, List<Occurrence>>() }
  LaunchedEffect(source, from, to, calendars, generation) {
    fun read(part: Long, of: Set<Long>) = launch {
      parts[part] = if (of.isEmpty()) emptyList() else try {
        runInterruptible(Dispatchers.IO) { source.occurrences(from, to, of) }
      } catch (x: CancellationException) { throw x } catch (_: Exception) { emptyList() }
    }
    read(0, calendars.filterTo(HashSet()) { it >= 0 })
    for (id in MADE) read(id, if (id in calendars) setOf(id) else emptySet())
  }
  val all by remember(source) { derivedStateOf { parts.values.flatten().sortedBy { it.begin } } }
  return all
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
 * Days across the top of their columns or, in the day view, a week to choose from: each day's name
 * over its number, today's in the app's red, the chosen one in a filled circle.
 */
@Composable
internal fun DayHeads(days: List<LocalDate>, selected: LocalDate?, today: LocalDate, modifier: Modifier = Modifier, onPick: (LocalDate) -> Unit) {
  val locale = LocalConfiguration.current.locales[0]
  val accent = MaterialTheme.colorScheme.primary
  val ink = MaterialTheme.colorScheme.onSurface
  val label = pattern("yMMMMEEEEd", locale)
  Row(modifier.fillMaxWidth()) {
    for (day in days) {
      val chosen = day == selected
      val isToday = day == today
      Column(
        Modifier.weight(1f).clip(MaterialTheme.shapes.small).clickable(role = Role.Button) { onPick(day) }
          .clearAndSetSemantics { contentDescription = day.format(label); this.selected = chosen; role = Role.Button; onClick { onPick(day); true } }
          .padding(vertical = Space.x1),
        horizontalAlignment = Alignment.CenterHorizontally,
      ) {
        Text(
          day.dayOfWeek.getDisplayName(if (days.size > 3) TextStyle.NARROW_STANDALONE else TextStyle.SHORT_STANDALONE, locale), maxLines = 1,
          style = MaterialTheme.typography.labelMedium, color = if (isToday) accent else MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Box(Modifier.size(dayCircle()).background(if (isToday && (chosen || selected == null)) accent else if (chosen) ink else Color.Transparent, CircleShape), contentAlignment = Alignment.Center) {
          Text(
            day.dayOfMonth.toString(), maxLines = 1,
            style = dayNumber().copy(fontWeight = if (isToday || chosen) FontWeight.SemiBold else FontWeight.Normal),
            color = if (chosen || (isToday && selected == null)) MaterialTheme.colorScheme.surface else if (isToday) accent else ink,
          )
        }
      }
    }
  }
}

/** Whether it is shown over the hours, not among them: an all-day event, or one a day long or more. */
internal val Occurrence.whole get() = allDay || end - begin >= 24 * 3_600_000L

/**
 * The all-day events over their columns, one running over several days unbroken. More than fit
 * wait behind "+2", which opens them all.
 */
@Composable
internal fun AllDayRow(days: List<LocalDate>, occurrences: List<Occurrence>, onOpen: (Occurrence) -> Unit) {
  val spans = remember(days, occurrences) { spansOf(days.first(), occurrences.filter { it.whole }, days.size) }
  if (spans.isEmpty()) return
  var all by remember(days) { mutableStateOf(false) }
  val count = spans.maxOf { it.line } + 1
  val fold = count > 3 && !all
  val shown = if (fold) 2 else count
  val scale = LocalDensity.current.fontScale
  val style = MaterialTheme.typography.labelMedium.let { it.copy(fontSize = it.fontSize * (scale.coerceAtMost(1.4f) / scale), lineHeight = it.lineHeight * (scale.coerceAtMost(1.4f) / scale), letterSpacing = it.letterSpacing * 0) }
  val tall = 24.dp * scale.coerceIn(1f, 1.4f)
  Row(Modifier.fillMaxWidth().padding(end = Space.x1, bottom = Space.x1), verticalAlignment = Alignment.Bottom) {
    Box(Modifier.width(timeGutter()).padding(end = Space.x2), contentAlignment = Alignment.CenterEnd) {
      if (count > 3) Text(
        if (fold) "+${spans.count { it.line >= shown }}" else "–", style = style.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.clip(MaterialTheme.shapes.small).clickable(role = Role.Button) { all = !all }.padding(horizontal = Space.x2, vertical = Space.x1),
      )
    }
    BoxWithConstraints(Modifier.weight(1f).height(tall * shown)) {
      val cell = maxWidth / days.size
      for (span in spans.filter { it.line < shown }) {
        val c = Color(span.o.colour)
        Row(
          Modifier.offset(x = cell * span.from, y = tall * span.line).width(cell * (span.to - span.from + 1)).height(tall).padding(1.dp)
            .clip(MaterialTheme.shapes.extraSmall).background(c.copy(alpha = 0.24f)).clickable(role = Role.Button) { onOpen(span.o) },
          verticalAlignment = Alignment.CenterVertically,
        ) {
          if (span.o.kind == Kind.Reminder) Ring(c, 10.dp, Modifier.padding(start = Space.x1))
          Text(span.o.title, style = style, maxLines = 1, softWrap = false, overflow = TextOverflow.Clip, modifier = Modifier.padding(horizontal = 6.dp))
        }
      }
    }
  }
}

/** An open reminder's circle, in its list's colour, where it is too small to tick. */
@Composable
internal fun Ring(colour: Color, size: Dp, modifier: Modifier = Modifier) {
  Box(modifier.size(size).border(1.5.dp, colour, CircleShape))
}
