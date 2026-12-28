package io.github.yashwanthkamireddi.skykeep.ui.shell

import android.content.Context
import androidx.compose.animation.Crossfade
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.navigation3.runtime.NavBackStack
import androidx.navigation3.runtime.NavEntry
import androidx.navigation3.runtime.NavKey
import androidx.navigation3.runtime.rememberDecoratedNavEntries
import androidx.navigation3.runtime.rememberNavBackStack
import androidx.navigation3.runtime.rememberSaveableStateHolderNavEntryDecorator
import androidx.navigation3.ui.NavDisplay
import androidx.navigation3.scene.SinglePaneSceneStrategy
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.ui.drive.DrivePage
import io.github.yashwanthkamireddi.skykeep.ui.Kept
import io.github.yashwanthkamireddi.skykeep.ui.LicencesPage
import io.github.yashwanthkamireddi.skykeep.ui.NotesPage
import io.github.yashwanthkamireddi.skykeep.ui.RemindersPage
import io.github.yashwanthkamireddi.skykeep.ui.ReportPage
import io.github.yashwanthkamireddi.skykeep.ui.account.AboutPage
import io.github.yashwanthkamireddi.skykeep.ui.photos.Pictures
import io.github.yashwanthkamireddi.skykeep.ui.photos.PhotosCollectionsPage
import io.github.yashwanthkamireddi.skykeep.ui.photos.PhotosPage
import io.github.yashwanthkamireddi.skykeep.ui.account.AccountPage
import io.github.yashwanthkamireddi.skykeep.ui.account.FetchPage
import io.github.yashwanthkamireddi.skykeep.ui.account.NotSentPage
import io.github.yashwanthkamireddi.skykeep.ui.account.PhotosSettingsPage
import io.github.yashwanthkamireddi.skykeep.ui.account.PrivacyPage
import io.github.yashwanthkamireddi.skykeep.ui.account.ServicePage
import io.github.yashwanthkamireddi.skykeep.ui.search.SearchScreen
import io.github.yashwanthkamireddi.skykeep.ui.calendar.CalendarPage
import io.github.yashwanthkamireddi.skykeep.ui.contacts.ContactsPage
import androidx.activity.compose.BackHandler
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalFullScreen
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalTopTaps
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalUndo
import io.github.yashwanthkamireddi.skykeep.ui.kit.UndoCenter
import io.github.yashwanthkamireddi.skykeep.ui.kit.UndoSnackbar
import io.github.yashwanthkamireddi.skykeep.ui.phoneAccount
import io.github.yashwanthkamireddi.skykeep.ui.rememberAccess
import io.github.yashwanthkamireddi.skykeep.ui.rememberNotSent
import io.github.yashwanthkamireddi.skykeep.ui.rememberOnline
import io.github.yashwanthkamireddi.skykeep.ui.rememberProfile
import io.github.yashwanthkamireddi.skykeep.ui.rememberSyncView
import io.github.yashwanthkamireddi.skykeep.ui.syncIfStale
import io.github.yashwanthkamireddi.skykeep.ui.syncNow
import io.github.yashwanthkamireddi.skykeep.ui.theme.AppTheme
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading
import io.github.yashwanthkamireddi.skykeep.ui.theme.moving
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.quince_mobile.AccountInterface

/**
 * A page's way around its own tab: deeper ([push]) and back up from itself ([back]), on that
 * tab's back stack. Back from a page takes it and anything above it off, so a page that is
 * leaving (still drawn in a transition) can never take the one after it.
 */
@Stable
class Nav internal constructor(
  private val stack: MutableList<NavKey>,
  val key: Key,
  private val popped: (Key) -> Unit = {},
  private val replaced: (Key) -> Unit = {},
  private val tabs: (Tab) -> Unit,
) {
  /**
   * What this page opens, over it. A page with others already over it is a list with its detail
   * beside it (Panes.kt): what it opens takes their place, as another row tapped in an iPad's list
   * does; the same row again leaves them as they are.
   */
  fun push(to: Key) {
    val at = stack.lastIndexOf(key)
    if (at >= 0 && at < stack.lastIndex) {
      if (stack[at + 1] == to) return
      while (stack.size > at + 1) replaced(stack.removeAt(stack.lastIndex) as Key)
    }
    if (stack.lastOrNull() != to) stack.add(to)
  }
  fun back() {
    val at = stack.lastIndexOf(key)
    if (at > 0) {
      while (stack.size > at) stack.removeAt(stack.lastIndex)
      popped(key)
    }
  }
  /** This page gives its place to another (a card just made, in place of its editor). */
  fun become(to: Key) {
    val at = stack.lastIndexOf(key)
    if (at < 0) return
    while (stack.size > at + 1) stack.removeAt(stack.lastIndex)
    stack[at] = to
  }
  /** Another tab shown, as it was left. */
  fun show(tab: Tab) = tabs(tab)

  /** Back from this page and the [levels] − 1 pages under it (an event deleted in its editor closes its detail too). */
  fun backOut(levels: Int) {
    val at = stack.lastIndexOf(key) - (levels - 1)
    if (at > 0) {
      while (stack.size > at) stack.removeAt(stack.lastIndex)
      popped(key)
    }
  }
}

/**
 * Back from Contacts' root on a phone, where Contacts has no place on the bar: to the tab it was
 * opened from (Account's Contacts row). Null where Contacts is a tab of the rail.
 */
internal val LocalOffBarBack = androidx.compose.runtime.compositionLocalOf<(() -> Unit)?> { null }

/** The tab the app was last left on: it opens there again, as each iPhone app reopens where it was. */
private fun lastTab(context: Context): Tab =
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).getString("tab", null)
    ?.let { name -> Tab.entries.firstOrNull { it.name == name } } ?: Tab.Notes

private fun keepTab(context: Context, tab: Tab) =
  context.getSharedPreferences("settings", Context.MODE_PRIVATE).edit().putString("tab", tab.name).apply()

/** At or past this width (Material's medium window class) the tabs move to a rail at the side. */
private val RAIL_FROM = 600.dp

/**
 * Skykeep once set up: five apps on a floating bar (all six, Contacts too, on a wide window's
 * rail), each with its own back stack that keeps its place while another is shown, Search at the
 * bar's end (a place of its own, its results opening in their tabs, Back from one returning to
 * it), and the account behind the avatar on every tab's root. On a phone Contacts opens from
 * Account and from Search, Back from its root returning where it was opened from. Opens on the
 * tab last used; `start` sets it (the screenshot tests). `link` is a widget's, an alert's or a
 * shortcut's destination (DeepLink.kt).
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MainScreens(
  engine: AccountInterface,
  link: Link? = null,
  onLinkTaken: () -> Unit = {},
  start: Tab? = null,
  onSignedOut: () -> Unit,
) {
  val context = LocalContext.current
  val haptics = LocalHapticFeedback.current
  var tab by rememberSaveable { mutableStateOf(start ?: lastTab(context)) }
  LaunchedEffect(tab) { keepTab(context, tab) }
  // One back stack per tab, each saved with the screen (a rotation, the process let go).
  val stacks: Map<Tab, NavBackStack<NavKey>> = Tab.entries.associateWith { rememberNavBackStack(it.root) }
  // Search shown in place of the tabs; `searchAsk` changes each time it is opened (the keyboard
  // comes up); `fromSearch` is the page a result opened, Back from which returns to Search.
  var searching by rememberSaveable { mutableStateOf(false) }
  var searchAsk by remember { mutableLongStateOf(0L) }
  var fromSearch by remember { mutableStateOf<Pair<Tab, Key>?>(null) }
  // Tapping the tab shown, at its root: its list goes back to the top.
  val topTaps = remember { mutableStateMapOf<Tab, Int>() }
  val full = remember { mutableStateOf(false) }
  val hiddenOpen = remember { mutableStateOf(false) }
  // The tab Contacts was opened from, for its Back on a phone (Contacts has no place on the bar).
  var beforeContacts by rememberSaveable { mutableStateOf<Tab?>(null) }
  fun showTab(t: Tab) {
    if (t == Tab.Contacts && tab != Tab.Contacts) beforeContacts = tab.takeIf { it.onBar }
    tab = t
  }

  fun reset(t: Tab, to: List<Key>) {
    val stack = stacks.getValue(t)
    val old = stack.size
    stack.addAll(to)
    repeat(old) { stack.removeAt(0) }
  }
  fun select(t: Tab) {
    fromSearch = null
    if (searching) {
      haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
      searching = false
      tab = t
      return
    }
    if (t != tab) {
      haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
      showTab(t)
      return
    }
    // The tab shown tapped again: back to its root, and at the root, to the top (iOS and Material).
    val stack = stacks.getValue(t)
    if (stack.size > 1) reset(t, listOf(t.root)) else topTaps[t] = (topTaps[t] ?: 0) + 1
  }
  /** Search, at the bar's end: everything Skykeep holds, the keyboard up. */
  fun search() {
    if (!searching) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
    fromSearch = null
    searching = true
    searchAsk = System.nanoTime()
  }
  /** A search's result opened in its tab, on top of where that tab was. */
  fun openFound(t: Tab, k: Key) {
    searching = false
    showTab(t)
    stacks.getValue(t).let { if (it.lastOrNull() != k) it.add(k) }
    fromSearch = t to k
  }
  /** A page gone from a tab's stack: the one a search opened goes back to Search. */
  fun popped(t: Tab, k: Key) {
    if (fromSearch == t to k) {
      fromSearch = null
      searching = true
    }
  }
  /** A page another took the place of (a list's row tapped beside it): no way back to Search from it. */
  fun replaced(t: Tab, k: Key) {
    if (fromSearch == t to k) fromSearch = null
  }

  // A widget's, an alert's or a shortcut's destination: that tab, its stack made what was asked.
  LaunchedEffect(link?.id) {
    val l = link ?: return@LaunchedEffect
    val t = l.tab
    if (t == null) search() else {
      searching = false
      fromSearch = null
      tab = t
      reset(t, l.stack)
    }
    onLinkTaken()
  }

  // Photos' Hidden locks again whenever Photos is left or Skykeep leaves the screen: unlocking
  // holds for this sitting only, and Hidden (with a photo open in it) is taken off Photos' stack.
  fun lockHidden() {
    hiddenOpen.value = false
    val stack = stacks.getValue(Tab.Photos)
    val at = stack.indexOf(Key.PhotosPlace("hidden"))
    if (at > 0) while (stack.size > at) stack.removeAt(stack.lastIndex)
  }
  LaunchedEffect(tab) { if (tab != Tab.Photos) lockHidden() }
  val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
  DisposableEffect(lifecycle) {
    val watch = androidx.lifecycle.LifecycleEventObserver { _, event ->
      if (event == androidx.lifecycle.Lifecycle.Event.ON_STOP) lockHidden()
    }
    lifecycle.addObserver(watch)
    onDispose { lifecycle.removeObserver(watch) }
  }

  // What the tabs read, kept for them (Kept.kt) until these screens close; a sign-out empties it,
  // a rotation doesn't.
  val kept = androidx.lifecycle.viewmodel.compose.viewModel { Kept() }
  val activity = androidx.activity.compose.LocalActivity.current
  DisposableEffect(kept) {
    onDispose {
      if (activity?.isChangingConfigurations != true) {
        kept.states.clear()
        Pictures.forget()
      }
    }
  }
  // Coming to the screen: Notes, Reminders and Photos fetched from iCloud if their last sync is
  // more than a few minutes old (syncIfStale). The tabs themselves only read the phone's library,
  // so moving between them never starts a sync.
  androidx.lifecycle.compose.LifecycleStartEffect(Unit) {
    syncIfStale(context)
    onStopOrDispose {}
  }

  // How syncing and the account stand, gathered once for every screen (Shell).
  var asked by remember { mutableLongStateOf(0L) }
  val account = remember { phoneAccount(context) }
  val sync = rememberSyncView(account, asked)
  val online = rememberOnline()
  val lastAt = sync.last.values.maxOfOrNull { it?.at ?: 0L }
  // Advanced Data Protection's standing, from what the phone holds alone, read again whenever a sync says something new.
  val adp by produceState<uniffi.quince_mobile.DataAccessNow?>(null, sync.last) {
    value = withContext(Dispatchers.IO) { runCatching { engine.dataAccessStanding() }.getOrNull() }
  }
  val notSent = rememberNotSent(engine, lastAt)
  fun syncAll() { account?.let { asked = System.currentTimeMillis(); syncNow(it) } }
  val access = rememberAccess { given -> if (given) syncAll() }
  val profile = rememberProfile(engine, account, key = lastAt, size = 30)
  val shell = Shell(
    engine = engine, account = account, sync = sync, asked = asked, online = online, adp = adp, notSent = notSent,
    access = access, battery = Outcome.pausedByPhone(sync.last.values, System.currentTimeMillis()), profile = profile,
    avatarColours = MaterialTheme.colorScheme.primaryContainer to MaterialTheme.colorScheme.onPrimaryContainer,
    hiddenOpen = hiddenOpen, syncAll = ::syncAll, signIn = onSignedOut, signedOut = onSignedOut,
    push = { k -> stacks.getValue(tab).let { if (it.lastOrNull() != k) it.add(k) } },
    show = ::showTab,
  )

  // Each tab's pages, decorated to keep their state (scroll, search, what is typed) while another
  // page or tab is shown, or the window changes size; a page's state goes when it leaves its
  // stack. Each page says which pane it takes on a wide window, and how wide (Panes.kt).
  val keeps = Tab.entries.associateWith { rememberSaveableStateHolderNavEntryDecorator<NavKey>() }
  @Composable
  fun pages(widths: PaneWidths): Map<Tab, List<NavEntry<NavKey>>> = Tab.entries.associateWith { t ->
    val stack = stacks.getValue(t)
    val made = remember(stack.toList(), widths) {
      stack.map { k ->
        val key = k as Key
        val pane = paneOf(stack, key)
        NavEntry<NavKey>(k, metadata = paneMetadata(pane, widths)) {
          val nav = remember(stack, key) { Nav(stack, key, popped = { k -> popped(t, k) }, replaced = { k -> replaced(t, k) }) { showTab(it) } }
          val above = stack.getOrNull(stack.lastIndexOf(key) + 1) as? Key
          Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
            PaneFrame(pane, above) {
              val app = key.app()
              if (app != null) AppTheme(app) { Page(engine, key, nav) }
              else Page(engine, key, nav)
            }
          }
        }
      }
    }
    rememberDecoratedNavEntries(made, listOf(keeps.getValue(t)))
  }

  // Push and pop as the platform moves screens: the new one in from the trailing edge over the
  // one it leaves, which drifts a third and fades; back reverses it. Back with a swipe peeks: the
  // leaving page shrinks toward the edge it is swiped from while the one below waits underneath.
  val slide = moving(Motion.push<IntOffset>())
  val shrink = moving(Motion.spatialDefault<Float>())
  val fade = fading(Motion.effectsDefault<Float>())
  val nudge = with(LocalDensity.current) { 8.dp.roundToPx() }

  // Undo for what was just removed, over the bar of whichever page is shown (a note deleted in
  // its editor offers Undo on the folder it goes back to).
  val undo = remember { UndoCenter(io.github.yashwanthkamireddi.skykeep.sync.Work.scope) }

  CompositionLocalProvider(LocalFullScreen provides full, LocalShell provides shell, LocalUndo provides undo) {
    BoxWithConstraints(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
      val wide = maxWidth >= RAIL_FROM
      Row(Modifier.fillMaxSize()) {
        if (wide && !full.value) SkyRail(tab.takeUnless { searching }, onSelect = ::select, onSearch = ::search)
        BoxWithConstraints(Modifier.weight(1f).fillMaxSize()) {
          val (panes, parts) = rememberPanes()
          val entries = pages(paneWidths(maxWidth, parts, LocalDensity.current.fontScale))
          // What the floating bar covers at the foot (the bar, its margin, the gesture bar) and a
          // gap: every list pads its end by it (TitledList, the photo grid, a note), so its last
          // row scrolls fully clear of the bar and nothing is ever left under it.
          val nav = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
          // An event or a card being made or changed takes the whole page, as Android's editors do:
          // no tabs to leave by with it half written.
          val editing = !searching && stacks.getValue(tab).lastOrNull().let { it is Key.EventEdit || it is Key.ContactEdit }
          val barSpace = if (full.value || wide) 0.dp else BAR_HEIGHT + BAR_MARGIN + nav + 8.dp
          // Contacts on a phone: its root's Back returns to where it was opened from.
          val offBar = if (!wide && tab == Tab.Contacts) ({ showTab(beforeContacts ?: Tab.Notes) }) else null
          BackHandler(enabled = offBar != null && !searching && stacks.getValue(Tab.Contacts).size == 1) { offBar?.invoke() }
          CompositionLocalProvider(LocalBottomBar provides barSpace, LocalOffBarBack provides offBar) {
            // Tabs change in place with a short fade, each back where it was left; Search (null)
            // in place of them.
            Crossfade(tab.takeUnless { searching }, animationSpec = fading(Motion.effectsDefault()), label = "tab") { shown ->
              if (shown == null) {
                BackHandler { searching = false }
                SearchScreen(engine, searchAsk, ::openFound)
                return@Crossfade
              }
              CompositionLocalProvider(LocalTopTaps provides (topTaps[shown] ?: 0)) {
                val stack = stacks.getValue(shown)
                NavDisplay(
                  entries = entries.getValue(shown),
                  // List and detail side by side where the window is wide enough; pushed pages otherwise.
                  sceneStrategies = listOf(panes, SinglePaneSceneStrategy()),
                  onBack = { if (stack.size > 1) popped(shown, stack.removeAt(stack.lastIndex) as Key) },
                  transitionSpec = {
                    (slideInHorizontally(slide) { it } + fadeIn(fade, 0.6f)) togetherWith (slideOutHorizontally(slide) { -it / 3 } + fadeOut(fade, 0.4f))
                  },
                  popTransitionSpec = {
                    (slideInHorizontally(slide) { -it / 3 } + fadeIn(fade, 0.4f)) togetherWith (slideOutHorizontally(slide) { it } + fadeOut(fade, 0.6f))
                  },
                  predictivePopTransitionSpec = { edge ->
                    // edge 0: swiped from the left; the page moves the way the finger does.
                    EnterTransition.None togetherWith
                      (scaleOut(shrink, 0.9f) + slideOutHorizontally(slide) { if (edge == 0) nudge else -nudge } + fadeOut(fade))
                  },
                )
              }
            }
          }
          // The bar steps aside for the keyboard and anything full screen (the photo viewer).
          if (!wide && !full.value && !editing && !WindowInsets.isImeVisible) {
            // Under the bar, the page fades into its own background, so rows passing behind the
            // bar never show in the gaps around it or over the gesture bar.
            val page = MaterialTheme.colorScheme.background
            Box(
              Modifier.align(Alignment.BottomCenter).fillMaxWidth().height(BAR_HEIGHT + BAR_MARGIN + nav + 16.dp)
                .background(androidx.compose.ui.graphics.Brush.verticalGradient(0f to page.copy(alpha = 0f), 0.3f to page.copy(alpha = 0.96f), 0.5f to page, 1f to page)),
            )
            SkyNavBar(tab.takeUnless { searching }, Modifier.align(Alignment.BottomCenter), onSelect = ::select, onSearch = ::search)
          }
          UndoSnackbar(undo, Modifier.align(Alignment.BottomCenter).imePadding().padding(bottom = barSpace))
        }
      }
    }
  }
}

/** The page for a key: each app's own screens, then the Account pages. */
@Composable
private fun Page(engine: AccountInterface, key: Key, nav: Nav) {
  when (key) {
    Key.NotesHome, is Key.NotesFolder, is Key.Note -> NotesPage(engine, key, nav)
    Key.RemindersHome, is Key.RemindersList -> RemindersPage(engine, key, nav)
    Key.PhotosHome, is Key.PhotosPlace -> PhotosPage(engine, key, nav)
    Key.PhotosCollections -> PhotosCollectionsPage(engine, nav)
    Key.DriveHome, is Key.DriveFolder -> DrivePage(engine, key, nav)
    Key.CalendarHome, is Key.CalendarEvent -> CalendarPage(engine, key, nav)
    // The bar is away while one is open; only this page takes its room, so what is under it is
    // where it was when it closes.
    is Key.EventEdit, is Key.ContactEdit -> {
      val foot = if (LocalBottomBar.current > 0.dp) WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() else 0.dp
      CompositionLocalProvider(LocalBottomBar provides foot) { if (key is Key.ContactEdit) ContactsPage(key, nav) else CalendarPage(engine, key, nav) }
    }
    Key.ContactsHome, is Key.Contact -> ContactsPage(key, nav)
    Key.Account -> AccountPage(nav)
    is Key.Service -> ServicePage(key.authority, nav)
    Key.PhotosSettings -> PhotosSettingsPage(nav)
    Key.Fetch -> FetchPage(nav)
    Key.NotSent -> NotSentPage(nav)
    Key.Privacy -> PrivacyPage(nav)
    Key.About -> AboutPage(nav)
    Key.Licences -> LicencesPage(onBack = nav::back)
    Key.Report -> ReportPage(onBack = nav::back)
  }
}
