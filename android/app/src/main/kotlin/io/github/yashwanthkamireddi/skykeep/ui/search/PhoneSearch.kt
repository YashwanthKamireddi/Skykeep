package io.github.yashwanthkamireddi.skykeep.ui.search

import android.Manifest
import android.accounts.Account
import android.content.Context
import android.content.pm.PackageManager
import android.provider.CalendarContract
import android.provider.ContactsContract
import android.provider.ContactsContract.CommonDataKinds.Email
import android.provider.ContactsContract.CommonDataKinds.Phone
import android.provider.ContactsContract.CommonDataKinds.StructuredName
import android.provider.ContactsContract.Data
import android.provider.ContactsContract.RawContacts
import kotlin.math.abs

/**
 * iCloud's contacts and events, searched where the phone keeps them: Android's Contacts and
 * Calendar providers, the Skykeep account's rows only, found as the engine finds a note (every
 * word begins a word). Nothing when the service doesn't sync here or its access isn't given.
 */
internal object PhoneSearch {
  /** The most rows read for one search; Show All lists up to these. */
  const val MOST = 200

  private fun allowed(context: Context, permission: String) =
    context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

  /** A LIKE pattern for a word, its wildcards taken as themselves. */
  private fun like(word: String) = "%" + word.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"

  /** Contacts whose name holds every word, or whose number or address holds the query. */
  fun contacts(context: Context, account: Account, query: String): Found? {
    if (!allowed(context, Manifest.permission.READ_CONTACTS)) return null
    val words = words(query)
    val longest = words.maxByOrNull { it.length } ?: return null
    val digits = query.filter { it.isDigit() }
    val byPhone = digits.length >= 3 && query.all { it.isDigit() || it in " +-()." }
    val folded = fold(query.trim())
    data class Row(val lookup: String, val name: String, var detail: String? = null, var named: Boolean = false)
    val rows = LinkedHashMap<Long, Row>()
    // The longest word narrows the read; every word is then checked here.
    context.contentResolver.query(
      Data.CONTENT_URI,
      arrayOf(Data.CONTACT_ID, Data.LOOKUP_KEY, Data.DISPLAY_NAME, Data.MIMETYPE, Data.DATA1),
      "${RawContacts.ACCOUNT_TYPE}=? AND ${RawContacts.ACCOUNT_NAME}=? AND ${Data.MIMETYPE} IN (?,?,?) AND " +
        "(${Data.DISPLAY_NAME} LIKE ? ESCAPE '\\' OR ${Data.DATA1} LIKE ? ESCAPE '\\'" + (if (byPhone) " OR ${Data.MIMETYPE}=?" else "") + ")",
      arrayOf(account.type, account.name, StructuredName.CONTENT_ITEM_TYPE, Phone.CONTENT_ITEM_TYPE, Email.CONTENT_ITEM_TYPE, like(longest), like(longest)) +
        (if (byPhone) arrayOf(Phone.CONTENT_ITEM_TYPE) else emptyArray()),
      "${Data.DISPLAY_NAME} COLLATE LOCALIZED ASC",
    )?.use { c ->
      while (c.moveToNext()) {
        val id = c.getLong(0)
        val name = c.getString(2) ?: continue
        val row = rows.getOrPut(id) { Row(c.getString(1) ?: "", name) }
        val value = c.getString(4) ?: continue
        when (c.getString(3)) {
          StructuredName.CONTENT_ITEM_TYPE -> if (holdsAll(name, words)) row.named = true
          Phone.CONTENT_ITEM_TYPE -> if (byPhone && row.detail == null && value.filter { it.isDigit() }.contains(digits)) row.detail = value
          Email.CONTENT_ITEM_TYPE -> if (row.detail == null && fold(value).contains(folded)) row.detail = value
        }
      }
    }
    val hits = rows.filter { (_, r) -> r.named || r.detail != null }.map { (id, r) ->
      Hit(
        id = id.toString(), within = r.lookup, title = r.name, titleMarks = marksIn(r.name, words),
        detail = r.detail.takeIf { !r.named },
      )
    }
    return Found(SearchApp.Contacts, hits.size, hits.take(MOST))
  }

  /** Events whose title, place or notes hold every word, the nearest to now first. */
  fun events(context: Context, account: Account, query: String, now: Long = System.currentTimeMillis()): Found? {
    if (!allowed(context, Manifest.permission.READ_CALENDAR)) return null
    val words = words(query)
    val longest = words.maxByOrNull { it.length } ?: return null
    data class Row(val id: Long, val title: String, val place: String?, val start: Long, val end: Long?, val allDay: Boolean)
    val rows = mutableListOf<Row>()
    context.contentResolver.query(
      CalendarContract.Events.CONTENT_URI,
      arrayOf(
        CalendarContract.Events._ID, CalendarContract.Events.TITLE, CalendarContract.Events.EVENT_LOCATION,
        CalendarContract.Events.DTSTART, CalendarContract.Events.DTEND, CalendarContract.Events.ALL_DAY, CalendarContract.Events.DESCRIPTION,
      ),
      "${CalendarContract.Events.ACCOUNT_TYPE}=? AND ${CalendarContract.Events.ACCOUNT_NAME}=? AND ${CalendarContract.Events.DELETED}=0 AND " +
        "${CalendarContract.Events.ORIGINAL_ID} IS NULL AND (${CalendarContract.Events.TITLE} LIKE ? ESCAPE '\\' OR " +
        "${CalendarContract.Events.EVENT_LOCATION} LIKE ? ESCAPE '\\' OR ${CalendarContract.Events.DESCRIPTION} LIKE ? ESCAPE '\\')",
      arrayOf(account.type, account.name, like(longest), like(longest), like(longest)),
      null,
    )?.use { c ->
      while (c.moveToNext()) {
        val title = c.getString(1).orEmpty()
        val place = c.getString(2)?.takeIf { it.isNotBlank() }
        if (!holdsAll(listOfNotNull(title, place, c.getString(6)).joinToString(" "), words)) continue
        rows += Row(c.getLong(0), title, place, c.getLong(3), if (c.isNull(4)) null else c.getLong(4), c.getInt(5) != 0)
      }
    }
    val hits = rows.sortedBy { abs(it.start - now) }.take(MOST).map { r ->
      Hit(
        id = r.id.toString(), title = r.title, titleMarks = marksIn(r.title, words),
        detail = r.place, detailMarks = r.place?.let { marksIn(it, words) }.orEmpty(),
        at = r.start / 1000, end = r.end?.let { it / 1000 }, allDay = r.allDay,
      )
    }
    return Found(SearchApp.Calendar, rows.size, hits)
  }

  /** A contact found, opened in the phone's Contacts app. */
  fun openContact(hit: Hit) =
    android.content.Intent(android.content.Intent.ACTION_VIEW, ContactsContract.Contacts.getLookupUri(hit.id.toLong(), hit.within.orEmpty()))

  /** An event found, opened in the phone's Calendar app at its time. */
  fun openEvent(hit: Hit) =
    android.content.Intent(android.content.Intent.ACTION_VIEW, android.content.ContentUris.withAppendedId(CalendarContract.Events.CONTENT_URI, hit.id.toLong()))
      .apply {
        hit.at?.let { putExtra(CalendarContract.EXTRA_EVENT_BEGIN_TIME, it * 1000) }
        hit.end?.let { putExtra(CalendarContract.EXTRA_EVENT_END_TIME, it * 1000) }
      }
}
