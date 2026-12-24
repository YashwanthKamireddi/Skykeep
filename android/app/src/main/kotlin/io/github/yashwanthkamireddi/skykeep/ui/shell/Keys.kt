package io.github.yashwanthkamireddi.skykeep.ui.shell

import androidx.annotation.StringRes
import androidx.navigation3.runtime.NavKey
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import kotlinx.serialization.Serializable

/**
 * Every place in the app, as Navigation 3 keeps it on a tab's back stack: plain values, saved with
 * the stack through a rotation and the process being let go. Each tab's stack starts at its root;
 * the Account pages are pushed onto whichever tab the avatar was tapped in, as Gmail and Photos
 * open the account from any tab.
 */
@Serializable
sealed interface Key : NavKey {
  /** Notes' folders. */
  @Serializable data object NotesHome : Key
  /** One folder's notes; `guid` null for All iCloud. */
  @Serializable data class NotesFolder(val guid: String?, val title: String) : Key
  /**
   * A note open; `guid` null for a new one, made only once something is typed in it, in
   * `folderGuid` (null: Notes' own folder). `ask` tells two new notes apart, so each is its own.
   */
  @Serializable data class Note(val guid: String?, val folderGuid: String?, val ask: Long = 0) : Key

  /** Reminders' overview. */
  @Serializable data object RemindersHome : Key
  /**
   * A smart list (`kind` today, scheduled, all, flagged, completed) or a person's list (`kind`
   * list, its `listGuid`, `title` and `colour` until the library says them). `open` is a reminder
   * whose details open with it (a widget's or an alert's tap); `ask` keeps two such taps apart.
   */
  @Serializable data class RemindersList(
    val kind: String,
    val listGuid: String? = null,
    val title: String = "",
    val colour: Int? = null,
    val open: String? = null,
    val ask: Long = 0,
  ) : Key

  /** Photos' library. */
  @Serializable data object PhotosHome : Key
  /** Collections: the places, albums and shared albums. */
  @Serializable data object PhotosCollections : Key
  /**
   * One place of Collections (`favorites`, `hidden`, `album:<id>` …), by its key; or, with
   * `open`, a photo of it opened in the viewer (a search's result), the place left with it.
   */
  @Serializable data class PhotosPlace(val key: String, val open: String? = null) : Key

  /** iCloud Drive's top. */
  @Serializable data object DriveHome : Key
  /** A folder in iCloud Drive. */
  @Serializable data class DriveFolder(val id: String, val name: String) : Key

  /** The account: iCloud's health, storage, settings, sign out. Replaces Home and Settings. */
  @Serializable data object Account : Key
  /** One service's page under Account › iCloud, by its sync authority. */
  @Serializable data class Service(val authority: String) : Key
  /** Account › Photos: backup and copies on this phone. */
  @Serializable data object PhotosSettings : Key
  /** Account › Fetch New Data. */
  @Serializable data object Fetch : Key
  /** Account › Not Sent. */
  @Serializable data object NotSent : Key
  /** Account › Privacy. */
  @Serializable data object Privacy : Key
  /** Account › About Skykeep. */
  @Serializable data object About : Key
  /** About › Open-source licences. */
  @Serializable data object Licences : Key
  /** Account › Report a Problem. */
  @Serializable data object Report : Key
}

/**
 * The four apps on the bar, in the desktop's order without Calendar and Contacts (they live in the
 * phone's own apps), Photos before Drive as phones open it far more. Each is the root of its own
 * back stack. Search sits apart, at the bar's end. Each has its glyph from one set (Material
 * Symbols), outlined, and filled when it is the one shown, as iOS and Material mark the tab shown.
 */
enum class Tab(@StringRes val label: Int, val icon: Int, val selectedIcon: Int, val app: Palette.App, val root: Key) {
  Notes(R.string.app_notes, R.drawable.tab_notes, R.drawable.tab_notes_filled, Palette.App.Notes, Key.NotesHome),
  Reminders(R.string.app_reminders, R.drawable.tab_reminders, R.drawable.tab_reminders_filled, Palette.App.Reminders, Key.RemindersHome),
  Photos(R.string.app_photos, R.drawable.tab_photos, R.drawable.tab_photos_filled, Palette.App.Photos, Key.PhotosHome),
  Drive(R.string.app_drive, R.drawable.tab_drive, R.drawable.tab_drive_filled, Palette.App.Drive, Key.DriveHome),
}

/** The app a key belongs to, for its accent; the Account pages have none (Skykeep's own blue). */
internal fun Key.app(): Palette.App? = when (this) {
  Key.NotesHome, is Key.NotesFolder, is Key.Note -> Palette.App.Notes
  Key.RemindersHome, is Key.RemindersList -> Palette.App.Reminders
  Key.PhotosHome, Key.PhotosCollections, is Key.PhotosPlace -> Palette.App.Photos
  Key.DriveHome, is Key.DriveFolder -> Palette.App.Drive
  else -> null
}
