package io.github.yashwanthkamireddi.skykeep.ui

import android.accounts.Account
import android.content.ContentResolver
import android.content.Context
import android.os.Bundle
import android.provider.CalendarContract
import android.provider.ContactsContract
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import io.github.yashwanthkamireddi.skykeep.sync.Outcome
import io.github.yashwanthkamireddi.skykeep.sync.SyncWork

/** Every service the account syncs: Contacts, Calendar, Reminders, Notes and Photos. */
val AUTHORITIES = listOf(ContactsContract.AUTHORITY, CalendarContract.AUTHORITY, io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY, io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY, io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY)

/** The Skykeep account on this phone, once the first sync has made it. */
fun phoneAccount(context: Context): Account? = io.github.yashwanthkamireddi.skykeep.sync.currentAccount(context)

/** The services that sync on this phone now: Contacts and Calendar only once they have access. */
fun syncedHere(account: Account): List<String> = AUTHORITIES.filter { ContentResolver.getIsSyncable(account, it) > 0 }

/** Android asked to sync now — the adapters are the one place a sync runs. */
fun syncNow(account: Account) {
  val now = Bundle().apply {
    putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
    putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
  }
  for (authority in AUTHORITIES) ContentResolver.requestSync(account, authority, now)
}

/** One service's sync, now: a change sent again from Settings goes at once. */
fun syncOne(account: Account, authority: String) {
  val now = Bundle().apply {
    putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
    putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
  }
  ContentResolver.requestSync(account, authority, now)
}

/** What the screens show about syncing, as it is now: a new one for each change, never changed in place. */
@Immutable
data class SyncView(
  /** A sync is running, or one asked for here hasn't answered yet. */
  val busy: Boolean,
  /** Each authority's last outcome, if it has synced at all. */
  val last: Map<String, Outcome.Last?>,
  /** Changes held by the circuit breaker, waiting for the person to confirm. */
  val held: Int,
  /** The authorities Android is syncing at this moment. */
  val active: Set<String> = emptySet(),
)

/**
 * The sync state, kept current: told by Android when a sync starts or stops, and by the adapters
 * when one finishes. `asked` is when a sync was last asked for here: busy until each authority
 * has answered since, or two minutes pass (never stuck on an answer that doesn't come).
 */
@Composable
fun rememberSyncView(account: Account?, asked: Long): SyncView {
  val context = LocalContext.current
  // Syncing on the interval runs as WorkManager work, which Android's sync status doesn't see:
  // the services whose sync work is running, as WorkManager says.
  var working by remember { mutableStateOf(emptySet<String>()) }
  fun read(): SyncView {
    val last = AUTHORITIES.associateWith { Outcome.last(context, it) }
    // A service that doesn't sync here (Contacts or Calendar without access) never answers.
    val due = account?.let { syncedHere(it) } ?: AUTHORITIES
    val waiting = asked > 0 && System.currentTimeMillis() - asked < 120_000 &&
      due.any { (last[it]?.at ?: 0) < asked }
    val active = if (account == null) emptySet() else AUTHORITIES.filter { ContentResolver.isSyncActive(account, it) || it in working }.toSet()
    return SyncView(waiting || active.isNotEmpty(), last, AUTHORITIES.sumOf { Outcome.held(context, it) }, active)
  }
  var view by remember(account, asked) { mutableStateOf(read()) }
  androidx.compose.runtime.LaunchedEffect(Unit) {
    androidx.work.WorkManager.getInstance(context).getWorkInfosByTagFlow(SyncWork.SYNCING).collect { infos ->
      working = infos.filter { it.state == androidx.work.WorkInfo.State.RUNNING }
        .flatMap { info -> AUTHORITIES.filter { SyncWork.authorityTag(it) in info.tags } }.toSet()
      view = read()
    }
  }
  DisposableEffect(account, asked) {
    val handle = ContentResolver.addStatusChangeListener(ContentResolver.SYNC_OBSERVER_TYPE_ACTIVE) {
      android.os.Handler(android.os.Looper.getMainLooper()).post { view = read() }
    }
    val unwatch = Outcome.watch(context) { view = read() }
    val tick = android.os.Handler(android.os.Looper.getMainLooper())
    // The two-minute limit on waiting passes with no event to say so.
    val check = object : Runnable {
      override fun run() { view = read(); if (asked > 0) tick.postDelayed(this, 5_000) }
    }
    tick.postDelayed(check, 5_000)
    onDispose {
      ContentResolver.removeStatusChangeListener(handle)
      unwatch()
      tick.removeCallbacks(check)
    }
  }
  return view
}

/**
 * How long a service's last sync counts as fresh: coming back to Skykeep within it fetches
 * nothing. Long enough that switching apps for a moment costs no radio, short enough that what
 * changed on the iPhone meanwhile is there by the time the person looks.
 */
internal const val FRESH_FOR = 5 * 60_000L

/**
 * Which of `services` are due a sync on coming to the screen: those not synced in the last
 * [FRESH_FOR] (or never, or "later" than now after the clock was set back), and not syncing or
 * waiting to already. `lastAt` is when each last sync ended (Outcome).
 */
internal fun dueForSync(services: List<String>, lastAt: (String) -> Long?, busy: (String) -> Boolean, now: Long): List<String> =
  services.filter { s ->
    val last = lastAt(s)
    !busy(s) && (last == null || last > now || now - last > FRESH_FOR)
  }

/**
 * Skykeep came to the screen: Notes, Reminders and Photos (the apps it shows itself) fetched from
 * iCloud if due ([dueForSync]). Only the services the account syncs on its own, as the periodic
 * sync decides it; one the person turned off stays off. Contacts and Calendar are the phone's own
 * apps' and keep their schedule. Read and asked off the main thread (Android's sync settings are
 * calls to the system).
 */
fun syncIfStale(context: Context) {
  val app = context.applicationContext
  io.github.yashwanthkamireddi.skykeep.sync.Work.scope.launch {
    val account = phoneAccount(app) ?: return@launch
    val shown = listOf(
      io.github.yashwanthkamireddi.skykeep.sync.NOTES_AUTHORITY,
      io.github.yashwanthkamireddi.skykeep.sync.REMINDERS_AUTHORITY,
      io.github.yashwanthkamireddi.skykeep.sync.PHOTOS_AUTHORITY,
    ).filter {
      ContentResolver.getMasterSyncAutomatically() && ContentResolver.getSyncAutomatically(account, it) &&
        ContentResolver.getIsSyncable(account, it) > 0
    }
    val due = dueForSync(
      shown,
      lastAt = { Outcome.last(app, it)?.at },
      busy = { ContentResolver.isSyncActive(account, it) || ContentResolver.isSyncPending(account, it) },
      now = System.currentTimeMillis(),
    )
    for (authority in due) syncOne(account, authority)
  }
}

/**
 * A tab's root pulls down to sync its service now, as Home pulls to sync them all; a tab shown
 * never syncs by itself (syncIfStale does, on coming to the screen). The indicator
 * shows until that service has answered, while Android says it is syncing; offline (nothing
 * starts) it lets go after a moment, and after two minutes whatever happens.
 */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun PullToSync(authority: String?, content: @Composable BoxScope.() -> Unit) {
  // None: a screen below the root, which doesn't pull.
  if (authority == null) { androidx.compose.foundation.layout.Box(Modifier.fillMaxSize(), content = content); return }
  val context = LocalContext.current
  val account = remember { phoneAccount(context) }
  var asked by remember { mutableLongStateOf(0L) }
  val sync = rememberSyncView(account, asked)
  // 1: just pulled, before Android says the sync started; 2: watching it run; 0: idle or given up.
  var phase by remember { mutableIntStateOf(0) }
  LaunchedEffect(asked) {
    if (asked == 0L) return@LaunchedEffect
    phase = 1; delay(3_000); phase = 2; delay(117_000); phase = 0
  }
  val answered = (sync.last[authority]?.at ?: 0L) >= asked
  val refreshing = phase != 0 && !answered && (phase == 1 || authority in sync.active)
  val pull = androidx.compose.material3.pulltorefresh.rememberPullToRefreshState()
  androidx.compose.material3.pulltorefresh.PullToRefreshBox(
    isRefreshing = refreshing,
    onRefresh = { account?.let { asked = System.currentTimeMillis(); syncOne(it, authority) } },
    state = pull,
    modifier = Modifier.fillMaxSize(),
    indicator = {
      androidx.compose.material3.pulltorefresh.PullToRefreshDefaults.Indicator(
        state = pull, isRefreshing = refreshing,
        modifier = Modifier.align(Alignment.TopCenter).statusBarsPadding().padding(top = Space.bar),
      )
    },
    content = content,
  )
}
