package io.github.yashwanthkamireddi.skykeep.ui.reminders

import java.time.LocalDate
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.quince_mobile.REdit

/** A reminder's swipe acts go through the engine's own calls; its quick days are the iPhone's. */
class ReminderActionsTest {
  private class Engine : ReminderWrites {
    val calls = mutableListOf<String>()
    val edits = mutableListOf<REdit>()
    override fun delete(guid: String) { calls += "delete $guid" }
    override fun undelete(guid: String) { calls += "undelete $guid" }
    override fun edit(guid: String, edit: REdit) { calls += "edit $guid"; edits += edit }
  }

  @Test fun undoBringsTheDeletedReminderBackThroughTheEngine() {
    val e = Engine()
    val undo = ReminderActions.delete(e, "r1")
    assertEquals(listOf("delete r1"), e.calls)
    undo()
    assertEquals(listOf("delete r1", "undelete r1"), e.calls)
  }

  @Test fun flagChangesOnlyTheFlag() {
    val e = Engine()
    ReminderActions.flag(e, "r2", true)
    val edit = e.edits.single()
    assertEquals(true, edit.flagged)
    assertEquals(REdit(null, null, false, null, null, false, true, null, null), edit)
  }

  @Test fun quickDaysFromAWednesday() {
    val wed = LocalDate.of(2026, 12, 23)
    assertEquals(wed, QuickDay.Today.from(wed))
    assertEquals(LocalDate.of(2026, 12, 24), QuickDay.Tomorrow.from(wed))
    assertEquals(LocalDate.of(2026, 12, 26), QuickDay.ThisWeekend.from(wed))
    assertEquals(LocalDate.of(2026, 12, 28), QuickDay.NextWeek.from(wed))
  }

  @Test fun atTheWeekendThisWeekendIsToday() {
    val sat = LocalDate.of(2026, 12, 26)
    val sun = LocalDate.of(2026, 12, 27)
    assertEquals(sat, QuickDay.ThisWeekend.from(sat))
    assertEquals(sun, QuickDay.ThisWeekend.from(sun))
    assertEquals(LocalDate.of(2026, 12, 28), QuickDay.NextWeek.from(sun))
  }
}
