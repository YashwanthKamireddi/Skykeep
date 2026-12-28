package io.github.yashwanthkamireddi.skykeep

import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.compose.ReportDrawn
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import io.github.yashwanthkamireddi.skykeep.sync.SessionEnded
import io.github.yashwanthkamireddi.skykeep.ui.shell.Link
import io.github.yashwanthkamireddi.skykeep.ui.shell.MainScreens
import io.github.yashwanthkamireddi.skykeep.ui.shell.linkFor
import io.github.yashwanthkamireddi.skykeep.ui.Setup
import io.github.yashwanthkamireddi.skykeep.ui.Welcome
import io.github.yashwanthkamireddi.skykeep.ui.phoneAccount
import io.github.yashwanthkamireddi.skykeep.ui.theme.SkykeepTheme
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetIntents
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.Account
import uniffi.quince_mobile.Reopened

/** Where the app is: starting; first-run welcome; signing in; setting up the phone; in use. */
private enum class Stage { Starting, Welcome, SignIn, Setup, Main }

/** Whether this phone has seen the welcome: shown once, before the first sign-in. */
private fun welcomed(context: Context) =
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).getBoolean("welcomed", false)

private fun markWelcomed(context: Context) =
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit().putBoolean("welcomed", true).apply()

class MainActivity : ComponentActivity() {
  /** Where a widget, an alert or a launcher shortcut asked to go, until the screens have gone there. */
  private var link by mutableStateOf<Link?>(null)

  /** Where the app is; the system's splash stays up while it is still [Stage.Starting]. */
  private var stage by mutableStateOf(Stage.Starting)

  /** "Sign in to Skykeep again" was tapped, and when: each tap is its own, read once. */
  private var signInAsk by mutableStateOf<Long?>(null)

  override fun onCreate(savedInstanceState: Bundle?) {
    // The start window (Theme.Skykeep.Starting) is the system's splash: kept until the phone's
    // library says which screen comes first, usually a few frames, so that screen is the first
    // thing drawn. Before, a light window flashed in dark mode and Compose drew a second logo.
    installSplashScreen().setKeepOnScreenCondition { stage == Stage.Starting }
    super.onCreate(savedInstanceState)
    take(intent, rebuilt = savedInstanceState != null)
    // Skykeep's own updates: at most one look at GitHub a day, on opening (update/Updates.kt).
    if (savedInstanceState == null) io.github.yashwanthkamireddi.skykeep.update.Updates.onAppOpened(this)
    enableEdgeToEdge()
    setContent {
      SkykeepTheme {
        Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
          var engine by remember { mutableStateOf<Account?>(null) }
          // Apple is waiting for a sign-in's code: asked for at once, not the password again.
          var codeWanted by remember { mutableStateOf(false) }
          LaunchedEffect(Unit) {
            withContext(Dispatchers.IO) {
              io.github.yashwanthkamireddi.skykeep.sync.Channels.ensure(applicationContext)
              WidgetUpdates.publishPreviewsIfNeeded(applicationContext)
            }
            // From the phone alone: a kept session opens the library at once, offline included;
            // Apple is asked behind it, and only Apple refusing the session (or Apple wanting a
            // code) brings sign-in up. The screen never waits on the network to draw.
            val (a, kept) = withContext(Dispatchers.IO) {
              val a = Engine.account(applicationContext)
              a to a.hasSession()
            }
            engine = a
            // Opened from "Sign in to Skykeep again": Apple ended the session, so sign-in is
            // where the person is going, whatever is kept.
            val signInAsked = askedToSignIn(a)
            stage = when {
              !kept -> if (welcomed(applicationContext)) Stage.SignIn else Stage.Welcome
              signInAsked -> Stage.SignIn
              // Signed in, but the phone not set up yet: no account here. Contacts and Calendar
              // access isn't asked for here again; Account offers it while it is missing.
              phoneAccount(applicationContext) == null -> Stage.Setup
              else -> Stage.Main
            }
            if (kept) {
              val where = withContext(Dispatchers.IO) { runCatching { a.reopen() }.getOrNull() }
              // A failure to ask (not Apple's answer) leaves the library open: the next sync tries again.
              if (where == Reopened.SIGN_IN || where == Reopened.CODE) { codeWanted = where == Reopened.CODE; stage = Stage.SignIn }
              // Marked "ended" on a refusal Apple has since taken back: background sync comes back
              // without a sign-in, once Apple says the session is alive (not merely offline).
              val tag = withContext(Dispatchers.IO) { runCatching { a.accountTag() }.getOrNull() }
              if (tag != null && SessionEnded.ended(applicationContext, tag) && where == Reopened.LIBRARY) {
                val now = withContext(Dispatchers.IO) { runCatching { a.ensureSession() }.getOrNull() }
                if (SessionEnded.canTakeBack(true, where, now)) {
                  SessionEnded.clear(applicationContext)
                }
              }
            }
            // An account made before something synced (Reminders, 10 Nov) is given it now, and
            // Contacts and Calendar follow access given or taken back in the phone's settings.
            // Only the signed-in Apple Account's own phone account, never another's kept here.
            phoneAccount(applicationContext)?.let { existing ->
              withContext(Dispatchers.IO) {
                val tag = a.accountTag()
                if (tag != null && io.github.yashwanthkamireddi.skykeep.sync.syncsFor(applicationContext, a, existing)) {
                  io.github.yashwanthkamireddi.skykeep.sync.ensureAccount(applicationContext, existing.name, tag)
                }
              }
            }
            // Drive saves an earlier run held and had not sent yet go now.
            if (kept) {
              io.github.yashwanthkamireddi.skykeep.sync.DriveWrites.resume(applicationContext)
              WidgetUpdates.scheduleReminders(applicationContext)
            }
          }
          // "Sign in to Skykeep again" tapped with Skykeep already open (it reaches the open
          // screen through onNewIntent), or while it was starting: read once it has started.
          LaunchedEffect(signInAsk, stage == Stage.Starting) {
            val a = engine ?: return@LaunchedEffect
            if (stage != Stage.Starting && askedToSignIn(a)) stage = Stage.SignIn
          }
          // The first screen is drawn: what "fully drawn" means for Android's startup timing.
          if (stage != Stage.Starting) ReportDrawn()
          when (stage) {
            // Opening: nothing of its own; the system's splash stays over it (onCreate).
            Stage.Starting -> {}
            Stage.Welcome -> Welcome { markWelcomed(applicationContext); stage = Stage.SignIn }
            Stage.SignIn -> SignInScreen(engine!!, codeWanted) {
              // Signed in again: background syncing goes on (Setup gives the account its work
              // back) and "Sign in again" is taken down.
              SessionEnded.clear(applicationContext)
              stage = Stage.Setup
            }
            Stage.Setup -> Setup {
              WidgetUpdates.scheduleReminders(applicationContext)
              stage = Stage.Main
            }
            Stage.Main -> MainScreens(
              engine = engine!!,
              link = link,
              onLinkTaken = { link = null },
              onSignedOut = { codeWanted = false; stage = Stage.SignIn },
            )
          }
        }
      }
    }
  }

  /** Leaving the screen locks every locked note opened, as Notes does when it closes. */
  override fun onStop() {
    super.onStop()
    if (!isChangingConfigurations) Engine.lockNotes()
  }

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    setIntent(intent)
    take(intent, rebuilt = false)
  }

  /**
   * What an intent asks for, read the same way whether it started the activity or reached it
   * running: MainActivity is singleTop, so a notification's, a widget's or a shortcut's intent
   * reaches the open screen through onNewIntent, not a new activity.
   */
  private fun take(intent: Intent?, rebuilt: Boolean) {
    val asked = arrival(
      signIn = intent?.getBooleanExtra(SessionEnded.SIGN_IN, false) == true,
      link = linkFor(intent?.action, WidgetIntents.parseLaunchTarget(intent)),
      rebuilt = rebuilt,
    )
    if (asked.signIn) signInAsk = System.nanoTime()
    asked.link?.let { link = it }
  }

  /**
   * Whether a tap on "Sign in to Skykeep again" is waiting and still true: Apple ended this
   * account's session and nobody has signed in since. An old notification tapped after signing
   * in again opens the library as usual. Each tap is read once.
   */
  private suspend fun askedToSignIn(engine: Account): Boolean {
    if (signInAsk == null) return false
    signInAsk = null
    return withContext(Dispatchers.IO) { engine.accountTag() }?.let { SessionEnded.ended(applicationContext, it) } == true
  }
}

/** What an intent reaching MainActivity asks for (see [arrival]). */
internal data class Arrival(val signIn: Boolean, val link: Link?)

/**
 * What to act on in an intent, whether it started MainActivity or reached it open: `signIn` (the
 * notification's "Sign in to Skykeep again") and `link` (a widget's list or reminder, an alert's
 * reminder, a launcher shortcut; see linkFor). An activity Android rebuilt (a rotation, or back
 * from Recents after the process was let go) still holds the intent it was first opened with: its
 * link is not followed again, so where the person moved to since is kept; sign-in, checked
 * against the session, is.
 */
internal fun arrival(signIn: Boolean, link: Link?, rebuilt: Boolean) =
  Arrival(signIn = signIn, link = link.takeUnless { rebuilt })
