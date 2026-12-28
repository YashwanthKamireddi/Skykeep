package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Event
import android.provider.ContactsContract.CommonDataKinds.GroupMembership
import android.provider.ContactsContract.CommonDataKinds.Note
import android.provider.ContactsContract.CommonDataKinds.Organization
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.StructuredName
import android.provider.ContactsContract.CommonDataKinds.StructuredPostal
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A card edited in place writes only what changed, each in its own row, so the sync sends iCloud
 * exactly the change and every part the phone doesn't edit (a middle name, a job title, a PO box)
 * stays as it was. A card opened and saved untouched writes nothing at all: Android would mark
 * it changed, and iCloud would be sent an edit of nothing.
 */
class CardChangesTest {
  private val card = CardData(
    rawId = 4, first = "Ana", last = "Lima", company = "Studio",
    phones = listOf(CardField(10, Phone.TYPE_MOBILE, null, "+91 90000 00001"), CardField(11, Phone.TYPE_WORK, null, "080 1234")),
    emails = listOf(CardField(12, Email.TYPE_HOME, null, "ana@example.com")),
    addresses = listOf(CardAddress(13, StructuredPostal.TYPE_HOME, null, street = "12 MG Road", city = "Bengaluru")),
    birthday = "1990-12-25", notes = "Met at the fair",
    nameId = 1, orgId = 2, noteId = 3, birthdayId = 14,
  )

  @Test fun aCardSavedAsItWasWritesNothing() {
    assertEquals(emptyList<RowChange>(), cardChanges(card, card.copy()))
  }

  @Test fun anEditChangesOnlyItsOwnRows() {
    val after = card.copy(
      phones = listOf(card.phones[0].copy(value = "+91 90000 00002")),
      emails = card.emails + CardField(null, Email.TYPE_WORK, null, "ana@work.example"),
      addresses = listOf(card.addresses[0].copy(city = "Mysuru")),
      birthday = null,
    )
    val changes = cardChanges(card, after)
    assertEquals(
      setOf(
        RowChange.Update(10, mapOf(Phone.NUMBER to "+91 90000 00002", "data2" to Phone.TYPE_MOBILE, "data3" to null)),
        RowChange.Delete(11),
        RowChange.Insert(Email.CONTENT_ITEM_TYPE, mapOf(Email.ADDRESS to "ana@work.example", "data2" to Email.TYPE_WORK, "data3" to null)),
        RowChange.Delete(14),
      ),
      changes.filter { it !is RowChange.Update || it.id != 13L }.toSet(),
    )
    val address = changes.filterIsInstance<RowChange.Update>().single { it.id == 13L }
    assertEquals("Mysuru", address.values[StructuredPostal.CITY])
    // The parts the page doesn't edit are left out of the write, so Android keeps them.
    assertTrue(StructuredPostal.POBOX !in address.values && StructuredPostal.NEIGHBORHOOD !in address.values)
  }

  @Test fun theNameAndWorkChangeInPlace() {
    val changes = cardChanges(card, card.copy(first = "Anna", company = "", notes = ""))
    assertEquals(
      listOf(
        RowChange.Update(1, mapOf(StructuredName.GIVEN_NAME to "Anna", StructuredName.FAMILY_NAME to "Lima", StructuredName.DISPLAY_NAME to null)),
        RowChange.Update(2, mapOf(Organization.COMPANY to null)),
        RowChange.Update(3, mapOf(Note.NOTE to null)),
      ),
      changes,
    )
  }

  @Test fun aMiddleNameAJobAndAListAreWrittenAlone() {
    val family = ContactGroup(7, "Family")
    val work = ContactGroup(8, "Work")
    val before = card.copy(groups = listOf(family), memberships = mapOf(7L to 20L))
    assertEquals(
      listOf(
        RowChange.Update(1, mapOf(StructuredName.GIVEN_NAME to "Ana", StructuredName.FAMILY_NAME to "Lima", StructuredName.DISPLAY_NAME to null, StructuredName.MIDDLE_NAME to "Rosa")),
        RowChange.Update(2, mapOf(Organization.TITLE to "Editor")),
        RowChange.Insert(GroupMembership.CONTENT_ITEM_TYPE, mapOf(GroupMembership.GROUP_ROW_ID to 8L)),
        RowChange.Delete(20),
      ),
      cardChanges(before, before.copy(middle = "Rosa", jobTitle = "Editor", groups = listOf(work))),
    )
  }

  /** A sync wrote the card again (new rows, a new note) while it was being edited: neither side is lost. */
  @Test fun anEditIsPutOnTheCardAsItIsNow() {
    val now = card.copy(notes = "Moved to Lisbon", noteId = 33, phones = listOf(card.phones[0].copy(id = 30), card.phones[1].copy(id = 31)))
    val saved = rebase(card, card.copy(first = "Anna", phones = card.phones + CardField(null, Phone.TYPE_HOME, null, "080 9")), now)
    assertEquals("Anna" to "Moved to Lisbon", saved.first to saved.notes)
    assertEquals(listOf(null, null, null), saved.phones.map { it.id })
    // Untouched numbers keep the rows they have now, so nothing is written for them.
    assertEquals(now.phones, rebase(card, card.copy(first = "Anna"), now).phones)
  }

  @Test fun aNewCardIsWrittenWholeWithoutItsEmptyFields() {
    val made = cardChanges(
      null,
      CardData(null, first = "", last = "", company = "Northfield University", phones = listOf(CardField(null, Phone.TYPE_MAIN, null, "  "), CardField(null, Phone.TYPE_MAIN, null, "0891 2840 000")), birthday = "--03-14"),
    )
    assertEquals(
      listOf(
        RowChange.Insert(StructuredName.CONTENT_ITEM_TYPE, mapOf(StructuredName.GIVEN_NAME to null, StructuredName.FAMILY_NAME to null, StructuredName.DISPLAY_NAME to "Northfield University")),
        RowChange.Insert(Organization.CONTENT_ITEM_TYPE, mapOf(Organization.COMPANY to "Northfield University")),
        RowChange.Insert(Event.CONTENT_ITEM_TYPE, mapOf(Event.TYPE to Event.TYPE_BIRTHDAY, Event.START_DATE to "--03-14")),
        RowChange.Insert(Phone.CONTENT_ITEM_TYPE, mapOf(Phone.NUMBER to "0891 2840 000", "data2" to Phone.TYPE_MAIN, "data3" to null)),
      ),
      made,
    )
  }
}
