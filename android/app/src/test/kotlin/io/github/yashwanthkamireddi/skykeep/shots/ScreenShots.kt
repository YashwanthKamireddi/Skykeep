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
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performSemanticsAction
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
import io.github.yashwanthkamireddi.skykeep.ui.Setup
import io.github.yashwanthkamireddi.skykeep.ui.Welcome
import io.github.yashwanthkamireddi.skykeep.ui.shell.MainScreens
import io.github.yashwanthkamireddi.skykeep.ui.shell.Tab
import io.github.yashwanthkamireddi.skykeep.ui.theme.SkykeepTheme
import android.view.LayoutInflater
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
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
    // The shell reads sync work from WorkManager, which the app starts on its own.
    runCatching { androidx.work.WorkManager.initialize(app, androidx.work.Configuration.Builder().build()) }
    // Signed in and set up: the phone account there, access given, every service synced.
    shadowOf(AccountManager.get(app)).addAccount(Account("alex@example.com", ACCOUNT_TYPE))
    // Every service's switch on, as a new account's are (switchOn).
    for (authority in io.github.yashwanthkamireddi.skykeep.sync.SYNCED) ContentResolver.setSyncAutomatically(Account("alex@example.com", ACCOUNT_TYPE), authority, true)
    shadowOf(app).grantPermissions(
      Manifest.permission.READ_CONTACTS, Manifest.permission.WRITE_CONTACTS,
      Manifest.permission.READ_CALENDAR, Manifest.permission.WRITE_CALENDAR,
      Manifest.permission.POST_NOTIFICATIONS,
    )
    // Online, as a phone in use is: Robolectric's network has no internet, and every tab said Offline.
    val cm = app.getSystemService(android.net.ConnectivityManager::class.java)
    val caps = org.robolectric.shadows.ShadowNetworkCapabilities.newInstance()
    shadowOf(caps).addCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET)
    shadowOf(cm).setNetworkCapabilities(cm.activeNetwork, caps)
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
  private fun waitForLabel(label: String) = rule.waitUntil(10_000) { rule.onAllNodes(hasContentDescription(label, substring = true)).fetchSemanticsNodes().isNotEmpty() }
  private fun shown(text: String) = rule.onAllNodes(hasText(text, substring = true)).fetchSemanticsNodes().isNotEmpty()
  /**
   * Taps [text], scrolling the screen's list to it first if it is below the fold (a lazy list
   * hasn't composed it yet): the large bar and 200% text push rows down past the first screen.
   */
  private fun tap(text: String, exact: Boolean = false) {
    // The library is read off the main thread: give it a moment to land before looking further down.
    runCatching { rule.waitUntil(3_000) { shown(text) } }
    if (!shown(text)) rule.onAllNodes(hasScrollAction()).onFirst().performScrollToNode(hasText(text, substring = !exact))
    waitFor(text)
    // A row inside a composed item can still sit below the screen's edge, where a tap lands nowhere.
    runCatching { rule.onAllNodes(hasText(text, substring = !exact)).onFirst().performScrollTo() }
    // By its click action, not a touch: a row scrolled just into view can sit under the floating
    // tab bar, which would take a touch there (a person scrolls it clear first).
    rule.onAllNodes(hasText(text, substring = !exact)).onFirst().performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick)
  }
  private fun tapLabel(label: String) {
    rule.waitUntil(10_000) { rule.onAllNodes(hasContentDescription(label, substring = true)).fetchSemanticsNodes().isNotEmpty() }
    rule.onAllNodes(hasContentDescription(label, substring = true)).onFirst().performClick()
  }

  /** The signed-in app as it opens, on [tab], with the made-up library (empty, or full). */
  private fun app(tab: Tab, empty: Boolean = false) = show {
    androidx.compose.runtime.CompositionLocalProvider(
      io.github.yashwanthkamireddi.skykeep.ui.calendar.LocalCalendarSource provides DemoCalendar(),
      io.github.yashwanthkamireddi.skykeep.ui.contacts.LocalContactsSource provides DemoContacts(),
    ) { MainScreens(DemoEngine(empty = empty), start = tab, onSignedOut = {}) }
  }

  /** Account, from the avatar on a tab's root. */
  private fun openAccount() { app(Tab.Notes); tapLabel(text(R.string.account_title)); waitFor("Alex Morgan") }

  @Test fun welcome() { show { Welcome {} }; shot("01-welcome") }

  @Test fun signIn() { show { SignInScreen(uniffi.quince_mobile.Account(NoHandle)) {} }; shot("02-sign-in") }

  @Test fun setup() {
    shadowOf(app).denyPermissions(Manifest.permission.READ_CONTACTS)
    // No engine on the JVM: the phone account isn't made here.
    show { Setup(makeAccount = { null }) {} }; shot("03-setup-access")
  }

  @Test fun account() { openAccount(); shot("04-account") }

  @Test fun about() { openAccount(); tap(text(R.string.main_section_about), exact = true); waitFor(text(R.string.main_source_code)); shot("05-about") }

  @Test fun contacts() {
    openAccount()
    // The second Contacts row: the first (under the person) opens Contacts itself.
    rule.onAllNodes(hasScrollAction()).onFirst().performScrollToNode(hasText(text(R.string.app_calendar)))
    rule.onAllNodes(hasText(text(R.string.app_contacts))).onLast().performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.OnClick)
    waitFor(text(R.string.main_open_contacts)); shot("06-contacts")
  }

  @Test fun calendar() { openAccount(); tap(text(R.string.app_calendar)); waitFor(text(R.string.main_open_calendar)); shot("07-calendar") }

  @Test fun photosSettings() { openAccount(); tap(text(R.string.app_photos)); waitFor(text(R.string.keep_section)); shot("07b-photos-settings") }

  @Test fun reminders() { app(Tab.Reminders); waitFor("Groceries"); shot("08-reminders") }

  @Test fun remindersList() { app(Tab.Reminders); tap("Groceries"); waitFor("Oat milk"); shot("09-reminders-list") }

  @Test fun remindersEdit() {
    app(Tab.Reminders)
    tap("Groceries"); tap("Sourdough flour"); waitFor(text(R.string.reminders_priority)); shot("10-reminders-edit")
  }

  @Test fun remindersEmpty() { app(Tab.Reminders, empty = true); shot("11-reminders-empty") }

  @Test fun notes() { app(Tab.Notes); waitFor("Recipes"); shot("12-notes-folders") }

  @Test fun notesList() { app(Tab.Notes); tap(text(R.string.notes_all_icloud)); waitFor("Weeknight dal"); shot("13-notes-list") }

  @Test fun noteOpen() {
    app(Tab.Notes)
    tap(text(R.string.notes_all_icloud)); tap("Lisbon in spring"); waitFor("Things to do"); shot("14-note")
  }

  /** An Arabic note, read and typed in from the right (#818). */
  @Test fun noteRightToLeft() {
    app(Tab.Notes); tap(text(R.string.notes_all_icloud))
    rule.onAllNodes(hasScrollAction()).onFirst().performScrollToNode(hasText("رحلة الربيع", substring = true))
    tap("رحلة الربيع"); waitFor("قبل السفر"); shot("14f-note-rtl")
  }

  /** The note being typed in: its title, headings, checklist and bullets as they are while reading. */
  @Test fun noteTyping() {
    app(Tab.Notes)
    tap(text(R.string.notes_all_icloud)); tap("Lisbon in spring"); waitFor("Things to do")
    rule.onAllNodes(hasSetTextAction()).onLast().performClick()
    shot("14e-note-typing")
  }

  @Test fun noteLocked() {
    app(Tab.Notes)
    tap(text(R.string.notes_all_icloud)); tap("Gift ideas"); waitFor(text(R.string.notes_locked_title)); shot("14b-note-locked")
    rule.onAllNodes(hasSetTextAction()).onFirst().performTextInput("guess")
    tap(text(R.string.notes_unlock)); waitFor("the dog"); shot("14c-note-wrong-password")
    rule.onAllNodes(hasSetTextAction()).onFirst().performTextInput("demo")
    tap(text(R.string.notes_unlock)); waitFor("bread knife"); shot("14d-note-unlocked")
  }

  @Test fun notesEmpty() { app(Tab.Notes, empty = true); tap(text(R.string.notes_all_icloud)); shot("15-notes-empty") }

  @Test fun photos() { app(Tab.Photos); shot("16-photos") }

  @Test fun photosCollections() { app(Tab.Photos); tapLabel(text(R.string.photos_collections)); waitFor("Lisbon"); shot("17-photos-collections") }

  @Test fun photosViewer() { app(Tab.Photos); tapLabel(text(R.string.photos_photo)); shot("18-photos-viewer") }

  @Test fun photosEmpty() { app(Tab.Photos, empty = true); shot("19-photos-empty") }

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

  @Test fun drive() { app(Tab.Drive); waitFor("Documents"); shot("20-drive") }

  @Test fun driveEmpty() { app(Tab.Drive, empty = true); shot("21-drive-empty") }

  @Test fun search() {
    app(Tab.Notes)
    waitFor("Recipes")
    rule.onAllNodes(hasContentDescription(text(R.string.action_search)) and androidx.compose.ui.test.isSelectable()).onFirst().performClick()
    rule.waitUntil(5_000) { rule.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
    rule.onAllNodes(hasSetTextAction()).onFirst().performTextInput("lis")
    waitFor("Lisbon itinerary")
    shot("22-search")
  }

  /** Calendar opened, one of its views chosen from the View menu. */
  private fun openCalendar(view: Int? = null) {
    app(Tab.Calendar); waitForLabel("Design review")
    if (view != null) { tapLabel(text(R.string.calendar_view)); tap(text(view), exact = true) }
  }

  /** Today tapped in the full month: its events come up under it. */
  private fun calendarDayOpen() { openCalendar(); rule.onAllNodes(hasContentDescription("Design review", substring = true)).onFirst().performClick(); waitFor("Studio") }

  @Test fun calendarMonth() { openCalendar(); shot("40-calendar-month") }

  @Test fun calendarMonthDay() { calendarDayOpen(); shot("40b-calendar-month-day") }

  @Test fun calendarList() { openCalendar(R.string.calendar_list); waitFor("Sprint planning"); shot("40c-calendar-list") }

  @Test fun calendarWeek() { openCalendar(R.string.calendar_week); waitFor("Standup"); shot("41-calendar-week") }

  @Test fun calendarThree() { openCalendar(R.string.calendar_three_days); waitFor("Lunch with Priya"); shot("41b-calendar-three") }

  @Test fun calendarDay() { openCalendar(R.string.calendar_day); waitFor("Lunch with Priya"); shot("42-calendar-day") }

  @Test fun calendarYear() { openCalendar(R.string.calendar_year); shot("42b-calendar-year") }

  @Test fun calendarEvent() { calendarDayOpen(); tap("Design review"); waitFor("Bring the new"); shot("43-calendar-event") }

  @Test fun calendarEdit() {
    calendarDayOpen(); tap("Design review"); waitFor("Bring the new")
    tap(text(R.string.action_edit), exact = true); waitFor(text(R.string.calendar_starts)); shot("44-calendar-edit")
  }

  @Test fun calendarSheet() {
    openCalendar(); tapLabel(text(R.string.calendar_view)); tap(text(R.string.calendar_calendars), exact = true); waitFor(text(R.string.calendar_birthdays)); shot("45b-calendar-calendars")
    tap(text(R.string.calendar_add_calendar)); waitFor(text(R.string.action_done)); shot("45c-calendar-add")
  }

  @Test fun calendarNew() { openCalendar(); tapLabel(text(R.string.calendar_new_event)); waitFor(text(R.string.calendar_starts)); shot("45-calendar-new") }

  @Test fun contactsList() { app(Tab.Contacts); waitFor("Ahuja"); shot("46-contacts") }

  @Test fun contactCard() { app(Tab.Contacts); tap("Ahuja"); waitFor("Loves filter coffee"); shot("47-contact-card") }

  @Test fun contactEdit() { app(Tab.Contacts); tap("Ahuja"); waitFor("Loves filter coffee"); tap(text(R.string.action_edit), exact = true); waitFor(text(R.string.contacts_add_phone)); shot("48-contact-edit") }

  @Test fun contactNew() { app(Tab.Contacts); waitFor("Ahuja"); tapLabel(text(R.string.contacts_new)); waitFor(text(R.string.contacts_add_phone)); shot("48b-contact-new") }

  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun calendarTablet() { calendarDayOpen(); shot("49-calendar-tablet"); tap("Design review"); waitFor("Bring the new"); shot("49b-calendar-tablet-event") }

  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun contactsTablet() { app(Tab.Contacts); tap("Ahuja"); waitFor("Loves filter coffee"); shot("50-contacts-tablet") }

  /** A wide window (a foldable open, a tablet): the tabs on a rail at the side. */
  @Config(qualifiers = "+w700dp-h900dp")
  @Test fun rail() { app(Tab.Notes); waitFor("Recipes"); shot("25-rail") }

  // List and detail side by side: a tablet (840 × 1000 dp), a foldable open (a book's two halves,
  // 700 × 840 dp), and a large tablet on its side (1280 × 800 dp), where Notes shows all three.

  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun notesTablet() {
    app(Tab.Notes); waitFor("Recipes"); shot("26-notes-tablet-folders")
    tap(text(R.string.notes_all_icloud)); waitFor("Weeknight dal"); shot("26b-notes-tablet-list")
    tap("Lisbon in spring"); waitFor("Things to do"); shot("26c-notes-tablet-note")
  }

  @Config(qualifiers = "+w700dp-h840dp")
  @Test fun notesFoldable() { app(Tab.Notes); tap(text(R.string.notes_all_icloud)); tap("Lisbon in spring"); waitFor("Things to do"); shot("27-notes-foldable") }

  @Config(qualifiers = "+w1280dp-h800dp")
  @Test fun notesLarge() { app(Tab.Notes); tap(text(R.string.notes_all_icloud)); tap("Lisbon in spring"); waitFor("Things to do"); shot("28-notes-large") }

  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun remindersTablet() { app(Tab.Reminders); tap("Groceries"); waitFor("Oat milk"); shot("29-reminders-tablet") }

  @Config(qualifiers = "+w700dp-h840dp")
  @Test fun remindersFoldable() { app(Tab.Reminders); tap(text(R.string.day_today), exact = true); shot("30-reminders-foldable") }

  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun driveTablet() { app(Tab.Drive); tap("Documents"); shot("31-drive-tablet") }

  @Config(qualifiers = "+w700dp-h840dp")
  @Test fun driveFoldable() { app(Tab.Drive); waitFor("Documents"); shot("32-drive-foldable") }

  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun photosTablet() { app(Tab.Photos); shot("33-photos-tablet") }

  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun photosCollectionsTablet() { app(Tab.Photos); tapLabel(text(R.string.photos_collections)); waitFor("Lisbon"); shot("34-photos-collections-tablet") }

  /**
   * A note open in a phone-wide window, then the window made wide (a foldable opened): the same
   * stack, so the note stays open, now beside its folder. Android 15 resizes some windows without
   * recreating the activity; this is that path (the recreated one restores saved state, as a
   * rotation does).
   */
  @Config(qualifiers = "+w840dp-h1000dp")
  @Test fun resized() {
    val narrow = androidx.compose.runtime.mutableStateOf(true)
    show {
      val real = androidx.compose.ui.platform.LocalWindowInfo.current
      val phone = with(androidx.compose.ui.platform.LocalDensity.current) { androidx.compose.ui.unit.IntSize(393.dp.roundToPx(), real.containerSize.height) }
      val window = androidx.compose.runtime.remember(real) {
        object : androidx.compose.ui.platform.WindowInfo by real {
          override val containerSize get() = if (narrow.value) phone else real.containerSize
        }
      }
      androidx.compose.runtime.CompositionLocalProvider(androidx.compose.ui.platform.LocalWindowInfo provides window) {
        androidx.compose.foundation.layout.Box(if (narrow.value) Modifier.width(393.dp) else Modifier) {
          MainScreens(DemoEngine(), start = Tab.Notes, onSignedOut = {})
        }
      }
    }
    tap(text(R.string.notes_all_icloud)); tap("Lisbon in spring"); waitFor("Things to do")
    narrow.value = false
    waitFor("Weeknight dal"); waitFor("Things to do"); shot("35-resized-wide")
  }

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
