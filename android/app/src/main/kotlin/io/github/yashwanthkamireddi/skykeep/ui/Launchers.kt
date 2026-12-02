package io.github.yashwanthkamireddi.skykeep.ui

/**
 * Each app's own launcher entry (the activity-aliases in AndroidManifest.xml) names its app in
 * this meta-data; MainActivity reads it from the entry that opened it.
 */
const val LAUNCHER_APP = "io.github.yashwanthkamireddi.skykeep.APP"

/** One opening from an app's launcher entry; [id] tells two taps on the same entry apart. */
data class AppLaunch(val app: String, val id: Long = System.nanoTime())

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
