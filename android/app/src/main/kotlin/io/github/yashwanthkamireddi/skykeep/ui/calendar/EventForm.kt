package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.provider.CalendarContract.Events
import androidx.annotation.StringRes
import io.github.yashwanthkamireddi.skykeep.R
import java.io.Serializable
import java.time.Duration
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter

/**
 * An event as the editor holds it. A timed event's [start] and [end] are wall-clock times in the
 * phone's zone; an all-day one's are its first and last days (the last included, as iOS shows
 * "Ends"), their times ignored. [repeat] is the RRULE, null for Never.
 */
data class EventForm(
  val title: String,
  val location: String,
  val allDay: Boolean,
  val start: LocalDateTime,
  val end: LocalDateTime,
  val calendarId: Long,
  val repeat: String?,
  val alerts: List<Int>,
  val notes: String,
  val url: String = "",
  /** Show As: free rather than busy. */
  val free: Boolean = false,
) : Serializable {
  /** An end before its start is moved to keep the event whole, as iOS moves it. */
  fun fixed(): EventForm = when {
    allDay && end.toLocalDate() < start.toLocalDate() -> copy(end = start)
    !allDay && !end.isAfter(start) -> copy(end = start.plusHours(1))
    else -> this
  }
}

/**
 * The event row's columns for [f], as Android's Calendar keeps them: an all-day event at UTC
 * midnight of its days with an exclusive end (or it shows a day early west of Greenwich); a
 * timed one as instants on the phone's clock; a repeating one with a DURATION in place of its
 * end, which Android requires of a series. [repeat] false leaves the row's RRULE out entirely
 * (an iCloud occurrence, whose series lives in iCloud, never gets one here).
 */
fun eventColumns(f: EventForm, zone: ZoneId, repeat: Boolean): Map<String, Any?> {
  val out = LinkedHashMap<String, Any?>()
  out[Events.CALENDAR_ID] = f.calendarId
  out[Events.TITLE] = f.title.trim()
  out[Events.EVENT_LOCATION] = f.location.trim().ifEmpty { null }
  out[Events.DESCRIPTION] = f.notes.trim().ifEmpty { null }
  val startMs: Long
  val endMs: Long
  if (f.allDay) {
    val first = f.start.toLocalDate()
    val last = maxOf(f.end.toLocalDate(), first)
    startMs = first.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
    endMs = last.plusDays(1).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
    out[Events.ALL_DAY] = 1
    out[Events.EVENT_TIMEZONE] = "UTC"
  } else {
    startMs = f.start.atZone(zone).toInstant().toEpochMilli()
    endMs = maxOf(f.end.atZone(zone).toInstant().toEpochMilli(), startMs)
    out[Events.ALL_DAY] = 0
    out[Events.EVENT_TIMEZONE] = zone.id
  }
  out[Events.DTSTART] = startMs
  if (repeat && f.repeat != null) {
    out[Events.RRULE] = f.repeat
    out[Events.DTEND] = null
    out[Events.DURATION] = if (f.allDay) "P${(endMs - startMs) / 86_400_000}D" else "PT${(endMs - startMs) / 1000}S"
  } else {
    if (repeat) out[Events.RRULE] = null
    out[Events.DTEND] = endMs
    out[Events.DURATION] = null
  }
  return out
}

/** iOS's repeat choices, each with its rule (Custom: any other rule, shown but not offered). */
enum class RepeatChoice(@StringRes val label: Int, val rule: String?) {
  Never(R.string.calendar_repeat_never, null),
  Daily(R.string.calendar_repeat_daily, "FREQ=DAILY"),
  Weekly(R.string.calendar_repeat_weekly, "FREQ=WEEKLY"),
  Biweekly(R.string.calendar_repeat_biweekly, "FREQ=WEEKLY;INTERVAL=2"),
  Monthly(R.string.calendar_repeat_monthly, "FREQ=MONTHLY"),
  Yearly(R.string.calendar_repeat_yearly, "FREQ=YEARLY"),
  Custom(R.string.calendar_repeat_custom, null),
}

/** A rule as the editor shows it: its choice and the day it ends (End Repeat), if any. */
data class RepeatShown(val choice: RepeatChoice, val until: LocalDate?) : Serializable

/** What an RRULE shows as: one of iOS's choices when it is exactly one, Custom otherwise. */
fun repeatShown(rule: String?): RepeatShown {
  if (rule.isNullOrBlank()) return RepeatShown(RepeatChoice.Never, null)
  val parts = rule.removePrefix("RRULE:").split(';').mapNotNull { p -> p.split('=', limit = 2).takeIf { it.size == 2 }?.let { it[0].uppercase() to it[1] } }.toMap()
  val until = parts["UNTIL"]?.let(::untilDay)
  val interval = parts["INTERVAL"]?.toIntOrNull() ?: 1
  val rest = parts.keys - setOf("FREQ", "INTERVAL", "UNTIL", "WKST")
  val choice = when {
    rest.isNotEmpty() -> RepeatChoice.Custom
    parts["FREQ"] == "DAILY" && interval == 1 -> RepeatChoice.Daily
    parts["FREQ"] == "WEEKLY" && interval == 1 -> RepeatChoice.Weekly
    parts["FREQ"] == "WEEKLY" && interval == 2 -> RepeatChoice.Biweekly
    parts["FREQ"] == "MONTHLY" && interval == 1 -> RepeatChoice.Monthly
    parts["FREQ"] == "YEARLY" && interval == 1 -> RepeatChoice.Yearly
    else -> RepeatChoice.Custom
  }
  return RepeatShown(choice, until)
}

/** UNTIL's day: `20270131` or `20270131T235959Z` (read in UTC, as the rule says it). */
private fun untilDay(v: String): LocalDate? = runCatching { LocalDate.parse(v.take(8), DateTimeFormatter.BASIC_ISO_DATE) }.getOrNull()

/**
 * The rule for a choice ending on [until] (included): a date for an all-day event, the last
 * moment of that day on the phone's clock, in UTC, for a timed one (RFC 5545's UNTIL takes the
 * start's own type).
 */
fun ruleOf(choice: RepeatChoice, until: LocalDate?, allDay: Boolean, zone: ZoneId): String? {
  val base = choice.rule ?: return null
  until ?: return base
  val stamp = if (allDay) until.format(DateTimeFormatter.BASIC_ISO_DATE)
  else until.atTime(LocalTime.MAX).atZone(zone).withZoneSameInstant(ZoneOffset.UTC)
    .format(DateTimeFormatter.ofPattern("yyyyMMdd'T'HHmmss'Z'"))
  return "$base;UNTIL=$stamp"
}

/** The engine's reading of Apple's repeat, as the editor shows it (Custom for what iOS can't pick). */
fun repeatShown(r: uniffi.quince_mobile.Repeat?): RepeatShown {
  r ?: return RepeatShown(RepeatChoice.Never, null)
  val until = r.until?.let { u -> runCatching { LocalDate.parse(u.take(10)) }.getOrNull() ?: untilDay(u.replace("-", "")) }
  val simple = r.count == null && r.position == null && r.monthDays.isEmpty() && r.months.isEmpty() && r.weekDays.size <= 1
  val choice = when {
    !simple -> RepeatChoice.Custom
    r.freq == "daily" && r.interval == 1L -> RepeatChoice.Daily
    r.freq == "weekly" && r.interval == 1L -> RepeatChoice.Weekly
    r.freq == "weekly" && r.interval == 2L -> RepeatChoice.Biweekly
    r.freq == "monthly" && r.interval == 1L -> RepeatChoice.Monthly
    r.freq == "yearly" && r.interval == 1L -> RepeatChoice.Yearly
    else -> RepeatChoice.Custom
  }
  return RepeatShown(choice, until)
}

/** icloud.com's alert presets (the desktop's), minutes before the start. */
val TIMED_ALERTS = listOf(0, 5, 15, 30, 60, 120, 1440, 2880)

/** An all-day event's: at 9 AM on the day, a day, two days and a week before (minutes from its midnight). */
val ALL_DAY_ALERTS = listOf(-540, 900, 2340, 9540)

/** An alert's words. */
@StringRes
fun alertLabel(minutes: Int, allDay: Boolean): Int? = if (allDay) when (minutes) {
  -540 -> R.string.calendar_alert_day_9
  900 -> R.string.calendar_alert_1d_9
  2340 -> R.string.calendar_alert_2d_9
  9540 -> R.string.calendar_alert_1w_9
  else -> null
} else when (minutes) {
  0 -> R.string.calendar_alert_at_time
  5 -> R.string.calendar_alert_5m
  15 -> R.string.calendar_alert_15m
  30 -> R.string.calendar_alert_30m
  60 -> R.string.calendar_alert_1h
  120 -> R.string.calendar_alert_2h
  1440 -> R.string.calendar_alert_1d
  2880 -> R.string.calendar_alert_2d
  else -> null
}

/** A new event's times as iOS sets them: the next whole hour on [day] (today) for an hour. */
fun newEventTimes(day: LocalDate, now: LocalDateTime): Pair<LocalDateTime, LocalDateTime> {
  val start = when {
    day == now.toLocalDate() -> now.plusHours(1).withMinute(0).withSecond(0).withNano(0)
    else -> day.atTime(9, 0)
  }
  return start to start.plus(Duration.ofHours(1))
}
