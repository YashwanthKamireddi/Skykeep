package io.github.yashwanthkamireddi.skykeep.ui.reminders

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.temporal.TemporalAdjusters
import io.github.yashwanthkamireddi.skykeep.R
import uniffi.quince_mobile.REdit

/** The engine calls a reminder's swipe and menu acts need; the engine's account is one, a test another. */
internal interface ReminderWrites {
  fun delete(guid: String)
  fun undelete(guid: String)
  fun edit(guid: String, edit: REdit)
}

internal object ReminderActions {
  /**
   * A reminder deleted, with its subtasks: gone at once, queued for Apple. Answers its Undo,
   * which brings it back as it was through the engine (reminderUndelete): a delete not sent yet
   * is taken off the queue, so Apple never hears of it; one already sent is restored at Apple.
   */
  fun delete(w: ReminderWrites, guid: String): () -> Unit {
    w.delete(guid)
    return { w.undelete(guid) }
  }

  /** Flagged or unflagged, through the same edit the details sheet sends. */
  fun flag(w: ReminderWrites, guid: String, flagged: Boolean) = w.edit(guid, change(flagged = flagged))

  /** An edit that changes only what is given, as the details sheet sends one. */
  fun change(dueAt: Long? = null, allDay: Boolean? = null, flagged: Boolean? = null) = REdit(
    title = null, notes = null, clearNotes = false, dueAt = dueAt, allDay = allDay, clearDue = false,
    flagged = flagged, priority = null, listGuid = null,
  )
}

/**
 * The days Reminders offers in one tap, as the iPhone's quick toolbar has them: Today, Tomorrow,
 * This Weekend (Saturday; today, at the weekend), Next Week (next Monday). Each sets the day
 * alone, all day, as on the iPhone.
 */
internal enum class QuickDay {
  Today, Tomorrow, ThisWeekend, NextWeek;

  fun from(today: LocalDate): LocalDate = when (this) {
    Today -> today
    Tomorrow -> today.plusDays(1)
    ThisWeekend -> if (today.dayOfWeek == DayOfWeek.SATURDAY || today.dayOfWeek == DayOfWeek.SUNDAY) today else today.with(TemporalAdjusters.next(DayOfWeek.SATURDAY))
    NextWeek -> today.with(TemporalAdjusters.next(DayOfWeek.MONDAY))
  }
}

/** The day each quick choice is called by, in the phone's language. */
internal val QuickDay.label: Int get() = when (this) {
  QuickDay.Today -> R.string.day_today
  QuickDay.Tomorrow -> R.string.day_tomorrow
  QuickDay.ThisWeekend -> R.string.reminders_this_weekend
  QuickDay.NextWeek -> R.string.reminders_next_week
}
