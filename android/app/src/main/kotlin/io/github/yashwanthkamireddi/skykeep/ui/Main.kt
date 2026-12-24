package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.ui.draw.clip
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
import androidx.compose.material3.IconButton
import androidx.compose.ui.text.style.TextOverflow
import io.github.yashwanthkamireddi.skykeep.ui.kit.*
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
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
 * The tab bar: five places, as iOS's and Material's bars hold (three to five). Contacts and
 * Calendar live in the phone's own apps; their settings open from their rows on Home.
 */
internal enum class Tab(@androidx.annotation.StringRes val label: Int, val icon: Int, val app: Palette.App?) {
  Home(R.string.home, R.drawable.ic_home, null),
  Reminders(R.string.app_reminders, R.drawable.ic_reminders, Palette.App.Reminders),
  Notes(R.string.app_notes, R.drawable.ic_notes, Palette.App.Notes),
  Photos(R.string.app_photos, R.drawable.ic_photos, Palette.App.Photos),
  Drive(R.string.app_drive, R.drawable.ic_drive, Palette.App.Drive),
}

/** A page opened from Home rather than the bar: Contacts' or Calendar's settings. */
private enum class Page { Contacts, Calendar, Settings, Licences, Report }

/** How deep a page sits under Home, for the direction a change slides. */
private fun Page?.depth() = when (this) { null -> 0; Page.Licences, Page.Report -> 2; else -> 1 }

/**
 * Skykeep once set up. The using happens in the phone's own Contacts and Calendar apps and in the
 * four apps on the tab bar; Home has the account, how syncing is going, and what syncs.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun MainScreens(
  engine: uniffi.quince_mobile.AccountInterface,
  widgetLaunch: io.github.yashwanthkamireddi.skykeep.widgets.WidgetLaunchTarget? = null,
  onWidgetLaunchConsumed: () -> Unit = {},
  notesLaunch: NotesLaunch? = null,
  onNotesLaunchConsumed: () -> Unit = {},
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
  // What a launcher shortcut asked of Notes, until Notes has done it: Notes, whatever was open before.
  var notesAsk by remember { mutableStateOf<NotesLaunch?>(null) }
  LaunchedEffect(notesLaunch?.id) {
    val launch = notesLaunch ?: return@LaunchedEffect
    tab = Tab.Notes
    page = null
    notesAsk = launch
    onNotesLaunchConsumed()
  }
  // Back goes up one level: a page to Home, another tab to Home, then out of the app.
  androidx.activity.compose.BackHandler(enabled = page != null || tab != Tab.Home) { if (page != null) page = null else tab = Tab.Home }
  var asked by remember { mutableLongStateOf(0L) }
  val account = remember { phoneAccount(context) }
  val sync = rememberSyncView(account, asked)
  fun now() { account?.let { asked = System.currentTimeMillis(); syncNow(it) } }
  val full = remember { mutableStateOf(false) }
  val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
  // Each tab's own place (folder, list, album, Drive path, scroll), kept while another tab is
  // shown: a tab left is taken out of the screen, and without this it came back at its top.
  val tabs = androidx.compose.runtime.saveable.rememberSaveableStateHolder()
  // What the tabs read, kept for them (Kept.kt) until these screens close; a sign-out empties it,
  // a rotation doesn't.
  val kept = androidx.lifecycle.viewmodel.compose.viewModel { Kept() }
  val activity = androidx.activity.compose.LocalActivity.current
  androidx.compose.runtime.DisposableEffect(kept) {
    onDispose { if (activity?.isChangingConfigurations != true) kept.states.clear() }
  }
  // Coming to the screen: Notes, Reminders and Photos fetched from iCloud if their last sync is
  // more than a few minutes old (syncIfStale). The tabs themselves only read the phone's library,
  // so moving between them never starts a sync.
  androidx.lifecycle.compose.LifecycleStartEffect(Unit) {
    syncIfStale(context)
    onStopOrDispose {}
  }
  androidx.compose.runtime.CompositionLocalProvider(LocalFullScreen provides full) {
    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
      // What the floating bar covers at the foot: lists scroll their last rows clear of it.
      val nav = androidx.compose.foundation.layout.WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
      val barSpace = if (full.value) 0.dp else TAB_BAR_HEIGHT + 12.dp + nav
      androidx.compose.runtime.CompositionLocalProvider(LocalBottomBar provides barSpace) {
        // Tabs change in place, with a short fade, each back where it was left, as iOS's tabs are
        // (`tabs` keeps its place); a page from Home slides over it and back.
        androidx.compose.animation.Crossfade(tab, animationSpec = fading(Motion.effectsDefault()), label = "tab") { shown ->
          tabs.SaveableStateProvider(shown.name) {
            when (shown) {
              Tab.Notes -> AppTheme(Palette.App.Notes) { NotesPage(engine, notesAsk) { notesAsk = null } }
              Tab.Photos -> PhotosPage(engine)
              Tab.Drive -> DrivePage(engine)
              Tab.Reminders -> RemindersPage(
                engine = engine,
                widgetTarget = pendingReminderTarget,
                onWidgetTargetConsumed = { pendingReminderTarget = null },
              )
              Tab.Home -> Pushed(page, depth = { it.depth() }) { p ->
                when (p) {
                  Page.Licences -> LicencesPage { page = Page.Settings }
                  Page.Report -> ReportPage { page = Page.Settings }
                  Page.Contacts -> ContactsPage(account) { page = null }
                  Page.Calendar -> AppTheme(Palette.App.Calendar) { CalendarPage(account) { page = null } }
                  Page.Settings -> SettingsPage(engine, account, onSignedOut, onBack = { page = null }, onReport = { page = Page.Report }) { page = Page.Licences }
                  null -> Home(engine, account, sync, asked, onSync = ::now, onOpen = { page = it }, onTab = { tab = it; page = null }, onSignIn = onSignedOut)
                }
              }
            }
          }
        }
      }
      if (!full.value) TabBar(tab, Modifier.align(Alignment.BottomCenter)) { t ->
        if (t != tab) haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.SegmentTick)
        tab = t; page = null
      }
    }
  }
}

private val TAB_BAR_HEIGHT = 64.dp

/**
 * The floating tab bar: a frosted capsule above the gesture bar, each app's mark in its own
 * colour, the one shown on a soft lozenge of that colour, its name under it.
 */
@Composable
private fun TabBar(selected: Tab, modifier: Modifier, onSelect: (Tab) -> Unit) {
  val extras = LocalExtras.current
  val shape = CircleShape
  Row(
    modifier.navigationBarsPadding().padding(horizontal = 14.dp).padding(bottom = 8.dp)
      .fillMaxWidth().height(TAB_BAR_HEIGHT).frost(shape, extras).padding(horizontal = 6.dp)
      .selectableGroup(),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    for (t in Tab.entries) {
      val on = t == selected
      val colour = t.app?.let { mark(it) } ?: MaterialTheme.colorScheme.primary
      val lozenge by androidx.compose.animation.core.animateFloatAsState(if (on) 1f else 0f, fading(Motion.effectsFast()), label = "tab-on")
      Column(
        Modifier.weight(1f).height(54.dp).clip(CircleShape)
          .background(colour.copy(alpha = 0.13f * lozenge))
          .selectable(selected = on, role = Role.Tab, onClick = { onSelect(t) }),
        horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
      ) {
        Icon(
          painterResource(t.icon), contentDescription = null,
          tint = if (on) colour else MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(22.dp),
        )
        Spacer(Modifier.height(3.dp))
        Text(
          stringResource(t.label), style = MaterialTheme.typography.labelSmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
          color = if (on) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
        )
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
 * Home: the account, anything that needs the person, then one row per service in one group (the
 * ones that need the person first) and iCloud's storage. Each row says its own state in the same
 * few calm words (Up to date, Syncing, Will try again, Sign in again); nothing spins for the whole
 * screen. Sync is in the bar and on a pull. A row that says Sign in again opens sign-in.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
private fun Home(
  engine: uniffi.quince_mobile.AccountInterface, account: Account?, sync: SyncView, asked: Long,
  onSync: () -> Unit, onOpen: (Page) -> Unit, onTab: (Tab) -> Unit, onSignIn: () -> Unit,
) {
  val context = LocalContext.current
  val online = rememberOnline()
  // "2 minutes ago" stays true while Home is open: the time moves on each minute.
  val now by produceState(System.currentTimeMillis()) {
    while (true) { kotlinx.coroutines.delay(60_000); value = System.currentTimeMillis() }
  }
  val refreshing = asked > 0 && sync.busy
  // Home pulls down to sync (the same as its Sync button); the mark shows only for a sync asked
  // for here, until each service has answered.
  PullToRefresh(refreshing, onRefresh = onSync) {
    TitledList(
      title = stringResource(R.string.app_name),
      actions = {
        BarButton(R.drawable.ic_sync, stringResource(R.string.action_sync_now), onSync, enabled = account != null && !sync.busy && online)
        BarButton(R.drawable.ic_settings, stringResource(R.string.settings), { onOpen(Page.Settings) })
      },
    ) {
      // The account, as iOS's Settings opens with it: a tap opens Settings.
      item(key = "account") {
        InsetGroup {
          row {
            Box(Modifier.fillMaxWidth().clickable { onOpen(Page.Settings) }.padding(Space.x4)) {
              // Read again after each sync: the session (name, address) is open by then, and
              // Contacts brings the person's own card and its picture.
              AccountRow(engine, account, key = sync.last.values.maxOfOrNull { it?.at ?: 0L }, size = 56) {
                Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = MaterialTheme.colorScheme.outline, modifier = Modifier.size(18.dp))
              }
            }
          }
        }
      }
      item(key = "notices") {
        Column(Modifier.padding(horizontal = Space.page).padding(top = Space.x3), verticalArrangement = Arrangement.spacedBy(Space.x3)) {
          // Offline passes by itself: amber, with its own mark, never red.
          if (!online) StatusLine(stringResource(R.string.main_offline), Modifier.padding(horizontal = Space.x1), tone = Tone.Caution, icon = R.drawable.ic_cloud_off, maxLines = 3)
          val access = rememberAccess { given -> if (given) onSync() }
          if (!access.allowed) {
            AttentionBanner(stringResource(R.string.main_allow_access)) {
              SecondaryButton(stringResource(R.string.action_allow), access.ask)
            }
          }
          if (sync.held > 0 && !sync.busy) {
            AttentionBanner(pluralStringResource(R.plurals.main_held, sync.held, sync.held), tone = Tone.Caution) {
              SecondaryButton(stringResource(R.string.main_apply_them), {
                AUTHORITIES.forEach { Outcome.confirmMassRemoval(context, it) }
                onSync()
              })
            }
          }
          DataProtection(engine, sync.last, onApproved = onSync)
          // Changes iCloud didn't accept wait in Settings for the person to decide; said here once,
          // calmly, and read again after each sync.
          val notSent = rememberNotSent(engine, sync.last.values.maxOfOrNull { it?.at ?: 0L })
          if (notSent.isNotEmpty()) {
            AttentionBanner(pluralStringResource(R.plurals.main_not_sent, notSent.size, notSent.size), tone = Tone.Risk) {
              SecondaryButton(stringResource(R.string.main_review), { onOpen(Page.Settings) })
            }
          }
          UpdateNotice()
          // Phone makers' battery savers pause apps that aren't opened often, and a sync with them.
          // Said only when it has happened: nothing synced cleanly for two days, though Skykeep has
          // synced before, and not because Apple ended the session (Outcome.pausedByPhone).
          if (Outcome.pausedByPhone(sync.last.values, System.currentTimeMillis())) {
            val brand = android.os.Build.MANUFACTURER.replaceFirstChar { it.uppercase() }
            AttentionBanner(stringResource(R.string.main_battery_notice, brand), tone = Tone.Caution) {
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
        }
      }
      item(key = "services") {
        Spacer(Modifier.height(Space.x5))
        // Problems float up; otherwise the order people use them in.
        val shown = SERVICES.sortedBy { if (sync.last[it.authority].needsYou()) 0 else 1 }
        InsetGroup {
          for (s in shown) row {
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
        }
      }
      item(key = "drive") {
        Spacer(Modifier.height(Space.x5))
        DriveCard(engine, online) { onTab(Tab.Drive) }
      }
    }
  }
}

/**
 * Drive on Home: it has no sync of its own (folders are read as they're opened, files fetched as
 * they're used), so its card says how much of iCloud is used, the one number that matters here,
 * as a bar the way iCloud's own storage meter shows it.
 */
@Composable
private fun DriveCard(engine: uniffi.quince_mobile.AccountInterface, online: Boolean, onClick: () -> Unit) {
  val context = LocalContext.current
  // Asked again when the phone comes back online: offline, Apple can't say.
  val space by produceState<List<ULong>?>(null, online) {
    if (online) value = runCatching { kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { engine.driveSpace() } }.getOrNull()
  }
  InsetGroup {
    row {
      Column(Modifier.fillMaxWidth().clickable(onClick = onClick).semantics(mergeDescendants = true) {}.padding(Space.x4), verticalArrangement = Arrangement.spacedBy(Space.x3)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
          Image(painterResource(R.drawable.app_drive), contentDescription = null, modifier = Modifier.size(Marks.avatar))
          Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.app_drive), style = MaterialTheme.typography.titleMedium)
            // How much of iCloud is used, once Apple has said; nothing in its place before.
            space?.let { (used, total) ->
              Text(
                stringResource(
                  R.string.main_drive_used,
                  android.text.format.Formatter.formatShortFileSize(context, used.toLong()),
                  android.text.format.Formatter.formatShortFileSize(context, total.toLong()),
                ),
                style = MaterialTheme.typography.bodyMedium.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant,
              )
            }
          }
          Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = MaterialTheme.colorScheme.outline, modifier = Modifier.size(18.dp))
        }
        space?.let { (used, total) ->
          val fraction = if (total > 0u) (used.toDouble() / total.toDouble()).toFloat().coerceIn(0f, 1f) else 0f
          StorageBar(fraction, mark(Palette.App.Drive))
        }
      }
    }
  }
}

/** iCloud's storage meter: a rounded track, the used part filled, no stop mark. */
@Composable
internal fun StorageBar(fraction: Float, colour: Color) {
  val track = LocalExtras.current.fill
  Box(Modifier.fillMaxWidth().height(8.dp).clip(CircleShape).background(track)) {
    Box(Modifier.fillMaxWidth(fraction).height(8.dp).clip(CircleShape).background(colour))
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
  // Waiting on the person's approval is passing trouble; Apple holding the account is too.
  AttentionBanner(text, tone = Tone.Caution) {
    if (n.state !in setOf(
        uniffi.quince_mobile.DataState.WEB_ACCESS_OFF, uniffi.quince_mobile.DataState.TERMS, uniffi.quince_mobile.DataState.REPAIR,
      )
    ) {
      SecondaryButton(enabled = !asking, text = stringResource(if (asking) R.string.main_waiting_for_approval else R.string.main_approve_on_iphone), onClick = {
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
      })
    }
  }
}

/** One service's sync health, in the design's words, as one stop for TalkBack: a row of Home's group. */
@Composable
private fun Health(s: Service, last: Outcome.Last?, syncing: Boolean, firstRun: Boolean, now: Long, onClick: () -> Unit) {
  val colours = MaterialTheme.colorScheme
  val context = LocalContext.current
  val signIn = last?.asksSignIn() == true
  // Amber for what passes or waits on the person; red only where changes can't reach iCloud
  // until they act (Sign in again).
  val (status, tone) = when {
    syncing -> stringResource(R.string.main_syncing) to Tone.Calm
    last == null && firstRun -> stringResource(R.string.main_setting_up) to Tone.Calm
    last == null -> stringResource(R.string.main_not_synced_yet) to Tone.Calm
    // Advanced Data Protection: waiting on the person, not failing (the approval is above).
    last.paused -> stringResource(R.string.main_waiting_for_your_approval) to Tone.Caution
    last.ok -> stringResource(R.string.main_up_to_date, ago(context, last.at, now)) to Tone.Calm
    signIn -> stringResource(R.string.main_sign_in_again) to Tone.Risk
    else -> stringResource(R.string.main_will_try_again) to Tone.Caution
  }
  // A second line only for why a sync failed: the status above already says what is happening.
  val detail = when {
    last == null -> null
    last.ok || last.paused || signIn -> null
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
  Column(
    Modifier.fillMaxWidth().clickable(onClick = onClick).semantics(mergeDescendants = true) {}
      .padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 12.dp),
    verticalArrangement = Arrangement.spacedBy(8.dp),
  ) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
      Image(painterResource(s.icon), contentDescription = null, modifier = Modifier.size(Marks.avatar))
      Column(Modifier.weight(1f)) {
        Text(stringResource(s.name), style = MaterialTheme.typography.titleMedium)
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
          if (syncing) CircularProgressIndicator(Modifier.size(Space.x3), strokeWidth = 1.5.dp, color = colours.onSurfaceVariant)
          StatusLine(status, tone = tone)
        }
        counts?.let { Text(it, style = MaterialTheme.typography.bodySmall.tabular, color = colours.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis) }
      }
      Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = colours.outline, modifier = Modifier.size(18.dp))
    }
    detail?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = colours.onSurfaceVariant, modifier = Modifier.padding(start = 54.dp)) }
    if (last != null && last.onlyHere > 0) {
      val only = pluralStringResource(
        if (s.authority == ContactsContract.AUTHORITY) R.plurals.main_only_here_contacts else R.plurals.main_only_here_events,
        last.onlyHere, last.onlyHere,
      )
      Row(Modifier.padding(start = 54.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        // Only on this phone: data at risk, the one red line here.
        Icon(painterResource(R.drawable.ic_warning), contentDescription = null, tint = colours.error, modifier = Modifier.padding(top = 2.dp).size(14.dp))
        Text(
          last.why?.let { stringResource(R.string.main_sentences, only, it) } ?: only,
          style = MaterialTheme.typography.bodySmall, color = colours.error,
        )
      }
    }
  }
}

/** A page under Home's: its bar with back, its name large, then what it holds. */
@Composable
private fun SubPage(title: String, onBack: () -> Unit, content: androidx.compose.foundation.lazy.LazyListScope.() -> Unit) {
  androidx.activity.compose.BackHandler(onBack = onBack)
  TitledList(title = title, onBack = onBack, content = content)
}

/**
 * Home's Allow notice, on a page whose service has no access: Android refuses the page's reads
 * without it (the access can be taken back in the phone's settings at any time).
 */
private fun androidx.compose.foundation.lazy.LazyListScope.allowNotice(access: Access) = item(key = "allow") {
  AttentionBanner(stringResource(R.string.main_allow_access), Modifier.padding(horizontal = Space.page).padding(bottom = Space.group)) {
    SecondaryButton(stringResource(R.string.action_allow), access.ask)
  }
}

@Composable
private fun ContactsPage(account: Account?, onBack: () -> Unit) {
  val context = LocalContext.current
  val access = rememberAccess { given -> if (given) account?.let { syncNow(it) } }
  val allowed = ContactsContract.AUTHORITY in access.granted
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
  SubPage(stringResource(R.string.app_contacts), onBack) {
    if (!allowed) allowNotice(access)
    item {
      InsetGroup {
        if (allowed) row { SyncSwitch(account, ContactsContract.AUTHORITY, stringResource(R.string.main_sync_contacts), pluralStringResource(R.plurals.main_contacts_on_phone, count, count)) }
        row { ListRow(stringResource(R.string.main_open_contacts), titleColor = MaterialTheme.colorScheme.primary, chevron = true, onClick = { openApp(context, contacts = true) }) }
      }
      // Kept: a contact made in another account never reaches iCloud, and nothing else says so.
      GroupFooter(stringResource(R.string.main_contacts_new_account))
    }
  }
}

private data class PhoneCalendar(val id: Long, val name: String, val colour: Int, val visible: Boolean, val readOnly: Boolean)

@Composable
private fun CalendarPage(account: Account?, onBack: () -> Unit) {
  val context = LocalContext.current
  val access = rememberAccess { given -> if (given) account?.let { syncNow(it) } }
  val allowed = CalendarContract.AUTHORITY in access.granted
  val calendars = remember { mutableStateListOf<PhoneCalendar>() }
  // Only with access: without it Android throws.
  LaunchedEffect(account, allowed) {
    calendars.clear()
    if (!allowed) return@LaunchedEffect
    calendars += withContext(Dispatchers.IO) { account?.let { runCatching { phoneCalendars(context, it) }.getOrNull() } ?: emptyList() }
  }
  SubPage(stringResource(R.string.app_calendar), onBack) {
    if (!allowed) allowNotice(access)
    item {
      InsetGroup {
        if (allowed) row { SyncSwitch(account, CalendarContract.AUTHORITY, stringResource(R.string.main_sync_calendars)) }
        row { ListRow(stringResource(R.string.main_open_calendar), titleColor = MaterialTheme.colorScheme.primary, chevron = true, onClick = { openApp(context, contacts = false) }) }
      }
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
              showCalendar(context, account!!, k.id, on)
            },
          ) { Switch(checked = k.visible, onCheckedChange = null) }
        }
      }
    }
  }
}

/** Whether Android syncs this authority on its own (and on a change made on the phone). */
@Composable
private fun SyncSwitch(account: Account?, authority: String, title: String, detail: String? = null) {
  var on by remember { mutableStateOf(account?.let { ContentResolver.getSyncAutomatically(it, authority) } ?: false) }
  SwitchRow(title, on, detail = detail, enabled = account != null) { v ->
    on = v
    account?.let { ContentResolver.setSyncAutomatically(it, authority, v) }
  }
}

@Composable
private fun SettingsPage(engine: uniffi.quince_mobile.AccountInterface, account: Account?, onSignedOut: () -> Unit, onBack: () -> Unit, onReport: () -> Unit, onLicences: () -> Unit) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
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
  // Copies of photos kept where other apps see them (#590): off unless turned on.
  val keep = io.github.yashwanthkamireddi.skykeep.sync.KeepCopies
  var keepPhotos by remember { mutableStateOf(keep.on(context)) }
  // How many photos are kept so far, and whether the phone is too full to go on, read every few seconds while shown.
  val kept by androidx.compose.runtime.produceState<Pair<uniffi.quince_mobile.KCount?, Boolean>>(null to false, keepPhotos) {
    while (keepPhotos) {
      value = withContext(Dispatchers.IO) { runCatching { engine.keepPhotosCount() }.getOrNull() to keep.full(context) }
      kotlinx.coroutines.delay(5_000)
    }
    value = null to false
  }
  var cellular by remember { mutableStateOf(io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.mobileData(context)) }
  var charging by remember { mutableStateOf(io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.whileCharging(context)) }
  var every by remember { mutableLongStateOf(syncEvery(context)) }
  val choices = listOf(
    3_600L to R.string.main_every_hour, 3 * 3_600L to R.string.main_every_3_hours, 6 * 3_600L to R.string.main_every_6_hours,
    12 * 3_600L to R.string.main_every_12_hours, 86_400L to R.string.main_once_a_day,
  )
  val version = remember { runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }.getOrNull() }
  var leaving by remember { mutableStateOf(false) }
  var unsent by remember { mutableIntStateOf(0) }
  var working by remember { mutableStateOf(false) }
  var trouble by remember { mutableStateOf<String?>(null) }

  // Report a Problem's recording outlives its page, as on the desktop: said here, with Stop.
  var recording by remember { mutableStateOf(ProblemReport.recordingSince(context)) }
  androidx.compose.runtime.LaunchedEffect(recording) {
    while (recording != null) { kotlinx.coroutines.delay(15_000); recording = ProblemReport.recordingSince(context) }
  }

  SubPage(stringResource(R.string.settings), onBack) {
    recording?.let { since ->
      item(key = "recording") {
        val left = ((ProblemReport.RECORD_FOR_MS - (System.currentTimeMillis() - since)) / 60_000 + 1).toInt().coerceAtLeast(1)
        InsetGroup {
          row {
            ListRow(
              stringResource(R.string.report_recording),
              detail = pluralStringResource(R.plurals.report_minutes_left, left, left),
              trailing = { SecondaryButton(stringResource(R.string.report_stop), onClick = { ProblemReport.stopRecording(context); recording = null }) },
            )
          }
        }
        Spacer(Modifier.height(Space.group))
      }
    }
    item(key = "account") {
      InsetGroup { row { Box(Modifier.fillMaxWidth().padding(Space.x4)) { AccountRow(engine, account, size = 56) } } }
    }
    item(key = "photos") {
      GroupLabel(stringResource(R.string.app_photos))
      InsetGroup {
        row {
          // How many are still to go is the one line under it: live, and only while backing up.
          val n = left?.takeIf { backup && it > 0 }
          SwitchRow(
            stringResource(R.string.main_back_up_photos), backup,
            detail = n?.let { pluralStringResource(R.plurals.main_left_to_back_up, it, it) },
          ) { on ->
            if (on) askMedia.launch(media) else { backup = false; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.set(context, false) }
          }
        }
        if (backup) {
          if (!all) row { ListRow(stringResource(R.string.main_back_up_existing), titleColor = MaterialTheme.colorScheme.primary, onClick = { askAll = true }) }
          row { SwitchRow(stringResource(R.string.main_mobile_data), cellular) { cellular = it; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.setMobileData(context, it) } }
          row { SwitchRow(stringResource(R.string.main_while_charging), charging) { charging = it; io.github.yashwanthkamireddi.skykeep.sync.PhotoBackup.setWhileCharging(context, it) } }
        }
      }
    }
    item(key = "keep") {
      GroupLabel(stringResource(R.string.keep_section))
      InsetGroup {
        row {
          // How far the copies have got, or that the phone is too full to go on: live state only.
          val n = kept.first?.takeIf { keepPhotos && it.total > 0u }
          SwitchRow(
            stringResource(R.string.keep_photos), keepPhotos,
            detail = if (kept.second) stringResource(R.string.keep_full)
            else n?.let { pluralStringResource(R.plurals.keep_photos_progress, it.total.toInt(), it.kept.toInt(), it.total.toInt()) },
            detailTone = if (kept.second) Tone.Risk else Tone.Calm,
          ) {
            keepPhotos = it; keep.set(context, it)
          }
        }
      }
      // Kept: what a deleted copy or a deletion in iCloud does here is a choice's cost, said nowhere else.
      GroupFooter(stringResource(R.string.keep_footer))
    }
    item(key = "sync") {
      GroupLabel(stringResource(R.string.main_section_sync))
      InsetGroup(Modifier.selectableGroup()) {
        for ((seconds, label) in choices) row {
          Row(
            Modifier.fillMaxWidth().selectable(selected = every == seconds, role = Role.RadioButton, onClick = {
              every = seconds
              setSyncEvery(context, account, seconds)
            }).heightIn(min = Space.row).padding(horizontal = Space.x4),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Text(stringResource(label), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            // A tick beside the one chosen, as iOS marks a choice in a list.
            if (every == seconds) Icon(painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Space.x5))
          }
        }
      }
    }
    item(key = "not-sent") { NotSentSection(engine, account) }
    item(key = "privacy") {
      GroupLabel(stringResource(R.string.main_section_privacy))
      InsetGroup {
        row { Text(stringResource(R.string.main_privacy_body), style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(Space.x4)) }
      }
    }
    item(key = "about") {
      GroupLabel(stringResource(R.string.main_section_about))
      InsetGroup {
        row {
          Row(Modifier.padding(Space.x4), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
            Image(painterResource(R.drawable.skykeep_logo), contentDescription = null, modifier = Modifier.size(Space.row))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
              Text("Skykeep${version?.let { " $it" } ?: ""}", style = MaterialTheme.typography.titleMedium)
              UpdateRow()
            }
          }
          // The licence and that Skykeep isn't Apple's: what the app must say, not an explanation.
          Text(
            stringResource(R.string.main_about_body), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(start = Space.x4, end = Space.x4, bottom = 14.dp),
          )
        }
        row {
          ListRow(stringResource(R.string.main_source_code), chevron = true, onClick = {
            context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://github.com/YashwanthKamireddi/Skykeep")))
          })
        }
        row { ListRow(stringResource(R.string.report_title), chevron = true, onClick = onReport) }
        row { ListRow(stringResource(R.string.licences_title), chevron = true, onClick = onLicences) }
      }
    }
    item(key = "sign-out") {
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
                      io.github.yashwanthkamireddi.skykeep.widgets.WidgetUpdates.scheduleReminders(context)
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
