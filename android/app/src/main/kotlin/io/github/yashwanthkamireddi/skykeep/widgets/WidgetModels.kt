package io.github.yashwanthkamireddi.skykeep.widgets

import androidx.annotation.StringRes
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

/** Which Reminders view a widget shows when opened or configured. */
enum class SmartPlace(val key: String, @StringRes val title: Int, val accentArgb: Long) {
  ALL("all", R.string.widget_list_all, Palette.Smart.ALL),
  TODAY("today", R.string.day_today, Palette.Smart.TODAY),
  SCHEDULED("scheduled", R.string.widget_list_scheduled, Palette.Smart.SCHEDULED),
  FLAGGED("flagged", R.string.widget_list_flagged, Palette.Smart.FLAGGED);

  companion object {
    fun fromKey(key: String?): SmartPlace? = entries.firstOrNull { it.key == key }
  }
}

/**
 * The words a widget puts around dates, in the person's language: read from the app's strings
 * by [DayWords.of] (WidgetData.kt), so the date logic here stays plain and testable.
 */
data class DayWords(
  val today: String,
  val tomorrow: String,
  val yesterday: String,
  val allDay: String,
  /** A day and a time together: "%1$s, %2$s" in English. */
  val dayAndTime: String,
  /** A short weekday, month and day in the language's own order: "Sat, May 16" in English. */
  val weekdayDate: DateTimeFormatter,
) {
  companion object
}

/** Formatted reminder due label and whether it is past due. */
data class DueDisplay(val text: String, val overdue: Boolean)

/** Pure formatting of a reminder's due timestamp, matching [Reminders.kt]. */
object WidgetFormat {
  fun priorityMarks(priority: Long): String = when (priority) {
    1L -> "!!! "
    5L -> "!! "
    9L -> "! "
    else -> ""
  }

  fun reminderDue(
    words: DayWords,
    dueAtSeconds: Long?,
    allDay: Boolean,
    completedAt: Long?,
    now: Instant = Instant.now(),
    zone: ZoneId = ZoneId.systemDefault(),
    locale: Locale = Locale.getDefault(),
  ): DueDisplay? {
    val at = dueAtSeconds ?: return null
    val today = now.atZone(zone).toLocalDate()
    val moment = Instant.ofEpochSecond(at).atZone(zone)
    val date = moment.toLocalDate()
    val day = when (date) {
      today -> words.today
      today.plusDays(1) -> words.tomorrow
      today.minusDays(1) -> words.yesterday
      else -> date.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale))
    }
    val text = if (allDay) {
      day
    } else {
      val time = moment.toLocalTime()
        .format(DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale))
      words.dayAndTime.format(day, time)
    }
    val overdue = completedAt == null && if (allDay) {
      date.isBefore(today)
    } else {
      at < now.epochSecond
    }
    return DueDisplay(text, overdue)
  }

  fun eventTimeRange(
    words: DayWords,
    startMs: Long,
    endMs: Long,
    allDay: Boolean,
    zone: ZoneId = ZoneId.systemDefault(),
    locale: Locale = Locale.getDefault(),
  ): String {
    if (allDay) return words.allDay
    val fmt = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale)
    val start = Instant.ofEpochMilli(startMs).atZone(zone).toLocalTime().format(fmt)
    val end = Instant.ofEpochMilli(endMs).atZone(zone).toLocalTime().format(fmt)
    return if (endMs > startMs) "$start – $end" else start
  }

  fun agendaDayLabel(
    words: DayWords,
    date: LocalDate,
    today: LocalDate,
  ): String = when (date) {
    today -> words.today
    today.plusDays(1) -> words.tomorrow
    else -> date.format(words.weekdayDate)
  }
}

/** One calendar event instance shown by the Agenda widget. */
data class AgendaEventItem(
  val eventId: Long,
  val title: String,
  val startMs: Long,
  val endMs: Long,
  val allDay: Boolean,
  val location: String?,
  val calendarColor: Int,
  val calendarName: String,
  val day: LocalDate,
)

/** Events grouped under a single calendar day for the Agenda widget. */
data class AgendaDayGroup(
  val day: LocalDate,
  val label: String,
  val events: List<AgendaEventItem>,
)

/** Groups chronological events by day, putting all-day events first within each day. */
fun groupAgendaByDay(
  words: DayWords,
  items: List<AgendaEventItem>,
  today: LocalDate,
): List<AgendaDayGroup> = items
  .sortedWith(compareBy<AgendaEventItem> { it.day }.thenByDescending { it.allDay }.thenBy { it.startMs })
  .groupBy { it.day }
  .map { (day, dayEvents) ->
    AgendaDayGroup(
      day = day,
      label = WidgetFormat.agendaDayLabel(words, day, today),
      events = dayEvents,
    )
  }
