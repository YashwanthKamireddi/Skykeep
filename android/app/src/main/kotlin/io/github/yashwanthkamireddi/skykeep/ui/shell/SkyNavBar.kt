package io.github.yashwanthkamireddi.skykeep.ui.shell

import androidx.compose.animation.animateColorAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.NavigationRailItemDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.theme.Elevation
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading

/** The floating bar's height; the Search circle is as tall. */
internal val BAR_HEIGHT = 64.dp

/** The gap under the bar, above the gesture bar. */
internal val BAR_MARGIN = 8.dp

/**
 * What the floating bar is drawn on: a solid raised surface (never see-through, so no row shows
 * through it), a hairline edge and the one shadow floating chrome casts, as the iOS 26 and Google
 * Photos bars sit over a list.
 */
@Composable
private fun Modifier.barSurface(shape: Shape): Modifier {
  val extras = LocalExtras.current
  return this.shadow(Elevation.floating, shape, ambientColor = extras.shadow, spotColor = extras.shadow)
    .background(MaterialTheme.colorScheme.surfaceBright, shape)
    .border(1.dp, extras.separator, shape)
}

/**
 * The tabs on a phone: a floating capsule of the five apps above the gesture bar, each app's glyph
 * over its name, the one shown filled and in Skykeep's accent (the same on every tab), the rest
 * outlined and quiet; Search apart at its end, a circle of the same surface, as iOS 26 and Google
 * Photos draw a search beside their tabs.
 */
@Composable
internal fun SkyNavBar(selected: Tab?, modifier: Modifier, onSelect: (Tab) -> Unit, onSearch: () -> Unit) {
  val accent = MaterialTheme.colorScheme.primary
  val quiet = MaterialTheme.colorScheme.onSurfaceVariant
  Row(
    modifier.navigationBarsPadding().padding(horizontal = 14.dp).padding(bottom = BAR_MARGIN).fillMaxWidth(),
    verticalAlignment = Alignment.CenterVertically,
    horizontalArrangement = Arrangement.spacedBy(8.dp),
  ) {
    Row(
      Modifier.weight(1f).height(BAR_HEIGHT).barSurface(CircleShape).padding(horizontal = 6.dp).selectableGroup(),
      verticalAlignment = Alignment.CenterVertically,
    ) {
      for (t in Tab.entries.filter { it.onBar }) {
        val on = t == selected
        val tint by animateColorAsState(if (on) accent else quiet, fading(Motion.effectsFast()), label = "tab-tint")
        Column(
          Modifier.weight(1f).height(54.dp).clip(MaterialTheme.shapes.large)
            .selectable(selected = on, role = Role.Tab, onClick = { onSelect(t) }),
          horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
        ) {
          Icon(painterResource(if (on) t.selectedIcon else t.icon), contentDescription = null, tint = tint, modifier = Modifier.size(Marks.icon))
          Spacer(Modifier.height(2.dp))
          // Five names in a phone's width: a long one ("Reminders", "Erinnerungen") steps down a
          // little to fit whole rather than being cut.
          // As iOS's tab bar, whose names don't grow with the text size: up to 120% here.
          val scale = androidx.compose.ui.platform.LocalDensity.current.fontScale
          val base = MaterialTheme.typography.labelSmall
          val label = base.copy(fontSize = base.fontSize * (scale.coerceAtMost(1.2f) / scale), fontWeight = if (on) FontWeight.SemiBold else FontWeight.Medium, color = tint)
          androidx.compose.foundation.text.BasicText(
            stringResource(t.label), maxLines = 1, style = label,
            autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = label.fontSize * 0.7f, maxFontSize = label.fontSize),
            modifier = Modifier.padding(horizontal = 4.dp),
          )
        }
      }
    }
    // Search is a place of its own: marked in the accent while it is the one shown.
    val searching = selected == null
    Box(
      Modifier.size(BAR_HEIGHT).barSurface(CircleShape).clip(CircleShape)
        .selectable(selected = searching, role = Role.Tab, onClick = onSearch),
      contentAlignment = Alignment.Center,
    ) {
      Icon(painterResource(R.drawable.tab_search), contentDescription = stringResource(R.string.action_search), tint = if (searching) accent else MaterialTheme.colorScheme.onSurface, modifier = Modifier.size(Marks.icon))
    }
  }
}

/**
 * The tabs on a wide window (a foldable open, a tablet, a desktop window): Material's rail at the
 * start edge, Search at its head, all six apps under it (Contacts too), marked as on the phone's bar.
 */
@Composable
internal fun SkyRail(selected: Tab?, onSelect: (Tab) -> Unit, onSearch: () -> Unit) {
  val accent = MaterialTheme.colorScheme.primary
  NavigationRail(
    containerColor = MaterialTheme.colorScheme.background,
    header = {
      Box(
        Modifier.padding(vertical = 8.dp).size(56.dp).barSurface(CircleShape).clip(CircleShape)
          .selectable(selected = selected == null, role = Role.Tab, onClick = onSearch),
        contentAlignment = Alignment.Center,
      ) {
        Icon(painterResource(R.drawable.tab_search), contentDescription = stringResource(R.string.action_search), tint = if (selected == null) accent else MaterialTheme.colorScheme.onSurface, modifier = Modifier.size(Marks.icon))
      }
    },
  ) {
    Spacer(Modifier.height(8.dp))
    for (t in Tab.entries) {
      val on = t == selected
      NavigationRailItem(
        selected = on, onClick = { onSelect(t) },
        icon = { Icon(painterResource(if (on) t.selectedIcon else t.icon), contentDescription = null, modifier = Modifier.size(Marks.icon)) },
        label = { Text(stringResource(t.label), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        colors = NavigationRailItemDefaults.colors(
          selectedIconColor = accent, selectedTextColor = accent, indicatorColor = Color.Transparent,
        ),
      )
    }
  }
}
