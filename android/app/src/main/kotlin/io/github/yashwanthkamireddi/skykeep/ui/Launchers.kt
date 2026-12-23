package io.github.yashwanthkamireddi.skykeep.ui

import android.content.ComponentName
import android.content.Context
import android.content.pm.PackageManager

/**
 * Each app's own launcher entry (the activity-aliases in AndroidManifest.xml) names its app in
 * this meta-data; MainActivity reads it from the entry that opened it.
 */
const val LAUNCHER_APP = "io.github.yashwanthkamireddi.skykeep.APP"

/**
 * One opening from an app's launcher entry or a launcher shortcut; [id] tells two taps on the
 * same one apart. [ask]: what a shortcut asks of the app once it is open.
 */
data class AppLaunch(val app: String, val id: Long = System.nanoTime(), val ask: NotesAsk? = null)

/** What a launcher shortcut asks of Notes. */
enum class NotesAsk { NewNote, Search }

/** The actions of the launcher shortcuts that open MainActivity (res/xml/shortcuts.xml). */
const val SHORTCUT_NEW_NOTE = "io.github.yashwanthkamireddi.skykeep.NEW_NOTE"
const val SHORTCUT_SEARCH_NOTES = "io.github.yashwanthkamireddi.skykeep.SEARCH_NOTES"

/** Long-press the icon › New Note or Search: Notes, with a new note open or its search field ready. */
internal fun shortcutLaunch(action: String?): AppLaunch? = when (action) {
  SHORTCUT_NEW_NOTE -> AppLaunch("notes", ask = NotesAsk.NewNote)
  SHORTCUT_SEARCH_NOTES -> AppLaunch("notes", ask = NotesAsk.Search)
  else -> null
}

/**
 * The tab an app's launcher entry opens: its meta-data value to the tab. Nothing (Skykeep's own
 * entry, or a value no tab has) leaves Skykeep where the person last was.
 */
internal fun tabFor(app: String?): Tab? = when (app) {
  "reminders" -> Tab.Reminders
  "notes" -> Tab.Notes
  "photos" -> Tab.Photos
  "drive" -> Tab.Drive
  else -> null
}

/**
 * Settings › Show each app in the app drawer (Discussion #709): on, the drawer has Skykeep and
 * each app's own entry; off, only Skykeep, every app still inside it as a tab. The entries'
 * enabled state is Android's own and the only record of the choice, so nothing else is kept.
 * MainActivity is never touched, and the long-press shortcuts and widgets open it by name, so
 * they work either way. A home-screen icon of an entry goes with it, as the launcher removes it.
 */
internal object LauncherEntries {
  private val names = listOf("Reminders", "Notes", "Photos", "Drive")

  /** The activity-aliases in AndroidManifest.xml: the package is the build's (".verify" too), the classes the namespace's. */
  private fun components(context: Context) =
    names.map { ComponentName(context.packageName, "io.github.yashwanthkamireddi.skykeep.$it") }

  /** On unless turned off: an entry Android was never told about is as the manifest has it, shown. */
  fun shown(context: Context): Boolean = components(context).any {
    context.packageManager.getComponentEnabledSetting(it) != PackageManager.COMPONENT_ENABLED_STATE_DISABLED
  }

  /** DEFAULT rather than ENABLED when shown: back to the manifest's own, as if never changed. Skykeep keeps running. */
  fun show(context: Context, on: Boolean) {
    val state = if (on) PackageManager.COMPONENT_ENABLED_STATE_DEFAULT else PackageManager.COMPONENT_ENABLED_STATE_DISABLED
    for (c in components(context)) context.packageManager.setComponentEnabledSetting(c, state, PackageManager.DONT_KILL_APP)
  }
}
