package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CornerBasedShape
import androidx.compose.foundation.shape.ZeroCornerSize
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.GroupShape
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular

/** The rows of an [InsetGroup], each added with [row]. */
class InsetGroupScope internal constructor() {
  internal val rows = mutableListOf<@Composable () -> Unit>()

  /** One segment of the group: a row, a switch, a block of its own. */
  fun row(content: @Composable () -> Unit) { rows += content }
}

/** A segment's corners: the group's outer ones where it starts or ends, small inner ones between. */
@Composable
@ReadOnlyComposable
private fun segment(i: Int, n: Int): CornerBasedShape {
  val outer = GroupShape
  val inner = MaterialTheme.shapes.extraSmall.topStart
  return outer.copy(
    topStart = if (i == 0) outer.topStart else inner, topEnd = if (i == 0) outer.topEnd else inner,
    bottomStart = if (i == n - 1) outer.bottomStart else inner, bottomEnd = if (i == n - 1) outer.bottomEnd else inner,
  )
}

/**
 * A settings-type group (Settings, a service's page, a sheet's form): segmented, as Android 16's
 * Settings draws it. Each row its own surface with a small gap between and no hairlines, the
 * group's outer corners round and the inner ones nearly square, so a row that comes or goes
 * leaves the others whole.
 */
@Composable
fun InsetGroup(modifier: Modifier = Modifier, content: InsetGroupScope.() -> Unit) {
  val rows = InsetGroupScope().apply(content).rows
  Column(modifier.fillMaxWidth().padding(horizontal = Space.page), verticalArrangement = Arrangement.spacedBy(Space.segment)) {
    rows.forEachIndexed { i, row ->
      Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = segment(i, rows.size), modifier = Modifier.fillMaxWidth()) {
        Column { row() }
      }
    }
  }
}

/**
 * A content list (notes, reminders, files, lists): one continuous card with hairlines set in past
 * each row's leading mark, better for reading many rows than separate segments.
 */
@Composable
fun <T> ContentGroup(items: List<T>, inset: Dp = 56.dp, modifier: Modifier = Modifier, row: @Composable (T) -> Unit) {
  Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = GroupShape, modifier = modifier.fillMaxWidth()) {
    Column {
      items.forEachIndexed { i, item ->
        row(item)
        if (i < items.lastIndex) RowDivider(inset)
      }
    }
  }
}

/**
 * [ContentGroup] for a long list: each row its own item of the lazy list, drawn as its slice of
 * the one card (the first row with the card's top corners, the last with its bottom ones), so only
 * the rows on screen are built. A folder of thousands of notes built every row before its first
 * frame inside one card.
 */
fun <T> LazyListScope.contentItems(
  items: List<T>,
  key: (T) -> Any,
  inset: Dp = 56.dp,
  modifier: Modifier = Modifier,
  row: @Composable (T) -> Unit,
) {
  itemsIndexed(items, key = { _, item -> key(item) }) { i, item ->
    val card = GroupShape
    val shape = when {
      items.size == 1 -> card
      i == 0 -> card.copy(bottomStart = ZeroCornerSize, bottomEnd = ZeroCornerSize)
      i == items.lastIndex -> card.copy(topStart = ZeroCornerSize, topEnd = ZeroCornerSize)
      else -> RectangleShape
    }
    Surface(color = MaterialTheme.colorScheme.surfaceContainer, shape = shape, modifier = modifier.fillMaxWidth()) {
      Column {
        row(item)
        if (i < items.lastIndex) RowDivider(inset)
      }
    }
  }
}

/** The hairline between two rows of a content list, set in past the leading mark. */
@Composable
fun RowDivider(inset: Dp = Space.x4) {
  val c = LocalExtras.current.separator
  Box(Modifier.fillMaxWidth().padding(start = inset).height(1.dp).drawBehind { drawLine(c, Offset(0f, 0f), Offset(size.width, 0f), 1f) })
}

/** How many lines a row's title may take: one more at the largest font sizes, so it isn't cut. */
@Composable
@ReadOnlyComposable
private fun titleLines(): Int = if (LocalDensity.current.fontScale > 1.5f) 3 else 2

/**
 * One row: a leading mark, the title over an optional [detail] line (live state only: a count,
 * how far something has got, why it failed; never what the row means), then a value and a chevron
 * (where it opens something) or any trailing control. 52 high at least; the whole row is one
 * TalkBack stop.
 */
@Composable
fun ListRow(
  title: String,
  modifier: Modifier = Modifier,
  detail: String? = null,
  detailTone: Tone = Tone.Calm,
  value: String? = null,
  leading: (@Composable () -> Unit)? = null,
  chevron: Boolean = false,
  titleColor: Color = MaterialTheme.colorScheme.onSurface,
  onClick: (() -> Unit)? = null,
  trailing: (@Composable RowScope.() -> Unit)? = null,
) {
  // At the largest text sizes a long value goes under its title, as iOS sets it, not over it.
  val under = value != null && LocalDensity.current.fontScale > 1.5f && title.length + value.length > 14
  Row(
    modifier.fillMaxWidth()
      .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
      .semantics(mergeDescendants = true) {}
      .heightIn(min = Space.row)
      .padding(horizontal = Space.x4, vertical = 10.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    if (leading != null) { leading(); Spacer(Modifier.width(14.dp)) }
    Column(Modifier.weight(1f)) {
      Text(title, style = MaterialTheme.typography.bodyLarge, color = titleColor, maxLines = titleLines(), overflow = TextOverflow.Ellipsis)
      detail?.let { Text(it, style = MaterialTheme.typography.bodyMedium.tabular, color = detailTone.colour()) }
      if (under) Text(value.orEmpty(), style = MaterialTheme.typography.bodyLarge.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    value?.takeIf { !under }?.let {
      Spacer(Modifier.width(Space.x2))
      Text(it, style = MaterialTheme.typography.bodyLarge.tabular, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    trailing?.let { Spacer(Modifier.width(Space.x2)); it() }
    if (chevron) {
      Spacer(Modifier.width(6.dp))
      Icon(painterResource(R.drawable.ic_chevron_right), contentDescription = null, tint = MaterialTheme.colorScheme.outline, modifier = Modifier.size(18.dp))
    }
  }
}

/**
 * A setting that is on or off: its name and Android's switch, the whole row toggling, felt as
 * well as seen. [detail] only for live state (how many are left to back up), never what it does.
 */
@Composable
fun SwitchRow(title: String, on: Boolean, detail: String? = null, detailTone: Tone = Tone.Calm, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
  val haptics = LocalHapticFeedback.current
  ListRow(
    title, detail = detail, detailTone = detailTone,
    modifier = Modifier.toggleable(on, enabled = enabled, role = Role.Switch, onValueChange = { v ->
      haptics.performHapticFeedback(if (v) HapticFeedbackType.ToggleOn else HapticFeedbackType.ToggleOff)
      onChange(v)
    }),
  ) { Switch(on, onCheckedChange = null, enabled = enabled) }
}

/** A glyph on a small rounded tile in a colour, as Settings marks its rows. */
@Composable
fun IconTile(icon: Int, colour: Color, size: Dp = Marks.tile) {
  Box(Modifier.size(size).background(colour, MaterialTheme.shapes.small), contentAlignment = Alignment.Center) {
    Icon(painterResource(icon), contentDescription = null, tint = glyphOn(colour), modifier = Modifier.size(size * 0.58f))
  }
}

/**
 * A section's name over its group, bold, as Reminders heads My Lists and Notes heads Today.
 * [start] is its indent from the screen's edge (less inside a list already set in by the page).
 */
@Composable
fun SectionHeader(text: String, modifier: Modifier = Modifier, start: Dp = Space.inset, trailing: (@Composable RowScope.() -> Unit)? = null) {
  Row(
    modifier.fillMaxWidth().padding(start = start, end = Space.page, top = Space.x5, bottom = Space.x2),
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
    modifier = modifier.padding(start = Space.page + Space.x4, end = Space.page, top = Space.x6, bottom = Space.x2).semantics { heading() },
  )
}

/** A line under a group: what just happened (a failure), or what a choice there will cost. */
@Composable
fun GroupFooter(text: String, modifier: Modifier = Modifier, tone: Tone = Tone.Calm) {
  Text(
    text, style = MaterialTheme.typography.bodySmall, color = tone.colour(),
    modifier = modifier.padding(start = Space.page + Space.x4, end = Space.page + Space.x4, top = Space.x2),
  )
}
