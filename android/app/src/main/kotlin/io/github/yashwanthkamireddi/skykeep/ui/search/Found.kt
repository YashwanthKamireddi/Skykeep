package io.github.yashwanthkamireddi.skykeep.ui.search

import androidx.annotation.StringRes
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import java.text.Normalizer

/**
 * The apps a search looks in, in the desktop's order (quince_core::search::APPS), by the engine's
 * key for each. Contacts and Calendar are read from Android's own providers, where the phone keeps
 * them; the rest from the library.
 */
enum class SearchApp(val key: String, @StringRes val label: Int, val icon: Int, val app: Palette.App) {
  Notes("notes", R.string.app_notes, R.drawable.tab_notes, Palette.App.Notes),
  Reminders("reminders", R.string.app_reminders, R.drawable.tab_reminders, Palette.App.Reminders),
  Calendar("calendar", R.string.app_calendar, R.drawable.ic_calendar, Palette.App.Calendar),
  Contacts("contacts", R.string.app_contacts, R.drawable.ic_person, Palette.App.Contacts),
  Drive("drivews", R.string.app_drive, R.drawable.tab_drive, Palette.App.Drive),
  Photos("photos", R.string.app_photos, R.drawable.tab_photos, Palette.App.Photos);

  companion object {
    fun of(key: String): SearchApp? = entries.firstOrNull { it.key == key }
  }
}

/**
 * One thing found, as a row shows it: its name and one line more, with where the typed words fall
 * in each ([IntRange]s of UTF-16 offsets, end exclusive), and what opens it: [id] (a note's guid,
 * a file's id, a contact's or event's row), [within] (a reminder's list, a contact's lookup key).
 */
data class Hit(
  val id: String,
  val title: String,
  val titleMarks: List<IntRange> = emptyList(),
  val detail: String? = null,
  val detailMarks: List<IntRange> = emptyList(),
  /** Unix seconds: modified, due, starting or taken. */
  val at: Long? = null,
  val allDay: Boolean = false,
  /** An event's end, Unix seconds. */
  val end: Long? = null,
  val within: String? = null,
  val locked: Boolean = false,
)

/** One app's part of a search: how many it found in all, and the first of them. */
data class Found(val app: SearchApp, val count: Int, val hits: List<Hit>)

/** Every app's part in the desktop's order, the apps that found nothing left out. */
fun inOrder(parts: List<Found>): List<Found> = parts.filter { it.hits.isNotEmpty() }.sortedBy { it.app.ordinal }

/** A text folded for matching as the engine matches: lower case, accents aside. */
internal fun fold(text: String): String =
  Normalizer.normalize(text, Normalizer.Form.NFD).replace(Regex("\\p{Mn}+"), "").lowercase()

/** The words of a query as a search looks for them; a word without a letter or digit is none. */
fun words(query: String): List<String> =
  query.split(Regex("\\s+")).filter { w -> w.any { it.isLetterOrDigit() } }.map(::fold).take(12)

/**
 * Whether every word begins a word of [text] (in any order, case and accents aside): how the
 * engine finds a note, and so how a contact or an event is found too.
 */
fun holdsAll(text: String, words: List<String>): Boolean {
  if (words.isEmpty()) return false
  val starts = starts(fold(text))
  return words.all { w -> starts.any { it.startsWith(w) } }
}

/** Where each word begins a word of [text], as ranges of the text as shown. */
fun marksIn(text: String, words: List<String>): List<IntRange> {
  // Folded a char at a time, so each offset is still the shown text's.
  val folded = text.map { c -> fold(c.toString()).firstOrNull() ?: c }.joinToString("")
  val out = mutableListOf<IntRange>()
  var i = 0
  while (i < folded.length) {
    val begins = folded[i].isLetterOrDigit() && (i == 0 || !folded[i - 1].isLetterOrDigit())
    if (begins) {
      val w = words.filter { folded.startsWith(it, i) }.maxByOrNull { it.length }
      if (w != null) out += i until i + w.length
    }
    i++
  }
  return out
}

private fun starts(folded: String): List<String> {
  val out = mutableListOf<String>()
  folded.forEachIndexed { i, c ->
    if (c.isLetterOrDigit() && (i == 0 || !folded[i - 1].isLetterOrDigit())) out += folded.substring(i)
  }
  return out
}
