package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.reducedMotion

/*
 * Skykeep's phone kit: the few parts every screen is built from, so the same thing looks the
 * same everywhere (the desktop's rule). The structure is Apple's (large titles that collapse into
 * the bar, inset groups on a grouped background, a floating tab bar), drawn with Android's own
 * insets, back and touch sizes.
 */

/** The spacing scale: page margins, the gap between groups, a row's least height. */
object Space {
  val page = 16.dp
  val group = 28.dp
  val row = 52.dp
  val bar = 56.dp
}

/** How much the floating tab bar covers at the foot of a screen: a list pads its end by it. */
val LocalBottomBar = compositionLocalOf { 0.dp }

/** How far a list has scrolled past its large title: 0 at the top, 1 once it is under the bar. */
@Composable
fun rememberCollapse(state: LazyListState): () -> Float {
  val f by remember(state) {
    derivedStateOf {
      if (state.firstVisibleItemIndex > 0) 1f
      else (state.firstVisibleItemScrollOffset / 120f).coerceIn(0f, 1f)
    }
  }
  return { f }
}

/** The same for a grid (Photos). */
@Composable
fun rememberCollapse(state: LazyGridState): () -> Float {
  val f by remember(state) {
    derivedStateOf {
      if (state.firstVisibleItemIndex > 0) 1f
      else (state.firstVisibleItemScrollOffset / 120f).coerceIn(0f, 1f)
    }
  }
  return { f }
}

/**
 * A screen's bar: back on the left, actions on the right, and the screen's name small in the
 * middle once its large title has scrolled under. Clear at the top; frosted with a hairline once
 * content runs beneath it (the desktop's frost, nearly opaque, never a live blur). Draws under
 * the status bar, edge to edge.
 */
@Composable
fun TopBar(
  title: String,
  collapse: () -> Float,
  onBack: (() -> Unit)? = null,
  backLabel: String? = null,
  alwaysTitled: Boolean = false,
  actions: @Composable RowScope.() -> Unit = {},
) {
  val extras = LocalExtras.current
  val shown by animateFloatAsState(if (alwaysTitled || collapse() > 0.85f) 1f else 0f, motion(Motion.effect()), label = "bar-title")
  val frosted by animateFloatAsState(if (collapse() > 0.02f) 1f else 0f, motion(Motion.effect()), label = "bar-frost")
  Box(
    Modifier.fillMaxWidth()
      .drawBehind {
        if (frosted > 0f) {
          drawRect(extras.frost.copy(alpha = extras.frost.alpha * frosted))
          drawLine(extras.separator.copy(alpha = extras.separator.alpha * frosted), Offset(0f, size.height), Offset(size.width, size.height), 1f)
        }
      }
      .windowInsetsPadding(WindowInsets.statusBars)
      .height(Space.bar),
  ) {
    Row(Modifier.align(Alignment.CenterStart).padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
      if (onBack != null) BarButton(R.drawable.ic_back, backLabel ?: "", onBack, tint = MaterialTheme.colorScheme.primary)
    }
    Text(
      title, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
      modifier = Modifier.align(Alignment.Center).padding(horizontal = 104.dp).graphicsLayer { alpha = shown },
    )
    Row(
      Modifier.align(Alignment.CenterEnd).padding(end = 8.dp),
      verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp), content = actions,
    )
  }
}

/**
 * A round control in a bar: the glyph on a quiet disc, 40 drawn and 48 to touch, as the
 * desktop's toolbar capsules and iOS's bar buttons. Named for TalkBack.
 */
@Composable
fun BarButton(icon: Int, label: String, onClick: () -> Unit, tint: Color = MaterialTheme.colorScheme.onSurface, enabled: Boolean = true) {
  val extras = LocalExtras.current
  Box(
    Modifier.size(48.dp).clip(CircleShape).clickable(enabled = enabled, onClick = onClick, role = androidx.compose.ui.semantics.Role.Button)
      .semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
  ) {
    Box(Modifier.size(40.dp).background(extras.fill, CircleShape), contentAlignment = Alignment.Center) {
      Icon(painterResource(icon), contentDescription = null, tint = if (enabled) tint else tint.copy(alpha = 0.38f), modifier = Modifier.size(20.dp))
    }
  }
}

/** A bar's word button (Done, Show Completed): the accent, semibold, no fill. */
@Composable
fun BarText(text: String, onClick: () -> Unit, color: Color = MaterialTheme.colorScheme.primary, enabled: Boolean = true) {
  TextButton(onClick = onClick, enabled = enabled, contentPadding = PaddingValues(horizontal = 12.dp)) {
    Text(text, style = MaterialTheme.typography.labelLarge, color = if (enabled) color else color.copy(alpha = 0.38f))
  }
}

/**
 * A screen's large title, the first thing in its list: the name, bold, and under it one quiet
 * line (a count, a span of dates). Scrolls away under the bar, where the name stays small.
 */
@Composable
fun LargeTitle(
  title: String,
  subtitle: String? = null,
  color: Color = MaterialTheme.colorScheme.onBackground,
  leading: (@Composable () -> Unit)? = null,
  modifier: Modifier = Modifier,
) {
  Column(modifier.fillMaxWidth().padding(start = Space.page + 4.dp, end = Space.page, top = 4.dp, bottom = 12.dp)) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
      leading?.invoke()
      Text(title, style = MaterialTheme.typography.headlineLarge, color = color, maxLines = 2, overflow = TextOverflow.Ellipsis, modifier = Modifier.semantics { heading() })
    }
    subtitle?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
  }
}

/**
 * A whole screen of the common kind: the bar over a list whose first item is the large title.
 * `header` sits under the title (a search field); the list pads its foot for the tab bar.
 */
@Composable
fun TitledList(
  title: String,
  subtitle: String? = null,
  titleColor: Color = MaterialTheme.colorScheme.onBackground,
  titleLeading: (@Composable () -> Unit)? = null,
  onBack: (() -> Unit)? = null,
  backLabel: String? = null,
  actions: @Composable RowScope.() -> Unit = {},
  state: LazyListState = rememberLazyListState(),
  barTitle: String = title,
  bottomExtra: Dp = 0.dp,
  footer: @Composable BoxScope.() -> Unit = {},
  content: LazyListScope.() -> Unit,
) {
  val collapse = rememberCollapse(state)
  Box(Modifier.fillMaxSize()) {
    LazyColumn(
      Modifier.fillMaxSize(), state = state,
      contentPadding = PaddingValues(bottom = LocalBottomBar.current + bottomExtra + 24.dp),
    ) {
      item(key = "bar-space", contentType = "bar") {
        Spacer(Modifier.windowInsetsPadding(WindowInsets.statusBars).height(Space.bar))
      }
      item(key = "large-title", contentType = "title") { LargeTitle(title, subtitle, titleColor, titleLeading) }
      content()
    }
    TopBar(barTitle, collapse, onBack, backLabel, actions = actions)
    footer()
  }
}

/** An inset group: rows on one rounded card on the grouped background, as Settings has them. */
@Composable
fun Group(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
  Surface(
    color = MaterialTheme.colorScheme.surfaceContainer, shape = MaterialTheme.shapes.large,
    modifier = modifier.fillMaxWidth().padding(horizontal = Space.page),
  ) { Column(content = content) }
}

/** The hairline between two rows of a group, set in past the leading mark. */
@Composable
fun RowDivider(inset: Dp = 16.dp) {
  val c = LocalExtras.current.separator
  Box(Modifier.fillMaxWidth().padding(start = inset).height(1.dp).drawBehind { drawLine(c, Offset(0f, 0f), Offset(size.width, 0f), 1f) })
}

/**
 * One row of a group: a leading mark, the title over an optional detail line, then a value and
 * a chevron (where it opens something) or any trailing control. 52 high at least; the whole
 * row is one TalkBack stop.
 */
@Composable
fun ListRow(
  title: String,
  modifier: Modifier = Modifier,
  detail: String? = null,
  detailColor: Color = MaterialTheme.colorScheme.onSurfaceVariant,
  value: String? = null,
  leading: (@Composable () -> Unit)? = null,
  chevron: Boolean = false,
  titleColor: Color = MaterialTheme.colorScheme.onSurface,
  onClick: (() -> Unit)? = null,
  trailing: (@Composable RowScope.() -> Unit)? = null,
) {
  Row(
    modifier.fillMaxWidth()
      .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
      .semantics(mergeDescendants = true) {}
      .heightIn(min = Space.row)
      .padding(horizontal = 16.dp, vertical = 10.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (leading != null) { leading(); Spacer(Modifier.width(14.dp)) }
    Column(Modifier.weight(1f)) {
      Text(title, style = MaterialTheme.typography.bodyLarge, color = titleColor, maxLines = 2, overflow = TextOverflow.Ellipsis)
      detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium, color = detailColor) }
    }
    value?.let {
      Spacer(Modifier.width(8.dp))
      Text(it, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    trailing?.let { Spacer(Modifier.width(8.dp)); it() }
    if (chevron) {
      Spacer(Modifier.width(6.dp))
      Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = MaterialTheme.colorScheme.outline, modifier = Modifier.size(18.dp))
    }
  }
}

/** A glyph on a small rounded tile in a colour, as Settings marks its rows. */
@Composable
fun IconTile(icon: Int, colour: Color, size: Dp = 30.dp) {
  Box(Modifier.size(size).background(colour, RoundedCornerShape(size * 0.28f)), contentAlignment = Alignment.Center) {
    Icon(painterResource(icon), contentDescription = null, tint = glyphOn(colour), modifier = Modifier.size(size * 0.58f))
  }
}

/** A section's name over its group, bold, as Reminders heads My Lists. */
@Composable
fun SectionHeader(text: String, modifier: Modifier = Modifier, trailing: (@Composable RowScope.() -> Unit)? = null) {
  Row(
    modifier.fillMaxWidth().padding(start = Space.page + 4.dp, end = Space.page, top = Space.group - 8.dp, bottom = 8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    Text(text, style = MaterialTheme.typography.titleLarge, modifier = Modifier.weight(1f).semantics { heading() })
    trailing?.invoke(this)
  }
}

/** A group's small label above it, as Settings names its groups. */
@Composable
fun GroupLabel(text: String, modifier: Modifier = Modifier) {
  Text(
    text, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
    modifier = modifier.padding(start = Space.page + 16.dp, end = Space.page, top = Space.group - 4.dp, bottom = 8.dp).semantics { heading() },
  )
}

/** What a group means, said once under it. */
@Composable
fun GroupFooter(text: String, modifier: Modifier = Modifier) {
  Text(
    text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
    modifier = modifier.padding(start = Space.page + 16.dp, end = Space.page + 16.dp, top = 8.dp),
  )
}

/**
 * Nothing to show: a mark in a soft disc and one sentence, centred in the space, as iOS says an
 * empty folder. Calm; never an error colour.
 */
@Composable
fun EmptyState(icon: Int, text: String, modifier: Modifier = Modifier, tint: Color = MaterialTheme.colorScheme.primary) {
  Column(
    modifier.fillMaxWidth().padding(horizontal = 40.dp, vertical = 56.dp),
    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(16.dp),
  ) {
    Box(Modifier.size(72.dp).background(tint.copy(alpha = 0.12f), CircleShape), contentAlignment = Alignment.Center) {
      Icon(painterResource(icon), contentDescription = null, tint = tint, modifier = Modifier.size(32.dp))
    }
    Text(text, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
  }
}

/**
 * Still reading: a small spinner, shown only once the wait has lasted long enough to notice
 * (a library read from the phone usually lands before it would draw).
 */
@Composable
fun Loading(modifier: Modifier = Modifier) {
  var late by remember { mutableStateOf(false) }
  LaunchedEffect(Unit) { kotlinx.coroutines.delay(400); late = true }
  Box(modifier.fillMaxWidth().padding(vertical = 64.dp), contentAlignment = Alignment.Center) {
    if (late) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.5.dp, color = MaterialTheme.colorScheme.onSurfaceVariant)
  }
}

/** The one primary action of a screen: a filled pill, full width, 52 high; a spinner while it works. */
@Composable
fun PrimaryButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, busy: Boolean = false) {
  Button(
    onClick = onClick, enabled = enabled && !busy, shape = CircleShape,
    modifier = modifier.fillMaxWidth().height(52.dp),
    colors = ButtonDefaults.buttonColors(disabledContainerColor = LocalExtras.current.fill),
  ) {
    if (busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.primary)
    else Text(text, style = MaterialTheme.typography.labelLarge)
  }
}

/** A second action beside the primary one: the accent's tint, the accent's words. */
@Composable
fun SecondaryButton(text: String, onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true, color: Color = MaterialTheme.colorScheme.primary) {
  Button(
    onClick = onClick, enabled = enabled, shape = CircleShape, modifier = modifier.heightIn(min = 44.dp),
    colors = ButtonDefaults.buttonColors(containerColor = color.copy(alpha = 0.12f), contentColor = color),
    contentPadding = PaddingValues(horizontal = 18.dp),
  ) { Text(text, style = MaterialTheme.typography.labelLarge) }
}

/**
 * The floating surface chrome sits on (the tab bar, a selection's actions): frost, a lit rim
 * and a soft lift, the desktop's veil recipe.
 */
fun Modifier.frost(shape: androidx.compose.ui.graphics.Shape, extras: io.github.yashwanthkamireddi.skykeep.ui.theme.Extras): Modifier =
  this.shadow(18.dp, shape, ambientColor = extras.shadow, spotColor = extras.shadow)
    .background(extras.frost, shape)
    .border(1.dp, extras.rim, shape)

/**
 * One level of a stack (folders, a folder, a note): going deeper slides the new level in from
 * the trailing edge over the one it leaves, which drifts a third of the way and fades, as iOS
 * pushes; going back reverses it. `depth` says which way. Instant when animations are off.
 * A level gone back to is where it was left (its scroll, its search), as iOS's stacks are; one
 * left by going back is forgotten, so the next folder opened at that depth starts at its top.
 */
@Composable
fun <T> Pushed(state: T, depth: (T) -> Int, modifier: Modifier = Modifier, content: @Composable (T) -> Unit) {
  val reduced = reducedMotion()
  val levels = androidx.compose.runtime.saveable.rememberSaveableStateHolder()
  val now = depth(state)
  val was = remember { intArrayOf(now) }
  androidx.compose.runtime.SideEffect {
    if (now < was[0]) for (gone in now + 1..was[0]) levels.removeState(gone)
    was[0] = now
  }
  AnimatedContent(
    targetState = state, modifier = modifier, label = "push",
    transitionSpec = { if (reduced) ContentTransform(fadeIn(androidx.compose.animation.core.snap()), fadeOut(androidx.compose.animation.core.snap())) else push(depth(targetState) >= depth(initialState)) },
    contentKey = { depth(it) },
  ) { levels.SaveableStateProvider(depth(it)) { content(it) } }
}

private fun <T> AnimatedContentTransitionScope<T>.push(forward: Boolean): ContentTransform {
  val slide = Motion.slide<androidx.compose.ui.unit.IntOffset>()
  val fade = Motion.fade<Float>()
  return if (forward) {
    (slideInHorizontally(slide) { it } + fadeIn(fade, 0.6f)) togetherWith (slideOutHorizontally(slide) { -it / 3 } + fadeOut(fade, 0.4f))
  } else {
    (slideInHorizontally(slide) { -it / 3 } + fadeIn(fade, 0.4f)) togetherWith (slideOutHorizontally(slide) { it } + fadeOut(fade, 0.6f))
  }.apply { targetContentZIndex = if (forward) 1f else -1f }
}

/** What went wrong reading or writing, said in a line under the title, in the error colour. */
@Composable
fun ProblemLine(text: String) {
  Row(Modifier.padding(horizontal = Space.page + 4.dp).padding(bottom = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    Icon(painterResource(R.drawable.ic_warning), contentDescription = null, tint = MaterialTheme.colorScheme.error, modifier = Modifier.padding(top = 2.dp).size(16.dp))
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
  }
}

/** A value that opens a picker (a date, a time): the accent's words on its tint, a small pill. */
@Composable
fun Chip(text: String, onClick: () -> Unit) {
  val c = MaterialTheme.colorScheme.primary
  Box(
    Modifier.clip(RoundedCornerShape(10.dp)).background(c.copy(alpha = 0.12f)).clickable(onClick = onClick, role = androidx.compose.ui.semantics.Role.Button)
      .heightIn(min = 36.dp).padding(horizontal = 12.dp),
    contentAlignment = Alignment.Center,
  ) { Text(text, style = MaterialTheme.typography.labelLarge, color = c) }
}
