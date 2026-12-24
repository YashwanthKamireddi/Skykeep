package io.github.yashwanthkamireddi.skykeep.shots

import android.Manifest
import android.accounts.Account
import android.accounts.AccountManager
import android.app.Application
import android.provider.CalendarContract
import android.provider.ContactsContract
import androidx.activity.ComponentActivity
import androidx.compose.runtime.Composable
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ApplicationProvider
import com.github.takahirom.roborazzi.captureScreenRoboImage
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.SignInScreen
import io.github.yashwanthkamireddi.skykeep.sync.ACCOUNT_TYPE
import io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.ui.DrivePage
import io.github.yashwanthkamireddi.skykeep.ui.MainScreens
import io.github.yashwanthkamireddi.skykeep.ui.NotesPage
import io.github.yashwanthkamireddi.skykeep.ui.PhotosPage
import io.github.yashwanthkamireddi.skykeep.ui.RemindersPage
import io.github.yashwanthkamireddi.skykeep.ui.Setup
import io.github.yashwanthkamireddi.skykeep.ui.Welcome
import io.github.yashwanthkamireddi.skykeep.ui.theme.AppTheme
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.SkykeepTheme
import android.view.LayoutInflater
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowContentResolver
import android.content.ContentResolver
import android.content.SyncStatusObserver
import uniffi.quince_mobile.NoHandle

/**
 * Every screen drawn on the JVM (Robolectric's native graphics) with a made-up library
 * (DemoEngine), in light and in dark, written as PNGs to the folder named by the `shots` Gradle
 * property:
 *
 *   ./gradlew :app:testDebugUnitTest --tests '*Shots*' -Pshots=$HOME/.cache/skykeep-shots
 *
 * Skipped in an ordinary test run. No emulator, no device, no account.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
abstract class ScreenShots(private val scheme: String) {
  @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()
  private val app get() = ApplicationProvider.getApplicationContext<Application>()
  private val dir: String = System.getProperty("skykeep.shots").orEmpty()

  @Before fun setUp() {
    assumeTrue("screenshots only with -Pshots", dir.isNotEmpty())
    // Home reads sync work from WorkManager, which the app starts on its own.
    runCatching { androidx.work.WorkManager.initialize(app, androidx.work.Configuration.Builder().build()) }
    // Signed in and set up: the phone account there, access given, every service synced.
    shadowOf(AccountManager.get(app)).addAccount(Account("alex@example.com", ACCOUNT_TYPE))
    shadowOf(app).grantPermissions(
      Manifest.permission.READ_CONTACTS, Manifest.permission.WRITE_CONTACTS,
      Manifest.permission.READ_CALENDAR, Manifest.permission.WRITE_CALENDAR,
      Manifest.permission.POST_NOTIFICATIONS,
    )
    Outcome.record(app, ContactsContract.AUTHORITY, true, "214 contacts · 2 changed")
    Outcome.record(app, CalendarContract.AUTHORITY, true, "6 calendars, 412 events")
    Outcome.record(app, REMINDERS_AUTHORITY, true, "4 lists, 19 reminders")
    Outcome.record(app, NOTES_AUTHORITY, true, "13 notes")
    Outcome.record(app, PHOTOS_AUTHORITY, true, "1,284 photos and videos")
  }

  private fun shot(name: String) {
    // Reads and thumbnails run on real IO threads, which the test clock doesn't wait for.
    repeat(4) {
      rule.waitForIdle()
      Thread.sleep(250)
      rule.mainClock.advanceTimeBy(500)
    }
    rule.waitForIdle()
    captureScreenRoboImage("$dir/$name-$scheme.png")
  }

  private fun show(content: @Composable () -> Unit) = rule.setContent { SkykeepTheme { androidx.compose.material3.Surface(color = androidx.compose.material3.MaterialTheme.colorScheme.background) { content() } } }

  private fun text(id: Int) = app.getString(id)
  private fun waitFor(text: String) = rule.waitUntil(10_000) { rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty() }
  private fun shown(text: String) = rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty()
  /**
   * Taps [text], scrolling the screen's list to it first if it is below the fold (a lazy list
   * hasn't composed it yet): the large bar and 200% text push rows down past the first screen.
   */
  private fun tap(text: String) {
    // The library is read off the main thread: give it a moment to land before looking further down.
    runCatching { rule.waitUntil(3_000) { shown(text) } }
    if (!shown(text)) rule.onAllNodes(hasScrollAction()).onFirst().performScrollToNode(hasText(text, substring = true))
    waitFor(text)
    // A row inside a composed item can still sit below the screen's edge, where a tap lands nowhere.
    runCatching { rule.onAllNodes(hasText(text, substring = true)).onFirst().performScrollTo() }
    rule.onAllNodes(hasText(text, substring = true)).onFirst().performClick()
  }
  private fun tapLabel(label: String) {
    rule.waitUntil(10_000) { rule.onAllNodes(hasContentDescription(label)).fetchSemanticsNodes().isNotEmpty() }
    rule.onAllNodes(hasContentDescription(label)).onFirst().performClick()
  }

  @Test fun welcome() { show { Welcome {} }; shot("01-welcome") }

  @Test fun signIn() { show { SignInScreen(uniffi.quince_mobile.Account(NoHandle)) {} }; shot("02-sign-in") }

  @Test fun setup() {
    shadowOf(app).denyPermissions(Manifest.permission.READ_CONTACTS)
    // No engine on the JVM: the phone account isn't made here.
    show { Setup(makeAccount = { null }) {} }; shot("03-setup-access")
  }

  @Test fun home() { show { MainScreens(DemoEngine(), onSignedOut = {}) }; waitFor("Alex Morgan"); shot("04-home") }

  @Test fun settings() {
    show { MainScreens(DemoEngine(), onSignedOut = {}) }
    tapLabel(text(R.string.settings)); waitFor(text(R.string.main_section_sync)); shot("05-settings")
  }

  @Test fun contacts() {
    show { MainScreens(DemoEngine(), onSignedOut = {}) }
    tap(text(R.string.app_contacts)); waitFor(text(R.string.main_open_contacts)); shot("06-contacts")
  }

  @Test fun calendar() {
    show { MainScreens(DemoEngine(), onSignedOut = {}) }
    tap(text(R.string.app_calendar)); waitFor(text(R.string.main_open_calendar)); shot("07-calendar")
  }

  @Test fun reminders() { show { RemindersPage(DemoEngine()) }; waitFor("Groceries"); shot("08-reminders") }

  @Test fun remindersList() { show { RemindersPage(DemoEngine()) }; tap("Groceries"); waitFor("Oat milk"); shot("09-reminders-list") }

  @Test fun remindersEdit() {
    show { RemindersPage(DemoEngine()) }
    tap("Groceries"); tap("Sourdough flour"); waitFor(text(R.string.reminders_priority)); shot("10-reminders-edit")
  }

  @Test fun remindersEmpty() { show { RemindersPage(DemoEngine(empty = true)) }; shot("11-reminders-empty") }

  @Test fun notes() { show { AppTheme(Palette.App.Notes) { NotesPage(DemoEngine()) } }; waitFor("Recipes"); shot("12-notes-folders") }

  @Test fun notesList() {
    show { AppTheme(Palette.App.Notes) { NotesPage(DemoEngine()) } }
    tap(text(R.string.notes_all_icloud)); waitFor("Weeknight dal"); shot("13-notes-list")
  }

  @Test fun noteOpen() {
    show { AppTheme(Palette.App.Notes) { NotesPage(DemoEngine()) } }
    tap(text(R.string.notes_all_icloud)); tap("Lisbon in spring"); waitFor("Things to do"); shot("14-note")
  }

  @Test fun noteLocked() {
    show { AppTheme(Palette.App.Notes) { NotesPage(DemoEngine()) } }
    tap(text(R.string.notes_all_icloud)); tap("Gift ideas"); waitFor(text(R.string.notes_locked_title)); shot("14b-note-locked")
    rule.onAllNodes(hasSetTextAction()).onFirst().performTextInput("guess")
    tap(text(R.string.notes_unlock)); waitFor("the dog"); shot("14c-note-wrong-password")
    rule.onAllNodes(hasSetTextAction()).onFirst().performTextInput("demo")
    tap(text(R.string.notes_unlock)); waitFor("bread knife"); shot("14d-note-unlocked")
  }

  @Test fun notesEmpty() {
    show { AppTheme(Palette.App.Notes) { NotesPage(DemoEngine(empty = true)) } }
    tap(text(R.string.notes_all_icloud)); shot("15-notes-empty")
  }

  @Test fun photos() { show { PhotosPage(DemoEngine()) }; shot("16-photos") }

  @Test fun photosCollections() {
    show { PhotosPage(DemoEngine()) }
    tapLabel(text(R.string.photos_collections)); waitFor("Lisbon"); shot("17-photos-collections")
  }

  @Test fun photosViewer() {
    show { PhotosPage(DemoEngine()) }
    tapLabel(text(R.string.photos_photo)); shot("18-photos-viewer")
  }

  @Test fun photosEmpty() { show { PhotosPage(DemoEngine(empty = true)) }; shot("19-photos-empty") }

  @Test fun report() {
    show { io.github.yashwanthkamireddi.skykeep.ui.ReportPage {} }
    tap(text(R.string.report_area_drive))
    rule.onAllNodes(hasScrollAction()).onFirst().performScrollToNode(hasSetTextAction())
    rule.onAllNodes(androidx.compose.ui.test.hasSetTextAction()).onFirst().performTextInput("A folder with spaces won't open")
    shot("22-report")
    // Review sits below the fold; the list composes it once scrolled to.
    rule.onAllNodes(androidx.compose.ui.test.hasScrollAction()).onFirst()
      .performScrollToNode(hasText(text(R.string.report_review)))
    shot("23-report-record")
    tap(text(R.string.report_review)); waitFor("report.txt"); shot("24-report-review")
  }

  @Test fun drive() { show { DrivePage(DemoEngine()) }; waitFor("Documents"); shot("20-drive") }

  @Test fun driveEmpty() { show { DrivePage(DemoEngine(empty = true)) }; shot("21-drive-empty") }

  /**
   * The Reminders widget as the picker shows it (its preview layout), on a wallpaper-grey home
   * screen at its usual 4×3 size.
   */
  @Test fun widgets() {
    show {
      Column(Modifier.fillMaxSize().background(Color(0xFF8A94A3)).padding(16.dp)) {
        AndroidView({ LayoutInflater.from(it).inflate(R.layout.widget_reminders_preview, null) }, Modifier.size(width = 360.dp, height = 230.dp))
      }
    }
    shot("22-widgets")
  }
}

/**
 * Android's sync status listener, which Robolectric's ContentResolver leaves to the real system
 * service (absent on the JVM): a listener that never hears anything, as on a quiet phone.
 */
@Implements(ContentResolver::class)
class QuietSyncStatus : ShadowContentResolver() {
  companion object {
    @JvmStatic @Implementation
    fun addStatusChangeListener(mask: Int, callback: SyncStatusObserver): Any = Any()

    @JvmStatic @Implementation
    fun removeStatusChangeListener(handle: Any?) {}
  }
}

// SDK 34: Robolectric's SDK 36 needs Java 21, and the app builds with 17.
@Config(qualifiers = "w393dp-h852dp-notnight-xxhdpi", sdk = [34], shadows = [QuietSyncStatus::class])
class LightShots : ScreenShots("light")

@Config(qualifiers = "w393dp-h852dp-night-xxhdpi", sdk = [34], shadows = [QuietSyncStatus::class])
class DarkShots : ScreenShots("dark")

// Text at 200%, the largest Android offers: every title and row must still read whole there.
@Config(qualifiers = "w393dp-h852dp-notnight-xxhdpi", sdk = [34], fontScale = 2.0f, shadows = [QuietSyncStatus::class])
class LargeTextShots : ScreenShots("text200")
