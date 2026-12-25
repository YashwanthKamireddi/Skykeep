package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.provider.CalendarContract.Events
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.quince_mobile.Repeat

/**
 * An event made or edited in Skykeep's Calendar is written as Android's Calendar keeps one, so the
 * sync sends iCloud what the person saw: all-day on its dates whatever the zone, a series with
 * the DURATION Android requires, and never a rule on an iCloud occurrence (Android would repeat
 * it a second time here).
 */
class EventFormTest {
  private val kolkata = ZoneId.of("Asia/Kolkata")
  private fun form(allDay: Boolean = false, repeat: String? = null) = EventForm(
    "  Lunch ", "", allDay, LocalDateTime.of(2026, 12, 25, 13, 0), LocalDateTime.of(2026, 12, if (allDay) 26 else 25, 14, 0),
    7, repeat, emptyList(), "",
  )
  private fun utc(d: LocalDate) = d.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()

  @Test fun anAllDayEventIsItsDatesAtUtcMidnightWithTheLastIncluded() {
    val c = eventColumns(form(allDay = true), kolkata, repeat = true)
    assertEquals(utc(LocalDate.of(2026, 12, 25)), c[Events.DTSTART])
    assertEquals(utc(LocalDate.of(2026, 12, 27)), c[Events.DTEND])
    assertEquals(1, c[Events.ALL_DAY])
    assertEquals("UTC", c[Events.EVENT_TIMEZONE])
    assertEquals("Lunch", c[Events.TITLE])
    assertNull(c[Events.EVENT_LOCATION])
  }

  @Test fun aTimedEventIsItsInstantsOnThePhonesClock() {
    val c = eventColumns(form(), kolkata, repeat = true)
    assertEquals(LocalDateTime.of(2026, 12, 25, 13, 0).atZone(kolkata).toInstant().toEpochMilli(), c[Events.DTSTART])
    assertEquals(LocalDateTime.of(2026, 12, 25, 14, 0).atZone(kolkata).toInstant().toEpochMilli(), c[Events.DTEND])
    assertEquals("Asia/Kolkata", c[Events.EVENT_TIMEZONE])
    assertTrue(Events.RRULE in c && c[Events.RRULE] == null)
  }

  @Test fun aSeriesHasADurationInPlaceOfItsEnd() {
    val c = eventColumns(form(repeat = "FREQ=WEEKLY"), kolkata, repeat = true)
    assertEquals("FREQ=WEEKLY", c[Events.RRULE])
    assertNull(c[Events.DTEND])
    assertEquals("PT3600S", c[Events.DURATION])
    assertEquals("P2D", eventColumns(form(allDay = true, repeat = "FREQ=YEARLY"), kolkata, repeat = true)[Events.DURATION])
  }

  @Test fun anICloudOccurrenceNeverGetsARule() {
    val c = eventColumns(form(repeat = "FREQ=DAILY"), kolkata, repeat = false)
    assertFalse(Events.RRULE in c)
    assertEquals(LocalDateTime.of(2026, 12, 25, 14, 0).atZone(kolkata).toInstant().toEpochMilli(), c[Events.DTEND])
  }

  @Test fun anEndBeforeItsStartKeepsTheEventWhole() {
    val f = form().copy(end = LocalDateTime.of(2026, 12, 25, 12, 0)).fixed()
    assertEquals(LocalDateTime.of(2026, 12, 25, 14, 0), f.end)
    val d = form(allDay = true).copy(end = LocalDateTime.of(2026, 12, 20, 0, 0)).fixed()
    assertEquals(d.start, d.end)
  }

  @Test fun iOSsChoicesAreWrittenAndReadBackAsRules() {
    assertEquals("FREQ=WEEKLY;UNTIL=20270131", ruleOf(RepeatChoice.Weekly, LocalDate.of(2027, 1, 31), allDay = true, ZoneOffset.UTC))
    assertEquals("FREQ=WEEKLY;INTERVAL=2;UNTIL=20270131T235959Z", ruleOf(RepeatChoice.Biweekly, LocalDate.of(2027, 1, 31), allDay = false, ZoneOffset.UTC))
    assertNull(ruleOf(RepeatChoice.Never, null, false, kolkata))
    assertEquals(RepeatShown(RepeatChoice.Weekly, LocalDate.of(2027, 1, 31)), repeatShown("FREQ=WEEKLY;UNTIL=20270131T235959Z"))
    assertEquals(RepeatShown(RepeatChoice.Biweekly, null), repeatShown("RRULE:FREQ=WEEKLY;INTERVAL=2"))
    assertEquals(RepeatChoice.Custom, repeatShown("FREQ=WEEKLY;BYDAY=MO,WE").choice)
    assertEquals(RepeatChoice.Never, repeatShown(null as String?).choice)
  }

  @Test fun applesRepeatShowsAsTheChoiceItIs() {
    fun r(freq: String, interval: Long = 1, days: List<String> = emptyList(), position: String? = null, until: String? = null) =
      Repeat(freq, interval, null, days, position, emptyList(), emptyList(), until)
    assertEquals(RepeatShown(RepeatChoice.Weekly, null), repeatShown(r("weekly", days = listOf("FR"))))
    assertEquals(RepeatShown(RepeatChoice.Monthly, LocalDate.of(2027, 6, 1)), repeatShown(r("monthly", until = "2027-06-01")))
    assertEquals(RepeatChoice.Custom, repeatShown(r("monthly", position = "2TU")).choice)
    assertEquals(RepeatChoice.Custom, repeatShown(r("daily", interval = 3)).choice)
    assertEquals(RepeatChoice.Never, repeatShown(null as Repeat?).choice)
  }

  @Test fun aNewEventStartsOnTheNextHour() {
    val now = LocalDateTime.of(2026, 12, 25, 10, 20)
    assertEquals(LocalDateTime.of(2026, 12, 25, 11, 0) to LocalDateTime.of(2026, 12, 25, 12, 0), newEventTimes(now.toLocalDate(), now))
    assertEquals(LocalDateTime.of(2026, 12, 26, 9, 0), newEventTimes(LocalDate.of(2026, 12, 26), now).first)
    assertEquals(LocalDateTime.of(2026, 12, 26, 15, 0), newEventTimes(LocalDate.of(2026, 12, 26), now, hour = 15).first)
  }
}
