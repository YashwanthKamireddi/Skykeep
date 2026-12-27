package io.github.yashwanthkamireddi.skykeep.widgets

import java.time.LocalDate
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WidgetModelsTest {
  private val zone = ZoneOffset.UTC
  private val locale = Locale.US
  private val today = LocalDate.of(2026, 5, 14)
  private val now = today.atTime(14, 0).atZone(zone).toInstant()
  // The English words, as values/strings.xml has them: the logic is checked, the words are the app's.
  private val words = DayWords("Today", "Tomorrow", "Yesterday", "%1\$s, %2\$s", DateTimeFormatter.ofPattern("h:mm a", locale))

  @Test
  fun smart_place_round_trips_keys() {
    for (place in SmartPlace.entries) {
      assertEquals(place, SmartPlace.fromKey(place.key))
    }
    assertNull(SmartPlace.fromKey(null))
    assertNull(SmartPlace.fromKey("unknown"))
  }

  @Test
  fun priority_marks_match_apple_reminders_levels() {
    assertEquals("!!! ", WidgetFormat.priorityMarks(1L))
    assertEquals("!! ", WidgetFormat.priorityMarks(5L))
    assertEquals("! ", WidgetFormat.priorityMarks(9L))
    assertEquals("", WidgetFormat.priorityMarks(0L))
  }

  @Test
  fun reminder_due_handles_relative_days_and_overdue() {
    assertNull(WidgetFormat.reminderDue(words, null, allDay = false, completedAt = null, now = now, zone = zone, locale = locale))

    // All-day today stays not overdue throughout the day.
    val todayAllDay = WidgetFormat.reminderDue(
      words,
      dueAtSeconds = today.atStartOfDay(zone).toEpochSecond(),
      allDay = true,
      completedAt = null,
      now = now,
      zone = zone,
      locale = locale,
    )!!
    assertEquals("Today", todayAllDay.text)
    assertFalse(todayAllDay.overdue)

    // Timed reminder earlier today is overdue while open, not overdue once completed.
    val earlierToday = today.atTime(9, 30).atZone(zone).toEpochSecond()
    val timedOverdue = WidgetFormat.reminderDue(words, earlierToday, allDay = false, completedAt = null, now = now, zone = zone, locale = locale)!!
    assertTrue(timedOverdue.text.startsWith("Today, "))
    assertTrue(timedOverdue.overdue)

    val timedDone = WidgetFormat.reminderDue(words, earlierToday, allDay = false, completedAt = now.epochSecond, now = now, zone = zone, locale = locale)!!
    assertFalse(timedDone.overdue)

    // Tomorrow & Yesterday labels.
    val tomorrow = WidgetFormat.reminderDue(
      words,
      dueAtSeconds = today.plusDays(1).atStartOfDay(zone).toEpochSecond(),
      allDay = true,
      completedAt = null,
      now = now,
      zone = zone,
      locale = locale,
    )!!
    assertEquals("Tomorrow", tomorrow.text)
    assertFalse(tomorrow.overdue)

    val yesterday = WidgetFormat.reminderDue(
      words,
      dueAtSeconds = today.minusDays(1).atStartOfDay(zone).toEpochSecond(),
      allDay = true,
      completedAt = null,
      now = now,
      zone = zone,
      locale = locale,
    )!!
    assertEquals("Yesterday", yesterday.text)
    assertTrue(yesterday.overdue)

    // Later date uses localized medium format.
    val nextWeek = WidgetFormat.reminderDue(
      words,
      dueAtSeconds = today.plusDays(5).atStartOfDay(zone).toEpochSecond(),
      allDay = true,
      completedAt = null,
      now = now,
      zone = zone,
      locale = locale,
    )!!
    assertEquals("May 19, 2026", nextWeek.text)
    assertFalse(nextWeek.overdue)
  }

  /** #405: a widget writes times on the phone's clock (DayWords.time, from Clock.kt), not the
   *  language's: an English phone set to 24 hours reads 13:00, never 1:00 PM. */
  @Test
  fun widget_times_follow_the_phones_clock() {
    val twentyFour = words.copy(time = DateTimeFormatter.ofPattern("HH:mm", locale))
    val afternoon = today.atTime(13, 0).atZone(zone).toInstant()
    assertEquals("Today, 13:00", WidgetFormat.reminderDue(twentyFour, afternoon.epochSecond, allDay = false, completedAt = null, now = now, zone = zone, locale = locale)!!.text)
    assertEquals("Today, 1:00 PM", WidgetFormat.reminderDue(words, afternoon.epochSecond, allDay = false, completedAt = null, now = now, zone = zone, locale = locale)!!.text)
    assertEquals("Hm", io.github.yashwanthkamireddi.skykeep.Clock.skeleton(true))
    assertEquals("hm", io.github.yashwanthkamireddi.skykeep.Clock.skeleton(false))
  }
}
