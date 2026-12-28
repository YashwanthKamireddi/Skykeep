package io.github.yashwanthkamireddi.skykeep.shots

import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.StructuredPostal
import io.github.yashwanthkamireddi.skykeep.ui.calendar.BIRTHDAYS
import io.github.yashwanthkamireddi.skykeep.ui.calendar.CalendarInfo
import io.github.yashwanthkamireddi.skykeep.ui.calendar.CalendarSource
import io.github.yashwanthkamireddi.skykeep.ui.calendar.EventDetail
import io.github.yashwanthkamireddi.skykeep.ui.calendar.EventForm
import io.github.yashwanthkamireddi.skykeep.ui.calendar.HOLIDAYS
import io.github.yashwanthkamireddi.skykeep.ui.calendar.Kind
import io.github.yashwanthkamireddi.skykeep.ui.calendar.Occurrence
import io.github.yashwanthkamireddi.skykeep.ui.calendar.REMINDERS
import io.github.yashwanthkamireddi.skykeep.ui.calendar.Scope
import io.github.yashwanthkamireddi.skykeep.ui.contacts.CardAddress
import io.github.yashwanthkamireddi.skykeep.ui.contacts.CardData
import io.github.yashwanthkamireddi.skykeep.ui.contacts.CardField
import io.github.yashwanthkamireddi.skykeep.ui.contacts.ContactGroup
import io.github.yashwanthkamireddi.skykeep.ui.contacts.ContactSummary
import io.github.yashwanthkamireddi.skykeep.ui.contacts.ContactsSource
import io.github.yashwanthkamireddi.skykeep.ui.contacts.PhotoChange
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset

/** A made-up week of iCloud calendars, around today, as the Calendar tab reads the phone's. */
class DemoCalendar : CalendarSource {
  private val zone = ZoneId.systemDefault()
  private val today = LocalDate.now(zone)
  private val cals = listOf(
    CalendarInfo(1, "Home", 0xFF1BADF8.toInt(), true, true, true, "alex@example.com"),
    CalendarInfo(2, "Work", 0xFFFF9500.toInt(), true, true, true, "alex@example.com"),
    CalendarInfo(3, "Family", 0xFF34C759.toInt(), true, true, true, "alex@example.com"),
    CalendarInfo(4, "Holidays in India", 0xFFA2845E.toInt(), false, false, false, "alex@gmail.com"),
    CalendarInfo(BIRTHDAYS, "Birthdays", 0xFF8E8E93.toInt(), true, false, false, ""),
    CalendarInfo(HOLIDAYS, "Holidays", 0xFF34C759.toInt(), true, false, false, ""),
    CalendarInfo(REMINDERS, "Reminders", 0xFF007AFF.toInt(), true, false, false, ""),
  )
  private fun made(kind: Kind, cal: Long, title: String, day: LocalDate, colour: Int, at: LocalTime? = null) =
    if (at == null) Occurrence(-1, cal, title, null, utc(day), utc(day.plusDays(1)), true, colour, day, day, kind, title)
    else Occurrence(-1, cal, title, null, ms(day, at), ms(day, at), false, colour, day, day, kind, title)
  private val beside = listOf(
    made(Kind.Birthday, BIRTHDAYS, "Zoya Ahuja’s Birthday", today.minusDays(1), 0xFF8E8E93.toInt()),
    made(Kind.Holiday, HOLIDAYS, "Christmas Day", LocalDate.of(today.year, 12, 25), 0xFF34C759.toInt()),
    made(Kind.Holiday, HOLIDAYS, "New Year’s Day", LocalDate.of(today.year + 1, 1, 1), 0xFF34C759.toInt()),
    made(Kind.Reminder, REMINDERS, "Pick up the cake", today, 0xFFFF9500.toInt()),
    made(Kind.Reminder, REMINDERS, "Call the bank", today.plusDays(1), 0xFF007AFF.toInt(), LocalTime.of(16, 30)),
  )
  private data class E(val id: Long, val cal: Long, val title: String, val day: LocalDate, val from: LocalTime?, val to: LocalTime?, val days: Long = 1, val place: String? = null, val notes: String? = null)
  private val events: List<E> = buildList {
    var id = 100L
    // Standup on each weekday of these weeks, a series from iCloud: one row each.
    for (d in -14L..21L) {
      val day = today.plusDays(d)
      if (day.dayOfWeek != DayOfWeek.SATURDAY && day.dayOfWeek != DayOfWeek.SUNDAY) add(E(id++, 2, "Standup", day, LocalTime.of(9, 30), LocalTime.of(9, 45)))
    }
    add(E(1, 2, "Design review", today, LocalTime.of(11, 0), LocalTime.of(12, 0), place = "Studio", notes = "Bring the new Calendar screens.\nhttps://meet.google.com/abc-defg-hij"))
    add(E(2, 1, "Dentist", today, LocalTime.of(11, 30), LocalTime.of(12, 15), place = "Smile Clinic"))
    add(E(3, 1, "Lunch with Priya", today, LocalTime.of(13, 0), LocalTime.of(14, 0), place = "Toit, Indiranagar"))
    add(E(4, 3, "Zoya’s birthday", today.plusDays(1), null, null))
    add(E(5, 2, "Sprint planning", today.plusDays(1), LocalTime.of(14, 0), LocalTime.of(15, 30)))
    add(E(6, 1, "Flight to Hyderabad", today.plusDays(3), null, null, days = 2))
    add(E(7, 3, "Dinner with family", today.minusDays(2), LocalTime.of(19, 30), LocalTime.of(21, 0)))
    add(E(8, 1, "Yoga", today.plusDays(2), LocalTime.of(7, 0), LocalTime.of(8, 0)))
  }
  private fun ms(d: LocalDate, t: LocalTime) = d.atTime(t).atZone(zone).toInstant().toEpochMilli()
  private fun utc(d: LocalDate) = d.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()
  private fun colour(cal: Long) = cals.first { it.id == cal }.colour

  override fun calendars() = cals
  override fun occurrences(from: LocalDate, to: LocalDate, calendars: Set<Long>) = events
    .filter { it.cal in calendars && !it.day.isAfter(to) && !it.day.plusDays(it.days - 1).isBefore(from) }
    .map { e ->
      if (e.from == null) Occurrence(e.id, e.cal, e.title, e.place, utc(e.day), utc(e.day.plusDays(e.days)), true, colour(e.cal), e.day, e.day.plusDays(e.days - 1))
      else Occurrence(e.id, e.cal, e.title, e.place, ms(e.day, e.from), ms(e.day, e.to!!), false, colour(e.cal), e.day, e.day)
    } + beside.filter { it.calendarId in calendars && it.firstDay in from..to }
  override fun event(id: Long): EventDetail? {
    val e = events.firstOrNull { it.id == id } ?: return null
    val allDay = e.from == null
    return EventDetail(
      id, e.cal, if (e.title == "Standup") "S__x" else "G$id", e.title, e.place, e.notes,
      if (allDay) utc(e.day) else ms(e.day, e.from!!), if (allDay) utc(e.day.plusDays(e.days)) else ms(e.day, e.to!!),
      allDay, null, if (id == 1L) listOf(15) else emptyList(), writable = true, ours = true, base = null,
    )
  }
  override fun create(f: EventForm): Long? = null
  override fun update(before: EventDetail, f: EventForm, scope: Scope, alertsChanged: Boolean, repeatChanged: Boolean, link: String?, free: Boolean?) {}
  override fun delete(e: EventDetail, scope: Scope) {}
  override fun show(c: CalendarInfo, shown: Boolean) {}
  override fun watch(changed: () -> Unit): () -> Unit = {}
}

/** A made-up address book, as the Contacts tab reads the phone's. */
class DemoContacts : ContactsSource {
  private val people = listOf(
    ContactSummary(1, "Zoya", "Ahuja", null, listOf("+91 90000 00001"), listOf("zoya@example.com"), setOf(1)),
    ContactSummary(2, "Amma", null, null, listOf("+91 90000 00002"), groups = setOf(1)),
    ContactSummary(3, "Arjun", "Bhat", "Northfield University", groups = setOf(2)),
    ContactSummary(4, "Chloé", "Dubois", null, emails = listOf("chloe@example.fr")),
    ContactSummary(5, "Daniel", "Evans", "Studio", groups = setOf(2)),
    ContactSummary(6, null, null, "Northfield University"),
    ContactSummary(7, "Priya", "Iyer", null, listOf("+91 98450 12345")),
    ContactSummary(8, "Kenji", "Mori", null),
    ContactSummary(9, "Lena", "Müller", "Studio", groups = setOf(2)),
    ContactSummary(10, "Rahul", "Nair", null),
    ContactSummary(11, "Sofia", "Rossi", null),
    ContactSummary(12, "小明", "王", null),
    ContactSummary(13, null, null, null, listOf("+91 90000 11111")),
  )
  private val groups = listOf(ContactGroup(1, "Family"), ContactGroup(2, "Work"))
  override fun contacts() = people
  override fun groups() = groups
  override fun card(rawId: Long): CardData? {
    val p = people.firstOrNull { it.rawId == rawId } ?: return null
    if (rawId != 1L) return CardData(rawId, p.first.orEmpty(), p.last.orEmpty(), p.company.orEmpty(), phones = p.phones.map { CardField(0, Phone.TYPE_MOBILE, null, it) })
    return CardData(
      1, "Zoya", "Ahuja", "Skykeep",
      phones = listOf(CardField(10, Phone.TYPE_MOBILE, null, "+91 90000 00001"), CardField(11, Phone.TYPE_WORK, null, "080 4567 8901")),
      emails = listOf(CardField(12, Email.TYPE_HOME, null, "zoya@example.com")),
      addresses = listOf(CardAddress(13, StructuredPostal.TYPE_HOME, null, "12 MG Road", "Bengaluru", "Karnataka", "560001", "India")),
      birthday = "1994-12-26", notes = "Loves filter coffee.", groups = listOf(groups[0]), jobTitle = "Designer", nickname = "Zo",
    )
  }
  override fun photo(rawId: Long): ByteArray? = null
  override fun thumb(rawId: Long): ByteArray? = null
  override fun save(before: CardData?, after: CardData, photo: PhotoChange?): Long? = after.rawId
  override fun delete(rawId: Long) {}
  override fun watch(changed: () -> Unit): () -> Unit = {}
}
