package io.github.yashwanthkamireddi.skykeep

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.ui.unit.dp
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import io.github.yashwanthkamireddi.skykeep.sync.SessionEnded
import io.github.yashwanthkamireddi.skykeep.ui.AppLaunch
import io.github.yashwanthkamireddi.skykeep.ui.LAUNCHER_APP
import io.github.yashwanthkamireddi.skykeep.ui.MainScreens
import io.github.yashwanthkamireddi.skykeep.ui.Setup
import io.github.yashwanthkamireddi.skykeep.ui.Welcome
import io.github.yashwanthkamireddi.skykeep.ui.allowed
import io.github.yashwanthkamireddi.skykeep.ui.phoneAccount
import io.github.yashwanthkamireddi.skykeep.ui.theme.SkykeepTheme
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetIntents
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetLaunchTarget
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
  private var widgetLaunch by mutableStateOf<WidgetLaunchTarget?>(null)
  private var appLaunch by mutableStateOf<AppLaunch?>(null)

  /** "Sign in to Skykeep again" was tapped, and when: each tap is its own, read once. */
  private var signInAsk by mutableStateOf<Long?>(null)

  /**
   * The app whose own launcher entry opened Skykeep (an activity-alias in AndroidManifest.xml,
   * named in its meta-data), or null for Skykeep's own entry and anything else. The intent keeps
   * the alias it was sent to; the activity's own componentName is always MainActivity.
   */
  private fun launchedApp(intent: Intent?): String? {
    val component = intent?.component ?: return null
    if (intent.action != Intent.ACTION_MAIN) return null
    return runCatching {
      val info = if (Build.VERSION.SDK_INT >= 33) {
        packageManager.getActivityInfo(component, PackageManager.ComponentInfoFlags.of(PackageManager.GET_META_DATA.toLong()))
      } else {
        @Suppress("DEPRECATION") packageManager.getActivityInfo(component, PackageManager.GET_META_DATA)
      }
      info.metaData?.getString(LAUNCHER_APP)
    }.getOrNull()
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    take(intent, rebuilt = savedInstanceState != null)
    // Skykeep's own updates: at most one look at GitHub a day, on opening (update/Updates.kt).
    if (savedInstanceState == null) io.github.yashwanthkamireddi.skykeep.update.Updates.onAppOpened(this)
    enableEdgeToEdge()
    setContent {
      SkykeepTheme {
        Surface(modifier = Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
          var stage by remember { mutableStateOf(Stage.Starting) }
          var engine by remember { mutableStateOf<Account?>(null) }
          LaunchedEffect(Unit) {
            withContext(Dispatchers.IO) { WidgetUpdates.publishPreviewsIfNeeded(applicationContext) }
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
              // Signed in, but the phone not set up yet (no account here, or no access).
              phoneAccount(applicationContext) == null || !allowed(applicationContext) -> Stage.Setup
              else -> Stage.Main
            }
            if (kept) {
              val where = withContext(Dispatchers.IO) { runCatching { a.reopen() }.getOrNull() }
              // A failure to ask (not Apple's answer) leaves the library open: the next sync tries again.
              if (where == Reopened.SIGN_IN || where == Reopened.CODE) stage = Stage.SignIn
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
            // An account made before something synced (Reminders, 10 Nov) is given it now.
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
              WidgetUpdates.scheduleAll(applicationContext)
            }
          }
          // "Sign in to Skykeep again" tapped with Skykeep already open (it reaches the open
          // screen through onNewIntent), or while it was starting: read once it has started.
          LaunchedEffect(signInAsk, stage == Stage.Starting) {
            val a = engine ?: return@LaunchedEffect
            if (stage != Stage.Starting && askedToSignIn(a)) stage = Stage.SignIn
          }
          when (stage) {
            // Opening: the mark, still, where the system's splash left it; usually a few frames.
            Stage.Starting -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
              androidx.compose.foundation.Image(androidx.compose.ui.res.painterResource(R.drawable.skykeep_logo), contentDescription = null, modifier = androidx.compose.ui.Modifier.size(96.dp))
            }
            Stage.Welcome -> Welcome { markWelcomed(applicationContext); stage = Stage.SignIn }
            Stage.SignIn -> SignInScreen(engine!!) {
              // Signed in again: background syncing goes on (Setup gives the account its work
              // back) and "Sign in again" is taken down.
              SessionEnded.clear(applicationContext)
              stage = Stage.Setup
            }
            Stage.Setup -> Setup {
              WidgetUpdates.scheduleAll(applicationContext)
              stage = Stage.Main
            }
            Stage.Main -> MainScreens(
              engine = engine!!,
              widgetLaunch = widgetLaunch,
              onWidgetLaunchConsumed = { widgetLaunch = null },
              appLaunch = appLaunch,
              onAppLaunchConsumed = { appLaunch = null },
              onSignedOut = { stage = Stage.SignIn },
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
   * running: MainActivity is singleTop (for the launcher entries), so a notification's or a
   * widget's intent reaches the open screen through onNewIntent, not a new activity.
   */
  private fun take(intent: Intent?, rebuilt: Boolean) {
    val asked = arrival(
      signIn = intent?.getBooleanExtra(SessionEnded.SIGN_IN, false) == true,
      app = launchedApp(intent),
      widget = WidgetIntents.parseLaunchTarget(intent),
      rebuilt = rebuilt,
    )
    if (asked.signIn) signInAsk = System.nanoTime()
    // Skykeep's own entry, or nothing asked: the person stays where they were.
    asked.app?.let { appLaunch = AppLaunch(it) }
    // A launcher shortcut (long-press the icon), read once as an app's entry is.
    if (!rebuilt) io.github.yashwanthkamireddi.skykeep.ui.shortcutLaunch(intent?.action)?.let { appLaunch = it }
    asked.widget?.let { widgetLaunch = it }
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
internal data class Arrival(val signIn: Boolean, val app: String?, val widget: WidgetLaunchTarget?)

/**
 * What to act on in an intent, whether it started MainActivity or reached it open: `signIn` (the
 * notification's "Sign in to Skykeep again"), `app` (an app's own launcher entry), `widget` (a
 * Reminders widget's list or reminder). An activity Android rebuilt (a rotation, or back from
 * Recents after the process was let go) still holds the intent it was first opened with: an app's
 * entry or a widget's target is not read again, so the tab the person moved to since is kept;
 * sign-in, checked against the session, is.
 */
internal fun arrival(signIn: Boolean, app: String?, widget: WidgetLaunchTarget?, rebuilt: Boolean) =
  Arrival(signIn = signIn, app = app.takeUnless { rebuilt }, widget = widget.takeUnless { rebuilt })
