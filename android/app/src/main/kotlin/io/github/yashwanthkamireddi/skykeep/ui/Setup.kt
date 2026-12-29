package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Surface
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.text.style.TextAlign
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalAccent
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.Alignment
import androidx.compose.material3.Icon
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.Row
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.provider.CalendarContract
import android.provider.ContactsContract
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.GroupShape
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.yashwanthkamireddi.skykeep.sync.ACCESS
import io.github.yashwanthkamireddi.skykeep.sync.ensureAccount
import io.github.yashwanthkamireddi.skykeep.sync.permitted
import io.github.yashwanthkamireddi.skykeep.sync.switchOn
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The access the sync needs: the phone's Contacts and Calendar. */
val NEEDED = ACCESS.values.flatMap { it.asList() }.toTypedArray()

fun allowed(context: Context) = NEEDED.all { ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED }

/** Contacts' and Calendar's access as it is now: the services that have it, and a way to ask. */
class Access(val granted: Set<String>, val ask: () -> Unit) {
  val allowed get() = granted.size == ACCESS.size
}

/** Whether the person has been shown Android's prompt for Contacts and Calendar on this phone. */
private const val ACCESS_ASKED = "accessAsked"

/**
 * Contacts' and Calendar's access, read again each time Skykeep comes back to the front, as it
 * may have been given or taken back in the phone's settings meanwhile. Access given turns that
 * service on for the account at once (switchOn). `onAnswer` hears whether anything was given:
 * after Android's prompt, and after a return that changed something.
 *
 * Ask shows Android's prompt. Once the person has refused it twice, or chose not to be asked
 * again, Android answers "denied" without showing anything, so Ask opens Skykeep's page in the
 * phone's settings instead, where access can still be allowed.
 */
@Composable
fun rememberAccess(onAnswer: (given: Boolean) -> Unit = {}): Access {
  val context = LocalContext.current
  val answer by rememberUpdatedState(onAnswer)
  fun now() = ACCESS.keys.filter { permitted(context, it) }.toSet()
  var granted by remember { mutableStateOf(now()) }
  fun reread(asked: Boolean) {
    val before = granted
    val after = now()
    granted = after
    if (after != before) phoneAccount(context)?.let { switchOn(context, it) }
    if (asked || after != before) answer(after.any { it !in before })
  }
  val prompt = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { reread(asked = true) }
  LifecycleResumeEffect(Unit) {
    reread(asked = false)
    onPauseOrDispose {}
  }
  return Access(granted) {
    val prefs = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    val activity = context.activity()
    val missing = NEEDED.filter { ContextCompat.checkSelfPermission(context, it) != PackageManager.PERMISSION_GRANTED }
    val refused = prefs.getBoolean(ACCESS_ASKED, false) && activity != null &&
      missing.none { activity.shouldShowRequestPermissionRationale(it) }
    if (refused) {
      val details = Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, android.net.Uri.fromParts("package", context.packageName, null))
      runCatching { context.startActivity(details) }
    } else {
      prefs.edit().putBoolean(ACCESS_ASKED, true).apply()
      prompt.launch(NEEDED)
    }
  }
}

/** The activity a screen's context belongs to, through Compose's and the theme's wrappers. */
private tailrec fun Context.activity(): android.app.Activity? = when (this) {
  is android.app.Activity -> this
  is android.content.ContextWrapper -> baseContext.activity()
  else -> null
}

/** One fact on the first screens: a mark on a tile in the brand's colour and a line, read as one by TalkBack. */
@Composable
private fun Fact(icon: Int, text: String) {
  Row(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
    Box(Modifier.size(44.dp).background(LocalAccent.current.copy(alpha = 0.13f), MaterialTheme.shapes.small), contentAlignment = Alignment.Center) {
      Icon(painterResource(icon), contentDescription = null, tint = LocalAccent.current, modifier = Modifier.size(22.dp))
    }
    Text(text, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
  }
}

/**
 * First run, before signing in: what Skykeep does on this phone, and why it can be trusted with
 * an Apple Account, each line literally true. The mark centred over a large title, as Apple's
 * own welcome screens open; one action, within the thumb's reach.
 */
@Composable
fun Welcome(onContinue: () -> Unit) {
  Column(
    Modifier.fillMaxSize().systemBarsPadding().padding(horizontal = 28.dp).padding(top = 40.dp, bottom = 20.dp),
    horizontalAlignment = Alignment.CenterHorizontally,
  ) {
    Column(Modifier.weight(1f).verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally) {
      Image(painterResource(R.drawable.skykeep_logo), contentDescription = stringResource(R.string.app_name), modifier = Modifier.size(120.dp))
      Spacer(Modifier.height(20.dp))
      Text(stringResource(R.string.setup_welcome_title), style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center)
      Spacer(Modifier.height(12.dp))
      Text(
        stringResource(R.string.setup_welcome_lede),
        style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
      )
      Spacer(Modifier.height(36.dp))
      Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
        Fact(R.drawable.ic_cloud_off, stringResource(R.string.setup_fact_offline))
        Fact(R.drawable.ic_lock, stringResource(R.string.setup_fact_private))
        Fact(R.drawable.ic_check_circle, stringResource(R.string.setup_fact_free))
      }
    }
    Spacer(Modifier.height(16.dp))
    PrimaryButton(stringResource(R.string.setup_get_started), onContinue)
  }
}

/**
 * After signing in: the phone account made at once, then access to the phone's Contacts and
 * Calendar, asked with its reason and a Not Now that says what it means; then the first sync,
 * each service as it arrives with what it brought (the adapters' real counts, never a made-up
 * percentage); then what happens next.
 */
@Composable
fun Setup(makeAccount: suspend (Context) -> android.accounts.Account? = ::makePhoneAccount, onDone: () -> Unit) {
  val context = LocalContext.current
  // Every sync, backup and Drive save is keyed on the phone account, so it is made before
  // anything is asked: Reminders, Notes, Photos and Drive then work whatever the answer below.
  // Before, it was made only once access was allowed, and Not Now stopped all syncing.
  var account by remember { mutableStateOf<android.accounts.Account?>(null) }
  var made by remember { mutableStateOf(false) }
  LaunchedEffect(Unit) {
    account = makeAccount(context)
    made = true
  }
  var step by remember { mutableStateOf(if (allowed(context)) 1 else 0) }
  var asked by remember { mutableLongStateOf(0L) }
  // To the apps with the first sync asked for: what has no access waits on Account's Allow.
  fun leave() {
    account?.let { syncNow(it) }
    onDone()
  }
  val access = rememberAccess { given -> if (step == 0) { if (given) step = 1 else leave() } }
  Column(Modifier.fillMaxSize().systemBarsPadding().padding(horizontal = 24.dp).padding(top = 48.dp, bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
    when (step) {
      0 -> {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(14.dp, Alignment.CenterHorizontally)) {
          Image(painterResource(R.drawable.app_contacts), contentDescription = null, modifier = Modifier.size(84.dp))
          Image(painterResource(R.drawable.app_calendar), contentDescription = null, modifier = Modifier.size(84.dp))
        }
        Spacer(Modifier.height(4.dp))
        Text(stringResource(R.string.setup_access_title), style = MaterialTheme.typography.headlineMedium, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
        Text(
          stringResource(R.string.setup_access_lede),
          style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth(),
        )
        Spacer(Modifier.weight(1f))
        Text(
          stringResource(R.string.setup_access_not_now),
          style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth(),
        )
        PrimaryButton(stringResource(R.string.action_allow), access.ask, enabled = made)
        TextButton(onClick = ::leave, enabled = made, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.action_not_now), style = MaterialTheme.typography.labelLarge) }
      }
      else -> {
        LaunchedEffect(account) {
          val made = account ?: return@LaunchedEffect
          asked = System.currentTimeMillis()
          syncNow(made)
        }
        val sync = rememberSyncView(account, asked)
        // Only what syncs here: Contacts or Calendar left without access isn't waited for.
        val shown = remember(account, access.granted) { account?.let { syncedHere(it) } ?: AUTHORITIES }
        val done = shown.count { (sync.last[it]?.at ?: 0) >= asked && asked > 0 }
        val arrived = done == shown.size
        Text(stringResource(if (arrived) R.string.setup_all_set else R.string.setup_bringing_in), style = MaterialTheme.typography.headlineMedium)
        if (!arrived) StorageBar(done / shown.size.toFloat(), LocalAccent.current)
        // Each service as it lands, with what it brought.
        val names = mapOf(
          ContactsContract.AUTHORITY to (R.string.app_contacts to R.drawable.app_contacts),
          CalendarContract.AUTHORITY to (R.string.app_calendar to R.drawable.app_calendar),
          io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY to (R.string.app_reminders to R.drawable.app_reminders),
          io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY to (R.string.app_notes to R.drawable.app_notes),
          io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY to (R.string.app_photos to R.drawable.app_photos),
        )
        Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = GroupShape) {
          Column {
            shown.forEachIndexed { i, authority ->
              val (name, icon) = names[authority] ?: return@forEachIndexed
              val last = sync.last[authority]?.takeIf { it.at >= asked && asked > 0 }
              Row(
                Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}.padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
              ) {
                Image(painterResource(icon), contentDescription = null, modifier = Modifier.size(40.dp))
                Column(Modifier.weight(1f)) {
                  Text(stringResource(name), style = MaterialTheme.typography.titleMedium)
                  Text(
                    when {
                      last == null -> stringResource(R.string.setup_waiting)
                      last.ok -> last.said.substringBefore(" · ")
                      else -> stringResource(R.string.main_will_try_again)
                    },
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                  )
                }
                if (last == null) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onSurfaceVariant)
                else Icon(painterResource(if (last.ok) R.drawable.ic_check_circle else R.drawable.ic_warning), contentDescription = null, tint = if (last.ok) LocalAccent.current else MaterialTheme.colorScheme.error, modifier = Modifier.size(22.dp))
              }
              if (i < shown.lastIndex) RowDivider(70.dp)
            }
          }
        }
        Spacer(Modifier.weight(1f))
        Text(
          stringResource(if (arrived) R.string.setup_from_now_on else R.string.setup_use_phone),
          style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth(),
        )
        // "Reminders due soon alert you here" holds once Android lets it: asked as setup ends, when
        // there is one still to ring. Reminders asks otherwise, but not of someone who opens Notes.
        val notify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { onDone() }
        val scope = rememberCoroutineScope()
        PrimaryButton(stringResource(if (arrived) R.string.setup_open_skykeep else R.string.setup_continue_background), {
          scope.launch {
            if (arrived && notifyNeeded(context) && reminderToRing(context)) {
              askedForAlerts(context)
              notify.launch(android.Manifest.permission.POST_NOTIFICATIONS)
            } else onDone()
          }
        })
      }
    }
  }
}

/** The signed-in Apple Account's phone account, made if it isn't here yet (null with no session). */
private suspend fun makePhoneAccount(context: Context): android.accounts.Account? = withContext(Dispatchers.IO) {
  val engine = io.github.yashwanthkamireddi.skykeep.Engine.account(context)
  // Named for the Apple ID, owned by the account's tag: a second Apple Account signed in later
  // gets its own phone account, and this one stops syncing (never mixed).
  val tag = engine.accountTag() ?: return@withContext null
  ensureAccount(context, engine.appleId() ?: "iCloud", tag)
}
