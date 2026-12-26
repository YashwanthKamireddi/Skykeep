package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshState
import androidx.compose.material3.pulltorefresh.pullToRefresh
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.ui.phoneAccount
import io.github.yashwanthkamireddi.skykeep.ui.rememberSyncView
import io.github.yashwanthkamireddi.skykeep.ui.syncOne
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import kotlinx.coroutines.delay

/**
 * Nothing to show: a mark in a soft disc and one sentence in Apple's words ("No Notes"), centred
 * in the space, plus at most one [action]. No line explaining why. Calm; never an error colour.
 */
@Composable
fun EmptyState(
  icon: Int,
  text: String,
  modifier: Modifier = Modifier,
  tint: Color = MaterialTheme.colorScheme.primary,
  action: (@Composable () -> Unit)? = null,
) {
  Column(
    modifier.fillMaxWidth().padding(horizontal = Space.x10, vertical = 56.dp),
    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(Space.x4),
  ) {
    Box(Modifier.size(72.dp).background(tint.copy(alpha = 0.12f), CircleShape), contentAlignment = Alignment.Center) {
      Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(Space.x8))
    }
    Text(text, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    action?.invoke()
  }
}

/**
 * Still reading: a small spinner, shown only once the wait has lasted long enough to notice (a
 * library read from the phone usually lands before it would draw, and a mark that flashes for a
 * frame only looks like a fault). No skeleton screens, for the same reason.
 */
@Composable
fun Loading(modifier: Modifier = Modifier) {
  var late by remember { mutableStateOf(false) }
  LaunchedEffect(Unit) { delay(400); late = true }
  Box(modifier.fillMaxWidth().padding(vertical = 64.dp), contentAlignment = Alignment.Center) {
    if (late) CircularProgressIndicator(Modifier.size(Space.x6), strokeWidth = 2.5.dp, color = MaterialTheme.colorScheme.onSurfaceVariant)
  }
}

/** A pull under way: its state and whether the work it started is still going. */
@OptIn(ExperimentalMaterial3Api::class)
class Pull internal constructor(val state: PullToRefreshState, val refreshing: Boolean)

/** The pull of the page around, for [TitledPage] to show its mark just under the bar. */
internal val LocalPull = staticCompositionLocalOf<Pull?> { null }

/** The pull's mark: Material's pull-to-refresh indicator. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PullMark(pull: Pull, modifier: Modifier) {
  PullToRefreshDefaults.Indicator(state = pull.state, isRefreshing = pull.refreshing, modifier = modifier)
}

/**
 * A page that pulls down to refresh. Wraps the page from outside its bar, so a pull at the top
 * first lets the large title come back down and only then pulls; the mark itself is drawn by the
 * [TitledPage] inside, under its bar.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PullToRefresh(refreshing: Boolean, onRefresh: () -> Unit, content: @Composable BoxScope.() -> Unit) {
  val state = rememberPullToRefreshState()
  Box(Modifier.fillMaxSize().pullToRefresh(refreshing, state, onRefresh = onRefresh)) {
    CompositionLocalProvider(LocalPull provides Pull(state, refreshing)) { content() }
  }
}

/**
 * A tab's root pulls down to sync its service now, as Account pulls to sync them all; a tab shown
 * never syncs by itself (syncIfStale does, on coming to the screen). The mark shows until that
 * service has answered, while Android says it is syncing; offline (nothing starts) it lets go
 * after a moment, and after two minutes whatever happens. No [authority]: a page below the root,
 * which doesn't pull.
 */
@Composable
fun PullToSync(authority: String?, content: @Composable BoxScope.() -> Unit) {
  if (authority == null) { Box(Modifier.fillMaxSize(), content = content); return }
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
  // Switched off in Account, the app doesn't sync: the pull lets go and nothing is fetched.
  PullToRefresh(refreshing, onRefresh = {
    if (authority !in sync.off) account?.let { asked = System.currentTimeMillis(); syncOne(it, authority) }
  }, content = content)
}
