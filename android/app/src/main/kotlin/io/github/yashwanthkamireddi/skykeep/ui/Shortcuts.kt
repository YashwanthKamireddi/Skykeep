package io.github.yashwanthkamireddi.skykeep.ui

/** What a launcher shortcut asks of Notes. */
enum class NotesAsk { NewNote, Search }

/**
 * One opening from a launcher shortcut that asks something of Notes; [id] tells two taps on the
 * same shortcut apart.
 */
data class NotesLaunch(val ask: NotesAsk, val id: Long = System.nanoTime())

/** The actions of the launcher shortcuts that open MainActivity (res/xml/shortcuts.xml). */
const val SHORTCUT_NEW_NOTE = "io.github.yashwanthkamireddi.skykeep.NEW_NOTE"
const val SHORTCUT_SEARCH_NOTES = "io.github.yashwanthkamireddi.skykeep.SEARCH_NOTES"

/** Long-press the icon › New Note or Search: Notes, with a new note open or its search field ready. */
internal fun shortcutLaunch(action: String?): NotesLaunch? = when (action) {
  SHORTCUT_NEW_NOTE -> NotesLaunch(NotesAsk.NewNote)
  SHORTCUT_SEARCH_NOTES -> NotesLaunch(NotesAsk.Search)
  else -> null
}
