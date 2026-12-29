package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.accounts.Account
import android.content.ContentProviderOperation
import android.content.ContentResolver
import android.content.ContentUris
import android.content.ContentValues
import android.content.Context
import android.database.ContentObserver
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.CalendarContract
import android.provider.CalendarContract.Calendars
import android.provider.CalendarContract.Events
import android.provider.CalendarContract.Instances
import android.provider.CalendarContract.Reminders
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.toArgb
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.ACCOUNT_TYPE
import io.github.yashwanthkamireddi.skykeep.sync.CalendarSync
import io.github.yashwanthkamireddi.skykeep.sync.EventExtras
import io.github.yashwanthkamireddi.skykeep.sync.seriesOf
import java.time.LocalDate
import java.time.ZoneId
import io.github.yashwanthkamireddi.skykeep.ui.sendChanges

/** A calendar the Calendar tab can show: Skykeep's own ([ours]), or another of the phone's. */
data class CalendarInfo(
  val id: Long,
  val name: String,
  val colour: Int,
  val shown: Boolean,
  val writable: Boolean,
  val ours: Boolean,
  /** The account it is in, for the phone's other calendars ("Google · alex@…"). */
  val account: String,
  /** Apple's id, for iCloud's own. */
  val guid: String? = null,
)

/** What an [Occurrence] is: an event, or one of the things Calendar shows beside them. */
enum class Kind { Event, Birthday, Holiday, Reminder }

/** The calendars Calendar makes itself, listed under Other: their ids are none of Android's. */
internal const val BIRTHDAYS = -1L
internal const val HOLIDAYS = -2L
internal const val REMINDERS = -3L
internal val MADE = listOf(BIRTHDAYS, HOLIDAYS, REMINDERS)

/** One occurrence on screen: an event, or one time a repeating event happens. */
data class Occurrence(
  val eventId: Long,
  val calendarId: Long,
  val title: String,
  val location: String?,
  /** Milliseconds; for an all-day one, ignored (its days are [firstDay]..[lastDay]). */
  val begin: Long,
  val end: Long,
  val allDay: Boolean,
  val colour: Int,
  val firstDay: LocalDate,
  val lastDay: LocalDate,
  val kind: Kind = Kind.Event,
  /** What it is beyond an event's row: a birthday's card, a reminder's guid. */
  val ref: String? = null,
)

/** An event as its detail and editor need it. */
data class EventDetail(
  val id: Long,
  val calendarId: Long,
  /** Apple's id (an occurrence's `<series>__<start>`), none until iCloud has it. */
  val syncId: String?,
  val title: String,
  val location: String?,
  val notes: String?,
  val start: Long,
  val end: Long,
  val allDay: Boolean,
  /** The rule of a series made on this phone and not yet replaced by iCloud's occurrences. */
  val rule: String?,
  /** The alerts this phone holds for it, minutes before its start. */
  val alerts: List<Int>,
  val writable: Boolean,
  val ours: Boolean,
  /** The event as last read from iCloud (the row's base), for asking Apple its repeat and alerts. */
  val base: uniffi.quince_mobile.Ev?,
  /** Its link: the one set here and not yet sent, else iCloud's. */
  val url: String? = null,
  /** Show As set here and not yet sent (true: free); null for whatever iCloud has. */
  val free: Boolean? = null,
) {
  /** One occurrence of an iCloud series: a change asks which events it is for. */
  val occurrence get() = seriesOf(syncId) != null
}

/** Which events of a series a change or a delete is for. */
enum class Scope { This, Future }

/**
 * Where the Calendar tab reads and writes: Android's Calendar for the Skykeep account (and, for
 * showing only, the phone's other calendars). Writes are the phone's own (marked changed), so the
 * sync sends them to iCloud as it sends any calendar app's. A screenshot test gives its own.
 */
interface CalendarSource {
  fun calendars(): List<CalendarInfo>
  fun occurrences(from: LocalDate, to: LocalDate, calendars: Set<Long>): List<Occurrence>
  fun event(id: Long): EventDetail?
  /** The new event's row id. */
  fun create(f: EventForm): Long?
  /** [link] and [free] are the event's link and Show As where they were changed, null where not. */
  fun update(before: EventDetail, f: EventForm, scope: Scope, alertsChanged: Boolean, repeatChanged: Boolean, link: String? = null, free: Boolean? = null)
  fun delete(e: EventDetail, scope: Scope)
  fun show(c: CalendarInfo, shown: Boolean)
  /** Makes a calendar in iCloud ([c] null), or renames or recolours one. Throws iCloud's reason when it can't. */
  fun keep(c: CalendarInfo?, name: String, colour: Int) {}
  /** Deletes a calendar from iCloud, its events with it. Throws iCloud's reason when it can't. */
  fun remove(c: CalendarInfo) {}
  /** Brings [from]..[to]'s events from iCloud where a sync hasn't: [watch] says when they land. */
  fun bring(from: LocalDate, to: LocalDate) {}
  /** A reminder ticked off, or back on. */
  fun tick(guid: String, done: Boolean) {}
  /** Calls [changed] (on the main thread) whenever the calendars or events change; returns its stop. */
  fun watch(changed: () -> Unit): () -> Unit
}

/** The tab's source: the phone's Calendar, unless a test gives another. */
val LocalCalendarSource = staticCompositionLocalOf<CalendarSource?> { null }

/** The phone's Calendar, for the Skykeep [account] (none: nothing of iCloud's is shown). */
class PhoneCalendar(private val context: Context, private val account: Account?, private val engine: uniffi.quince_mobile.AccountInterface) : CalendarSource {
  private val cr: ContentResolver get() = context.contentResolver
  private val prefs get() = context.getSharedPreferences("calendar", Context.MODE_PRIVATE)

  private fun Uri.asAdapter(a: Account) = buildUpon()
    .appendQueryParameter(CalendarContract.CALLER_IS_SYNCADAPTER, "true")
    .appendQueryParameter(Calendars.ACCOUNT_NAME, a.name)
    .appendQueryParameter(Calendars.ACCOUNT_TYPE, a.type)
    .build()

  private fun isOurs(type: String?, name: String?) = account != null && type == account.type && name == account.name

  override fun calendars(): List<CalendarInfo> {
    // The phone's other calendars are shown only once chosen here (iOS lists every account's;
    // Skykeep opens on iCloud's own), and that choice is Skykeep's alone: nothing is written
    // into another account's calendar.
    val others = prefs.getStringSet("shown", emptySet()).orEmpty()
    val out = ArrayList<CalendarInfo>()
    cr.query(
      Calendars.CONTENT_URI,
      arrayOf(Calendars._ID, Calendars.CALENDAR_DISPLAY_NAME, Calendars.CALENDAR_COLOR, Calendars.VISIBLE, Calendars.CALENDAR_ACCESS_LEVEL, Calendars.ACCOUNT_TYPE, Calendars.ACCOUNT_NAME, Calendars._SYNC_ID),
      // Another Skykeep account's (an earlier Apple Account's, kept) is never shown as this one's.
      "${Calendars.ACCOUNT_TYPE}!=? OR ${Calendars.ACCOUNT_NAME}=?", arrayOf(ACCOUNT_TYPE, account?.name ?: ""),
      "${Calendars.CALENDAR_DISPLAY_NAME} COLLATE NOCASE",
    )?.use { c ->
      while (c.moveToNext()) {
        val ours = isOurs(c.getString(5), c.getString(6))
        val id = c.getLong(0)
        out += CalendarInfo(
          id = id, name = c.getString(1).orEmpty(), colour = c.getInt(2),
          shown = if (ours) c.getInt(3) != 0 else id.toString() in others,
          writable = ours && c.getInt(4) >= Calendars.CAL_ACCESS_CONTRIBUTOR,
          ours = ours, account = c.getString(6).orEmpty(), guid = if (ours) c.getString(7) else null,
        )
      }
    }
    return out.sortedBy { !it.ours } + made()
  }

  /** Birthdays, Holidays and Reminders, shown until switched off, as on iPhone. */
  private fun made(): List<CalendarInfo> {
    if (account == null) return emptyList()
    val hidden = prefs.getStringSet("hidden", emptySet()).orEmpty()
    fun one(id: Long, name: Int, colour: Long) =
      CalendarInfo(id, context.getString(name), colour.toInt(), id.toString() !in hidden, writable = false, ours = false, account = "")
    return listOf(
      one(BIRTHDAYS, R.string.calendar_birthdays, 0xFF8E8E93), one(HOLIDAYS, R.string.calendar_holidays, 0xFF34C759), one(REMINDERS, R.string.app_reminders, 0xFF007AFF),
    )
  }

  private fun madeOccurrences(from: LocalDate, to: LocalDate, calendars: Set<Long>): List<Occurrence> = buildList {
    fun day(kind: Kind, calendar: Long, title: String, day: LocalDate, colour: Int, ref: String) {
      val at = day.atStartOfDay(java.time.ZoneOffset.UTC).toInstant().toEpochMilli()
      add(Occurrence(-1, calendar, title, null, at, at + 86_400_000, true, colour, day, day, kind, ref))
    }
    if (BIRTHDAYS in calendars && account != null) for (b in birthdays(context, engine, account, from, to)) {
      day(Kind.Birthday, BIRTHDAYS, context.getString(R.string.calendar_birthday_of, b.name), b.day, 0xFF8E8E93.toInt(), b.contact.toString())
    }
    if (HOLIDAYS in calendars) for (h in holidays(engine, from, to)) day(Kind.Holiday, HOLIDAYS, h.name, h.day, 0xFF34C759.toInt(), h.id)
    // Done, it is off the calendar, as on the desktop.
    if (REMINDERS in calendars) for (r in remindersDue(engine, from, to)) if (!r.done) {
      val colour = io.github.yashwanthkamireddi.skykeep.ui.colourOf(r.colour).toArgb()
      if (r.at == null) day(Kind.Reminder, REMINDERS, r.title, r.day, colour, r.guid)
      else add(Occurrence(-1, REMINDERS, r.title, null, r.at, r.at, false, colour, r.day, r.day, Kind.Reminder, r.guid))
    }
  }

  override fun bring(from: LocalDate, to: LocalDate) { bringEvents(context, engine, from, to) }

  override fun tick(guid: String, done: Boolean) {
    engine.reminderTick(guid, done)
    io.github.yashwanthkamireddi.skykeep.ui.remindersChanged(context)
  }

  override fun occurrences(from: LocalDate, to: LocalDate, calendars: Set<Long>): List<Occurrence> {
    val made = madeOccurrences(from, to, calendars)
    if (calendars.none { it >= 0 }) return made
    val uri = Instances.CONTENT_BY_DAY_URI.buildUpon()
      .appendPath(julian(from).toString()).appendPath(julian(to).toString()).build()
    val out = ArrayList<Occurrence>()
    cr.query(
      uri,
      arrayOf(Instances.EVENT_ID, Instances.CALENDAR_ID, Instances.TITLE, Instances.EVENT_LOCATION, Instances.BEGIN, Instances.END, Instances.ALL_DAY, Instances.DISPLAY_COLOR, Instances.START_DAY, Instances.END_DAY),
      "${Instances.CALENDAR_ID} IN (${calendars.joinToString(",")}) AND ${Events.DELETED}=0",
      null, "${Instances.BEGIN} ASC",
    )?.use { c ->
      while (c.moveToNext()) {
        out += Occurrence(
          eventId = c.getLong(0), calendarId = c.getLong(1), title = c.getString(2).orEmpty(),
          location = c.getString(3)?.takeIf { it.isNotBlank() }, begin = c.getLong(4), end = c.getLong(5),
          allDay = c.getInt(6) != 0, colour = c.getInt(7),
          firstDay = fromJulian(c.getInt(8)),
          // An event ending exactly at midnight ends on the day before (Android counts that day).
          lastDay = fromJulian(c.getInt(9)).let { d -> if (c.getInt(6) == 0 && c.getLong(5) > c.getLong(4) && isMidnight(c.getLong(5)) && d > fromJulian(c.getInt(8))) d.minusDays(1) else d },
        )
      }
    }
    return out + made
  }

  private fun isMidnight(ms: Long) =
    java.time.Instant.ofEpochMilli(ms).atZone(ZoneId.systemDefault()).toLocalTime() == java.time.LocalTime.MIDNIGHT

  override fun event(id: Long): EventDetail? {
    val e = cr.query(
      ContentUris.withAppendedId(Events.CONTENT_URI, id),
      arrayOf(
        Events.CALENDAR_ID, Events._SYNC_ID, Events.TITLE, Events.EVENT_LOCATION, Events.DESCRIPTION, Events.DTSTART,
        Events.DTEND, Events.DURATION, Events.ALL_DAY, Events.RRULE, Events.CALENDAR_ACCESS_LEVEL, Events.ACCOUNT_TYPE,
        Events.ACCOUNT_NAME, Events.SYNC_DATA2, Events.DELETED,
        Events.SYNC_DATA6,
      ),
      null, null, null,
    )?.use { c ->
      if (!c.moveToFirst() || c.getInt(14) != 0) return@use null
      val ours = isOurs(c.getString(11), c.getString(12))
      val start = c.getLong(5)
      val end = if (c.isNull(6)) start + (c.getString(7)?.let(::durationMs) ?: 3_600_000L) else c.getLong(6)
      val base = if (ours) c.getString(13)?.let { CalendarSync.evFromJson(it) } else null
      val waiting = EventExtras.parse(if (ours) c.getString(15) else null)
      EventDetail(
        id = id, calendarId = c.getLong(0), syncId = c.getString(1), title = c.getString(2).orEmpty(),
        location = c.getString(3)?.takeIf { it.isNotBlank() }, notes = c.getString(4)?.takeIf { it.isNotBlank() },
        start = start, end = end, allDay = c.getInt(8) != 0, rule = c.getString(9)?.takeIf { it.isNotBlank() },
        alerts = emptyList(), writable = ours && c.getInt(10) >= Calendars.CAL_ACCESS_CONTRIBUTOR, ours = ours,
        base = base, url = (waiting.url ?: base?.url)?.ifEmpty { null }, free = waiting.free,
      )
    } ?: return null
    return e.copy(alerts = alertsOf(id))
  }

  private fun alertsOf(id: Long): List<Int> =
    cr.query(Reminders.CONTENT_URI, arrayOf(Reminders.MINUTES), "${Reminders.EVENT_ID}=?", arrayOf(id.toString()), null)
      ?.use { c -> buildList { while (c.moveToNext()) add(c.getInt(0)) } }?.distinct()?.sortedDescending() ?: emptyList()

  private fun values(m: Map<String, Any?>) = ContentValues().apply {
    for ((k, v) in m) when (v) {
      null -> putNull(k)
      is Long -> put(k, v)
      is Int -> put(k, v)
      else -> put(k, v.toString())
    }
  }

  /** What an edit says beyond the columns, laid over what the row already waits to send. */
  private fun extrasOp(a: Account, id: Long, extras: EventExtras): ContentProviderOperation? {
    if (extras.empty) return null
    val kept = cr.query(ContentUris.withAppendedId(Events.CONTENT_URI, id).asAdapter(a), arrayOf(Events.SYNC_DATA6), null, null, null)
      ?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
    return ContentProviderOperation.newUpdate(ContentUris.withAppendedId(Events.CONTENT_URI, id).asAdapter(a))
      .withValue(Events.SYNC_DATA6, EventExtras.parse(kept).then(extras).json()).build()
  }

  /** Writes one change whole, and asks for it to go to iCloud now. */
  private fun write(a: Account, ops: ArrayList<ContentProviderOperation>) =
    cr.applyBatch(CalendarContract.AUTHORITY, ops).also { sendChanges(a, CalendarContract.AUTHORITY) }

  override fun create(f: EventForm): Long? {
    val a = account ?: return null
    val ops = ArrayList<ContentProviderOperation>()
    // The phone's own write: Android marks it new, and the sync makes it in iCloud.
    ops += ContentProviderOperation.newInsert(Events.CONTENT_URI).withValues(values(eventColumns(f, ZoneId.systemDefault(), repeat = true))).build()
    ops += CalendarSync.alertOps(a, null, 0, f.alerts)
    // What the editor set is what iCloud gets: "None" too, never iCloud's default in its place.
    // In the same batch, so the sync never finds the new row without it.
    ops += ContentProviderOperation.newUpdate(Events.CONTENT_URI.asAdapter(a))
      .withSelection("${Events._ID}=?", arrayOf("")).withSelectionBackReference(0, 0)
      .withValue(Events.SYNC_DATA6, EventExtras(alerts = f.alerts, url = f.url.trim().ifEmpty { null }, free = f.free.takeIf { it }).json()).build()
    val made = write(a, ops)
    return made.firstOrNull()?.uri?.lastPathSegment?.toLongOrNull()
  }

  override fun update(before: EventDetail, f: EventForm, scope: Scope, alertsChanged: Boolean, repeatChanged: Boolean, link: String?, free: Boolean?) {
    val a = account ?: return
    val zone = ZoneId.systemDefault()
    // An iCloud occurrence keeps its series in iCloud: no rule on its row (Android would repeat
    // it here as well), its repeat sent as the change says; it stays in its series' calendar.
    val occurrence = before.occurrence
    val columns = eventColumns(f, zone, repeat = !occurrence).toMutableMap()
    if (occurrence) columns[Events.CALENDAR_ID] = before.calendarId
    val ops = ArrayList<ContentProviderOperation>()
    ops += ContentProviderOperation.newUpdate(ContentUris.withAppendedId(Events.CONTENT_URI, before.id)).withValues(values(columns)).build()
    if (alertsChanged) ops += CalendarSync.alertOps(a, before.id, null, f.alerts)
    val extras = EventExtras(
      alerts = f.alerts.takeIf { alertsChanged },
      repeat = if (repeatChanged && before.syncId != null) f.repeat.orEmpty() else null,
      future = if (occurrence) scope == Scope.Future || repeatChanged else null,
      url = link?.trim(), free = free,
    )
    extrasOp(a, before.id, extras)?.let { ops += it }
    // All Future Events: the later occurrences show the new words at once. Their tags are let go
    // of, so the next read writes each again from iCloud, whatever iCloud made of the change.
    if (extras.future == true) {
      val later = ContentValues().apply {
        put(Events.TITLE, f.title.trim()); put(Events.EVENT_LOCATION, f.location.trim().ifEmpty { null })
        put(Events.DESCRIPTION, f.notes.trim().ifEmpty { null }); putNull(Events.SYNC_DATA1)
      }
      ops += ContentProviderOperation.newUpdate(Events.CONTENT_URI.asAdapter(a))
        .withSelection(laterOf(before), laterArgs(before)).withValues(later).build()
    }
    write(a, ops)
  }

  /** The later occurrences of [e]'s series on this phone, and none of anything else. By their
   * calendar, not their account: Android updates the bare table, which has no account in it, and
   * refused every All Future Events. */
  private fun laterOf(e: EventDetail) =
    "${Events.CALENDAR_ID}=? AND ${Events._SYNC_ID} LIKE ? ESCAPE '\\' AND ${Events.DTSTART}>? AND ${Events._ID}!=?"

  private fun laterArgs(e: EventDetail) = arrayOf(
    e.calendarId.toString(), seriesOf(e.syncId)!!.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "\\_\\_%",
    e.start.toString(), e.id.toString(),
  )

  override fun delete(e: EventDetail, scope: Scope) {
    val a = account ?: return
    if (!e.ours) return
    val ops = ArrayList<ContentProviderOperation>()
    val future = e.occurrence && scope == Scope.Future
    // Which events it is for, said on the row before it is marked deleted, in one batch: over
    // whatever an edit not yet sent said, and never without it.
    if (e.occurrence) extrasOp(a, e.id, EventExtras(future = future))?.let { ops += it }
    // The phone's own delete: Android marks it, and the sync deletes it in iCloud.
    ops += ContentProviderOperation.newDelete(ContentUris.withAppendedId(Events.CONTENT_URI, e.id)).build()
    // The later occurrences go from the phone at once, as the sync's own removal (iCloud's
    // delete of the series' rest covers them); should iCloud refuse, the next read brings them back.
    if (future) ops += ContentProviderOperation.newDelete(Events.CONTENT_URI.asAdapter(a)).withSelection(laterOf(e), laterArgs(e)).build()
    write(a, ops)
  }

  override fun keep(c: CalendarInfo?, name: String, colour: Int) {
    val a = account ?: return
    val hex = "#%06x".format(java.util.Locale.ROOT, colour and 0xFFFFFF)
    val guid = c?.guid
    // Told to iCloud first: only it can say the name is taken. Then this phone, at once.
    if (c == null || guid == null) CalendarSync.addCalendar(cr, a, uniffi.quince_mobile.Cal(engine.calendarMake(name, hex), name, hex, true))
    else {
      engine.calendarChange(guid, name.takeIf { it != c.name }, hex.takeIf { colour != c.colour })
      cr.update(Calendars.CONTENT_URI.asAdapter(a), ContentValues().apply { put(Calendars.CALENDAR_DISPLAY_NAME, name); put(Calendars.CALENDAR_COLOR, colour) }, "${Calendars._ID}=?", arrayOf(c.id.toString()))
    }
  }

  override fun remove(c: CalendarInfo) {
    val a = account ?: return
    engine.calendarRemove(c.guid ?: return)
    cr.delete(Calendars.CONTENT_URI.asAdapter(a), "${Calendars._ID}=?", arrayOf(c.id.toString()))
  }

  override fun show(c: CalendarInfo, shown: Boolean) {
    if (c.ours) {
      val a = account ?: return
      // A setting of this phone's, never sent to iCloud; every calendar app here follows it.
      cr.update(Calendars.CONTENT_URI.asAdapter(a), ContentValues().apply { put(Calendars.VISIBLE, if (shown) 1 else 0) }, "${Calendars._ID}=?", arrayOf(c.id.toString()))
    } else if (c.id in MADE) {
      val now = prefs.getStringSet("hidden", emptySet()).orEmpty().toMutableSet()
      if (shown) now -= c.id.toString() else now += c.id.toString()
      prefs.edit().putStringSet("hidden", now).apply()
    } else {
      val now = prefs.getStringSet("shown", emptySet()).orEmpty().toMutableSet()
      if (shown) now += c.id.toString() else now -= c.id.toString()
      prefs.edit().putStringSet("shown", now).apply()
    }
  }

  override fun watch(changed: () -> Unit): () -> Unit {
    val main = Handler(Looper.getMainLooper())
    val tick = Runnable { changed() }
    val observer = object : ContentObserver(main) {
      // A sync writes in batches: one read for the lot, a moment after the last.
      override fun onChange(selfChange: Boolean) { main.removeCallbacks(tick); main.postDelayed(tick, 250) }
    }
    runCatching { cr.registerContentObserver(CalendarContract.CONTENT_URI, true, observer) }
    // Birthdays and reminders come with their own syncs, which leave the phone's Calendar as it was.
    val stop = io.github.yashwanthkamireddi.skykeep.sync.Outcome.watch(context) { main.removeCallbacks(tick); main.postDelayed(tick, 250) }
    return { main.removeCallbacks(tick); stop(); runCatching { cr.unregisterContentObserver(observer) } }
  }
}

/** Android's Julian day for a date (the Instances table's START_DAY), and back. */
internal fun julian(d: LocalDate): Int = (d.toEpochDay() + 2_440_588).toInt()
internal fun fromJulian(j: Int): LocalDate = LocalDate.ofEpochDay(j - 2_440_588L)

/** An RFC 5545 duration ("PT3600S", "P1D", "PT1H30M") in milliseconds. */
internal fun durationMs(d: String): Long? {
  Regex("^P(\\d+)S$").matchEntire(d)?.let { return it.groupValues[1].toLong() * 1000 }
  val m = Regex("^P(?:(\\d+)W)?(?:(\\d+)D)?(?:T(?:(\\d+)H)?(?:(\\d+)M)?(?:(\\d+)S)?)?$").matchEntire(d) ?: return null
  val (w, day, h, min, sec) = m.destructured
  fun n(x: String) = x.toLongOrNull() ?: 0
  return ((n(w) * 7 + n(day)) * 86_400 + n(h) * 3_600 + n(min) * 60 + n(sec)) * 1000
}
