package io.github.yashwanthkamireddi.skykeep.ui.account

import android.content.Intent
import android.net.Uri
import android.provider.CalendarContract
import android.provider.ContactsContract
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.SignOut
import io.github.yashwanthkamireddi.skykeep.sync.syncEvery
import io.github.yashwanthkamireddi.skykeep.ui.AUTHORITIES
import io.github.yashwanthkamireddi.skykeep.ui.AccountRow
import io.github.yashwanthkamireddi.skykeep.ui.ProblemReport
import io.github.yashwanthkamireddi.skykeep.ui.UpdateNotice
import io.github.yashwanthkamireddi.skykeep.ui.setSyncSwitch
import io.github.yashwanthkamireddi.skykeep.ui.kit.SwitchRow
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.shell.DataProtection
import io.github.yashwanthkamireddi.skykeep.ui.shell.Key
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.Tab
import io.github.yashwanthkamireddi.skykeep.ui.shell.Shell
import io.github.yashwanthkamireddi.skykeep.ui.shell.rememberMinute
import io.github.yashwanthkamireddi.skykeep.ui.shell.serviceStatus
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.mark
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** One service as Account lists it: its sync authority, name and mark. */
internal data class Service(val authority: String, val name: Int, val icon: Int)

/** iCloud's apps that Skykeep shows itself, in the bar's order. */
private val ICLOUD = listOf(
  Service(NOTES_AUTHORITY, R.string.app_notes, R.drawable.app_notes),
  Service(REMINDERS_AUTHORITY, R.string.app_reminders, R.drawable.app_reminders),
  Service(PHOTOS_AUTHORITY, R.string.app_photos, R.drawable.app_photos),
)

/** The services kept in Android's own Contacts and Calendar, which the phone's apps show too. */
private val PHONE = listOf(
  Service(ContactsContract.AUTHORITY, R.string.app_contacts, R.drawable.app_contacts),
  Service(CalendarContract.AUTHORITY, R.string.app_calendar, R.drawable.app_calendar),
)

/** A page under Account: its bar with back, its name large, then what it holds. */
@Composable
internal fun SubPage(title: String, nav: Nav, content: LazyListScope.() -> Unit) {
  TitledList(title = title, onBack = nav::back, content = content)
}

/**
 * Account, which replaces Home and Settings, as iOS's Settings opens with the Apple Account: the
 * person and Contacts, anything that needs them (in the order it matters), each iCloud app's sync
 * in one line, Contacts and Calendar (kept in the phone's own too) with their switches, iCloud's
 * storage, Settings, and Sign Out alone at the foot. Pulls down to sync everything, as the bar's
 * Sync does.
 */
@Composable
fun AccountPage(nav: Nav) {
  val shell = LocalShell.current ?: return
  val context = LocalContext.current
  val now = rememberMinute()
  val refreshing = shell.asked > 0 && shell.sync.busy
  PullToRefresh(refreshing, onRefresh = shell.syncAll) {
    TitledList(
      title = stringResource(R.string.account_title),
      onBack = nav::back,
      actions = {
        BarButton(R.drawable.ic_sync, stringResource(R.string.action_sync_now), shell.syncAll, enabled = shell.account != null && !shell.sync.busy && shell.online)
      },
    ) {
      item(key = "me") {
        // Read again after each sync: the session (name, address) is open by then, and Contacts
        // brings the person's own card and its picture.
        InsetGroup {
          row {
            Box(Modifier.fillMaxWidth().padding(Space.x4)) {
              AccountRow(shell.engine, shell.account, key = shell.sync.last.values.maxOfOrNull { it?.at ?: 0L }, size = 56)
            }
          }
          // Contacts, which has no place on a phone's bar, opens here, as iPhone's sits apart.
          row {
            ListRow(
              stringResource(R.string.app_contacts), chevron = true,
              leading = { Image(painterResource(R.drawable.app_contacts), contentDescription = null, modifier = Modifier.size(Marks.tile)) },
              onClick = { shell.show(Tab.Contacts) },
            )
          }
        }
      }
      item(key = "attention") { Attention(shell, nav) }
      item(key = "icloud") {
        GroupLabel("iCloud")
        InsetGroup {
          // Each with its switch, as iPhone's Settings › iCloud: off, that app doesn't sync at all.
          for (s in ICLOUD) row {
            val (status, tone) = serviceStatus(shell, s.authority, now)
            ListRow(
              stringResource(s.name), detail = status, detailTone = tone,
              leading = { Image(painterResource(s.icon), contentDescription = null, modifier = Modifier.size(Marks.tile)) },
              onClick = { nav.push(if (s.authority == PHOTOS_AUTHORITY) Key.PhotosSettings else Key.Service(s.authority)) },
            ) { SyncSwitch(shell.account, s.authority, on = s.authority !in shell.sync.off) }
          }
        }
      }
      item(key = "phone") {
        GroupLabel(stringResource(R.string.account_phone_apps))
        InsetGroup {
          for (s in PHONE) row { PhoneServiceRow(shell, s, now) { nav.push(Key.Service(s.authority)) } }
        }
      }
      // iCloud's storage, said once, here (Drive has no sync of its own, so no row above).
      item(key = "storage") { Spacer(Modifier.height(Space.group)); Storage(shell) }
      item(key = "settings") {
        GroupLabel(stringResource(R.string.settings))
        InsetGroup {
          row {
            val every = remember { syncEvery(context) }
            ListRow(stringResource(R.string.main_section_sync), value = stringResource(everyLabel(every)), chevron = true, onClick = { nav.push(Key.Fetch) })
          }
          if (shell.notSent.isNotEmpty()) row {
            ListRow(stringResource(R.string.notsent_title), value = "${shell.notSent.size}", chevron = true, onClick = { nav.push(Key.NotSent) })
          }
          row { ListRow(stringResource(R.string.main_section_privacy), chevron = true, onClick = { nav.push(Key.Privacy) }) }
          row {
            val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() }
            ListRow(stringResource(R.string.main_section_about), value = version, chevron = true, onClick = { nav.push(Key.About) })
          }
          row { ListRow(stringResource(R.string.report_title), chevron = true, onClick = { nav.push(Key.Report) }) }
        }
      }
      item(key = "sign-out") { SignOutButton(shell) }
    }
  }
}

/** How often the phone fetches by itself, in the words of its choice. */
internal fun everyLabel(seconds: Long): Int = FETCH.firstOrNull { it.first == seconds }?.second ?: R.string.main_every_hour

/** The intervals Sync offers, as Settings offered them. */
internal val FETCH = listOf(
  3_600L to R.string.main_every_hour, 3 * 3_600L to R.string.main_every_3_hours, 6 * 3_600L to R.string.main_every_6_hours,
  12 * 3_600L to R.string.main_every_12_hours, 86_400L to R.string.main_once_a_day,
)

/**
 * Everything that needs the person, in the order it matters (sign in again, an approval, a mass
 * removal held, changes iCloud refused, access, an update, the battery saver), plus Offline and a
 * recording under way. In the apps only the first shows; here, where they are dealt with, all do.
 */
@Composable
private fun Attention(shell: Shell, nav: Nav) {
  val context = LocalContext.current
  // Report a Problem's recording outlives its page, as on the desktop: said here, with Stop.
  var recording by remember { mutableStateOf(ProblemReport.recordingSince(context)) }
  LaunchedEffect(recording) {
    while (recording != null) { kotlinx.coroutines.delay(15_000); recording = ProblemReport.recordingSince(context) }
  }
  val banner = Modifier
  Column(Modifier.padding(horizontal = Space.page).padding(top = Space.x3), verticalArrangement = Arrangement.spacedBy(Space.x3)) {
    // Offline passes by itself: amber, with its own mark, never red.
    if (!shell.online) StatusLine(stringResource(R.string.main_offline), Modifier.padding(horizontal = Space.x1), tone = Tone.Caution, icon = R.drawable.ic_cloud_off, maxLines = 3)
    if (shell.signInNeeded) {
      AttentionBanner(stringResource(R.string.sync_signed_out_title), banner, tone = Tone.Risk) {
        SecondaryButton(stringResource(R.string.signin_sign_in), shell.signIn)
      }
    }
    DataProtection(shell.engine, shell.adp, banner, onApproved = shell.syncAll)
    if (shell.sync.held > 0 && !shell.sync.busy) {
      AttentionBanner(pluralStringResource(R.plurals.main_held, shell.sync.held, shell.sync.held), banner, tone = Tone.Caution) {
        SecondaryButton(stringResource(R.string.main_apply_them), {
          AUTHORITIES.forEach { Outcome.confirmMassRemoval(context, it) }
          shell.syncAll()
        })
      }
    }
    if (shell.notSent.isNotEmpty()) {
      AttentionBanner(pluralStringResource(R.plurals.main_not_sent, shell.notSent.size, shell.notSent.size), banner, tone = Tone.Risk) {
        SecondaryButton(stringResource(R.string.main_review), { nav.push(Key.NotSent) })
      }
    }
    if (!shell.access.allowed) {
      AttentionBanner(stringResource(R.string.main_allow_access), banner) {
        SecondaryButton(stringResource(R.string.action_allow), shell.access.ask)
      }
    }
    UpdateNotice()
    // Phone makers' battery savers pause apps that aren't opened often, and a sync with them.
    // Said only when it has happened: nothing synced cleanly for two days, though Skykeep has
    // synced before, and not because Apple ended the session (Outcome.pausedByPhone).
    if (shell.battery) {
      val brand = android.os.Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
      AttentionBanner(stringResource(R.string.main_battery_notice, brand), banner, tone = Tone.Caution) {
        SecondaryButton(stringResource(R.string.main_battery_settings), {
          runCatching {
            context.startActivity(Intent(android.provider.Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
          }
        })
        TextButton(onClick = {
          context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://dontkillmyapp.com/${android.os.Build.MANUFACTURER.lowercase()}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }) { Text(stringResource(R.string.main_how_on, brand), style = MaterialTheme.typography.labelLarge) }
      }
    }
    recording?.let { since ->
      val left = ((ProblemReport.RECORD_FOR_MS - (System.currentTimeMillis() - since)) / 60_000 + 1).toInt().coerceAtLeast(1)
      AttentionBanner("${stringResource(R.string.report_recording)} · ${pluralStringResource(R.plurals.report_minutes_left, left, left)}", banner) {
        SecondaryButton(stringResource(R.string.report_stop), { ProblemReport.stopRecording(context); recording = null })
      }
    }
  }
}

/**
 * Contacts or Calendar under "In This Phone's Apps": its sync state, and its switch where the
 * phone has given access, or Allow where it hasn't. The row opens its page (Open Contacts, the
 * count, why a sync failed).
 */
@Composable
private fun PhoneServiceRow(shell: Shell, s: Service, now: Long, onOpen: () -> Unit) {
  val allowed = s.authority in shell.access.granted
  val last = shell.sync.last[s.authority]
  val (status, tone) = when {
    !allowed -> null to Tone.Calm
    last != null && last.onlyHere > 0 -> pluralStringResource(
      if (s.authority == ContactsContract.AUTHORITY) R.plurals.main_only_here_contacts else R.plurals.main_only_here_events,
      last.onlyHere, last.onlyHere,
    ) to Tone.Risk
    else -> serviceStatus(shell, s.authority, now)
  }
  ListRow(
    stringResource(s.name), detail = status, detailTone = tone, onClick = onOpen,
    leading = { Image(painterResource(s.icon), contentDescription = null, modifier = Modifier.size(Marks.tile)) },
  ) {
    if (allowed) SyncSwitch(shell.account, s.authority) else SecondaryButton(stringResource(R.string.action_allow), shell.access.ask)
  }
}

/** iCloud's storage meter: how much is used of how much, once Apple has said (asked again on coming back online). */
@Composable
private fun Storage(shell: Shell) {
  val context = LocalContext.current
  val space by produceState<List<ULong>?>(null, shell.online) {
    if (shell.online) value = runCatching { withContext(Dispatchers.IO) { shell.engine.driveSpace() } }.getOrNull()
  }
  val (used, total) = space ?: return
  InsetGroup {
    row {
      Column(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}.padding(Space.x4),
        verticalArrangement = Arrangement.spacedBy(Space.x3),
      ) {
        Text(
          stringResource(
            R.string.main_drive_used,
            android.text.format.Formatter.formatShortFileSize(context, used.toLong()),
            android.text.format.Formatter.formatShortFileSize(context, total.toLong()),
          ),
          style = MaterialTheme.typography.bodyLarge.tabular,
        )
        val fraction = if (total > 0u) (used.toDouble() / total.toDouble()).toFloat().coerceIn(0f, 1f) else 0f
        StorageBar(fraction, mark(Palette.App.Drive))
      }
    }
  }
}

/**
 * Whether Android syncs this authority on its own (and on a change made on the phone): the same
 * setting as Android's account settings. For an iCloud app, whether it syncs at all ([on], read
 * by the shell, so a change made in Android's settings shows here too). Turned on, it syncs now.
 */
@Composable
internal fun SyncSwitch(account: android.accounts.Account?, authority: String, on: Boolean? = null) {
  var shown by remember(account, authority, on) { mutableStateOf(on ?: account?.let { android.content.ContentResolver.getSyncAutomatically(it, authority) } ?: false) }
  Switch(shown, onCheckedChange = { v ->
    shown = v
    account?.let { setSyncSwitch(it, authority, v) }
  }, enabled = account != null)
}

/** [SyncSwitch] with its name, the whole row toggling. */
@Composable
internal fun SyncSwitchRow(title: String, account: android.accounts.Account?, authority: String, detail: String? = null) {
  var shown by remember(account, authority) { mutableStateOf(account?.let { android.content.ContentResolver.getSyncAutomatically(it, authority) } ?: false) }
  SwitchRow(title, shown, detail = detail, enabled = account != null) { v ->
    shown = v
    account?.let { setSyncSwitch(it, authority, v) }
  }
}

/**
 * Sign Out, red and alone at the foot as iOS has it. Asks first, saying how many changes haven't
 * reached iCloud yet: Keep a Copy (contacts and calendars stay on the phone as its own) or Remove
 * from Phone (the library and Skykeep's copies go too).
 */
@Composable
private fun SignOutButton(shell: Shell) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val engine = shell.engine
  val account = shell.account
  var leaving by remember { mutableStateOf(false) }
  var unsent by remember { mutableIntStateOf(0) }
  var working by remember { mutableStateOf(false) }
  var trouble by remember { mutableStateOf<String?>(null) }
  Spacer(Modifier.height(Space.group))
  InsetGroup {
    row {
      Box(
        Modifier.fillMaxWidth().clickable(enabled = !working) {
          scope.launch {
            // Everything not yet at Apple: the phone's contacts and calendars, and the notes,
            // reminders and photo changes waiting in the engine's library.
            unsent = withContext(Dispatchers.IO) {
              (account?.let { SignOut.unsent(context.contentResolver, it) } ?: 0) +
                (runCatching { engine.unsentChanges().toInt() }.getOrDefault(0))
            }
            leaving = true
          }
        }.heightIn(min = Space.row),
        contentAlignment = Alignment.Center,
      ) {
        Text(
          stringResource(R.string.main_sign_out), style = MaterialTheme.typography.bodyLarge,
          color = if (working) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error,
        )
      }
    }
  }
  trouble?.let { GroupFooter(it, tone = Tone.Risk) }
  if (leaving) {
    AlertDialog(
      onDismissRequest = { leaving = false },
      title = { Text(stringResource(R.string.main_sign_out_title)) },
      text = {
        val body = stringResource(R.string.main_sign_out_body)
        Text(if (unsent > 0) pluralStringResource(R.plurals.main_unsent_changes, unsent, unsent) + "\n\n" + body else body)
      },
      // Three choices, stacked as Material lays out more than two: the safe one first, the one
      // that removes in the error colour, Cancel last.
      confirmButton = {
        Column(horizontalAlignment = Alignment.End) {
          for ((label, keep) in listOf(R.string.main_keep_copy to true, R.string.main_remove_from_phone to false)) {
            TextButton(
              onClick = {
                leaving = false
                working = true
                scope.launch {
                  val done = withContext(Dispatchers.IO) {
                    runCatching {
                      account?.let { a ->
                        if (keep) SignOut.keepCopy(context.contentResolver, a, context.resources)
                        SignOut.removeAccount(context, a)
                      }
                      // Remove from Phone: the account's library and Skykeep's own copies go too,
                      // as the desktop's Remove does; nothing of it is left in the app's storage.
                      if (!keep) { engine.forgetAccount(); SignOut.forgetHere(context) }
                      engine.signOut()
                      // iCloud Drive leaves the Files app at once.
                      io.github.yashwanthkamireddi.skykeep.sync.DriveProvider.rootsChanged(context)
                      io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates.scheduleReminders(context)
                    }
                  }
                  working = false
                  done.onSuccess { shell.signedOut() }.onFailure { trouble = context.getString(R.string.main_sign_out_failed, it.message ?: "") }
                }
              },
              colors = if (keep) ButtonDefaults.textButtonColors() else ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
            ) { Text(stringResource(label)) }
          }
          TextButton(onClick = { leaving = false }) { Text(stringResource(R.string.action_cancel)) }
        }
      },
    )
  }
}
