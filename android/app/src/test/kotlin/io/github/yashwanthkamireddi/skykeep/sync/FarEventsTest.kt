package io.github.yashwanthkamireddi.skykeep.sync

import android.accounts.Account
import android.content.ContentProvider
import android.content.ContentResolver
import android.content.ContentUris
import android.content.ContentValues
import android.database.sqlite.SQLiteDatabase
import android.net.Uri
import android.provider.CalendarContract
import android.provider.CalendarContract.Events
import java.time.LocalDate
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import uniffi.quince_mobile.Cal
import uniffi.quince_mobile.CalendarWindow
import uniffi.quince_mobile.Ev

private val ACCOUNT = Account("alex@example.com", "io.github.yashwanthkamireddi.skykeep.account")

/** Android's calendar tables, as far as the sync uses them. */
class FakeCalendar : ContentProvider() {
  private lateinit var db: SQLiteDatabase
  override fun onCreate(): Boolean {
    db = SQLiteDatabase.create(null)
    val of = "account_name DEFAULT '${ACCOUNT.name}', account_type DEFAULT '${ACCOUNT.type}'"
    db.execSQL("CREATE TABLE calendars (_id INTEGER PRIMARY KEY, _sync_id, calendar_displayName, calendar_color, calendar_access_level, sync_events, name, ownerAccount, visible, calendar_timezone, $of)")
    db.execSQL(
      "CREATE TABLE events (_id INTEGER PRIMARY KEY, _sync_id, calendar_id, title, eventLocation, description, dtstart INTEGER, dtend INTEGER, allDay INTEGER DEFAULT 0, eventTimezone, hasAlarm, " +
        "dirty INTEGER DEFAULT 0, deleted INTEGER DEFAULT 0, sync_data1, sync_data2, sync_data3, sync_data4, sync_data5, sync_data6, $of)",
    )
    return true
  }
  private fun table(uri: Uri) = uri.pathSegments.first()
  override fun query(uri: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?) = db.query(table(uri), p, s, a, null, null, o)
  override fun insert(uri: Uri, v: ContentValues?): Uri = ContentUris.withAppendedId(uri, db.insertOrThrow(table(uri), null, v))
  override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = db.update(table(uri), v, s, a)
  override fun delete(uri: Uri, s: String?, a: Array<out String>?) = db.delete(table(uri), s, a)
  override fun getType(uri: Uri): String? = null
}

/**
 * A month outside the synced span is read when looked at, and written in beside what the phone
 * has: nothing outside the days read, and nothing changed here, is ever removed or marked to send.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class FarEventsTest {
  private val today = LocalDate.of(2026, 6, 15)
  // Two years on: well outside the span.
  private val from = LocalDate.of(2028, 3, 1)
  private val to = LocalDate.of(2028, 3, 31)
  private lateinit var cr: ContentResolver

  @Before fun fresh() {
    Robolectric.setupContentProvider(FakeCalendar::class.java, CalendarContract.AUTHORITY)
    cr = RuntimeEnvironment.getApplication().contentResolver
    CalendarSync.forgetFar()
  }

  private fun ev(guid: String, day: LocalDate, allDay: Boolean = false): Ev {
    val start = day.atStartOfDay(ZoneId.systemDefault()).toEpochSecond() + if (allDay) 0 else 9 * 3600
    return Ev(guid, "work", "Event $guid", null, start, start + if (allDay) 86_400 else 3600, allDay, if (allDay) null else "UTC", null, null, "v1")
  }
  private fun window(vararg events: Ev) = CalendarWindow(listOf(Cal("work", "Work", null, true)), events.toList(), emptyMap())
  /** What the phone has already, synced on the days given. */
  private fun have(vararg events: Ev) = CalendarSync.sync(cr, ACCOUNT, window(*events), "2020-01-01", "2030-12-31", confirmed = true)
  private fun rows(where: String? = null) =
    cr.query(Events.CONTENT_URI, arrayOf(Events._SYNC_ID), where, null, Events._SYNC_ID)!!.use { c -> buildList { while (c.moveToNext()) add(c.getString(0)) } }

  @Test fun aFarMonthTouchesOnlyItsOwnDays() {
    have(
      ev("in-span", today), ev("day-before", from.minusDays(1), allDay = true), ev("day-after", to.plusDays(1), allDay = true),
      ev("gone", from), ev("kept", to, allDay = true), ev("edited-here", from.plusDays(3)), ev("deleted-here", from.plusDays(4)),
    )
    cr.update(Events.CONTENT_URI, ContentValues().apply { put(Events.DIRTY, 1) }, "_sync_id='edited-here'", null)
    cr.update(Events.CONTENT_URI, ContentValues().apply { put(Events.DELETED, 1) }, "_sync_id='deleted-here'", null)
    val asked = ArrayList<Pair<String, String>>()
    val look = { CalendarSync.readFar(cr, ACCOUNT, from, to, today) { a, b -> asked += a to b; window(ev("kept", to, allDay = true), ev("new", from.plusDays(9)), ev("deleted-here", from.plusDays(4))) } }

    look()
    val after = listOf("day-after", "day-before", "deleted-here", "edited-here", "in-span", "kept", "new")
    assertEquals(after, rows())
    assertEquals(listOf("edited-here"), rows("dirty=1"))
    assertEquals(listOf("deleted-here"), rows("deleted=1"))

    // Looked at again: Apple isn't asked until a sync has run, and then nothing is put in twice.
    look()
    assertEquals(listOf("2028-03-01" to "2028-03-31"), asked)
    CalendarSync.forgetFar()
    look()
    assertEquals(2, asked.size)
    assertEquals(after, rows())
  }

  @Test fun onlyDaysOutsideTheSpanAreAsked() {
    val asked = ArrayList<Pair<String, String>>()
    fun look(a: String, b: String) = CalendarSync.readFar(cr, ACCOUNT, LocalDate.parse(a), LocalDate.parse(b), today) { x, y -> asked += x to y; window() }
    look("2026-05-15", "2027-06-15")
    assertEquals(emptyList<Any>(), asked)
    look("2026-04-27", "2026-06-07")
    look("2027-05-31", "2027-07-11")
    // The next month's grid shares a week with the one before: only its own days are read.
    look("2027-06-28", "2027-08-08")
    assertEquals(listOf("2026-04-27" to "2026-05-14", "2027-06-16" to "2027-07-11", "2027-07-12" to "2027-08-08"), asked)
  }

  @Test fun aFailedOrEmptiedReadRemovesNothing() {
    val many = (10..49).map { ev("e$it", from.plusDays(it % 28L)) }
    have(*many.toTypedArray())
    assertThrows(IllegalStateException::class.java) { CalendarSync.readFar(cr, ACCOUNT, from, to, today) { _, _ -> error("offline") } }
    assertEquals(many.map { it.guid }, rows())
    // The failed read isn't taken as done; an answer missing them all at once is held.
    CalendarSync.readFar(cr, ACCOUNT, from, to, today) { _, _ -> window() }
    assertEquals(many.map { it.guid }, rows())
  }
}
