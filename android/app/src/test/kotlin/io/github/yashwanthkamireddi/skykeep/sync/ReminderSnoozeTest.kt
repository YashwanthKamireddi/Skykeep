package io.github.yashwanthkamireddi.skykeep.sync

import java.time.ZoneId
import java.time.ZonedDateTime
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.quince_mobile.REdit

/**
 * Remind Me later on an alert moves the reminder's own date through the edit its details send
 * (so it syncs and every device has it due then), timed, to the minute.
 */
class ReminderSnoozeTest {
  private val zone = ZoneId.of("Asia/Kolkata")
  private val now = ZonedDateTime.of(2026, 12, 24, 21, 37, 42, 0, zone)

  private fun snoozed(s: ReminderAlerts.Snooze): Pair<String, REdit> {
    var sent: Pair<String, REdit>? = null
    ReminderAlerts.snooze("r1", s, now) { g, e -> sent = g to e }
    return sent!!
  }

  @Test fun inAnHourIsAnHourFromThisMinute() {
    val (guid, edit) = snoozed(ReminderAlerts.Snooze.Hour)
    assertEquals("r1", guid)
    assertEquals(ZonedDateTime.of(2026, 12, 24, 22, 37, 0, 0, zone).toEpochSecond(), edit.dueAt)
    assertEquals(false, edit.allDay)
    assertEquals(REdit(null, null, false, edit.dueAt, false, false, null, null, null), edit)
  }

  @Test fun tomorrowIsThisTimeTomorrow() {
    val (_, edit) = snoozed(ReminderAlerts.Snooze.Tomorrow)
    assertEquals(ZonedDateTime.of(2026, 12, 25, 21, 37, 0, 0, zone).toEpochSecond(), edit.dueAt)
  }

  @Test fun theAlertsButtonsAreHandled() {
    assertEquals(ReminderAlerts.Handling.SnoozeHour, ReminderAlerts.handling("io.github.yashwanthkamireddi.skykeep.REMINDER_SNOOZE_HOUR"))
    assertEquals(ReminderAlerts.Handling.SnoozeTomorrow, ReminderAlerts.handling("io.github.yashwanthkamireddi.skykeep.REMINDER_SNOOZE_TOMORROW"))
  }
}
