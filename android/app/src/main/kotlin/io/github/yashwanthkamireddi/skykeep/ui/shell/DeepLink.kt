package io.github.yashwanthkamireddi.skykeep.ui.shell

import io.github.yashwanthkamireddi.skykeep.widgets.SmartPlace
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetLaunchTarget

/**
 * The actions of the launcher shortcuts that open MainActivity (res/xml/shortcuts.xml). Search's
 * keeps its first name: a shortcut pinned to a Home screen holds the action it was pinned with.
 */
const val SHORTCUT_NEW_NOTE = "io.github.yashwanthkamireddi.skykeep.NEW_NOTE"
const val SHORTCUT_SEARCH_NOTES = "io.github.yashwanthkamireddi.skykeep.SEARCH_NOTES"
const val SHORTCUT_NEW_EVENT = "io.github.yashwanthkamireddi.skykeep.NEW_EVENT"

/**
 * Where something outside the app asked to go: a tab and what its back stack becomes, or (`tab`
 * null) Search with the keyboard up. `id` tells two taps on the same thing apart.
 */
data class Link(val tab: Tab?, val stack: List<Key>, val id: Long)

/**
 * The one way in from outside, for every intent MainActivity gets: a Reminders widget's list or
 * reminder (and a reminder alert's tap, which uses the widget's intent), and the launcher's New
 * Note, New Event and Search shortcuts (Search: the search of everything). Nothing else names a place: the app then opens where it was left.
 * Each stack starts at its tab's root, so Back from where a link lands goes up through the app.
 */
fun linkFor(action: String?, widget: WidgetLaunchTarget?, id: Long = System.nanoTime()): Link? = when {
  widget != null -> Link(Tab.Reminders, listOf(Key.RemindersHome, remindersKey(widget)), id = widget.id)
  // A new note typing at once, in Notes' own folder as on iPhone; Back goes to All iCloud, then the folders.
  action == SHORTCUT_NEW_NOTE -> Link(Tab.Notes, listOf(Key.NotesHome, Key.NotesFolder(null, ""), Key.Note(null, null, ask = id)), id = id)
  // A new event today, as iOS's New Event quick action opens it; Back goes to the calendar.
  action == SHORTCUT_NEW_EVENT -> Link(Tab.Calendar, listOf(Key.CalendarHome, Key.EventEdit(day = java.time.LocalDate.now().toEpochDay(), ask = id)), id = id)
  action == SHORTCUT_SEARCH_NOTES -> Link(null, emptyList(), id = id)
  else -> null
}

/** A widget's target as a Reminders list: a person's list, or a smart list (Today when unsure). */
private fun remindersKey(w: WidgetLaunchTarget): Key.RemindersList {
  val kind = when {
    w.viewKind == "list" && w.listGuid != null -> "list"
    w.viewKind == SmartPlace.SCHEDULED.key || w.viewKind == SmartPlace.FLAGGED.key || w.viewKind == SmartPlace.ALL.key -> w.viewKind
    else -> SmartPlace.TODAY.key
  }
  return Key.RemindersList(
    kind = kind,
    listGuid = w.listGuid.takeIf { kind == "list" },
    title = w.listTitle.orEmpty(),
    open = w.reminderGuid,
    ask = w.id,
  )
}
