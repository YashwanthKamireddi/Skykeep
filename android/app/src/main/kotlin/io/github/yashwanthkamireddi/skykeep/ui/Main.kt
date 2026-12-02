package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.semantics.semantics
import androidx.compose.material3.Surface
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.selection.toggleable
import io.github.yashwanthkamireddi.skykeep.ui.theme.mark
import io.github.yashwanthkamireddi.skykeep.ui.theme.AppTheme
import androidx.compose.foundation.Image
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.runtime.produceState
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.IconButton
import androidx.compose.ui.text.style.TextOverflow
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import android.accounts.Account
import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.CalendarContract
import android.provider.CalendarContract.Calendars
import android.provider.ContactsContract
import android.text.format.DateUtils
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.sync.SignOut
import io.github.yashwanthkamireddi.skykeep.sync.setSyncEvery
import io.github.yashwanthkamireddi.skykeep.sync.syncEvery
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The bottom bar: five places, as Material's navigation bar holds (three to five). Contacts and
 * Calendar live in the phone's own apps; their settings open from their cards on Home.
 */
internal enum class Tab(@androidx.annotation.StringRes val label: Int, val icon: Int, val app: Palette.App?) {
  Home(R.string.home, R.drawable.ic_home, null),
  Reminders(R.string.app_reminders, R.drawable.ic_reminders, Palette.App.Reminders),
  Notes(R.string.app_notes, R.drawable.ic_notes, Palette.App.Notes),
  Photos(R.string.app_photos, R.drawable.ic_photos, Palette.App.Photos),
  Drive(R.string.app_drive, R.drawable.ic_drive, Palette.App.Drive),
}

/** A page opened from Home rather than the bar: Contacts' or Calendar's settings. */
private enum class Page { Contacts, Calendar, Settings, Licences }

/**
 * Skykeep once set up. The using happens in the phone's own Contacts and Calendar apps; here are
 * the account, how syncing is going, and what syncs — management screens, as the design has it,
 * and saying so plainly.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun MainScreens(
  engine: uniffi.quince_mobile.AccountInterface,
  widgetLaunch: io.github.yashwanthkamireddi.skykeep.widgets.WidgetLaunchTarget? = null,
  onWidgetLaunchConsumed: () -> Unit = {},
  appLaunch: AppLaunch? = null,
  onAppLaunchConsumed: () -> Unit = {},
  onSignedOut: () -> Unit,
) {
  val context = LocalContext.current
  // Kept through a rotation or a light/dark switch (Android rebuilds the screen for both).
  var tab by rememberSaveable { mutableStateOf(Tab.Home) }
  var page by rememberSaveable { mutableStateOf<Page?>(null) }
  var pendingReminderTarget by remember { mutableStateOf<io.github.yashwanthkamireddi.skykeep.widgets.WidgetLaunchTarget?>(null) }
  LaunchedEffect(widgetLaunch?.id) {
    val target = widgetLaunch ?: return@LaunchedEffect
    tab = Tab.Reminders
    page = null
    pendingReminderTarget = target
    onWidgetLaunchConsumed()
  }
  // Opened from an app's own launcher entry: that app, whatever was open before.
  LaunchedEffect(appLaunch?.id) {
    val launch = appLaunch ?: return@LaunchedEffect
    tabFor(launch.app)?.let { tab = it; page = null }
    onAppLaunchConsumed()
  }
  // Back goes up one level: a page to Home, another tab to Home, then out of the app.
  androidx.activity.compose.BackHandler(enabled = page != null || tab != Tab.Home) { if (page != null) page = null else tab = Tab.Home }
  var asked by remember { mutableLongStateOf(0L) }
  val account = remember { phoneAccount(context) }
  val sync = rememberSyncView(account, asked)
  fun now() { account?.let { asked = System.currentTimeMillis(); syncNow(it) } }
  val full = remember { mutableStateOf(false) }
  androidx.compose.runtime.CompositionLocalProvider(LocalFullScreen provides full) {
  Scaffold(
    bottomBar = {
      if (!full.value) NavigationBar {
        for (t in Tab.entries) {
          // Each app's mark in its own colour, as the desktop's sidebar shows them.
          val tint = t.app?.let { mark(it) } ?: MaterialTheme.colorScheme.onSurfaceVariant
          NavigationBarItem(
            selected = tab == t,
            onClick = { tab = t; page = null },
            icon = { Icon(painterResource(t.icon), contentDescription = null) },
            label = { Text(stringResource(t.label)) },
            colors = NavigationBarItemDefaults.colors(
              selectedIconColor = t.app?.let { mark(it) } ?: MaterialTheme.colorScheme.onSurface,
              unselectedIconColor = tint,
              selectedTextColor = MaterialTheme.colorScheme.onSurface,
              indicatorColor = (t.app?.let { mark(it) } ?: MaterialTheme.colorScheme.onSurface).copy(alpha = 0.14f),
            ),
          )
        }
      }
    },
  ) { inner ->
    // Reminders, Notes and Photos scroll their own lists (they can be long); the rest are one column.
    if (page == Page.Licences) {
      Box(Modifier.padding(inner).fillMaxSize()) { LicencesPage { page = Page.Settings } }
    } else if (page == null && (tab == Tab.Reminders || tab == Tab.Notes || tab == Tab.Photos || tab == Tab.Drive)) {
      Box(Modifier.padding(inner).fillMaxSize()) {
        when (tab) {
          Tab.Notes -> AppTheme(Palette.App.Notes) { NotesPage(engine) }
          Tab.Photos -> PhotosPage(engine)
          Tab.Drive -> DrivePage(engine)
          else -> RemindersPage(
            engine = engine,
            widgetTarget = pendingReminderTarget,
            onWidgetTargetConsumed = { pendingReminderTarget = null },
          )
        }
      }
    } else {
      // Home pulls down to sync (the same as its Sync button); the indicator shows only for a
      // sync asked for here, until each service has answered.
      PullToRefreshBox(
        isRefreshing = asked > 0 && sync.busy,
        onRefresh = ::now,
        modifier = Modifier.padding(inner).fillMaxSize(),
      ) {
        Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
          Column(Modifier.padding(horizontal = 20.dp, vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            if (page != null) IconButton(onClick = { page = null }, modifier = Modifier.padding(start = 0.dp)) {
              Icon(painterResource(R.drawable.ic_back), contentDescription = stringResource(R.string.home))
            }
            when {
              page == Page.Contacts -> ContactsPage(account)
              page == Page.Calendar -> AppTheme(Palette.App.Calendar) { CalendarPage(account) }
              page == Page.Settings -> SettingsPage(engine, account, onSignedOut) { page = Page.Licences }
              tab == Tab.Home -> Home(engine, account, sync, onSync = ::now, onOpen = { page = it }, onTab = { tab = it; page = null }, onSignIn = onSignedOut)
            }
          }
        }
      }
    }
  }
  }
}

/** One service as Home lists it: its sync authority, name, mark and colour. */
private data class Service(val authority: String, @androidx.annotation.StringRes val name: Int, val icon: Int)

private val SERVICES = listOf(
  Service(io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY, R.string.app_reminders, R.drawable.app_reminders),
  Service(io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY, R.string.app_notes, R.drawable.app_notes),
  Service(io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY, R.string.app_photos, R.drawable.app_photos),
  Service(ContactsContract.AUTHORITY, R.string.app_contacts, R.drawable.app_contacts),
  Service(CalendarContract.AUTHORITY, R.string.app_calendar, R.drawable.app_calendar),
)

/** Something on a card the person should act on or know: a failed sync, or items only here. */
private fun Outcome.Last?.needsYou() = this != null && (!ok || paused || onlyHere > 0)

/**
 * Home: the account, then one card per service, the ones that need the person first. Each card
 * says its own state in the same few calm words (Up to date, Syncing, Will try again, Sign in
 * again); nothing spins for the whole screen. Sync is in the top bar and on a pull. A card that
 * says Sign in again opens sign-in (`onSignIn`).
 */
@Composable
private fun Home(
  engine: uniffi.quince_mobile.AccountInterface, account: Account?, sync: SyncView,
  onSync: () -> Unit, onOpen: (Page) -> Unit, onTab: (Tab) -> Unit, onSignIn: () -> Unit,
) {
  val context = LocalContext.current
  val online = rememberOnline()
  // "2 minutes ago" stays true while Home is open: the time moves on each minute.
  val now by produceState(System.currentTimeMillis()) {
    while (true) { kotlinx.coroutines.delay(60_000); value = System.currentTimeMillis() }
  }
  // Read again after each sync: the session (name, address) is open by then, and Contacts
  // brings the person's own card and its picture.
  AccountRow(engine, account, key = sync.last.values.maxOfOrNull { it?.at ?: 0L }) {
    IconButton(onClick = onSync, enabled = account != null && !sync.busy && online) {
      Icon(painterResource(R.drawable.ic_sync), contentDescription = stringResource(R.string.action_sync_now))
    }
    IconButton(onClick = { onOpen(Page.Settings) }) {
      Icon(painterResource(R.drawable.ic_settings), contentDescription = stringResource(R.string.settings))
    }
  }
  if (!online) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
      Icon(painterResource(R.drawable.ic_cloud_off), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(18.dp))
      Text(
        stringResource(R.string.main_offline),
        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
      )
    }
  }
  if (!allowed(context)) {
    val ask = androidx.activity.compose.rememberLauncherForActivityResult(
      androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions(),
    ) { granted -> if (granted.values.all { it }) onSync() }
    Notice(stringResource(R.string.main_allow_access)) {
      Button(onClick = { ask.launch(NEEDED) }) { Text(stringResource(R.string.action_allow)) }
    }
  }
  if (sync.held > 0 && !sync.busy) {
    Notice(pluralStringResource(R.plurals.main_held, sync.held, sync.held)) {
      Button(onClick = {
        AUTHORITIES.forEach { Outcome.confirmMassRemoval(context, it) }
        onSync()
      }) { Text(stringResource(R.string.main_apply_them)) }
    }
  }
  DataProtection(engine, sync.last, onApproved = onSync)
  // Changes iCloud didn't accept wait in Settings for the person to decide; said here once, calmly,
  // and read again after each sync.
  val notSent = rememberNotSent(engine, sync.last.values.maxOfOrNull { it?.at ?: 0L })
  if (notSent.isNotEmpty()) {
    Notice(
      pluralStringResource(R.plurals.main_not_sent, notSent.size, notSent.size),
    ) {
      TextButton(onClick = { onOpen(Page.Settings) }) { Text(stringResource(R.string.main_review)) }
    }
  }
  UpdateNotice()
  // Phone makers' battery savers pause apps that aren't opened often, and a sync with them. Said
  // only when it has happened: nothing synced cleanly for two days, though Skykeep has synced
  // before, and not because Apple ended the session (Outcome.pausedByPhone).
  if (Outcome.pausedByPhone(sync.last.values, System.currentTimeMillis())) {
    val brand = android.os.Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
    Notice(
      stringResource(R.string.main_battery_notice, brand),
      warning = true,
    ) {
      Button(onClick = {
        runCatching {
          context.startActivity(Intent(android.provider.Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
      }) { Text(stringResource(R.string.main_battery_settings)) }
      TextButton(onClick = {
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://dontkillmyapp.com/${android.os.Build.MANUFACTURER.lowercase()}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
      }) { Text(stringResource(R.string.main_how_on, brand)) }
    }
  }
  // Problems float up; otherwise the order people use them in.
  for (s in SERVICES.sortedBy { if (sync.last[it.authority].needsYou()) 0 else 1 }) {
    val open: () -> Unit = when (s.authority) {
      ContactsContract.AUTHORITY -> { { onOpen(Page.Contacts) } }
      CalendarContract.AUTHORITY -> { { onOpen(Page.Calendar) } }
      io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY -> { { onTab(Tab.Reminders) } }
      io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY -> { { onTab(Tab.Notes) } }
      else -> { { onTab(Tab.Photos) } }
    }
    val last = sync.last[s.authority]
    Health(s, last, syncing = s.authority in sync.active, firstRun = sync.busy, now = now, onClick = if (last?.asksSignIn() == true) onSignIn else open)
  }
  DriveCard(engine, online) { onTab(Tab.Drive) }
}

/**
 * Drive on Home: it has no sync of its own (folders are read as they're opened, files fetched as
 * they're used), so its card says how much of iCloud is used, the one number that matters here.
 */
@Composable
private fun DriveCard(engine: uniffi.quince_mobile.AccountInterface, online: Boolean, onClick: () -> Unit) {
  val context = LocalContext.current
  // Asked again when the phone comes back online: offline, Apple can't say.
  val space by produceState<List<ULong>?>(null, online) {
    if (online) value = runCatching { kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { engine.driveSpace() } }.getOrNull()
  }
  Surface(
    onClick = onClick, color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large,
    modifier = Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
  ) {
    Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
      Image(painterResource(R.drawable.app_drive), contentDescription = null, modifier = Modifier.size(48.dp))
      Column(Modifier.weight(1f)) {
        Text(stringResource(R.string.app_drive), style = MaterialTheme.typography.titleMedium)
        Text(
          space?.let { (used, total) ->
            stringResource(
              R.string.main_drive_used,
              android.text.format.Formatter.formatShortFileSize(context, used.toLong()),
              android.text.format.Formatter.formatShortFileSize(context, total.toLong()),
            )
          } ?: stringResource(R.string.main_drive_files_open),
          style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Text(stringResource(R.string.main_drive_files_app), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
      }
      Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
  }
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

/**
 * Advanced Data Protection, as the desktop asks for it (data_access.rs): with it on, Apple lets
 * this phone read Notes, Reminders, Photos and Drive only once the person approves on one of
 * their own devices, for about an hour at a time. Background syncs never ask (each request
 * shows a notice on their devices), and while it waits those services aren't asked of Apple at
 * all; this is the one place it is asked for, when the person presses the button. One approval
 * covers every service; once it lands, they sync.
 */
@Composable
private fun DataProtection(engine: uniffi.quince_mobile.AccountInterface, last: Map<String, Outcome.Last?>, onApproved: () -> Unit) {
  val scope = rememberCoroutineScope()
  var now by remember { mutableStateOf<uniffi.quince_mobile.DataAccessNow?>(null) }
  var asking by remember { mutableStateOf(false) }
  // From what the phone holds alone, read again whenever a sync says something new.
  LaunchedEffect(last) { now = withContext(Dispatchers.IO) { runCatching { engine.dataAccessStanding() }.getOrNull() } }
  val n = now ?: return
  if (n.state == uniffi.quince_mobile.DataState.OPEN && !asking) return
  val what = spoken(n.services.mapNotNull { PROTECTED[it] }.map { stringResource(it) })
  val said = when {
    asking || n.state == uniffi.quince_mobile.DataState.WAITING -> stringResource(R.string.main_adp_waiting, what)
    n.state == uniffi.quince_mobile.DataState.WEB_ACCESS_OFF -> stringResource(R.string.main_adp_web_off)
    // Apple holding the account at icloud.com: every service fails until it is done there (#374).
    n.state == uniffi.quince_mobile.DataState.TERMS -> stringResource(R.string.main_icloud_terms)
    n.state == uniffi.quince_mobile.DataState.REPAIR -> stringResource(R.string.main_icloud_repair)
    n.state == uniffi.quince_mobile.DataState.NOT_SENT -> stringResource(R.string.main_adp_not_sent)
    else -> stringResource(R.string.main_adp_held, what)
  }
  // Apple's own reason, when it gave one, follows as its own sentence.
  val text = n.problem?.let { stringResource(R.string.main_sentences, said, it) } ?: said
  Notice(text) {
    if (n.state !in setOf(
        uniffi.quince_mobile.DataState.WEB_ACCESS_OFF, uniffi.quince_mobile.DataState.TERMS, uniffi.quince_mobile.DataState.REPAIR,
      )
    ) {
      Button(enabled = !asking, onClick = {
        scope.launch {
          asking = true
          var step = withContext(Dispatchers.IO) { engine.dataAccessAsk() }
          now = step
          // Approved on a device: followed until the keys are here (five minutes at most).
          if (step.state == uniffi.quince_mobile.DataState.WAITING) {
            step = withContext(Dispatchers.IO) { engine.dataAccessFollow() }
            now = step
          }
          asking = false
          if (step.state == uniffi.quince_mobile.DataState.OPEN) onApproved()
        }
      }) { Text(stringResource(if (asking) R.string.main_waiting_for_approval else R.string.main_approve_on_iphone)) }
    }
  }
}

/** One service's sync health, in the design's words, as one stop for TalkBack. */
@Composable
private fun Health(s: Service, last: Outcome.Last?, syncing: Boolean, firstRun: Boolean, now: Long, onClick: () -> Unit) {
  val colours = MaterialTheme.colorScheme
  val context = LocalContext.current
  val signIn = last?.asksSignIn() == true
  val (status, trouble) = when {
    syncing -> stringResource(R.string.main_syncing) to false
    last == null && firstRun -> stringResource(R.string.main_setting_up) to false
    last == null -> stringResource(R.string.main_not_synced_yet) to false
    // Advanced Data Protection: waiting on the person, not failing (the approval is above).
    last.paused -> stringResource(R.string.main_waiting_for_your_approval) to false
    last.ok -> stringResource(R.string.main_up_to_date, ago(context, last.at, now)) to false
    signIn -> stringResource(R.string.main_sign_in_again) to true
    else -> stringResource(R.string.main_will_try_again) to true
  }
  val detail = when {
    last == null && firstRun -> stringResource(R.string.main_first_sync)
    last == null -> null
    last.paused ->
      if (last.okAt > 0) stringResource(R.string.main_paused_detail_last, ago(context, last.okAt, now))
      else stringResource(R.string.main_paused_detail)
    last.ok -> null
    signIn -> stringResource(R.string.main_sign_in_expired)
    // What failed, as the engine said it (#374: every failure read "Apple didn't answer", whatever
    // it was, so a report could never say which); Apple's own silence only when there are no words.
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
  Surface(
    onClick = onClick,
    color = colours.surfaceContainer,
    shape = MaterialTheme.shapes.large,
    modifier = Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
  ) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
      Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
        Image(painterResource(s.icon), contentDescription = null, modifier = Modifier.size(48.dp))
        Column(Modifier.weight(1f)) {
          Text(stringResource(s.name), style = MaterialTheme.typography.titleMedium)
          Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            if (trouble) Icon(painterResource(R.drawable.ic_warning), contentDescription = null, tint = colours.error, modifier = Modifier.size(16.dp))
            Text(
              status, style = MaterialTheme.typography.bodyMedium,
              color = if (trouble) colours.error else colours.onSurfaceVariant,
            )
          }
          counts?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = colours.onSurfaceVariant) }
        }
        Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = colours.onSurfaceVariant)
      }
      detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = colours.onSurfaceVariant) }
      if (last != null && last.onlyHere > 0) {
        val only = pluralStringResource(
          if (s.authority == ContactsContract.AUTHORITY) R.plurals.main_only_here_contacts else R.plurals.main_only_here_events,
          last.onlyHere, last.onlyHere,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
          Icon(painterResource(R.drawable.ic_warning), contentDescription = null, tint = colours.error, modifier = Modifier.size(18.dp))
          Text(
            last.why?.let { stringResource(R.string.main_sentences, only, it) } ?: only,
            style = MaterialTheme.typography.bodyMedium, color = colours.error,
          )
        }
      }
    }
  }
}

@Composable
private fun ContactsPage(account: Account?) {
  val context = LocalContext.current
  Text(stringResource(R.string.app_contacts), style = MaterialTheme.typography.headlineSmall)
  Text(
    stringResource(R.string.main_contacts_lede),
    style = MaterialTheme.typography.bodyMedium,
  )
  val count = remember {
    account?.let {
      context.contentResolver.query(
        ContactsContract.RawContacts.CONTENT_URI, arrayOf(ContactsContract.RawContacts._ID),
        "${ContactsContract.RawContacts.ACCOUNT_TYPE}=? AND ${ContactsContract.RawContacts.ACCOUNT_NAME}=? AND ${ContactsContract.RawContacts.DELETED}=0",
        arrayOf(it.type, it.name), null,
      )?.use { c -> c.count }
    } ?: 0
  }
  SyncSwitch(account, ContactsContract.AUTHORITY, stringResource(R.string.main_sync_contacts), pluralStringResource(R.plurals.main_contacts_on_phone, count, count))
  Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant)) {
    Text(
      stringResource(R.string.main_contacts_new_account),
      style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(16.dp),
    )
  }
  FilledTonalButton(onClick = { openApp(context, contacts = true) }) { Text(stringResource(R.string.main_open_contacts)) }
}

private data class PhoneCalendar(val id: Long, val name: String, val colour: Int, val visible: Boolean, val readOnly: Boolean)

@Composable
private fun CalendarPage(account: Account?) {
  val context = LocalContext.current
  Text(stringResource(R.string.app_calendar), style = MaterialTheme.typography.headlineSmall)
  Text(
    stringResource(R.string.main_calendar_lede),
    style = MaterialTheme.typography.bodyMedium,
  )
  SyncSwitch(account, CalendarContract.AUTHORITY, stringResource(R.string.main_sync_calendars), stringResource(R.string.main_calendar_range))
  val calendars = remember { mutableStateListOf<PhoneCalendar>() }
  LaunchedEffect(account) {
    calendars.clear()
    calendars += withContext(Dispatchers.IO) { account?.let { phoneCalendars(context, it) } ?: emptyList() }
  }
  if (calendars.isNotEmpty()) {
    Text(stringResource(R.string.main_shown_on_phone), style = MaterialTheme.typography.titleSmall)
    for ((i, k) in calendars.withIndex()) {
      ListItem(
        headlineContent = { Text(k.name) },
        supportingContent = if (k.readOnly) ({ Text(stringResource(R.string.main_read_only)) }) else null,
        leadingContent = { Box(Modifier.size(14.dp).background(Color(k.colour), CircleShape)) },
        trailingContent = {
          Switch(checked = k.visible, onCheckedChange = { on ->
            calendars[i] = k.copy(visible = on)
            showCalendar(context, account!!, k.id, on)
            io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates.scheduleAgenda(context)
          })
        },
      )
    }
    Text(
      stringResource(R.string.main_calendar_footer),
      style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
  }
  FilledTonalButton(onClick = { openApp(context, contacts = false) }) { Text(stringResource(R.string.main_open_calendar)) }
}

/** Whether Android syncs this authority on its own (and on a change made on the phone). */
@Composable
private fun SyncSwitch(account: Account?, authority: String, title: String, detail: String) {
  var on by remember { mutableStateOf(account?.let { ContentResolver.getSyncAutomatically(it, authority) } ?: false) }
  ListItem(
    headlineContent = { Text(title) },
    supportingContent = { Text(detail) },
    trailingContent = {
      Switch(checked = on, enabled = account != null, onCheckedChange = { v ->
        on = v
        account?.let { ContentResolver.setSyncAutomatically(it, authority, v) }
      })
    },
  )
}

@Composable
private fun SettingsPage(engine: uniffi.quince_mobile.AccountInterface, account: Account?, onSignedOut: () -> Unit, onLicences: () -> Unit) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  Text(stringResource(R.string.settings), style = MaterialTheme.typography.headlineLarge)
  Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large) {
    Box(Modifier.fillMaxWidth().padding(16.dp)) { AccountRow(engine, account) }
  }
  // Off unless turned on; from that moment on, never the whole camera roll at once unless asked.
  var backup by remember { mutableStateOf(io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.on(context)) }
  var all by remember { mutableStateOf(io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.all(context)) }
  var askAll by remember { mutableStateOf(false) }
  // What is still to go, read from the phone's own media list every few seconds while shown.
  val left by androidx.compose.runtime.produceState<Int?>(null, backup, all) {
    while (backup) {
      value = withContext(Dispatchers.IO) { runCatching { io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.left(context) }.getOrNull() }
      kotlinx.coroutines.delay(5_000)
    }
    value = null
  }
  // The photos to read, and where each was taken: without ACCESS_MEDIA_LOCATION Android hands
  // over photos with their location removed, and the backup in iCloud would be missing it.
  val media = (if (android.os.Build.VERSION.SDK_INT >= 33) arrayOf(android.Manifest.permission.READ_MEDIA_IMAGES, android.Manifest.permission.READ_MEDIA_VIDEO)
    else arrayOf(android.Manifest.permission.READ_EXTERNAL_STORAGE)) + android.Manifest.permission.ACCESS_MEDIA_LOCATION
  val askMedia = androidx.activity.compose.rememberLauncherForActivityResult(androidx.activity.result.contract.ActivityResultContracts.RequestMultiplePermissions()) { granted ->
    // Location is the person's choice: backup runs without it (photos then arrive without where).
    if (granted.filterKeys { it != android.Manifest.permission.ACCESS_MEDIA_LOCATION }.values.all { it }) {
      backup = true; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.set(context, true)
      // Turned on: the photos already here are the person's to send or not, asked once (#312).
      // Not asked again once Back Up All was chosen: "New Photos Only" would then change nothing.
      askAll = !all
    }
  }
  var cellular by remember { mutableStateOf(io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.mobileData(context)) }
  var charging by remember { mutableStateOf(io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.whileCharging(context)) }
  SectionLabel(stringResource(R.string.app_photos))
  Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large) {
    Column {
      SwitchRow(
        stringResource(R.string.main_back_up_photos),
        stringResource(if (all) R.string.main_back_up_all_detail else R.string.main_back_up_new_detail),
        backup,
      ) { on ->
        if (on) askMedia.launch(media) else { backup = false; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.set(context, false) }
      }
      if (backup) {
        left?.takeIf { it > 0 }?.let { n ->
          Text(
            pluralStringResource(R.plurals.main_left_to_back_up, n, n),
            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 16.dp).padding(bottom = 12.dp),
          )
        }
        if (!all) {
          HorizontalDivider(Modifier.padding(start = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
          TextButton(onClick = { askAll = true }, modifier = Modifier.padding(horizontal = 4.dp)) {
            Text(stringResource(R.string.main_back_up_existing))
          }
        }
        HorizontalDivider(Modifier.padding(start = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
        SwitchRow(stringResource(R.string.main_mobile_data), stringResource(R.string.main_mobile_data_detail), cellular) { cellular = it; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.setMobileData(context, it) }
        HorizontalDivider(Modifier.padding(start = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
        SwitchRow(stringResource(R.string.main_while_charging), stringResource(R.string.main_while_charging_detail), charging) { charging = it; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.setWhileCharging(context, it) }
      }
    }
  }
  if (askAll) {
    AlertDialog(
      onDismissRequest = { askAll = false },
      title = { Text(stringResource(R.string.main_back_up_existing_title)) },
      text = {
        Text(stringResource(R.string.main_back_up_existing_body))
      },
      confirmButton = {
        TextButton(onClick = { askAll = false; all = true; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.backUpAll(context) }) { Text(stringResource(R.string.main_back_up_all)) }
      },
      dismissButton = { TextButton(onClick = { askAll = false }) { Text(stringResource(R.string.main_new_photos_only)) } },
    )
  }
  SectionLabel(stringResource(R.string.main_section_sync))
  var every by remember { mutableLongStateOf(syncEvery(context)) }
  val choices = listOf(
    3_600L to R.string.main_every_hour, 3 * 3_600L to R.string.main_every_3_hours, 6 * 3_600L to R.string.main_every_6_hours,
    12 * 3_600L to R.string.main_every_12_hours, 86_400L to R.string.main_once_a_day,
  )
  GroupCard(choices, inset = 16) { (seconds, label) ->
    Row(
      Modifier.fillMaxWidth().selectable(selected = every == seconds, role = Role.RadioButton, onClick = {
        every = seconds
        setSyncEvery(context, account, seconds)
      }).padding(horizontal = 16.dp, vertical = 12.dp),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      Text(stringResource(label), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
      RadioButton(selected = every == seconds, onClick = null)
    }
  }
  Text(
    stringResource(R.string.main_sync_footer),
    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(horizontal = 4.dp),
  )
  NotSentSection(engine, account)
  SectionLabel(stringResource(R.string.main_section_privacy))
  Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large) {
    Text(
      stringResource(R.string.main_privacy_body),
      style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(16.dp),
    )
  }
  SectionLabel(stringResource(R.string.main_section_about))
  val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() }
  Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large) {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
      Text("Skykeep${version?.let { " $it" } ?: ""}", style = MaterialTheme.typography.titleMedium)
      UpdateRow()
      Text(stringResource(R.string.main_about_body), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
      TextButton(onClick = {
        context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/YashwanthKamireddi/Skykeep")))
      }, contentPadding = PaddingValues(0.dp)) { Text(stringResource(R.string.main_source_code)) }
      TextButton(onClick = onLicences, contentPadding = PaddingValues(0.dp)) { Text(stringResource(R.string.licences_title)) }
    }
  }
  Spacer(Modifier.height(8.dp))
  var leaving by remember { mutableStateOf(false) }
  var unsent by remember { mutableIntStateOf(0) }
  var working by remember { mutableStateOf(false) }
  var trouble by remember { mutableStateOf<String?>(null) }
  OutlinedButton(
    modifier = Modifier.fillMaxWidth(),
    colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
    enabled = !working,
    onClick = {
      scope.launch {
        // Everything not yet at Apple: the phone's contacts and calendars, and the notes,
        // reminders and photo changes waiting in the engine's library.
        unsent = withContext(Dispatchers.IO) {
          (account?.let { SignOut.unsent(context.contentResolver, it) } ?: 0) +
            (runCatching { engine.unsentChanges().toInt() }.getOrDefault(0))
        }
        leaving = true
      }
    },
  ) { Text(stringResource(R.string.main_sign_out)) }
  trouble?.let { Text(it, color = MaterialTheme.colorScheme.error) }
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
                      io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates.scheduleAll(context)
                    }
                  }
                  working = false
                  done.onSuccess { onSignedOut() }.onFailure { trouble = context.getString(R.string.main_sign_out_failed, it.message ?: "") }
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

/** A setting that is on or off: its name, what it means, and Android's switch; the whole row toggles. */
@Composable
private fun SwitchRow(title: String, detail: String, on: Boolean, onChange: (Boolean) -> Unit) {
  Row(
    Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).padding(horizontal = 16.dp, vertical = 12.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Column(Modifier.weight(1f)) {
      Text(title, style = MaterialTheme.typography.bodyLarge)
      Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    Spacer(Modifier.width(12.dp))
    androidx.compose.material3.Switch(on, onCheckedChange = null)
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

/**
 * "just now" under a minute (Android's own words would be "0 minutes ago"), then "5 minutes ago"
 * in the app's language. Lowercased in English only, where it sits mid-sentence: German nouns
 * ("vor 5 Minuten") keep their capital.
 */
private fun ago(context: Context, ms: Long, now: Long = System.currentTimeMillis()): String =
  if (now - ms < DateUtils.MINUTE_IN_MILLIS) context.getString(R.string.main_just_now)
  else DateUtils.getRelativeTimeSpanString(ms, now, DateUtils.MINUTE_IN_MILLIS).toString().let {
    if (context.resources.configuration.locales[0].language == "en") it.lowercase() else it
  }
