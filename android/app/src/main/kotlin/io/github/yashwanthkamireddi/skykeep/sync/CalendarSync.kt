package io.github.yashwanthkamireddi.skykeep.sync

import android.accounts.Account
import android.content.ContentProviderOperation
import android.content.ContentResolver
import android.content.ContentValues
import android.content.res.Resources
import android.graphics.Color
import android.net.Uri
import android.provider.CalendarContract
import android.provider.CalendarContract.Calendars
import android.provider.CalendarContract.Events
import io.github.yashwanthkamireddi.skykeep.R
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.TimeZone
import org.json.JSONObject
import uniffi.quince_mobile.Cal
import uniffi.quince_mobile.CalendarWindow
import uniffi.quince_mobile.ChangeKind
import uniffi.quince_mobile.CalendarSent
import uniffi.quince_mobile.Ev
import uniffi.quince_mobile.EventScope
import uniffi.quince_mobile.PhoneEvent
import uniffi.quince_mobile.SendState
import uniffi.quince_mobile.RepeatRead
import uniffi.quince_mobile.readRepeat

/**
 * iCloud's calendars and Android's Calendar, both ways, for the span the engine reads: each
 * calendar a calendar under the Skykeep account (found again by Apple's id, `_SYNC_ID`), editable
 * here where iCloud lets it be; each event, and each occurrence of a repeating one, an event found
 * again the same way.
 *
 * Each sync sends first, then reads. Sending: what Android marks changed (DIRTY), new (no
 * `_SYNC_ID`) or deleted is handed to the engine's outbox — the desktop's own queue and sending
 * code — as it is now against the event as last synced (its base, in SYNC_DATA2): sent by its id
 * however far from today, only what changed here written, one occurrence of a repeat changed
 * alone, as "This Event" on an iPhone. A row stays marked changed until the engine says it went
 * or was refused, and takes Apple's answer as its new base. Reading: an event rewritten only when its etag (SYNC_DATA1) changed,
 * never one still waiting to be sent, and removed when gone from iCloud — events outside the span
 * are left alone, since nothing was read about them. Every event iCloud sends is matched against
 * all of the account's, wherever they start: matched only within the span, one that began before
 * it (or on its last day) was put in again on every sync.
 */
object CalendarSync {
  data class Result(val calendars: Int, val added: Int, val updated: Int, val removed: Int, val unchanged: Int, val held: Int)

  data class Sent(val sent: Int, val failed: Int, val later: Int, val reason: String?, val held: Int)

  /** The circuit breaker: more than this many events at once, and a tenth of them, waits. */
  private const val MASS = 25
  /** No edit made here waits on the row. Android leaves the mark empty, not 0, on a row the sync
   * itself put in: asked for 0, nothing iCloud changed later ever reached it. */
  private const val UNEDITED = "${Events.DIRTY} IS NOT 1"
  /** So few events going at once are the person's own doing, however many days each had. */
  private const val FEW = 3

  /** An event made on this phone and not yet known to be in iCloud (SYNC_DATA5). */
  private const val MADE_HERE = "made-here"

  /**
   * How rows are written here (SYNC_DATA3): an older one is rewritten from iCloud on the next
   * sync. 3 = the base keeps the event's link (url), so an edit here leaves it as iCloud has it;
   * 4 = the event's iCloud alerts are its alarms here.
   */
  private const val FORMAT = "4"

  /**
   * The span every sync reads: a month back and a year ahead, both days included, in the phone's
   * zone. No wider: Apple answers 28 days at a time, two requests each, so this is already some
   * thirty requests an hour, and a year more would double them for months rarely looked at. A
   * month outside it is read when it is looked at ([readFar]).
   */
  fun span(today: LocalDate = LocalDate.now()): Pair<String, String> =
    today.minusMonths(1).toString() to today.plusMonths(12).toString()

  /** The days outside the span read since the last sync, and whose account's. */
  private var far: Pair<Account, Set<LocalDate>>? = null

  /** A sync ran: a month outside the span is read again when next looked at. */
  fun forgetFar() = synchronized(this) { far = null }

  /**
   * The days from `from` to `to` outside the span and not read since the last sync, each run
   * before and after the span read with `read` and written in as a sync writes the span: matched
   * by Apple's id against every row, one changed here left alone, and only what began in the days
   * read taken as gone. A failed read throws before anything is written.
   */
  fun readFar(cr: ContentResolver, account: Account, from: LocalDate, to: LocalDate, today: LocalDate = LocalDate.now(), read: (String, String) -> CalendarWindow) {
    val (first, last) = span(today).let { (a, b) -> LocalDate.parse(a) to LocalDate.parse(b) }
    val had = synchronized(this) { far?.takeIf { it.first == account }?.second.orEmpty() }
    val missing = generateSequence(from) { it.plusDays(1) }.takeWhile { it <= to }.filter { (it < first || it > last) && it !in had }.toList()
    for (run in missing.partition { it < first }.toList()) {
      if (run.isEmpty()) continue
      val (start, end) = run.first().toString() to run.last().toString()
      sync(cr, account, read(start, end), start, end, confirmed = false)
      synchronized(this) { far = account to (far?.takeIf { it.first == account }?.second.orEmpty() + run) }
    }
  }

  /** Whether a change made on this phone waits to be sent. */
  fun waiting(cr: ContentResolver, account: Account): Boolean =
    cr.query(
      Events.CONTENT_URI.asAdapter(account), arrayOf(Events._ID),
      "${Events.ACCOUNT_TYPE}=? AND ${Events.ACCOUNT_NAME}=? AND (${Events.DIRTY}=1 OR ${Events.DELETED}=1)",
      arrayOf(account.type, account.name), null,
    )?.use { it.count > 0 } ?: false

  private fun Uri.asAdapter(a: Account) = buildUpon()
    .appendQueryParameter(CalendarContract.CALLER_IS_SYNCADAPTER, "true")
    .appendQueryParameter(Calendars.ACCOUNT_NAME, a.name)
    .appendQueryParameter(Calendars.ACCOUNT_TYPE, a.type)
    .build()

  /**
   * iCloud's calendars and the span's events written here, with `kept` — Apple's own version of
   * each event this sync sent — written too wherever it falls, so an event edited far from today
   * takes Apple's version as its base as one inside the span does.
   */
  fun sync(cr: ContentResolver, account: Account, window: CalendarWindow, from: String, to: String, confirmed: Boolean, kept: List<Ev> = emptyList()): Result =
    synchronized(this) {
      val read = window.events.map { it.guid }.toSet()
      download(cr, account, window.copy(events = window.events + kept.filter { it.guid !in read }), from, to, confirmed)
    }

  /**
   * The phone's changes handed to `send` (the engine's outbox, which sends them as the desktop
   * does: by id, against the version each was made from). Each row is let go of once the engine
   * says it went or was refused; one still waiting stays marked changed.
   */
  fun send(cr: ContentResolver, account: Account, confirmed: Boolean, words: Resources, send: (List<PhoneEvent>) -> CalendarSent): Pair<Sent, List<Ev>> =
    synchronized(this) { upload(cr, account, confirmed, words, send) }

  // --- Sending ---------------------------------------------------------------------------------

  /** A changed event, and what the person can change of it ([asRead]) as it was read to be sent. */
  private data class Change(val rowId: Long, val change: PhoneEvent, val read: List<String?>)

  /** Where [asRead]'s columns are in the query [upload] reads the changed events with. */
  private val READ_AT = listOf(4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 3, 15)

  private fun asRead(cr: ContentResolver, rowId: Long): List<String?> {
    val columns = arrayOf(
      Events.CALENDAR_ID, Events.TITLE, Events.EVENT_LOCATION, Events.DESCRIPTION, Events.DTSTART, Events.DTEND,
      Events.DURATION, Events.ALL_DAY, Events.EVENT_TIMEZONE, Events.RRULE, Events.DELETED,
      // Alerts, a repeat or the scope set in Skykeep's Calendar.
      Events.SYNC_DATA6,
    )
    return cr.query(android.content.ContentUris.withAppendedId(Events.CONTENT_URI, rowId), columns, null, null, null)
      ?.use { c -> if (c.moveToFirst()) columns.indices.map(c::getString) else null } ?: emptyList()
  }

  private fun upload(cr: ContentResolver, account: Account, confirmed: Boolean, words: Resources, send: (List<PhoneEvent>) -> CalendarSent): Pair<Sent, List<Ev>> {
    // Android's calendar row id → Apple's calendar id.
    val guidOf = HashMap<Long, String>()
    cr.query(
      Calendars.CONTENT_URI.asAdapter(account), arrayOf(Calendars._ID, Calendars._SYNC_ID),
      "${Calendars.ACCOUNT_TYPE}=? AND ${Calendars.ACCOUNT_NAME}=?", arrayOf(account.type, account.name), null,
    )?.use { c -> while (c.moveToNext()) c.getString(1)?.let { guidOf[c.getLong(0)] = it } }

    val changes = ArrayList<Change>()
    val dropped = ArrayList<Long>()
    val unknown = ArrayList<Long>()
    val refused = ArrayList<Pair<Long, String>>()
    cr.query(
      Events.CONTENT_URI.asAdapter(account),
      arrayOf(
        Events._ID, Events._SYNC_ID, Events.SYNC_DATA2, Events.DELETED, Events.CALENDAR_ID, Events.TITLE,
        Events.EVENT_LOCATION, Events.DESCRIPTION, Events.DTSTART, Events.DTEND, Events.DURATION,
        Events.ALL_DAY, Events.EVENT_TIMEZONE, Events.RRULE, Events.SYNC_DATA5, Events.SYNC_DATA6,
      ),
      "${Events.ACCOUNT_TYPE}=? AND ${Events.ACCOUNT_NAME}=? AND (${Events.DIRTY}=1 OR ${Events.DELETED}=1)",
      arrayOf(account.type, account.name), null,
    )?.use { c ->
      while (c.moveToNext()) {
        val rowId = c.getLong(0)
        val sync = c.getString(1)
        val baseJson = c.getString(2)
        val base = baseJson?.let(::evFromJson)
        // A base kept before links were has none to say: the engine reads Apple's first.
        val baseHasUrl = baseJson == null || runCatching { JSONObject(baseJson).has("url") }.getOrDefault(false)
        val deleted = c.getInt(3) != 0
        val made = c.getString(14) == MADE_HERE
        // What an edit in Skykeep's Calendar set beyond the columns: alerts, a repeat, the scope.
        val extras = EventExtras.parse(c.getString(15))
        val scope = if (extras.future == true) EventScope.FUTURE else null
        val calendar = guidOf[c.getLong(4)]
        fun ev(guid: String) = Ev(
          guid = guid, calendarGuid = calendar ?: "", title = c.getString(5) ?: "",
          location = c.getString(6)?.takeIf { it.isNotBlank() }, startsAt = 0, endsAt = 0,
          allDay = c.getInt(11) != 0, timezone = c.getString(12), notes = c.getString(7)?.takeIf { it.isNotBlank() },
          // The link has no place in the row: as the base had it (one set here goes beside, in extras).
          url = base?.url, etag = base?.etag,
        ).let { e -> times(e, c.getLong(8), if (c.isNull(9)) null else c.getLong(9), c.getString(10)) }
        fun change(kind: ChangeKind, guid: String, event: Ev?, was: Ev?, repeat: uniffi.quince_mobile.Repeat? = null, repeatChanged: Boolean = false, alerts: List<Int>? = extras.alerts) =
          Change(rowId, PhoneEvent(kind, guid, event, was, repeat, baseHasUrl, alerts?.map { it.toLong() }, repeatChanged, scope, extras.url, extras.free), READ_AT.map(c::getString))
        /** A new event sent as `guid`: its repeat read the way the engine reads an .ics rule. */
        fun create(guid: String) {
          val read = c.getString(13)?.takeIf { it.isNotBlank() }?.let { rule ->
            val e = ev("")
            readRepeat(rule, e.startsAt, e.allDay, e.timezone, ZoneId.systemDefault().id)
          }
          if (read is RepeatRead.Refused) {
            refused += rowId to words.getString(R.string.sync_event_repeat_refused, read.reason)
          } else {
            // Its alerts as set in Skykeep, else those another app gave it here; none leaves
            // iCloud's default alerts to it.
            val alerts = extras.alerts ?: alertsOf(cr, rowId).takeIf { it.isNotEmpty() }
            changes += change(ChangeKind.CREATE, guid, ev(guid), null, (read as? RepeatRead.Repeats)?.repeat, alerts = alerts)
          }
        }
        /** An edit: with its repeat, when Skykeep's Calendar set one, read as an .ics rule is. */
        fun update(guid: String) {
          val rule = extras.repeat
          if (rule == null) { changes += change(ChangeKind.UPDATE, guid, ev(guid), base); return }
          val e = ev(guid)
          val read = rule.takeIf { it.isNotBlank() }?.let { readRepeat(it, e.startsAt, e.allDay, e.timezone, ZoneId.systemDefault().id) }
          if (read is RepeatRead.Refused) refused += rowId to words.getString(R.string.sync_event_repeat_refused, read.reason)
          else changes += change(ChangeKind.UPDATE, guid, e, base, (read as? RepeatRead.Repeats)?.repeat, repeatChanged = true)
        }
        when {
          deleted && sync == null -> dropped += rowId
          // Made here and deleted before iCloud said it had it: deleted there too, if it got there.
          deleted && made -> changes += change(ChangeKind.DELETE, sync!!, ev(sync), null)
          // Made here, its first send not answered yet: handed over again as the same new event.
          // Without its mark it read as an event this phone knew nothing of, was rewritten from
          // iCloud, which didn't have it, and was deleted.
          made && sync != null && calendar != null -> create(sync)
          // Changed with no base (an event written before bases were kept): never sent; read again.
          base == null && sync != null -> unknown += rowId
          deleted -> changes += change(ChangeKind.DELETE, sync!!, null, base)
          calendar == null -> refused += rowId to words.getString(R.string.sync_event_not_icloud)
          sync == null -> {
            // New here: its id chosen now and kept, and marked as made here until iCloud has it,
            // so a send repeated after a lost answer finds the event made rather than making a
            // second, and a send that didn't land is made again, never taken for unknown.
            val guid = java.util.UUID.randomUUID().toString().uppercase()
            cr.update(
              Events.CONTENT_URI.asAdapter(account), ContentValues().apply { put(Events._SYNC_ID, guid); put(Events.SYNC_DATA5, MADE_HERE) },
              "${Events._ID}=?", arrayOf(rowId.toString()),
            )
            create(guid)
          }
          else -> update(sync)
        }
      }
    }
    for (id in dropped) removeRow(cr, account, id)
    for (id in unknown) restore(cr, account, id)
    for ((id, why) in refused) settled(cr, account, id, kept = why)
    val refusedReason = refused.firstOrNull()?.second
    if (changes.isEmpty()) return Sent(0, refused.size, 0, refusedReason, 0) to emptyList()
    if (!confirmed && changes.size > MASS && changes.size * 10 > count(cr, account)) {
      return Sent(0, refused.size, 0, refusedReason, changes.size) to emptyList()
    }
    val out = send(changes.map { it.change })
    val states = out.settled.associateBy { it.guid }
    var sent = 0; var failed = refused.size; var later = 0; var reason = refusedReason
    for (c in changes) {
      when (val s = states[c.change.guid]?.state) {
        is SendState.Sent -> {
          sent++
          when {
            c.change.kind == ChangeKind.DELETE -> removeRow(cr, account, c.rowId)
            asRead(cr, c.rowId) == c.read -> settled(cr, account, c.rowId)
            // Edited again while it was being sent: still changed, from what iCloud has now.
            // Settled, the newer edit was read over with the older one and lost.
            else -> c.change.event?.let { sentThen(cr, account, c.rowId, it) }
          }
        }
        // Kept by the engine, in order, and handed over again next time: the row stays changed.
        is SendState.Waiting, null -> later++
        // Kept by the engine for Try Again or Discard (Settings, Not Sent); here the row is let
        // go of, and the next read shows iCloud's own.
        is SendState.Refused -> { reason = s.reason; failed++; settled(cr, account, c.rowId, kept = s.reason) }
      }
    }
    return Sent(sent, failed, later, reason, 0) to out.kept
  }

  /**
   * An event's moments as the engine keeps them: a timed one as the instant; an all-day one as
   * midnight on this phone's clock of its date, where Android keeps the date at UTC midnight —
   * the inverse of [values]. An end given as a DURATION (a repeating event's) is worked out.
   */
  private fun times(e: Ev, startMs: Long, endMs: Long?, duration: String?): Ev {
    val end = endMs ?: (startMs + (duration?.let(::durationMs) ?: 3_600_000))
    return if (e.allDay) {
      fun local(ms: Long) = Instant.ofEpochMilli(ms).atZone(ZoneOffset.UTC).toLocalDate()
        .atStartOfDay(ZoneId.systemDefault()).toEpochSecond()
      e.copy(startsAt = local(startMs), endsAt = local(end), timezone = null)
    } else {
      e.copy(startsAt = startMs / 1000, endsAt = end / 1000)
    }
  }

  /**
   * An RFC 5545 duration in milliseconds: "P1W", "P1D", "PT1H30M", "P1DT2H", and the "P3600S"
   * Android's own Calendar writes (seconds with no T). None for anything else.
   */
  private fun durationMs(d: String): Long? {
    Regex("^P(\\d+)S$").matchEntire(d)?.let { return it.groupValues[1].toLong() * 1000 }
    val m = Regex("^P(?:(\\d+)W)?(?:(\\d+)D)?(?:T(?:(\\d+)H)?(?:(\\d+)M)?(?:(\\d+)S)?)?$").matchEntire(d) ?: return null
    val (w, day, h, min, sec) = m.destructured
    fun n(x: String) = x.toLongOrNull() ?: 0
    val total = ((n(w) * 7 + n(day)) * 86_400 + n(h) * 3_600 + n(min) * 60 + n(sec)) * 1000
    return total.takeIf { it > 0 }
  }

  /**
   * Sent, or refused: no longer waiting. A refusal's reason is kept on the row (SYNC_DATA4) for as
   * long as iCloud doesn't have it, so the app says so every time rather than once; a row written
   * from iCloud, or sent, has none.
   */
  private fun settled(cr: ContentResolver, account: Account, rowId: Long, kept: String? = null) {
    cr.update(
      Events.CONTENT_URI.asAdapter(account),
      ContentValues().apply {
        put(Events.DIRTY, 0)
        putNull(Events.SYNC_DATA1)
        putNull(Events.SYNC_DATA6)
        if (kept != null) put(Events.SYNC_DATA4, kept) else putNull(Events.SYNC_DATA4)
      },
      "${Events._ID}=?", arrayOf(rowId.toString()),
    )
  }

  /** Sent as `event`, and edited since: what iCloud has is its base now, and it stays changed. */
  private fun sentThen(cr: ContentResolver, account: Account, rowId: Long, event: Ev) {
    cr.update(
      Events.CONTENT_URI.asAdapter(account),
      ContentValues().apply {
        put(Events.SYNC_DATA2, evJson(event))
        putNull(Events.SYNC_DATA5)
        putNull(Events.SYNC_DATA4)
        put(Events.DIRTY, 1)
      },
      "${Events._ID}=?", arrayOf(rowId.toString()),
    )
  }

  /**
   * Events made on this phone that iCloud couldn't take, so on this phone alone, and the first
   * one's reason where it reads as words; an event iCloud has is never counted (#310).
   */
  fun onlyHere(cr: ContentResolver, account: Account): Pair<Int, String?> =
    cr.query(
      Events.CONTENT_URI.asAdapter(account), arrayOf(Events.SYNC_DATA4),
      "${Events.ACCOUNT_TYPE}=? AND ${Events.ACCOUNT_NAME}=? AND ${Events.DELETED}=0 AND ${Events.SYNC_DATA4} IS NOT NULL AND ${Events.SYNC_DATA5}=?",
      arrayOf(account.type, account.name, MADE_HERE), null,
    )?.use { c -> c.count to (if (c.moveToFirst()) Outcome.readable(c.getString(0)) else null) } ?: (0 to null)

  private fun restore(cr: ContentResolver, account: Account, rowId: Long) {
    cr.update(
      Events.CONTENT_URI.asAdapter(account),
      ContentValues().apply { put(Events.DIRTY, 0); put(Events.DELETED, 0); putNull(Events.SYNC_DATA1); putNull(Events.SYNC_DATA6) },
      "${Events._ID}=?", arrayOf(rowId.toString()),
    )
  }

  /**
   * An event's alarm rows replaced by `alerts` (minutes before its start, an all-day event's from
   * its day's midnight, as both Apple and Android count them): the event's old rows deleted
   * (`eventId`), or, for an event inserted in the same batch, its new id taken from operation
   * `back`. Written as the sync adapter, so the event isn't marked changed here.
   */
  internal fun alertOps(a: Account, eventId: Long?, back: Int?, alerts: List<Int>): List<ContentProviderOperation> = buildList {
    if (eventId != null) add(ContentProviderOperation.newDelete(CalendarContract.Reminders.CONTENT_URI.asAdapter(a)).withSelection("${CalendarContract.Reminders.EVENT_ID}=?", arrayOf(eventId.toString())).build())
    for (m in alerts.distinct()) {
      val op = ContentProviderOperation.newInsert(CalendarContract.Reminders.CONTENT_URI.asAdapter(a))
        .withValue(CalendarContract.Reminders.MINUTES, m).withValue(CalendarContract.Reminders.METHOD, CalendarContract.Reminders.METHOD_ALERT)
      add((if (back != null) op.withValueBackReference(CalendarContract.Reminders.EVENT_ID, back) else op.withValue(CalendarContract.Reminders.EVENT_ID, eventId)).build())
    }
  }

  /** The alerts Android holds for an event row: minutes before its start, as Apple counts them. */
  private fun alertsOf(cr: ContentResolver, rowId: Long): List<Int> =
    cr.query(
      CalendarContract.Reminders.CONTENT_URI, arrayOf(CalendarContract.Reminders.MINUTES),
      "${CalendarContract.Reminders.EVENT_ID}=?", arrayOf(rowId.toString()), null,
    )?.use { c -> buildList { while (c.moveToNext()) add(c.getInt(0)) } }?.distinct()?.sortedDescending() ?: emptyList()

  private fun removeRow(cr: ContentResolver, account: Account, rowId: Long) {
    cr.delete(Events.CONTENT_URI.asAdapter(account), "${Events._ID}=?", arrayOf(rowId.toString()))
  }

  private fun count(cr: ContentResolver, account: Account): Int =
    cr.query(
      Events.CONTENT_URI.asAdapter(account), arrayOf(Events._ID),
      "${Events.ACCOUNT_TYPE}=? AND ${Events.ACCOUNT_NAME}=?", arrayOf(account.type, account.name), null,
    )?.use { it.count } ?: 0

  // --- Reading ---------------------------------------------------------------------------------

  private fun download(cr: ContentResolver, account: Account, window: CalendarWindow, from: String, to: String, confirmed: Boolean): Result {
    val ids = calendars(cr, account, window.calendars)
    val zone = ZoneId.systemDefault()
    // The span's bounds as moments: its first day's start to the day after its last. An
    // all-day event is kept at UTC midnight, so it is held to the span by its date in UTC.
    val first = LocalDate.parse(from)
    val after = LocalDate.parse(to).plusDays(1)
    val start = first.atStartOfDay(zone).toInstant().toEpochMilli()
    val end = after.atStartOfDay(zone).toInstant().toEpochMilli()
    val startUtc = first.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
    val endUtc = after.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()

    data class Local(val id: Long, val etag: String?, val starts: Long, val allDay: Boolean, val pending: Boolean, val format: String?)
    val local = HashMap<String, Local>()
    val extra = ArrayList<Long>()
    cr.query(
      Events.CONTENT_URI.asAdapter(account),
      arrayOf(Events._ID, Events._SYNC_ID, Events.SYNC_DATA1, Events.DTSTART, Events.ALL_DAY, Events.DIRTY, Events.DELETED, Events.SYNC_DATA3),
      "${Events.ACCOUNT_TYPE}=? AND ${Events.ACCOUNT_NAME}=?",
      arrayOf(account.type, account.name), null,
    )?.use { c ->
      while (c.moveToNext()) {
        val sync = c.getString(1) ?: continue
        val pending = c.getInt(5) != 0 || c.getInt(6) != 0
        if (sync in local) { if (!pending) extra += c.getLong(0); continue }
        local[sync] = Local(c.getLong(0), c.getString(2), c.getLong(3), c.getInt(4) != 0, pending, c.getString(7))
      }
    }
    fun inSpan(l: Local) = if (l.allDay) l.starts in startUtc until endUtc else l.starts in start until end

    var added = 0; var updated = 0; var unchanged = 0
    val ops = ArrayList<ContentProviderOperation>()
    fun flush() { if (ops.isNotEmpty()) { cr.applyBatch(CalendarContract.AUTHORITY, ops); ops.clear() } }
    for (e in window.events) {
      val calendarId = ids[e.calendarGuid] ?: continue
      val have = local.remove(e.guid)
      // Changed here and not yet in iCloud: left as it is, sent on the next sync.
      if (have != null && have.pending) continue
      if (have != null && have.etag != null && have.etag == e.etag && have.format == FORMAT) { unchanged++; continue }
      if (ops.size > 300) flush()
      val values = values(e, calendarId)
      // Its iCloud alerts as its alarms, where Apple's answer said them; else left as they are.
      val alerts = window.alerts[e.guid]?.map { it.toInt() }
      if (alerts != null) values.put(Events.HAS_ALARM, if (alerts.isEmpty()) 0 else 1)
      val at = ops.size
      ops += if (have == null) {
        added++
        ContentProviderOperation.newInsert(Events.CONTENT_URI.asAdapter(account)).withValues(values).build()
      } else {
        updated++
        ContentProviderOperation.newUpdate(Events.CONTENT_URI.asAdapter(account))
          // Not over an edit made here since the rows were read: that goes to iCloud first.
          .withSelection("${Events._ID}=? AND $UNEDITED", arrayOf(have.id.toString())).withValues(values).build()
      }
      if (alerts != null) ops += alertOps(account, have?.id, if (have == null) at else null, alerts)
    }
    // Gone from iCloud: those in the span that iCloud did not send (never one waiting to be
    // sent). Outside it, left alone. Far fewer than here at once is held until confirmed.
    val going = local.filterValues { !it.pending && inSpan(it) }
    val gone = going.values.map { it.id }
    // One repeating event is a row for each of its days: a weekly one moved or deleted is fifty
    // rows and one change, not an answer with most of the calendar missing.
    val massive = gone.size > MASS && gone.size * 10 > (window.events.size + gone.size) &&
      going.keys.distinctBy { it.substringBefore("__") }.size > FEW
    val removing = if (massive && !confirmed) emptyList() else gone
    for (id in removing + extra) {
      if (ops.size > 300) flush()
      ops += ContentProviderOperation.newDelete(Events.CONTENT_URI.asAdapter(account))
        .withSelection("${Events._ID}=? AND $UNEDITED", arrayOf(id.toString())).build()
    }
    flush()
    return Result(ids.size, added, updated, removing.size + extra.size, unchanged, gone.size - removing.size)
  }

  /** The account's calendars made to match iCloud's; Apple's id → Android's row id. */
  private fun calendars(cr: ContentResolver, account: Account, wanted: List<Cal>): Map<String, Long> {
    val have = HashMap<String, Long>()
    cr.query(
      Calendars.CONTENT_URI.asAdapter(account), arrayOf(Calendars._ID, Calendars._SYNC_ID),
      "${Calendars.ACCOUNT_TYPE}=? AND ${Calendars.ACCOUNT_NAME}=?", arrayOf(account.type, account.name), null,
    )?.use { c -> while (c.moveToNext()) c.getString(1)?.let { have[it] = c.getLong(0) } }
    val out = HashMap<String, Long>()
    for (k in wanted) {
      val id = have.remove(k.guid)
      if (id != null) {
        cr.update(Calendars.CONTENT_URI.asAdapter(account), values(k), "${Calendars._ID}=?", arrayOf(id.toString()))
        out[k.guid] = id
      } else addCalendar(cr, account, k)?.let { out[k.guid] = it }
    }
    // A calendar gone from iCloud goes, its events with it.
    for (id in have.values) {
      cr.delete(Calendars.CONTENT_URI.asAdapter(account), "${Calendars._ID}=?", arrayOf(id.toString()))
    }
    return out
  }

  private fun values(k: Cal) = ContentValues().apply {
    put(Calendars.CALENDAR_DISPLAY_NAME, k.title)
    put(Calendars.CALENDAR_COLOR, k.colour?.let { runCatching { Color.parseColor(it) }.getOrNull() } ?: Color.rgb(0x1E, 0x88, 0xE5))
    // Editable here where iCloud lets it be; a subscription or a calendar shared read-only
    // stays read-only.
    put(Calendars.CALENDAR_ACCESS_LEVEL, if (k.writable) Calendars.CAL_ACCESS_OWNER else Calendars.CAL_ACCESS_READ)
    put(Calendars.SYNC_EVENTS, 1)
  }

  /** iCloud's calendar [k], new on this phone: its row. */
  internal fun addCalendar(cr: ContentResolver, account: Account, k: Cal): Long? =
    cr.insert(Calendars.CONTENT_URI.asAdapter(account), values(k).apply {
      put(Calendars.ACCOUNT_NAME, account.name)
      put(Calendars.ACCOUNT_TYPE, account.type)
      put(Calendars.NAME, k.guid)
      put(Calendars._SYNC_ID, k.guid)
      put(Calendars.OWNER_ACCOUNT, account.name)
      // Shown when it first arrives; after that, shown or hidden as the person chose here.
      put(Calendars.VISIBLE, 1)
      put(Calendars.CALENDAR_TIME_ZONE, TimeZone.getDefault().id)
    })?.lastPathSegment?.toLongOrNull()

  private fun values(e: Ev, calendarId: Long) = ContentValues().apply {
    put(Events.CALENDAR_ID, calendarId)
    put(Events._SYNC_ID, e.guid)
    put(Events.SYNC_DATA1, e.etag)
    put(Events.SYNC_DATA2, evJson(e))
    put(Events.SYNC_DATA3, FORMAT)
    putNull(Events.SYNC_DATA4)
    // In iCloud now (it came back from it): no longer one made here and waiting.
    putNull(Events.SYNC_DATA5)
    putNull(Events.SYNC_DATA6)
    put(Events.TITLE, e.title)
    put(Events.EVENT_LOCATION, e.location)
    put(Events.DESCRIPTION, e.notes)
    if (e.allDay) {
      // The engine gives an all-day event as midnight on this phone's clock; Android keeps
      // them as the same dates at midnight UTC, or they show a day early west of Greenwich.
      fun utcMidnight(seconds: Long): Long {
        val day = Instant.ofEpochSecond(seconds).atZone(ZoneId.systemDefault()).toLocalDate()
        return day.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
      }
      val startDay = utcMidnight(e.startsAt)
      put(Events.DTSTART, startDay)
      put(Events.DTEND, maxOf(utcMidnight(e.endsAt), startDay + 86_400_000))
      put(Events.ALL_DAY, 1)
      put(Events.EVENT_TIMEZONE, "UTC")
    } else {
      put(Events.DTSTART, e.startsAt * 1000)
      put(Events.DTEND, e.endsAt * 1000)
      put(Events.ALL_DAY, 0)
      put(Events.EVENT_TIMEZONE, e.timezone ?: TimeZone.getDefault().id)
    }
  }

  // --- The base, as kept in SYNC_DATA2 -------------------------------------------------------

  private fun evJson(e: Ev): String = JSONObject().apply {
    put("guid", e.guid); put("calendar", e.calendarGuid); put("title", e.title); put("location", e.location)
    put("starts", e.startsAt); put("ends", e.endsAt); put("allDay", e.allDay); put("tz", e.timezone)
    put("notes", e.notes); put("etag", e.etag)
    // Always present, null included (org.json drops a null): its presence says the link is known.
    put("url", e.url ?: JSONObject.NULL)
  }.toString()

  internal fun evFromJson(s: String): Ev? = runCatching {
    val o = JSONObject(s)
    fun str(k: String) = if (o.isNull(k)) null else o.optString(k)
    Ev(
      guid = o.getString("guid"), calendarGuid = o.getString("calendar"), title = o.optString("title"),
      location = str("location"), startsAt = o.getLong("starts"), endsAt = o.getLong("ends"),
      allDay = o.optBoolean("allDay"), timezone = str("tz"), notes = str("notes"), url = str("url"), etag = str("etag"),
    )
  }.getOrNull()
}
