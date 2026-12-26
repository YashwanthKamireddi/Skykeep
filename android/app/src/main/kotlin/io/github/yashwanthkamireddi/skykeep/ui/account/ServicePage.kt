package io.github.yashwanthkamireddi.skykeep.ui.account

import android.accounts.Account
import android.content.ContentValues
import android.content.Context
import android.provider.CalendarContract
import android.provider.CalendarContract.Calendars
import android.provider.ContactsContract
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.shell.LocalShell
import io.github.yashwanthkamireddi.skykeep.ui.shell.Nav
import io.github.yashwanthkamireddi.skykeep.ui.shell.Tab
import io.github.yashwanthkamireddi.skykeep.ui.shell.Shell
import io.github.yashwanthkamireddi.skykeep.ui.shell.ago
import io.github.yashwanthkamireddi.skykeep.ui.shell.rememberMinute
import io.github.yashwanthkamireddi.skykeep.ui.shell.serviceStatus
import io.github.yashwanthkamireddi.skykeep.ui.setSyncSwitch
import io.github.yashwanthkamireddi.skykeep.ui.syncOne
import io.github.yashwanthkamireddi.skykeep.ui.theme.AppTheme
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Account › iCloud › a service: how its sync stands (when it last worked, what it counted, Apple's
 * reason if the last one failed) with Sync Now; for Contacts and Calendar, which Android's own
 * apps show as well, also their switch, Open (in Skykeep), and access.
 */
@Composable
fun ServicePage(authority: String, nav: Nav) {
  val shell = LocalShell.current ?: return
  when (authority) {
    ContactsContract.AUTHORITY -> ContactsPage(shell, nav)
    CalendarContract.AUTHORITY -> AppTheme(Palette.App.Calendar) { CalendarPage(shell, nav) }
    else -> SubPage(stringResource(if (authority == NOTES_AUTHORITY) R.string.app_notes else R.string.app_reminders), nav) {
      health(shell, authority)
    }
  }
}

/**
 * The service's sync, as one group: its state in the design's words with what it counted ("124
 * contacts"), why the last one failed and when it last worked, what is only on this phone, then
 * Sync Now. Read again as each sync ends.
 */
internal fun LazyListScope.health(shell: Shell, authority: String) = item(key = "health") {
  val context = LocalContext.current
  val now = rememberMinute()
  val last = shell.sync.last[authority]
  val (status, tone) = serviceStatus(shell, authority, now)
  // A second line only for why a sync failed: the status already says what is happening.
  val detail = when {
    last == null || last.ok || last.paused || last.asksSignIn() -> null
    // What failed, as the engine said it (#374), Apple's own silence only when there are no words.
    else -> Outcome.readable(last.said)?.let { why ->
      val again =
        if (last.okAt > 0) stringResource(R.string.main_try_again_own_last, ago(context, last.okAt, now))
        else stringResource(R.string.main_try_again_own)
      stringResource(R.string.main_sentences, Outcome.sentence(why), again)
    } ?: if (last.okAt > 0) stringResource(R.string.main_no_answer_last, ago(context, last.okAt, now))
    else stringResource(R.string.main_no_answer)
  }
  // What the adapter counted ("124 contacts"), without its per-sync change tally.
  val counts = last?.takeIf { it.ok && !it.paused }?.said?.substringBefore(" · ")
  InsetGroup {
    row {
      Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}.padding(Space.x4), verticalArrangement = Arrangement.spacedBy(Space.x1)) {
        StatusLine(status, tone = tone, style = MaterialTheme.typography.bodyLarge)
        counts?.let { Text(it, style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        if (last != null && last.onlyHere > 0) {
          val only = pluralStringResource(
            if (authority == ContactsContract.AUTHORITY) R.plurals.main_only_here_contacts else R.plurals.main_only_here_events,
            last.onlyHere, last.onlyHere,
          )
          // Only on this phone: data at risk, the one red line here.
          StatusLine(last.why?.let { stringResource(R.string.main_sentences, only, it) } ?: only, tone = Tone.Risk, maxLines = 6)
        }
      }
    }
    row {
      val account = shell.account
      // Switched off (Account › iCloud): Turn On in place of Sync Now, which would fetch nothing.
      if (account != null && authority in shell.sync.off) ListRow(
        stringResource(R.string.main_turn_on), titleColor = MaterialTheme.colorScheme.primary,
        onClick = { setSyncSwitch(account, authority, true) },
      ) else ListRow(
        stringResource(R.string.action_sync_now), titleColor = MaterialTheme.colorScheme.primary,
        onClick = if (account != null && authority !in shell.sync.active && shell.online) ({ syncOne(account, authority) }) else null,
      )
    }
  }
}

/**
 * A page whose service has no access: Android refuses the page's reads without it (the access can
 * be taken back in the phone's settings at any time).
 */
private fun LazyListScope.allowNotice(shell: Shell) = item(key = "allow") {
  AttentionBanner(stringResource(R.string.main_allow_access), Modifier.padding(horizontal = Space.page).padding(bottom = Space.group)) {
    SecondaryButton(stringResource(R.string.action_allow), shell.access.ask)
  }
}

@Composable
private fun ContactsPage(shell: Shell, nav: Nav) {
  val context = LocalContext.current
  val account = shell.account
  val allowed = ContactsContract.AUTHORITY in shell.access.granted
  // Read off the main thread, and only with access: without it Android throws.
  val count by produceState(0, account, allowed) {
    val a = account ?: return@produceState
    if (!allowed) return@produceState
    value = withContext(Dispatchers.IO) {
      runCatching {
        context.contentResolver.query(
          ContactsContract.RawContacts.CONTENT_URI, arrayOf(ContactsContract.RawContacts._ID),
          "${ContactsContract.RawContacts.ACCOUNT_TYPE}=? AND ${ContactsContract.RawContacts.ACCOUNT_NAME}=? AND ${ContactsContract.RawContacts.DELETED}=0",
          arrayOf(a.type, a.name), null,
        )?.use { c -> c.count }
      }.getOrNull() ?: 0
    }
  }
  SubPage(stringResource(R.string.app_contacts), nav) {
    if (!allowed) allowNotice(shell)
    item {
      InsetGroup {
        if (allowed) row {
          ListRow(stringResource(R.string.main_sync_contacts), detail = pluralStringResource(R.plurals.main_contacts_on_phone, count, count)) {
            SyncSwitch(account, ContactsContract.AUTHORITY)
          }
        }
        row { ListRow(stringResource(R.string.main_open_contacts), titleColor = MaterialTheme.colorScheme.primary, chevron = true, onClick = { shell.show(Tab.Contacts) }) }
      }
      // Kept: a contact made in another account never reaches iCloud, and nothing else says so.
      GroupFooter(stringResource(R.string.main_contacts_new_account))
    }
    if (allowed) {
      item { androidx.compose.foundation.layout.Spacer(Modifier.padding(top = Space.x6)) }
      health(shell, ContactsContract.AUTHORITY)
    }
  }
}

private data class PhoneCalendar(val id: Long, val name: String, val colour: Int, val visible: Boolean, val readOnly: Boolean)

@Composable
private fun CalendarPage(shell: Shell, nav: Nav) {
  val context = LocalContext.current
  val account = shell.account
  val allowed = CalendarContract.AUTHORITY in shell.access.granted
  val calendars = remember { mutableStateListOf<PhoneCalendar>() }
  // Only with access: without it Android throws.
  LaunchedEffect(account, allowed) {
    calendars.clear()
    if (!allowed) return@LaunchedEffect
    calendars += withContext(Dispatchers.IO) { account?.let { runCatching { phoneCalendars(context, it) }.getOrNull() } ?: emptyList() }
  }
  SubPage(stringResource(R.string.app_calendar), nav) {
    if (!allowed) allowNotice(shell)
    item {
      InsetGroup {
        if (allowed) row { ListRow(stringResource(R.string.main_sync_calendars)) { SyncSwitch(account, CalendarContract.AUTHORITY) } }
        row { ListRow(stringResource(R.string.main_open_calendar), titleColor = MaterialTheme.colorScheme.primary, chevron = true, onClick = { shell.show(Tab.Calendar) }) }
      }
    }
    if (allowed) {
      item { androidx.compose.foundation.layout.Spacer(Modifier.padding(top = Space.x6)) }
      health(shell, CalendarContract.AUTHORITY)
    }
    if (calendars.isNotEmpty()) item {
      GroupLabel(stringResource(R.string.main_shown_on_phone))
      InsetGroup {
        for ((i, k) in calendars.withIndex()) row {
          ListRow(
            k.name,
            detail = if (k.readOnly) stringResource(R.string.main_read_only) else null,
            leading = { Box(Modifier.size(Space.x3).background(Color(k.colour), CircleShape)) },
            modifier = Modifier.toggleable(k.visible, role = Role.Switch) { on ->
              calendars[i] = k.copy(visible = on)
              account?.let { showCalendar(context, it, k.id, on) }
            },
          ) { Switch(checked = k.visible, onCheckedChange = null) }
        }
      }
    }
  }
}

private fun phoneCalendars(context: Context, account: Account): List<PhoneCalendar> {
  val out = ArrayList<PhoneCalendar>()
  context.contentResolver.query(
    Calendars.CONTENT_URI,
    arrayOf(Calendars._ID, Calendars.CALENDAR_DISPLAY_NAME, Calendars.CALENDAR_COLOR, Calendars.VISIBLE, Calendars.CALENDAR_ACCESS_LEVEL),
    "${Calendars.ACCOUNT_TYPE}=? AND ${Calendars.ACCOUNT_NAME}=?", arrayOf(account.type, account.name),
    "${Calendars.CALENDAR_DISPLAY_NAME} COLLATE NOCASE",
  )?.use { c ->
    while (c.moveToNext()) {
      out += PhoneCalendar(c.getLong(0), c.getString(1) ?: "", c.getInt(2), c.getInt(3) != 0, c.getInt(4) < Calendars.CAL_ACCESS_CONTRIBUTOR)
    }
  }
  return out
}

/** A calendar shown or hidden on this phone: a setting of the phone's, never sent to iCloud. */
private fun showCalendar(context: Context, account: Account, id: Long, visible: Boolean) {
  val uri = Calendars.CONTENT_URI.buildUpon()
    .appendQueryParameter(CalendarContract.CALLER_IS_SYNCADAPTER, "true")
    .appendQueryParameter(Calendars.ACCOUNT_NAME, account.name)
    .appendQueryParameter(Calendars.ACCOUNT_TYPE, account.type)
    .build()
  context.contentResolver.update(uri, ContentValues().apply { put(Calendars.VISIBLE, if (visible) 1 else 0) }, "${Calendars._ID}=?", arrayOf(id.toString()))
}
