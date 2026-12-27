package io.github.yashwanthkamireddi.skykeep.ui.calendar

import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.animate
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.temporal.ChronoUnit
import kotlin.math.abs
import kotlin.math.floor
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** How much of the screen the month takes: all of it, half with the day's events under it, or one week. */
enum class Fold { Full, Half, Week }

/**
 * The month's height as it is dragged between its three sizes. Read only while laying out and
 * drawing, so a drag never recomposes the grid. [settled] is the size it rests at, or is going to.
 */
@Stable
class MonthFold(start: Fold, private val scope: CoroutineScope, private val spec: FiniteAnimationSpec<Float>) {
  private var at by mutableFloatStateOf(0f)
  private var moving by mutableStateOf<Job?>(null)
  var full = 0f; private set
  var half = 0f; private set
  var week = 0f; private set
  var settled by mutableStateOf(start); private set
  /** At one week and still: the week's own pager takes the grid's place. */
  val folded get() = settled == Fold.Week && moving == null && at <= week + 0.5f
  val height get() = at
  /** Filling the page and still: nothing of the day's list shows. */
  val filled get() = settled == Fold.Full && moving == null && at >= full - 0.5f
  /** How far from half to full, 0 to 1. */
  val opening get() = if (full <= half) 0f else ((at - half) / (full - half)).coerceIn(0f, 1f)
  /** How far from half to one week, 0 to 1. */
  val folding get() = if (half <= week) 0f else ((half - at) / (half - week)).coerceIn(0f, 1f)

  private fun of(f: Fold) = when (f) { Fold.Full -> full; Fold.Half -> half; Fold.Week -> week }

  /** The three sizes for the room there is now (the first time, a turned phone). */
  fun room(full: Float, half: Float, week: Float) {
    if (this.full == full && this.half == half && this.week == week) return
    this.full = full; this.half = half; this.week = week
    moving?.cancel(); moving = null
    at = of(settled)
  }

  fun go(to: Fold, velocity: Float = 0f) {
    settled = to
    moving?.cancel()
    moving = scope.launch {
      animate(at, of(to), velocity, spec) { v, _ -> at = v }
      moving = null
    }
  }

  /** Moves by [dy], answering how much of it was used. */
  fun drag(dy: Float): Float {
    val next = (at + dy).coerceIn(week, full)
    val used = next - at
    if (used != 0f) { moving?.cancel(); moving = null; at = next }
    return used
  }

  /** Rests at the nearest size, or the next one the way it was thrown. */
  fun rest(velocity: Float) {
    val sizes = listOf(Fold.Week, Fold.Half, Fold.Full)
    val now = at
    val to = when {
      velocity > THROW -> sizes.firstOrNull { of(it) > now + 1f } ?: Fold.Full
      velocity < -THROW -> sizes.lastOrNull { of(it) < now - 1f } ?: Fold.Week
      else -> sizes.minBy { abs(of(it) - now) }
    }
    go(to, velocity)
  }

  /** The list under the month moves the month first: up folds it, down past the list's top opens it. */
  val nested = object : NestedScrollConnection {
    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset =
      if (available.y < 0 && source == NestedScrollSource.UserInput) Offset(0f, drag(available.y)) else Offset.Zero

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset =
      if (available.y > 0 && source == NestedScrollSource.UserInput) Offset(0f, drag(available.y)) else Offset.Zero

    override suspend fun onPreFling(available: Velocity): Velocity {
      if (abs(at - of(settled)) < 1f) return Velocity.Zero
      rest(available.y)
      return available
    }
  }

  private companion object { const val THROW = 600f }
}

/** An event's run of days in one week of the grid, on its own line. */
internal class Span(val o: Occurrence, val from: Int, val to: Int, val line: Int)

/**
 * A week's events laid on lines, as Apple's month lays them: longest and all-day first, so a trip
 * runs unbroken over the days it takes and the timed events fill in under it.
 */
internal fun spansOf(week: LocalDate, occurrences: List<Occurrence>, days: Int = 7): List<Span> {
  val end = week.plusDays(days - 1L)
  val lines = ArrayList<BooleanArray>()
  return occurrences.filter { it.firstDay <= end && it.lastDay >= week }
    .sortedWith(compareBy({ -ChronoUnit.DAYS.between(it.firstDay, it.lastDay) }, { !it.allDay }, { it.begin }, { it.title }))
    .map { o ->
      val from = ChronoUnit.DAYS.between(week, maxOf(o.firstDay, week)).toInt()
      val to = ChronoUnit.DAYS.between(week, minOf(o.lastDay, end)).toInt()
      var line = lines.indexOfFirst { taken -> (from..to).none { taken[it] } }
      if (line < 0) { line = lines.size; lines += BooleanArray(days) }
      for (i in from..to) lines[line][i] = true
      Span(o, from, to, line)
    }
}

/** The weeks a month's grid shows, by each week's first day: as many as the month touches. */
internal fun weeksOf(month: YearMonth, first: DayOfWeek): List<LocalDate> {
  val start = weekStart(month.atDay(1), first)
  val end = month.atEndOfMonth()
  return generateSequence(start) { it.plusWeeks(1) }.takeWhile { it <= end }.toList()
}

private class GridStyles(
  val number: TextStyle, val bold: TextStyle, val event: TextStyle, val more: TextStyle,
  val ink: Color, val quiet: Color, val accent: Color, val surface: Color, val line: Color,
)

@Composable
private fun gridStyles(): GridStyles {
  val scheme = MaterialTheme.colorScheme
  val scale = LocalDensity.current.fontScale
  // Titles in a seventh of the width: with the person's text up to 130%, as iOS holds them.
  val small = MaterialTheme.typography.labelSmall.let { it.copy(fontSize = it.fontSize * (scale.coerceAtMost(1.3f) / scale), lineHeight = it.lineHeight * (scale.coerceAtMost(1.3f) / scale), letterSpacing = it.letterSpacing * 0) }
  return GridStyles(
    number = dayNumber(), bold = dayNumber().copy(fontWeight = FontWeight.SemiBold),
    event = small.copy(fontWeight = FontWeight.Medium), more = small.tabular,
    ink = scheme.onSurface, quiet = scheme.onSurfaceVariant, accent = scheme.primary, surface = scheme.surface, line = LocalExtras.current.separator,
  )
}

/**
 * The weeks' days with their events. Tall, each event is its title on its calendar's colour, one
 * running over several days unbroken, with "+2" where more don't fit; short, up to three dots.
 * One drawing whose rows follow [rowHeight], so it folds and opens under the finger. Tapping a day
 * chooses it; holding one makes an event there.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun DaysGrid(
  weeks: List<LocalDate>,
  month: YearMonth?,
  selected: LocalDate,
  today: LocalDate,
  occurrences: List<Occurrence>,
  rowHeight: () -> Float,
  /** Titles (1), dots (0), or passing from one to the other. */
  titles: () -> Float,
  onPick: (LocalDate) -> Unit,
  onHold: ((LocalDate) -> Unit)?,
  modifier: Modifier = Modifier,
) {
  val styles = gridStyles()
  val measurer = rememberTextMeasurer(cacheSize = 256)
  val haptic = LocalHapticFeedback.current
  val label = pattern("yMMMMEEEEd", LocalConfiguration.current.locales[0])
  val spans = remember(weeks, occurrences) { weeks.map { spansOf(it, occurrences) } }
  Box(modifier.fillMaxSize()) {
    Canvas(Modifier.fillMaxSize()) {
      val row = rowHeight()
      weeks.forEachIndexed { i, week -> drawWeek(week, spans[i], i * row, row, month, selected, today, styles, measurer, titles()) }
    }
    Column(Modifier.fillMaxSize()) {
      weeks.forEachIndexed { i, week ->
        Row(Modifier.fillMaxWidth().weight(1f)) {
          for (c in 0 until 7) {
            val day = week.plusDays(c.toLong())
            val said = remember(day, spans[i], label) {
              (listOf(day.format(label)) + spans[i].filter { c in it.from..it.to }.map { it.o.title }).joinToString(", ")
            }
            Box(
              Modifier.weight(1f).fillMaxHeight()
                .combinedClickable(
                  role = Role.Button, onClick = { onPick(day) },
                  onLongClick = onHold?.let { { haptic.performHapticFeedback(HapticFeedbackType.LongPress); it(day) } },
                )
                .semantics { contentDescription = said; this.selected = day == selected },
            )
          }
        }
      }
    }
  }
}

private fun DrawScope.drawWeek(
  week: LocalDate, spans: List<Span>, top: Float, row: Float, month: YearMonth?, selected: LocalDate, today: LocalDate,
  s: GridStyles, measurer: TextMeasurer, titled: Float,
) {
  val cell = size.width / 7
  val circle = 30.dp.toPx() * fontScale.coerceIn(1f, 1.4f)
  val head = 3.dp.toPx() + circle
  val lineHeight = 17.dp.toPx() * fontScale.coerceIn(1f, 1.3f)
  if (titled > 0f) drawLine(s.line.copy(alpha = s.line.alpha * titled), Offset(0f, top), Offset(size.width, top), 1f)
  for (c in 0 until 7) {
    val day = week.plusDays(c.toLong())
    val outside = month != null && YearMonth.from(day) != month
    val chosen = day == selected && !outside
    val isToday = day == today && !outside
    val centre = Offset(cell * (c + 0.5f), top + 3.dp.toPx() + circle / 2)
    if (chosen || isToday) drawCircle(if (isToday) s.accent else s.ink, circle / 2, centre, alpha = if (chosen || titled > 0f) 1f else 0.14f)
    val filled = chosen || (isToday && titled > 0f)
    val colour = when { filled -> s.surface; isToday -> s.accent; outside -> s.quiet.copy(alpha = 0.45f); day.dayOfWeek >= DayOfWeek.SATURDAY -> s.quiet; else -> s.ink }
    val number = measurer.measure(day.dayOfMonth.toString(), if (chosen || isToday) s.bold else s.number, maxLines = 1, softWrap = false)
    drawText(number, colour, Offset(centre.x - number.size.width / 2f, centre.y - number.size.height / 2f))
    if (titled < 1f) {
      val dots = spans.filter { c in it.from..it.to }.map { it.o.colour }.distinct().take(3)
      val r = 2.5.dp.toPx(); val gap = 8.dp.toPx()
      dots.forEachIndexed { i, colourOf ->
        drawCircle(Color(colourOf), r, Offset(centre.x + (i - (dots.size - 1) / 2f) * gap, top + head + 6.dp.toPx()), alpha = (1f - titled) * if (outside) 0.4f else 1f)
      }
    }
  }
  if (titled == 0f) return
  // How many lines fit, and the days with more than that: their last line says how many more.
  val lines = floor((row - head - 4.dp.toPx()) / lineHeight).toInt().coerceAtLeast(1)
  val over = BooleanArray(7) { c -> spans.any { c in it.from..it.to && it.line >= lines } }
  fun shows(span: Span) = span.line < lines - 1 || (span.line == lines - 1 && (span.from..span.to).none { over[it] })
  val gap = 1.5.dp.toPx()
  for (span in spans) {
    if (!shows(span)) continue
    val x = span.from * cell + gap
    val w = (span.to - span.from + 1) * cell - gap * 2
    val y = top + head + 3.dp.toPx() + span.line * lineHeight
    val h = lineHeight - gap
    val dim = titled * if (month != null && YearMonth.from(week.plusDays(span.to.toLong())) != month && YearMonth.from(week.plusDays(span.from.toLong())) != month) 0.4f else 1f
    val colour = Color(span.o.colour)
    val solid = (span.o.allDay || span.to > span.from) && span.o.kind != Kind.Reminder
    val corner = CornerRadius(4.dp.toPx())
    if (solid) drawRoundRect(colour, Offset(x, y), Size(w, h), corner, alpha = 0.26f * dim)
    else if (span.o.kind == Kind.Reminder) drawCircle(colour, 3.dp.toPx(), Offset(x + 4.dp.toPx(), y + h / 2), alpha = dim, style = Stroke(1.25.dp.toPx()))
    else drawRoundRect(colour, Offset(x + gap, y + 2.dp.toPx()), Size(2.5.dp.toPx(), h - 4.dp.toPx()), CornerRadius(2.dp.toPx()), alpha = dim)
    val left = if (solid) 4.dp.toPx() else if (span.o.kind == Kind.Reminder) 9.dp.toPx() else 6.dp.toPx()
    val room = (w - left).toInt()
    if (room <= 0) continue
    val title = measurer.measure(span.o.title, s.event, TextOverflow.Clip, softWrap = false, maxLines = 1, constraints = Constraints(maxWidth = room))
    drawText(title, s.ink, Offset(x + left, y + (h - title.size.height) / 2), alpha = dim)
  }
  for (c in 0 until 7) {
    if (!over[c]) continue
    val more = spans.count { c in it.from..it.to && !shows(it) }
    val text = measurer.measure("+$more", s.more, maxLines = 1, softWrap = false)
    val y = top + head + 3.dp.toPx() + (lines - 1) * lineHeight
    drawText(text, s.quiet, Offset(c * cell + 6.dp.toPx(), y + (lineHeight - text.size.height) / 2), alpha = titled)
  }
}
