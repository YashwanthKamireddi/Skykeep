package io.github.yashwanthkamireddi.skykeep.ui.contacts

import android.accounts.Account
import android.content.ContentProviderOperation
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.database.ContentObserver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Handler
import android.os.Looper
import android.provider.ContactsContract
import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Event
import android.provider.ContactsContract.CommonDataKinds.GroupMembership
import android.provider.ContactsContract.CommonDataKinds.Note
import android.provider.ContactsContract.CommonDataKinds.Organization
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.Photo
import android.provider.ContactsContract.CommonDataKinds.StructuredName
import android.provider.ContactsContract.CommonDataKinds.StructuredPostal
import android.provider.ContactsContract.CommonDataKinds.Website
import android.provider.ContactsContract.Data
import android.provider.ContactsContract.Groups
import android.provider.ContactsContract.RawContacts
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import java.io.ByteArrayOutputStream

/** One person in the list: what it is sorted, shown and found by. */
@Immutable
data class ContactSummary(
  val rawId: Long,
  val first: String?,
  val last: String?,
  val company: String?,
  val phones: List<String> = emptyList(),
  val emails: List<String> = emptyList(),
  val groups: Set<Long> = emptySet(),
)

/** A contacts list (iCloud's lists, the phone's labels). */
data class ContactGroup(val id: Long, val title: String)

/** A number, an address or a link on a card: its row (none while new), Android's type, its own label. */
data class CardField(val id: Long?, val type: Int, val label: String?, val value: String)

/** A postal address on a card, part by part, as iCloud keeps it. */
data class CardAddress(
  val id: Long?, val type: Int, val label: String?,
  val street: String = "", val city: String = "", val region: String = "", val postcode: String = "", val country: String = "",
) {
  val blank get() = listOf(street, city, region, postcode, country).all { it.isBlank() }
}

/**
 * A card as its page shows and edits it, with the row each single value lives in (so an edit
 * changes that row and leaves every other column of it, and every other row, as it was).
 */
data class CardData(
  val rawId: Long?,
  val first: String = "",
  val last: String = "",
  val company: String = "",
  val phones: List<CardField> = emptyList(),
  val emails: List<CardField> = emptyList(),
  val urls: List<CardField> = emptyList(),
  val addresses: List<CardAddress> = emptyList(),
  /** `yyyy-MM-dd`, or `--MM-dd` without a year, as Android's Contacts keeps a birthday. */
  val birthday: String? = null,
  val notes: String = "",
  val nameId: Long? = null,
  val orgId: Long? = null,
  val noteId: Long? = null,
  val birthdayId: Long? = null,
  val groups: List<ContactGroup> = emptyList(),
)

/** A change to a card's picture: a new one (an image file), or none. */
sealed interface PhotoChange {
  class Set(val image: ByteArray) : PhotoChange
  data object Removed : PhotoChange
}

/** One data row to write: made, changed (only the columns given) or removed. */
sealed interface RowChange {
  data class Insert(val mime: String, val values: Map<String, Any?>) : RowChange
  data class Update(val id: Long, val values: Map<String, Any?>) : RowChange
  data class Delete(val id: Long) : RowChange
}

private fun String.orNull() = trim().ifEmpty { null }

/**
 * The rows that make [before] into [after]: each value in its own row changed in place, a new one
 * added after the others (addresses line up with iCloud's by their order), an emptied one
 * removed. Only the columns the page edits are written; any other part of a row (a middle name,
 * a job title, a PO box) stays. Nothing for what didn't change, so a card opened and saved as it
 * was is never marked changed.
 */
fun cardChanges(before: CardData?, after: CardData): List<RowChange> {
  val out = ArrayList<RowChange>()
  val first = after.first.orNull()
  val last = after.last.orNull()
  val company = after.company.orNull()
  // The name: Android makes the shown name from its parts; a company's card shows the company.
  val nameChanged = before == null || before.first.orNull() != first || before.last.orNull() != last || (first == null && last == null && before.company.orNull() != company)
  if (nameChanged && (first != null || last != null || company != null || before?.nameId != null)) {
    val v = mapOf(StructuredName.GIVEN_NAME to first, StructuredName.FAMILY_NAME to last, StructuredName.DISPLAY_NAME to if (first == null && last == null) company else null)
    out += before?.nameId?.let { RowChange.Update(it, v) } ?: RowChange.Insert(StructuredName.CONTENT_ITEM_TYPE, v)
  }
  if (before?.company.orEmpty().orNull() != company) {
    val v = mapOf<String, Any?>(Organization.COMPANY to company)
    val orgId = before?.orgId
    if (orgId != null) out += RowChange.Update(orgId, v) else if (company != null) out += RowChange.Insert(Organization.CONTENT_ITEM_TYPE, v)
  }
  if (before?.notes.orEmpty().orNull() != after.notes.orNull()) {
    val v = mapOf<String, Any?>(Note.NOTE to after.notes.orNull())
    before?.noteId?.let { out += RowChange.Update(it, v) } ?: after.notes.orNull()?.let { out += RowChange.Insert(Note.CONTENT_ITEM_TYPE, v) }
  }
  if (before?.birthday != after.birthday) {
    val day = after.birthday
    when {
      day == null -> before?.birthdayId?.let { out += RowChange.Delete(it) }
      before?.birthdayId != null -> out += RowChange.Update(before.birthdayId, mapOf(Event.START_DATE to day))
      else -> out += RowChange.Insert(Event.CONTENT_ITEM_TYPE, mapOf(Event.TYPE to Event.TYPE_BIRTHDAY, Event.START_DATE to day))
    }
  }
  fields(out, Phone.CONTENT_ITEM_TYPE, Phone.NUMBER, before?.phones.orEmpty(), after.phones)
  fields(out, Email.CONTENT_ITEM_TYPE, Email.ADDRESS, before?.emails.orEmpty(), after.emails)
  fields(out, Website.CONTENT_ITEM_TYPE, Website.URL, before?.urls.orEmpty(), after.urls)
  val was = before?.addresses.orEmpty().filter { it.id != null }.associateBy { it.id }
  for (a in after.addresses) {
    val v = mapOf(
      StructuredPostal.TYPE to a.type, StructuredPostal.LABEL to a.label, StructuredPostal.STREET to a.street.orNull(),
      StructuredPostal.CITY to a.city.orNull(), StructuredPostal.REGION to a.region.orNull(),
      StructuredPostal.POSTCODE to a.postcode.orNull(), StructuredPostal.COUNTRY to a.country.orNull(),
    )
    val old = a.id?.let { was[it] }
    when {
      a.blank -> a.id?.let { out += RowChange.Delete(it) }
      old == null -> out += RowChange.Insert(StructuredPostal.CONTENT_ITEM_TYPE, v)
      old != a -> out += RowChange.Update(a.id, v)
    }
  }
  for (id in was.keys - after.addresses.mapNotNull { it.id }.toSet()) out += RowChange.Delete(id!!)
  return out
}

private fun fields(out: MutableList<RowChange>, mime: String, column: String, before: List<CardField>, after: List<CardField>) {
  val was = before.filter { it.id != null }.associateBy { it.id }
  for (f in after) {
    val v = mapOf(column to f.value.trim(), Data.DATA2 to f.type, Data.DATA3 to f.label)
    val old = f.id?.let { was[it] }
    when {
      f.value.isBlank() -> f.id?.let { out += RowChange.Delete(it) }
      old == null -> out += RowChange.Insert(mime, v)
      old != f -> out += RowChange.Update(f.id, v)
    }
  }
  for (id in was.keys - after.mapNotNull { it.id }.toSet()) out += RowChange.Delete(id!!)
}

/**
 * Where Contacts reads and writes: Android's Contacts for the Skykeep account, its cards and
 * lists only. Writes are the phone's own (marked changed), so the sync sends them to iCloud as it
 * sends any contacts app's. A screenshot test gives its own.
 */
interface ContactsSource {
  fun contacts(): List<ContactSummary>
  fun groups(): List<ContactGroup>
  fun card(rawId: Long): CardData?
  fun photo(rawId: Long): ByteArray?
  /** The card's row (a new one's once made). */
  fun save(before: CardData?, after: CardData, photo: PhotoChange?): Long?
  fun delete(rawId: Long)
  fun watch(changed: () -> Unit): () -> Unit
}

val LocalContactsSource = staticCompositionLocalOf<ContactsSource?> { null }

/** The phone's Contacts, for the Skykeep [account] (none: nothing is shown). */
class PhoneContacts(private val context: Context, private val account: Account?) : ContactsSource {
  private val cr: ContentResolver get() = context.contentResolver

  /** The account's cards on the phone, not those deleted here and waiting to go. */
  private fun rows(): Set<Long> {
    val a = account ?: return emptySet()
    return cr.query(
      RawContacts.CONTENT_URI, arrayOf(RawContacts._ID),
      "${RawContacts.ACCOUNT_TYPE}=? AND ${RawContacts.ACCOUNT_NAME}=? AND ${RawContacts.DELETED}=0", arrayOf(a.type, a.name), null,
    )?.use { c -> buildSet { while (c.moveToNext()) add(c.getLong(0)) } } ?: emptySet()
  }

  override fun contacts(): List<ContactSummary> {
    val a = account ?: return emptyList()
    val ids = rows()
    class Acc(var first: String? = null, var last: String? = null, var company: String? = null, val phones: MutableList<String> = ArrayList(), val emails: MutableList<String> = ArrayList(), val groups: MutableSet<Long> = HashSet())
    val by = HashMap<Long, Acc>()
    for (id in ids) by[id] = Acc()
    cr.query(
      Data.CONTENT_URI, arrayOf(Data.RAW_CONTACT_ID, Data.MIMETYPE, Data.DATA1, Data.DATA2, Data.DATA3),
      "${RawContacts.ACCOUNT_TYPE}=? AND ${RawContacts.ACCOUNT_NAME}=? AND ${Data.MIMETYPE} IN (?,?,?,?,?)",
      arrayOf(a.type, a.name, StructuredName.CONTENT_ITEM_TYPE, Organization.CONTENT_ITEM_TYPE, Phone.CONTENT_ITEM_TYPE, Email.CONTENT_ITEM_TYPE, GroupMembership.CONTENT_ITEM_TYPE),
      null,
    )?.use { c ->
      while (c.moveToNext()) {
        val acc = by[c.getLong(0)] ?: continue
        fun text(i: Int) = c.getString(i)?.trim()?.ifEmpty { null }
        when (c.getString(1)) {
          StructuredName.CONTENT_ITEM_TYPE -> { acc.first = text(3); acc.last = text(4); if (acc.first == null && acc.last == null && acc.company == null) acc.company = text(2) }
          Organization.CONTENT_ITEM_TYPE -> text(2)?.let { acc.company = it }
          Phone.CONTENT_ITEM_TYPE -> text(2)?.let { acc.phones += it }
          Email.CONTENT_ITEM_TYPE -> text(2)?.let { acc.emails += it }
          GroupMembership.CONTENT_ITEM_TYPE -> c.getString(2)?.toLongOrNull()?.let { acc.groups += it }
        }
      }
    }
    return by.map { (id, x) -> ContactSummary(id, x.first, x.last, x.company, x.phones, x.emails, x.groups) }
  }

  override fun groups(): List<ContactGroup> {
    val a = account ?: return emptyList()
    return cr.query(
      Groups.CONTENT_URI, arrayOf(Groups._ID, Groups.TITLE),
      "${Groups.ACCOUNT_TYPE}=? AND ${Groups.ACCOUNT_NAME}=? AND ${Groups.DELETED}=0", arrayOf(a.type, a.name),
      "${Groups.TITLE} COLLATE LOCALIZED ASC",
    )?.use { c -> buildList { while (c.moveToNext()) add(ContactGroup(c.getLong(0), c.getString(1).orEmpty())) } } ?: emptyList()
  }

  override fun card(rawId: Long): CardData? {
    if (rawId !in rows()) return null
    var card = CardData(rawId)
    val phones = ArrayList<CardField>(); val emails = ArrayList<CardField>(); val urls = ArrayList<CardField>()
    val addresses = ArrayList<CardAddress>()
    val memberOf = HashSet<Long>()
    cr.query(
      Data.CONTENT_URI,
      arrayOf(Data._ID, Data.MIMETYPE, Data.DATA1, Data.DATA2, Data.DATA3, Data.DATA4, Data.DATA7, Data.DATA8, Data.DATA9, Data.DATA10),
      "${Data.RAW_CONTACT_ID}=?", arrayOf(rawId.toString()), "${Data._ID} ASC",
    )?.use { c ->
      while (c.moveToNext()) {
        val id = c.getLong(0)
        fun s(i: Int) = c.getString(i).orEmpty()
        when (c.getString(1)) {
          StructuredName.CONTENT_ITEM_TYPE -> card = card.copy(first = s(3), last = s(4), nameId = id, company = card.company.ifEmpty { if (s(3).isBlank() && s(4).isBlank()) s(2) else "" })
          Organization.CONTENT_ITEM_TYPE -> card = card.copy(company = s(2).ifBlank { card.company }, orgId = id)
          Note.CONTENT_ITEM_TYPE -> card = card.copy(notes = s(2), noteId = id)
          Event.CONTENT_ITEM_TYPE -> if (c.getInt(3) == Event.TYPE_BIRTHDAY) card = card.copy(birthday = c.getString(2), birthdayId = id)
          Phone.CONTENT_ITEM_TYPE -> phones += CardField(id, c.getInt(3), c.getString(4), s(2))
          Email.CONTENT_ITEM_TYPE -> emails += CardField(id, c.getInt(3), c.getString(4), s(2))
          Website.CONTENT_ITEM_TYPE -> urls += CardField(id, c.getInt(3), c.getString(4), s(2))
          // STREET DATA4, CITY DATA7, REGION DATA8, POSTCODE DATA9, COUNTRY DATA10.
          StructuredPostal.CONTENT_ITEM_TYPE -> addresses += CardAddress(id, c.getInt(3), c.getString(4), s(5), s(6), s(7), s(8), s(9))
          GroupMembership.CONTENT_ITEM_TYPE -> c.getString(2)?.toLongOrNull()?.let { memberOf += it }
        }
      }
    }
    // A card the sync wrote for a company names it in the company's row; one with no org row
    // keeps it as its shown name.
    return card.copy(phones = phones, emails = emails, urls = urls, addresses = addresses, groups = groups().filter { it.id in memberOf })
  }

  override fun photo(rawId: Long): ByteArray? {
    val display = android.net.Uri.withAppendedPath(ContentUris.withAppendedId(RawContacts.CONTENT_URI, rawId), RawContacts.DisplayPhoto.CONTENT_DIRECTORY)
    runCatching { cr.openAssetFileDescriptor(display, "r")?.use { it.createInputStream().readBytes() } }.getOrNull()?.takeIf { it.isNotEmpty() }?.let { return it }
    return cr.query(Data.CONTENT_URI, arrayOf(Photo.PHOTO), "${Data.RAW_CONTACT_ID}=? AND ${Data.MIMETYPE}=?", arrayOf(rawId.toString(), Photo.CONTENT_ITEM_TYPE), null)
      ?.use { c -> if (c.moveToFirst()) c.getBlob(0) else null }
  }

  private fun op(c: RowChange, rawId: Long?, back: Int?): ContentProviderOperation = when (c) {
    is RowChange.Insert -> ContentProviderOperation.newInsert(Data.CONTENT_URI).withValue(Data.MIMETYPE, c.mime).apply {
      if (back != null) withValueBackReference(Data.RAW_CONTACT_ID, back) else withValue(Data.RAW_CONTACT_ID, rawId)
      for ((k, v) in c.values) withValue(k, v)
    }.build()
    is RowChange.Update -> ContentProviderOperation.newUpdate(ContentUris.withAppendedId(Data.CONTENT_URI, c.id)).apply { for ((k, v) in c.values) withValue(k, v) }.build()
    is RowChange.Delete -> ContentProviderOperation.newDelete(ContentUris.withAppendedId(Data.CONTENT_URI, c.id)).build()
  }

  override fun save(before: CardData?, after: CardData, photo: PhotoChange?): Long? {
    val a = account ?: return null
    val rawId = after.rawId
    val ops = ArrayList<ContentProviderOperation>()
    // The phone's own writes: Android marks the card changed (or new), and the sync sends it.
    val back = if (rawId == null) {
      ops += ContentProviderOperation.newInsert(RawContacts.CONTENT_URI)
        .withValue(RawContacts.ACCOUNT_TYPE, a.type).withValue(RawContacts.ACCOUNT_NAME, a.name).build()
      0
    } else null
    for (c in cardChanges(before, after)) ops += op(c, rawId, back)
    when (photo) {
      is PhotoChange.Set -> {
        if (rawId != null) ops += ContentProviderOperation.newDelete(Data.CONTENT_URI).withSelection("${Data.RAW_CONTACT_ID}=? AND ${Data.MIMETYPE}=?", arrayOf(rawId.toString(), Photo.CONTENT_ITEM_TYPE)).build()
        ops += op(RowChange.Insert(Photo.CONTENT_ITEM_TYPE, mapOf(Photo.PHOTO to photo.image, Data.IS_PRIMARY to 1, Data.IS_SUPER_PRIMARY to 1)), rawId, back)
      }
      PhotoChange.Removed -> if (rawId != null) ops += ContentProviderOperation.newDelete(Data.CONTENT_URI).withSelection("${Data.RAW_CONTACT_ID}=? AND ${Data.MIMETYPE}=?", arrayOf(rawId.toString(), Photo.CONTENT_ITEM_TYPE)).build()
      null -> {}
    }
    if (ops.isEmpty()) return rawId
    val done = cr.applyBatch(ContactsContract.AUTHORITY, ops)
    return rawId ?: done.firstOrNull()?.uri?.lastPathSegment?.toLongOrNull()
  }

  override fun delete(rawId: Long) {
    // Only the account's own card: the phone's own delete marks it, and the sync deletes it in iCloud.
    if (rawId !in rows()) return
    cr.delete(ContentUris.withAppendedId(RawContacts.CONTENT_URI, rawId), null, null)
  }

  override fun watch(changed: () -> Unit): () -> Unit {
    val main = Handler(Looper.getMainLooper())
    val tick = Runnable { changed() }
    val observer = object : ContentObserver(main) {
      override fun onChange(selfChange: Boolean) { main.removeCallbacks(tick); main.postDelayed(tick, 250) }
    }
    runCatching { cr.registerContentObserver(ContactsContract.AUTHORITY_URI, true, observer) }
    return { main.removeCallbacks(tick); runCatching { cr.unregisterContentObserver(observer) } }
  }
}

/** A picture chosen for a card, made the size Android keeps (720 px on its long side), as a JPEG. */
fun cardPicture(bytes: ByteArray): ByteArray? {
  val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
  BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
  if (bounds.outWidth <= 0) return null
  var sample = 1
  while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= 720) sample *= 2
  val bitmap = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
  val scale = 720f / maxOf(bitmap.width, bitmap.height)
  val sized = if (scale < 1f) Bitmap.createScaledBitmap(bitmap, (bitmap.width * scale).toInt(), (bitmap.height * scale).toInt(), true) else bitmap
  return ByteArrayOutputStream().use { out -> sized.compress(Bitmap.CompressFormat.JPEG, 88, out); out.toByteArray() }
}
