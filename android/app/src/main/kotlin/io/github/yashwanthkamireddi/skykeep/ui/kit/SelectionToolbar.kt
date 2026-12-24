package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space

/**
 * What a selection can do, floating over the foot of the content: one frosted pill around its
 * actions, centred above the tab bar (or the gesture bar where there is none), as Material's
 * floating toolbar and iOS's bar in Select. The title above says how many are selected.
 */
@Composable
fun SelectionToolbar(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) {
  val nav = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
  Box(modifier.padding(horizontal = Space.x4).padding(bottom = maxOf(LocalBottomBar.current, nav) + Space.x1)) {
    Row(
      Modifier.frost(CircleShape, LocalExtras.current).padding(horizontal = Space.x2, vertical = Space.x1),
      horizontalArrangement = Arrangement.spacedBy(Space.x2), verticalAlignment = Alignment.CenterVertically,
      content = content,
    )
  }
}
