package io.github.yashwanthkamireddi.skykeep.ui.shell

import android.content.Context
import android.content.Intent
import androidx.test.core.app.ApplicationProvider
import io.github.yashwanthkamireddi.skykeep.MainActivity
import io.github.yashwanthkamireddi.skykeep.sync.ReminderAlerts
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetIntents
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Every way into the app from outside lands where it says, through the intents the widget, the
 * alerts and the launcher's shortcuts really send (built by their own code, read by MainActivity's).
 * Home is gone, so a tap that opened "the app" and then the right tab must now open the right
 * tab's stack itself.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class DeepLinkTest {
  private val context = ApplicationProvider.getApplicationContext<Context>()

  /** What MainActivity makes of an intent (MainActivity.take). */
  private fun read(intent: Intent) = linkFor(intent.action, WidgetIntents.parseLaunchTarget(intent, id = 7), id = 7)

  @Test fun aWidgetsListOpensThatListOverReminders() {
    val link = read(WidgetIntents.openReminders(context, viewKind = "list", listGuid = "L1", listTitle = "Groceries"))!!
    assertEquals(Tab.Reminders, link.tab)
    assertEquals(listOf(Key.RemindersHome, Key.RemindersList("list", "L1", "Groceries", ask = 7)), link.stack)
  }

  @Test fun aWidgetsSmartListAndReminderOpenThem() {
    val link = read(WidgetIntents.openReminders(context, viewKind = "flagged", reminderGuid = "R9"))!!
    assertEquals(Key.RemindersList("flagged", open = "R9", ask = 7), link.stack.last())
  }

  /** A list target that lost its list (an old widget) opens Today, as Reminders did before. */
  @Test fun aListWithoutItsGuidOpensToday() {
    val link = read(WidgetIntents.openReminders(context, viewKind = "list"))!!
    assertEquals(Key.RemindersList("today", ask = 7), link.stack.last())
  }

  /** An alert's tap opens the reminder in its own list, its details up; before, only the app. */
  @Test fun anAlertsTapOpensItsReminder() {
    val link = read(ReminderAlerts.openIntent(context, guid = "R1", listGuid = "L2"))!!
    assertEquals(Tab.Reminders, link.tab)
    assertEquals(listOf(Key.RemindersHome, Key.RemindersList("list", "L2", open = "R1", ask = 7)), link.stack)
  }

  @Test fun newNoteOpensANewNoteOverAllICloud() {
    val link = read(Intent(context, MainActivity::class.java).setAction(SHORTCUT_NEW_NOTE))!!
    assertEquals(Tab.Notes, link.tab)
    assertEquals(listOf(Key.NotesHome, Key.NotesFolder(null, ""), Key.Note(null, null, ask = 7)), link.stack)
  }

  @Test fun newEventOpensANewEventTodayOverTheCalendar() {
    val link = read(Intent(context, MainActivity::class.java).setAction(SHORTCUT_NEW_EVENT))!!
    assertEquals(Tab.Calendar, link.tab)
    assertEquals(listOf(Key.CalendarHome, Key.EventEdit(day = java.time.LocalDate.now().toEpochDay(), ask = 7)), link.stack)
  }

  @Test fun searchOpensTheSearchOfEverything() {
    val link = read(Intent(context, MainActivity::class.java).setAction(SHORTCUT_SEARCH_NOTES))!!
    assertNull(link.tab)
  }

  /** The app's own icon, and the widget's "open the app": wherever the app was left. */
  @Test fun aPlainOpenGoesNowhereInParticular() {
    assertNull(read(WidgetIntents.openApp(context)))
    assertNull(read(Intent(Intent.ACTION_MAIN)))
  }

  /** Two taps on the same widget row are two links, so the second opens its reminder again. */
  @Test fun twoTapsAreTwoLinks() {
    val a = linkFor(null, WidgetIntents.parseLaunchTarget(WidgetIntents.openReminders(context, reminderGuid = "R1"), id = 1))
    val b = linkFor(null, WidgetIntents.parseLaunchTarget(WidgetIntents.openReminders(context, reminderGuid = "R1"), id = 2))
    assertTrue(a != b && a!!.stack.last() != b!!.stack.last())
  }
}
