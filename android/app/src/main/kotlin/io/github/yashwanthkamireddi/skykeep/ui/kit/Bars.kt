package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarColors
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.TopAppBarScrollBehavior
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space

/**
 * A bar's colours: the page's own background at rest, so the large title sits on the grouped
 * background like the content under it; the desktop's frost tone, made solid, once the bar has
 * collapsed over content scrolling beneath, so no row ever shows through the bar.
 */
@Composable
private fun barColours(): TopAppBarColors = TopAppBarDefaults.topAppBarColors(
  containerColor = MaterialTheme.colorScheme.background,
  scrolledContainerColor = LocalExtras.current.frost.copy(alpha = 1f),
  navigationIconContentColor = MaterialTheme.colorScheme.onSurface,
  titleContentColor = MaterialTheme.colorScheme.onBackground,
  actionIconContentColor = MaterialTheme.colorScheme.onSurface,
)

/**
 * Back, as Android draws it: the system's arrow (mirrored for right-to-left), named Back for
 * TalkBack, in place of iOS's "‹ Folders". [icon] and [label] change it where leaving is a cancel
 * (a selection's close).
 */
@Composable
private fun BackButton(onBack: () -> Unit, icon: Int = R.drawable.ic_back, label: String? = null) {
  IconButton(onClick = onBack) {
    Icon(painterResource(icon), contentDescription = label ?: stringResource(R.string.action_back), modifier = Modifier.size(Marks.icon))
  }
}

/**
 * A page's large title header: Material 3's large bar, the name large at the top of the page and
 * collapsing into the bar as the list scrolls (it follows a fling, and comes back once the list is
 * at its top again), start-aligned as Android sets titles. [status] is the one line of live state
 * under the large name (a count, a span of dates), never an explanation; the collapsed bar keeps
 * the name alone, as iOS's does. [titleColor] and [titleLeading] draw a list's name in its own
 * colour, or beside its mark.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LargeTopBar(
  title: String,
  scrollBehavior: TopAppBarScrollBehavior,
  status: String? = null,
  statusTone: Tone = Tone.Calm,
  titleColor: Color = Color.Unspecified,
  titleLeading: (@Composable () -> Unit)? = null,
  onBack: (() -> Unit)? = null,
  backIcon: Int = R.drawable.ic_back,
  backLabel: String? = null,
  actions: @Composable RowScope.() -> Unit = {},
  statusAction: StatusAction? = null,
) {
  val type = MaterialTheme.typography
  // Tall enough for the title and its status at the person's font size (sp scale non-linearly
  // to 200%): Material's fixed height would cut the words off at the largest sizes.
  val needed = with(LocalDensity.current) {
    TopAppBarDefaults.LargeAppBarCollapsedHeight + type.headlineLarge.lineHeight.toDp() +
      (if (status != null) type.bodyMedium.lineHeight.toDp() else 0.dp) + Space.x6
  }
  LargeTopAppBar(
    title = {
      // The bar draws this twice, large in its lower row and small in the collapsed one, each in
      // the style it provides; the large one is set in the large-title style (32/40 Bold) and
      // carries the status under it.
      val large = LocalTextStyle.current.fontSize > type.titleLarge.fontSize
      Column {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Space.x3)) {
          titleLeading?.invoke()
          Text(
            title, color = titleColor, maxLines = 1, overflow = TextOverflow.Ellipsis,
            style = if (large) type.headlineLarge else LocalTextStyle.current,
            modifier = Modifier.semantics { heading() },
          )
        }
        if (large && status != null) StatusLine(status, tone = statusTone, maxLines = 1, action = statusAction)
      }
    },
    expandedHeight = maxOf(TopAppBarDefaults.LargeAppBarExpandedHeight, needed),
    navigationIcon = { if (onBack != null && !LocalBeside.current) BackButton(onBack, backIcon, backLabel) },
    actions = actions,
    colors = barColours(),
    scrollBehavior = scrollBehavior,
  )
}

/**
 * A pushed page's bar with no large title of its own (an open note): back (none beside its list,
 * [LocalBeside]), then its actions, the title small if it has one. Stays put; the page scrolls
 * under nothing.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PushedTopBar(
  title: String,
  onBack: () -> Unit,
  backLabel: String? = null,
  backIcon: Int = R.drawable.ic_back,
  /** A cancel (an editor's ✕): shown beside the list too, as it leaves without saving. */
  cancel: Boolean = false,
  actions: @Composable RowScope.() -> Unit = {},
) {
  TopAppBar(
    title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
    navigationIcon = { if (cancel || !LocalBeside.current) BackButton(onBack, backIcon, backLabel) },
    actions = actions,
    colors = barColours(),
  )
}

/**
 * An icon action in a bar: the glyph alone, 48 to touch, as Material's bars draw them (no disc
 * behind it; discs are kept for controls over a photo). Named for TalkBack.
 */
@Composable
fun BarButton(icon: Int, label: String, onClick: () -> Unit, tint: Color = MaterialTheme.colorScheme.onSurface, enabled: Boolean = true) {
  IconButton(onClick = onClick, enabled = enabled, colors = IconButtonDefaults.iconButtonColors(contentColor = tint)) {
    Icon(painterResource(icon), contentDescription = label, modifier = Modifier.size(Marks.icon))
  }
}

/** A bar's word button (Done, Show Completed): the accent, semibold, no fill. */
@Composable
fun BarText(text: String, onClick: () -> Unit, color: Color = MaterialTheme.colorScheme.primary, enabled: Boolean = true) {
  TextButton(onClick = onClick, enabled = enabled, contentPadding = PaddingValues(horizontal = Space.x3)) {
    Text(text, style = MaterialTheme.typography.labelLarge, color = if (enabled) color else color.copy(alpha = 0.38f))
  }
}

/**
 * A whole page of the common kind: the [LargeTopBar] over content that scrolls beneath it. The
 * content gets the bar's height as its top padding, and is drawn under the bar so it can scroll
 * there. A [PullToRefresh] around the page shows its mark here, just under the bar. [footer]
 * floats over the foot of the page (a quick-add field).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TitledPage(
  title: String,
  modifier: Modifier = Modifier,
  status: String? = null,
  statusTone: Tone = Tone.Calm,
  titleColor: Color = Color.Unspecified,
  titleLeading: (@Composable () -> Unit)? = null,
  onBack: (() -> Unit)? = null,
  backIcon: Int = R.drawable.ic_back,
  backLabel: String? = null,
  actions: @Composable RowScope.() -> Unit = {},
  footer: @Composable BoxScope.() -> Unit = {},
  statusAction: StatusAction? = null,
  content: @Composable (PaddingValues) -> Unit,
) {
  val scroll = TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
  // The tab tapped again at its root: the large title comes back down with the list.
  OnTopTap { scroll.state.heightOffset = 0f; scroll.state.contentOffset = 0f }
  val pull = LocalPull.current
  Box(modifier.fillMaxSize()) {
    Scaffold(
      modifier = Modifier.fillMaxSize().nestedScroll(scroll.nestedScrollConnection),
      topBar = { LargeTopBar(title, scroll, status, statusTone, titleColor, titleLeading, onBack, backIcon, backLabel, actions, statusAction) },
      containerColor = Color.Transparent,
      contentWindowInsets = WindowInsets(0),
    ) { inner ->
      // The pull is this page's: a page pushed inside it has its own.
      CompositionLocalProvider(LocalPull provides null) {
        Box(Modifier.fillMaxSize()) {
          content(inner)
          pull?.let { PullMark(it, Modifier.align(Alignment.TopCenter).padding(top = inner.calculateTopPadding())) }
        }
      }
    }
    footer()
  }
}

/**
 * [TitledPage] over a list: the list pads its top for the bar and its foot for the tab bar (and
 * [bottomExtra] for anything floating over its end).
 */
@Composable
fun TitledList(
  title: String,
  status: String? = null,
  statusTone: Tone = Tone.Calm,
  titleColor: Color = Color.Unspecified,
  titleLeading: (@Composable () -> Unit)? = null,
  onBack: (() -> Unit)? = null,
  actions: @Composable RowScope.() -> Unit = {},
  state: LazyListState = rememberLazyListState(),
  bottomExtra: Dp = 0.dp,
  footer: @Composable BoxScope.() -> Unit = {},
  statusAction: StatusAction? = null,
  content: LazyListScope.() -> Unit,
) {
  OnTopTap { state.animateScrollToItem(0) }
  TitledPage(
    title, status = status, statusTone = statusTone, titleColor = titleColor, titleLeading = titleLeading,
    onBack = onBack, actions = actions, footer = footer, statusAction = statusAction,
  ) { inner ->
    LazyColumn(
      Modifier.fillMaxSize(), state = state,
      contentPadding = PaddingValues(top = inner.calculateTopPadding() + Space.x2, bottom = LocalBottomBar.current + bottomExtra + Space.x6),
      content = content,
    )
  }
}

/**
 * Runs [act] each time the tab shown is tapped again at its root ([LocalTopTaps]); never for the
 * taps counted before this page was drawn.
 */
@Composable
fun OnTopTap(act: suspend () -> Unit) {
  val taps = LocalTopTaps.current
  val seen = remember { intArrayOf(taps) }
  LaunchedEffect(taps) {
    if (taps != seen[0]) { seen[0] = taps; act() }
  }
}
