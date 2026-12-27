package io.github.yashwanthkamireddi.skykeep.sync

import android.accounts.Account
import android.content.ContentProviderResult
import android.content.ContentUris
import android.provider.CalendarContract
import android.provider.CalendarContract.Reminders
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * An event's iCloud alerts become its alarms on the phone, so it rings without being edited here.
 * Before: the sync wrote events with no Reminders rows at all.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class EventAlertsTest {
  @Test fun iCloudAlertsBecomeThePhonesAlarms() {
    val account = Account("me@icloud.com", "io.github.yashwanthkamireddi.skykeep")
    val inserted = arrayOf(ContentProviderResult(ContentUris.withAppendedId(CalendarContract.Events.CONTENT_URI, 42)))
    /** Each operation as (event id, minutes) for an alarm row written, (event id, -1) for its rows deleted. */
    fun written(ops: List<android.content.ContentProviderOperation>) = ops.map { op ->
      assertEquals("true", op.uri.getQueryParameter(CalendarContract.CALLER_IS_SYNCADAPTER))
      if (op.isDelete) {
        op.resolveSelectionArgsBackReferences(inserted, 1)!!.single().toLong() to -1
      } else {
        assertTrue(op.isInsert)
        val v = op.resolveValueBackReferences(inserted, 1)!!
        assertEquals(Reminders.METHOD_ALERT, v.getAsInteger(Reminders.METHOD))
        v.getAsLong(Reminders.EVENT_ID) to v.getAsInteger(Reminders.MINUTES)
      }
    }

    // A timed event already here: its old alarms replaced, 15 minutes before and at its time, once each.
    assertEquals(listOf(7L to -1, 7L to 15, 7L to 0), written(CalendarSync.alertOps(account, 7, null, listOf(15, 0, 15))))
    // An all-day event inserted in the same batch: Apple's minutes from its day's midnight kept,
    // the day before at 09:00 (900) and on the day at 09:00 (-540), on the row just inserted.
    assertEquals(listOf(42L to 900, 42L to -540), written(CalendarSync.alertOps(account, null, 0, listOf(900, -540))))
    // Its alerts removed in iCloud: its alarms here go.
    assertEquals(listOf(7L to -1), written(CalendarSync.alertOps(account, 7, null, emptyList())))
  }
}
