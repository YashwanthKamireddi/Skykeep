package io.github.yashwanthkamireddi.skykeep.ui.shell

import android.content.Context
import android.text.format.DateUtils
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.ui.Access
import io.github.yashwanthkamireddi.skykeep.ui.Avatar
import io.github.yashwanthkamireddi.skykeep.ui.Profile
import io.github.yashwanthkamireddi.skykeep.ui.SyncView
import io.github.yashwanthkamireddi.skykeep.ui.kit.AttentionBanner
import io.github.yashwanthkamireddi.skykeep.ui.kit.SecondaryButton
import io.github.yashwanthkamireddi.skykeep.ui.kit.StatusAction
import io.github.yashwanthkamireddi.skykeep.ui.kit.Tone
import io.github.yashwanthkamireddi.skykeep.ui.kit.colour
import io.github.yashwanthkamireddi.skykeep.ui.setSyncSwitch
import io.github.yashwanthkamireddi.skykeep.ui.syncOne
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.DataAccessNow
import uniffi.quince_mobile.DataState
import uniffi.quince_mobile.NotSent

/**
 * What every screen may say about syncing and the account, gathered once by the shell: the sync
 * state, the network, Advanced Data Protection's standing, the changes iCloud refused, access to
 * Contacts and Calendar, and the battery saver holding syncs back. Read by each tab's root (its
 * status line, its one banner, the avatar's dot) and by the Account pages.
 */
@Stable
internal class Shell(
  val engine: AccountInterface,
  val account: android.accounts.Account?,
  val sync: SyncView,
  /** When a sync of everything was last asked for here (Account's Sync Now or pull). */
  val asked: Long,
  val online: Boolean,
  val adp: DataAccessNow?,
  val notSent: List<NotSent>,
  val access: Access,
  /** Nothing synced cleanly for two days, though Skykeep has before (Outcome.pausedByPhone). */
  val battery: Boolean,
  val profile: Profile,
  /** Skykeep's own blue for the avatar's letter, the same on every tab whatever the app's accent. */
  val avatarColours: Pair<androidx.compose.ui.graphics.Color, androidx.compose.ui.graphics.Color>,
  /** Whether Photos' Hidden has been unlocked in this sitting (it locks again on leaving). */
  val hiddenOpen: MutableState<Boolean>,
  val syncAll: () -> Unit,
  /** Apple ended the session: sign-in. */
  val signIn: () -> Unit,
  /** Signed out from Account: back to sign-in. */
  val signedOut: () -> Unit,
  /** A page pushed onto the tab shown. */
  val push: (Key) -> Unit,
  /** Another tab shown, as it was left. */
  val show: (Tab) -> Unit,
) {
  /** Apple asks for sign-in again for some service. */
  val signInNeeded get() = sync.last.values.any { it?.asksSignIn() == true }

  /**
   * Whether something needs the person, and how much: red where data is at risk or a change
   * didn't happen (sign in again, changes iCloud refused, items only on this phone), amber where
   * it waits on them (an approval, a mass removal held, the battery saver). Nothing for trouble
   * that passes by itself (Will try again, offline).
   */
  val attention: Tone?
    get() = when {
      signInNeeded || notSent.isNotEmpty() || sync.last.values.any { (it?.onlyHere ?: 0) > 0 } -> Tone.Risk
      (adp != null && adp.state != DataState.OPEN) || sync.held > 0 || battery -> Tone.Caution
      else -> null
    }
}

/** The shell around the screen, for the tab roots and the Account pages; none in a preview. */
internal val LocalShell = compositionLocalOf<Shell?> { null }

/** Now, moving on each minute while shown, so "2 minutes ago" stays true. */
@Composable
internal fun rememberMinute(): Long {
  val now by produceState(System.currentTimeMillis()) {
    while (true) { kotlinx.coroutines.delay(60_000); value = System.currentTimeMillis() }
  }
  return now
}

/**
 * "just now" under a minute (Android's own words would be "0 minutes ago"), then "5 minutes ago"
 * in the app's language. Lowercased in English only, where it sits mid-sentence: German nouns
 * ("vor 5 Minuten") and a month's name keep their capital.
 */
internal fun ago(context: Context, ms: Long, now: Long = System.currentTimeMillis()): String =
  if (now - ms < DateUtils.MINUTE_IN_MILLIS) context.getString(R.string.main_just_now)
  else DateUtils.getRelativeTimeSpanString(ms, now, DateUtils.MINUTE_IN_MILLIS).toString().let {
    // A date ("Nov 29, 2026", past a week) keeps its capital.
    if (context.resources.configuration.locales[0].language == "en" && now - ms < DateUtils.WEEK_IN_MILLIS) it.lowercase() else it
  }

/**
 * One service's sync state in the design's few calm words (Up to date, Syncing, Will try again,
 * Sign in again), with how much it asks of the person: amber for what passes or waits on them,
 * red only where changes can't reach iCloud until they act.
 */
@Composable
internal fun serviceStatus(shell: Shell, authority: String, now: Long): Pair<String, Tone> {
  val context = LocalContext.current
  val last = shell.sync.last[authority]
  return when {
    // Switched off: nothing passes or waits, so calm.
    authority in shell.sync.off -> stringResource(R.string.main_sync_off) to Tone.Calm
    authority in shell.sync.active -> stringResource(R.string.main_syncing) to Tone.Calm
    last == null && shell.sync.busy -> stringResource(R.string.main_setting_up) to Tone.Calm
    // Its switch off, what is here is as old as the last sync asked for: never "Up to date".
    authority in shell.sync.onlyAsked && last?.ok != false -> stringResource(R.string.main_sync_off) to Tone.Calm
    last == null -> stringResource(R.string.main_not_synced_yet) to Tone.Calm
    // Advanced Data Protection: waiting on the person, not failing.
    last.paused -> stringResource(R.string.main_waiting_for_your_approval) to Tone.Caution
    last.ok -> stringResource(R.string.main_up_to_date, ago(context, last.at, now)) to Tone.Calm
    last.asksSignIn() -> stringResource(R.string.main_sign_in_again) to Tone.Risk
    else -> stringResource(R.string.main_will_try_again) to Tone.Caution
  }
}

/**
 * The quiet line under a tab root's title, as Mail says "Updated Just Now" under its list: how
 * that app's sync stands, or Offline. `authority` null for Drive, which has no sync of its own
 * (folders are read as they are opened): offline only. An app switched off says so, offline or
 * not ([turnOn] gives its action). Null outside the shell.
 */
@Composable
internal fun ambient(authority: String?): Pair<String, Tone>? {
  val shell = LocalShell.current ?: return null
  if (authority != null && authority in shell.sync.off) return serviceStatus(shell, authority, 0L)
  if (!shell.online) return stringResource(R.string.status_offline) to Tone.Caution
  authority ?: return null
  return serviceStatus(shell, authority, rememberMinute())
}

/** Turn On, after "Sync off" in the status line of an iCloud app switched off: it syncs again, at once. */
@Composable
internal fun turnOn(authority: String): StatusAction? {
  val shell = LocalShell.current ?: return null
  val account = shell.account ?: return null
  if (authority !in shell.sync.off) return null
  return StatusAction(stringResource(R.string.main_turn_on)) { setSyncSwitch(account, authority, true) }
}

/** The app's names for the services Advanced Data Protection holds, by the engine's. */
private val PROTECTED = mapOf("notes" to R.string.app_notes, "reminders" to R.string.app_reminders, "photos" to R.string.app_photos, "drive" to R.string.app_drive)

/**
 * "Notes", "Notes and Photos", "Notes, Reminders and Photos": joined the way the language joins a
 * list (ICU's, as the desktop's Intl.ListFormat), never an English "and" in another language.
 */
@Composable
private fun spoken(names: List<String>): String {
  if (names.size <= 1) return names.firstOrNull() ?: stringResource(R.string.main_your_data)
  return android.icu.text.ListFormatter.getInstance(LocalConfiguration.current.locales[0]).format(names)
}

/** Whether Advanced Data Protection's standing holds `service` back (every service when it names none). */
internal fun DataAccessNow?.holds(service: String?): Boolean =
  this != null && state != DataState.OPEN && (service == null || services.isEmpty() || service in services)

/**
 * Advanced Data Protection, as the desktop asks for it (data_access.rs): with it on, Apple lets
 * this phone read Notes, Reminders, Photos and Drive only once the person approves on one of
 * their own devices, for about an hour at a time. Background syncs never ask (each request
 * shows a notice on their devices), and while it waits those services aren't asked of Apple at
 * all; it is asked for only when the person presses the button. One approval covers every
 * service; once it lands, they sync.
 */
@Composable
internal fun DataProtection(engine: AccountInterface, standing: DataAccessNow?, modifier: Modifier = Modifier, onApproved: () -> Unit) {
  val scope = rememberCoroutineScope()
  var now by remember { mutableStateOf(standing) }
  var asking by remember { mutableStateOf(false) }
  // The shell's reading, from what the phone holds alone; the asking below moves it on here.
  LaunchedEffect(standing) { if (!asking) now = standing }
  val n = now ?: return
  if (n.state == DataState.OPEN && !asking) return
  val what = spoken(n.services.mapNotNull { PROTECTED[it] }.map { stringResource(it) })
  val said = when {
    asking || n.state == DataState.WAITING -> stringResource(R.string.main_adp_waiting, what)
    n.state == DataState.WEB_ACCESS_OFF -> stringResource(R.string.main_adp_web_off)
    // Apple holding the account at icloud.com: every service fails until it is done there (#374).
    n.state == DataState.TERMS -> stringResource(R.string.main_icloud_terms)
    n.state == DataState.REPAIR -> stringResource(R.string.main_icloud_repair)
    n.state == DataState.NOT_SENT -> stringResource(R.string.main_adp_not_sent)
    else -> stringResource(R.string.main_adp_held, what)
  }
  // Apple's own reason, when it gave one, follows as its own sentence.
  val text = n.problem?.let { stringResource(R.string.main_sentences, said, it) } ?: said
  // Waiting on the person's approval is passing trouble; Apple holding the account is too.
  AttentionBanner(text, modifier, tone = Tone.Caution) {
    if (n.state !in setOf(DataState.WEB_ACCESS_OFF, DataState.TERMS, DataState.REPAIR)) {
      SecondaryButton(enabled = !asking, text = stringResource(if (asking) R.string.main_waiting_for_approval else R.string.main_approve_on_iphone), onClick = {
        scope.launch {
          asking = true
          var step = withContext(Dispatchers.IO) { engine.dataAccessAsk() }
          now = step
          // Approved on a device: followed until the keys are here (five minutes at most).
          if (step.state == DataState.WAITING) {
            step = withContext(Dispatchers.IO) { engine.dataAccessFollow() }
            now = step
          }
          asking = false
          if (step.state == DataState.OPEN) onApproved()
        }
      })
    }
  }
}

/**
 * The one banner a tab's root may show, the most pressing of: Sign in again, Advanced Data
 * Protection holding this app, a mass removal held for the person to confirm, changes iCloud
 * refused. Never a stack: the rest wait in Account, and the avatar's dot says they are there.
 * `authority` is the app's sync (null for Drive), `service` the engine's name for it.
 */
@Composable
internal fun AppAttention(authority: String?, service: String, modifier: Modifier = Modifier) {
  val shell = LocalShell.current ?: return
  val context = LocalContext.current
  val last = authority?.let { shell.sync.last[it] }
  val held = authority?.let { Outcome.held(context, it) } ?: 0
  val refused = shell.notSent.count { it.service == service }
  when {
    last?.asksSignIn() == true -> AttentionBanner(stringResource(R.string.sync_signed_out_title), modifier, tone = Tone.Risk) {
      SecondaryButton(stringResource(R.string.signin_sign_in), shell.signIn)
    }
    shell.adp.holds(service) -> DataProtection(shell.engine, shell.adp, modifier, onApproved = shell.syncAll)
    held > 0 && !shell.sync.busy -> AttentionBanner(pluralStringResource(R.plurals.main_held, held, held), modifier, tone = Tone.Caution) {
      SecondaryButton(stringResource(R.string.main_apply_them), {
        Outcome.confirmMassRemoval(context, authority!!)
        shell.account?.let { syncOne(it, authority) }
      })
    }
    refused > 0 -> AttentionBanner(pluralStringResource(R.plurals.main_not_sent, refused, refused), modifier, tone = Tone.Risk) {
      SecondaryButton(stringResource(R.string.main_review), { shell.push(Key.NotSent) })
    }
  }
}

/**
 * The account at the top-right of every tab's root, as Gmail, Photos and Keep put it: the person's
 * picture, opening Account. A small dot on it when something needs them, amber or red by how
 * much (Shell.attention), said to TalkBack too.
 */
@Composable
internal fun AccountButton() {
  val shell = LocalShell.current ?: return
  val tone = shell.attention
  val label = stringResource(R.string.account_title)
  val needs = stringResource(R.string.account_needs_you)
  IconButton(
    onClick = { shell.push(Key.Account) },
    modifier = Modifier.semantics { contentDescription = if (tone != null) "$label, $needs" else label },
  ) {
    Box {
      Avatar(shell.profile, 30, shell.avatarColours.first, shell.avatarColours.second)
      if (tone != null) {
        val ring = androidx.compose.material3.MaterialTheme.colorScheme.background
        Box(
          Modifier.align(Alignment.TopEnd).offset(x = 2.dp, y = (-2).dp).size(11.dp)
            .background(tone.colour(), CircleShape).border(2.dp, ring, CircleShape),
        )
      }
    }
  }
}
