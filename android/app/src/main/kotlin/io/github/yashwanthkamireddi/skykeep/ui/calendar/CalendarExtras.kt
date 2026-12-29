package io.github.yashwanthkamireddi.skykeep.ui.calendar

import android.accounts.Account
import android.content.Context
import android.icu.util.TimeZone
import android.provider.ContactsContract
import android.provider.ContactsContract.CommonDataKinds.Event
import android.provider.ContactsContract.Data
import android.provider.ContactsContract.RawContacts
import io.github.yashwanthkamireddi.skykeep.sync.calendarFar
import io.github.yashwanthkamireddi.skykeep.sync.permitted
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.util.Locale
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.Born

// What the Calendar tab draws beside the phone's own rows: events outside the synced span,
// birthdays, holidays and reminders with a date. Every range is of days, both included. All
// block, so are called on Dispatchers.IO, and answer nothing rather than fail when offline,
// signed out or not allowed.

/** A birthday; [contact] is the card's raw contact, by which Contacts opens it. */
data class Birthday(val contact: Long, val name: String, val day: LocalDate)

/** A public holiday, named in the phone's language where Apple's feed has it, else English. */
data class Holiday(val id: String, val name: String, val day: LocalDate)

/** A reminder on its day; [at] is null for an all-day one, else its moment in milliseconds. */
data class DueReminder(
  val guid: String,
  val title: String,
  val day: LocalDate,
  val at: Long?,
  val done: Boolean,
  /** Its list's `#rrggbb`, none for Apple's default. */
  val colour: String?,
)

/** An interrupt goes on, so a caller that moved to another month stops waiting. */
private fun <T> orElse(otherwise: T, read: () -> T): T = try {
  read()
} catch (x: InterruptedException) {
  throw x
} catch (_: Exception) {
  otherwise
}

/**
 * The events of these days brought into the phone's Calendar when they fall outside the span a
 * sync reads: they are then rows like any other, shown, opened and edited the same way, and
 * CalendarSource's watch says when they land. Nothing is asked of Apple for days inside the span
 * or read since the last sync, so it can be called for every month shown. False when they
 * couldn't be read now.
 */
fun bringEvents(context: Context, engine: AccountInterface, from: LocalDate, to: LocalDate): Boolean =
  orElse(false) { calendarFar(context, engine, from, to) }

/** The birthdays of [account]'s contacts on this phone, by day. */
fun birthdays(context: Context, engine: AccountInterface, account: Account, from: LocalDate, to: LocalDate): List<Birthday> = orElse(emptyList()) {
  if (!permitted(context, ContactsContract.AUTHORITY)) return@orElse emptyList()
  val people = ArrayList<Born>()
  context.contentResolver.query(
    Data.CONTENT_URI, arrayOf(Data.RAW_CONTACT_ID, Data.DISPLAY_NAME, Event.START_DATE),
    "${RawContacts.ACCOUNT_TYPE}=? AND ${RawContacts.ACCOUNT_NAME}=? AND ${Data.MIMETYPE}=? AND ${Event.TYPE}=?",
    arrayOf(account.type, account.name, Event.CONTENT_ITEM_TYPE, Event.TYPE_BIRTHDAY.toString()), null,
  )?.use { c ->
    while (c.moveToNext()) people += Born(c.getLong(0).toString(), c.getString(1) ?: continue, c.getString(2) ?: continue)
  }
  if (people.isEmpty()) return@orElse emptyList()
  engine.birthdaysBetween(people, from.toString(), to.toString())
    .map { Birthday(it.id.toLong(), it.name, LocalDate.parse(it.day)) }.sortedBy { it.day }
}

/** The public holidays of where the phone is, as the desktop picks them, by day. */
fun holidays(engine: AccountInterface, from: LocalDate, to: LocalDate): List<Holiday> = orElse(emptyList()) {
  engine.holidaysBetween(holidayLocale(), from.toString(), to.toString())
    .map { Holiday(it.id, it.name, LocalDate.parse(it.day)) }.sortedBy { it.day }
}

/**
 * The phone's language and the region its clock is set to: a phone in India set up in US English
 * has India's holidays. A zone of no one region (UTC) leaves it to the language's own.
 */
private fun holidayLocale(): String {
  val locale = Locale.getDefault()
  val region = runCatching { TimeZone.getRegion(ZoneId.systemDefault().id) }.getOrNull()?.takeIf { it.length == 2 } ?: locale.country
  return "${locale.toLanguageTag().substringBefore('-')}_$region"
}

/** The reminders due on these days, done ones too, by day and then time, all-day ones first. */
fun remindersDue(engine: AccountInterface, from: LocalDate, to: LocalDate): List<DueReminder> = orElse(emptyList()) {
  val zone = ZoneId.systemDefault()
  // A day more each side: an all-day one is kept at its date's midnight in UTC, up to a day from
  // that day's here. Which day each is on is then told by its date on this phone.
  val found = engine.remindersDueBetween(from.minusDays(1).atStartOfDay(zone).toEpochSecond(), to.plusDays(2).atStartOfDay(zone).toEpochSecond())
  if (found.isEmpty()) return@orElse emptyList()
  val colours = engine.reminderLists().associate { it.guid to it.colour }
  found.mapNotNull { r ->
    val due = r.dueAt ?: return@mapNotNull null
    val day = Instant.ofEpochSecond(due).atZone(zone).toLocalDate()
    if (day < from || day > to) return@mapNotNull null
    DueReminder(r.guid, r.title, day, if (r.allDay) null else due * 1000, r.completedAt != null, colours[r.listGuid])
  }.sortedWith(compareBy({ it.day }, { it.at ?: Long.MIN_VALUE }))
}
