package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.content.Context
import android.text.format.DateFormat
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.Elevation
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

/** Times made by touch land on these minutes. */
private const val STEP = 15
private const val DAY = 24 * 60

/** An hour's label on the phone's clock: "09:00" on 24 hours, "9 AM" on 12. */
internal fun hourFormat(context: Context, locale: Locale): DateTimeFormatter =
  pattern(if (DateFormat.is24HourFormat(context)) "Hm" else "ha", locale)

/**
 * How tall an hour is and how far down the day is scrolled, the same for every day and week, so a
 * swipe to the next keeps the hours where they are.
 */
@Stable
class Hours(start: Float, val scroll: ScrollState, private val onSize: (Float) -> Unit) {
  /** In dp. */
  var tall by mutableFloatStateOf(start.coerceIn(MIN, MAX)); private set

  /** Two fingers spread or pinched by [by] about [y] (in pixels, down what is on screen), which stays put. */
  fun zoom(by: Float, y: Float) {
    val to = (tall * by).coerceIn(MIN, MAX)
    val ratio = to / tall
    if (ratio == 1f) return
    tall = to
    scroll.dispatchRawDelta((scroll.value + y) * (ratio - 1f))
    onSize(to)
  }

  companion object { const val START = 56f; private const val MIN = 34f; private const val MAX = 160f }
}

/** A new event being placed: its day and its first and last minutes. */
private data class Draft(val day: LocalDate, val from: Int, val to: Int)

/** An event being moved by touch, or just let go of: how many days and minutes it has gone. */
private data class Lift(val id: Long, val begin: Long, val days: Int, val minutes: Int)

/** What a touch on the hours does. */
internal class TimeActions(
  val open: (Occurrence) -> Unit,
  /** A new event on a day between two minutes; null where nothing can be made. */
  val create: ((LocalDate, Int, Int) -> Unit)?,
  val movable: (Occurrence) -> Boolean,
  /** Moved by days and minutes; the last is called if it goes back where it was. */
  val move: (Occurrence, Int, Int, () -> Unit) -> Unit,
)

/**
 * A day, three or a week of hours, as iPhone's Calendar lays a day out: the hours down the side on
 * the phone's clock, each event a block in its calendar's colour (events at the same time side by
 * side), and now as a line in the app's red across today. Tap an empty time for a new event, or
 * hold and drag to say how long; hold an event and drag to move it; pinch for taller hours.
 */
@Composable
internal fun Timeline(
  days: List<LocalDate>,
  occurrences: List<Occurrence>,
  today: LocalDate,
  now: LocalTime,
  hours: Hours,
  actions: TimeActions,
  foot: Dp,
  modifier: Modifier = Modifier,
) {
  val context = LocalContext.current
  val locale = LocalConfiguration.current.locales[0]
  val density = LocalDensity.current
  val hour = hours.tall.dp
  val hourPx = with(density) { hour.toPx() }
  val gutter = timeGutter()
  val top = 8.dp
  val line = LocalExtras.current.separator
  val accent = MaterialTheme.colorScheme.primary
  val clock = remember(locale) { hourFormat(context, locale) }
  val timed = remember(occurrences) { occurrences.filter { !it.whole } }
  var draft by remember(days) { mutableStateOf<Draft?>(null) }
  // Kept until the calendar's own answer comes, so a moved event never jumps back first.
  var lift by remember(occurrences) { mutableStateOf<Lift?>(null) }
  Box(
    modifier.fillMaxSize().pointerInput(hours) {
      awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        do {
          val e = awaitPointerEvent(PointerEventPass.Initial)
          if (e.changes.count { it.pressed } >= 2) {
            hours.zoom(e.calculateZoom(), e.calculateCentroid().y)
            e.changes.forEach { it.consume() }
          }
        } while (e.changes.any { it.pressed })
      }
    }.verticalScroll(hours.scroll),
  ) {
    Box(Modifier.fillMaxWidth().height(hour * 24 + top * 2 + foot)) {
      Canvas(Modifier.fillMaxSize().padding(start = gutter)) {
        for (h in 0..24) drawLine(line, Offset(0f, h * hourPx + top.toPx()), Offset(size.width, h * hourPx + top.toPx()), 1f)
        if (days.size > 1) for (d in 1 until days.size) drawLine(line, Offset(size.width / days.size * d, 0f), Offset(size.width / days.size * d, 24 * hourPx + top.toPx()), 1f)
      }
      val small = MaterialTheme.typography.labelSmall.tabular.let { it.copy(fontSize = it.fontSize * (density.fontScale.coerceAtMost(1.4f) / density.fontScale)) }
      val nowMinute = now.toSecondOfDay() / 60
      for (h in 1 until 24) {
        // An hour's name gives way to the time now where the two would meet.
        if (today in days && abs(h * 60 - nowMinute) * hourPx / 60 < with(density) { 14.dp.toPx() }) continue
        Text(
          LocalTime.of(h, 0).format(clock), style = small, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.End, maxLines = 1,
          modifier = Modifier.width(gutter - Space.x2).offset { IntOffset(0, (h * hourPx).toInt()) },
        )
      }
      if (today in days) Text(
        now.format(Clock.time(context, locale)), style = small.copy(fontWeight = FontWeight.SemiBold), color = accent, textAlign = TextAlign.End, maxLines = 1, softWrap = false,
        modifier = Modifier.width(gutter - Space.x1).offset { IntOffset(0, (nowMinute / 60f * hourPx).toInt()) },
      )
      Row(Modifier.fillMaxWidth().height(hour * 24 + top).padding(start = gutter, top = top)) {
        for ((column, day) in days.withIndex()) {
          DayColumn(
            day, days, column, timed, hourPx, actions, draft, { draft = it }, lift, { lift = it },
            Modifier.weight(1f).zIndex(if (lift != null && timed.any { it.eventId == lift?.id && it.begin == lift?.begin && it.firstDay == day }) 1f else 0f),
          ) {
            if (day == today) Canvas(Modifier.fillMaxWidth().height(10.dp).offset { IntOffset(0, (nowMinute / 60f * hourPx - 5.dp.toPx()).toInt()) }) {
              drawLine(accent, Offset(0f, size.height / 2), Offset(size.width, size.height / 2), 2.dp.toPx())
              drawCircle(accent, 4.dp.toPx(), Offset(0f, size.height / 2))
            }
          }
        }
      }
    }
  }
}

@Composable
private fun DayColumn(
  day: LocalDate, days: List<LocalDate>, column: Int, timed: List<Occurrence>, hourPx: Float, actions: TimeActions,
  draft: Draft?, onDraft: (Draft?) -> Unit, lift: Lift?, onLift: (Lift?) -> Unit, modifier: Modifier, over: @Composable () -> Unit,
) {
  val context = LocalContext.current
  val locale = LocalConfiguration.current.locales[0]
  val density = LocalDensity.current
  val haptic = LocalHapticFeedback.current
  val zone = ZoneId.systemDefault()
  val time = Clock.time(context, locale)
  val perMinute = rememberUpdatedState(hourPx / 60f)
  val held by rememberUpdatedState(draft)
  fun at(minute: Int) = day.atStartOfDay().plusMinutes(minute.toLong())
  fun snap(y: Float, down: Boolean = true): Int = (y / perMinute.value / STEP).let { if (down) it.toInt() else it.roundToInt() } * STEP
  BoxWithConstraints(
    modifier.fillMaxHeight()
      .then(if (actions.create == null) Modifier else Modifier.pointerInput(day) {
        // An empty hour tapped is offered as a new event, made when tapped again; elsewhere lets it go.
        detectTapGestures { p ->
          val from = (snap(p.y) / 30 * 30).coerceIn(0, DAY - 60)
          onDraft(if (held == null) Draft(day, from, from + 60) else null)
        }
      }.pointerInput(day) {
        var start = 0
        detectDragGesturesAfterLongPress(
          onDragStart = { p -> start = snap(p.y).coerceIn(0, DAY - STEP); haptic.performHapticFeedback(HapticFeedbackType.LongPress); onDraft(Draft(day, start, minOf(start + 60, DAY))) },
          onDragCancel = { onDraft(null) },
          onDragEnd = { held?.let { d -> actions.create(d.day, d.from, d.to); onDraft(null) } },
        ) { change, _ ->
          change.consume()
          val y = snap(change.position.y, down = false).coerceIn(0, DAY)
          val next = when { y > start -> Draft(day, start, y); y < start -> Draft(day, y, start); else -> Draft(day, start, minOf(start + STEP, DAY)) }
          if (next != held) { haptic.performHapticFeedback(HapticFeedbackType.SegmentTick); onDraft(next) }
        }
      }),
  ) {
    val width = maxWidth
    val widthPx = with(density) { width.toPx() }
    val dayStart = day.atStartOfDay(zone).toInstant().toEpochMilli()
    val dayEnd = day.plusDays(1).atStartOfDay(zone).toInstant().toEpochMilli()
    val placed = remember(timed, day) { lanes(timed.filter { it.begin < dayEnd && it.end >= dayStart && !(it.end == dayStart && it.begin < it.end) }, dayStart, dayEnd) }
    val least = with(density) { 22.dp.toPx() }
    val current = LocalDateTime.now(zone).atZone(zone).toInstant().toEpochMilli()
    for (p in placed) {
      // By the wall clock, not the time gone since midnight: the day the clocks change, an event
      // at 9 is still drawn at 9.
      val from = if (p.from <= dayStart) 0 else zoned(p.from, zone).toLocalTime().toSecondOfDay() / 60
      val to = if (p.to >= dayEnd) DAY else zoned(p.to, zone).toLocalTime().toSecondOfDay() / 60
      val w = width / p.lanes
      val mine = lift?.takeIf { it.id == p.o.eventId && it.begin == p.o.begin }
      val shift = mine?.minutes ?: 0
      val height = maxOf((to - from) / 60f * hourPx, least)
      EventBlock(
        p.o, narrow = days.size > 1, lifted = mine != null, over = p.o.kind == Kind.Event && p.o.end < current,
        tall = with(density) { height.toDp() },
        times = "${at(from + shift).format(time)} – ${at(to + shift).format(time)}",
        modifier = Modifier.zIndex(if (mine != null) 1f else 0f)
          .offset { IntOffset((w * p.lane).roundToPx() + ((mine?.days ?: 0) * widthPx).toInt(), ((from + shift) / 60f * hourPx).toInt()) }
          .width(w).height(with(density) { height.toDp() }).padding(end = 2.dp, bottom = 1.dp)
          .then(if (!actions.movable(p.o)) Modifier else Modifier.pointerInput(p.o, days) {
            var gone = Offset.Zero
            var last: Lift? = null
            detectDragGesturesAfterLongPress(
              onDragStart = { gone = Offset.Zero; haptic.performHapticFeedback(HapticFeedbackType.LongPress); last = Lift(p.o.eventId, p.o.begin, 0, 0); onLift(last) },
              onDragCancel = { onLift(null) },
              onDragEnd = { last?.let { l -> if (l.days == 0 && l.minutes == 0) onLift(null) else actions.move(p.o, l.days, l.minutes) { onLift(null) } } },
            ) { change, by ->
              change.consume()
              gone += by
              val next = Lift(
                p.o.eventId, p.o.begin, (gone.x / widthPx).roundToInt().coerceIn(-column, days.lastIndex - column),
                ((gone.y / perMinute.value / STEP).roundToInt() * STEP).coerceIn(-from, DAY - STEP - from),
              )
              if (next != last) { haptic.performHapticFeedback(HapticFeedbackType.SegmentTick); last = next; onLift(next) }
            }
          }),
      ) { actions.open(p.o) }
    }
    over()
    draft?.takeIf { it.day == day }?.let { d ->
      val c = MaterialTheme.colorScheme.primary
      Column(
        Modifier.offset { IntOffset(0, (d.from / 60f * hourPx).toInt()) }.fillMaxWidth().height(with(density) { ((d.to - d.from) / 60f * hourPx).toDp() }).padding(end = 2.dp)
          .shadow(Elevation.floating, MaterialTheme.shapes.small).background(c.copy(alpha = 0.2f).compositeOver(MaterialTheme.colorScheme.surfaceContainer), MaterialTheme.shapes.small)
          .border(1.5.dp, c, MaterialTheme.shapes.small)
          .clickable(role = Role.Button) { actions.create?.invoke(d.day, d.from, d.to); onDraft(null) }.padding(horizontal = 6.dp, vertical = 3.dp),
      ) {
        Text(stringResource(R.string.calendar_new_event), style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold), color = c, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text("${at(d.from).format(time)} – ${at(d.to).format(time)}", style = MaterialTheme.typography.labelSmall.tabular, color = c, maxLines = if (days.size > 1) 2 else 1)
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
private fun EventBlock(o: Occurrence, narrow: Boolean, lifted: Boolean, over: Boolean, tall: Dp, times: String, modifier: Modifier, onClick: () -> Unit) {
  val c = Color(o.colour)
  val shape = MaterialTheme.shapes.small
  val ground = MaterialTheme.colorScheme.background
  // A week's narrow columns hold a title only up to 130% text, as iOS's week does.
  val scale = LocalDensity.current.fontScale
  val k = if (narrow) scale.coerceAtMost(1.3f) / scale else 1f
  val title = (if (narrow) MaterialTheme.typography.labelSmall else MaterialTheme.typography.labelLarge).let { it.copy(fontWeight = FontWeight.SemiBold, fontSize = it.fontSize * k, lineHeight = it.lineHeight * k, letterSpacing = it.letterSpacing * 0) }
  Row(
    modifier.fillMaxSize().alpha(if (over && !lifted) 0.6f else 1f).then(if (lifted) Modifier.shadow(Elevation.sheet, shape) else Modifier)
      // Solid under its tint, so the hour lines never run through its words.
      .clip(shape).background(c.copy(alpha = if (lifted) 0.4f else 0.22f).compositeOver(ground)).clickable(role = Role.Button, onClick = onClick),
  ) {
    if (o.kind == Kind.Reminder) Ring(c, 12.dp, Modifier.padding(start = 3.dp, top = 4.dp).align(Alignment.Top))
    else Box(Modifier.width(3.dp).fillMaxHeight().background(c))
    Column(Modifier.padding(horizontal = if (narrow) 3.dp else 6.dp, vertical = if (tall < 28.dp) 1.dp else 3.dp), verticalArrangement = Arrangement.Top) {
      val lines = ((tall - 6.dp) / with(LocalDensity.current) { title.lineHeight.toDp() }).toInt().coerceAtLeast(1)
      Text(o.title, style = title, color = MaterialTheme.colorScheme.onSurface, maxLines = if (narrow) lines else minOf(lines, 2), overflow = if (narrow) TextOverflow.Clip else TextOverflow.Ellipsis)
      if (!narrow && lines > 1) Text(
        listOfNotNull(times.takeIf { o.kind == Kind.Event }, o.location).joinToString(" · "), style = MaterialTheme.typography.labelMedium.tabular,
        color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis,
      )
    }
  }
}
