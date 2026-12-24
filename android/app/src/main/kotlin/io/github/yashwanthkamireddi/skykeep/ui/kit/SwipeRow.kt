package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import io.github.yashwanthkamireddi.skykeep.ui.theme.Marks
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/**
 * What a swipe on a row does: its mark on its colour, its name (for TalkBack), and the act.
 * [removes]: the act takes the row away (Delete), so the row stays swiped out while it leaves
 * instead of springing back first, and the commit is felt as a confirmation.
 */
@Immutable
class SwipeAction(val icon: Int, val label: String, val colour: Color, val removes: Boolean = false, val onCommit: () -> Unit)

/**
 * A row that swipes, as Mail and Reminders rows do: [leading] from the start edge, [trailing] from
 * the end (mirrored in right-to-left). The action's mark shows on its colour as the row moves; a
 * swipe past the threshold is felt (a gesture tick) and, let go, commits the action. Each action
 * is also a TalkBack custom action, so nothing is reachable only by a gesture. Whoever uses it
 * offers the same acts in the row's long-press menu.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SwipeRow(
  modifier: Modifier = Modifier,
  leading: SwipeAction? = null,
  trailing: SwipeAction? = null,
  content: @Composable () -> Unit,
) {
  val state = rememberSwipeToDismissBoxState()
  val haptics = LocalHapticFeedback.current
  val scope = rememberCoroutineScope()
  // Felt once as the swipe crosses into committing, not on the way back.
  LaunchedEffect(state) {
    snapshotFlow { state.targetValue }.drop(1).collect {
      if (it != SwipeToDismissBoxValue.Settled) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
    }
  }
  SwipeToDismissBox(
    state = state,
    modifier = modifier.semantics {
      customActions = listOfNotNull(leading, trailing).map { a -> CustomAccessibilityAction(a.label) { a.onCommit(); true } }
    },
    enableDismissFromStartToEnd = leading != null,
    enableDismissFromEndToStart = trailing != null,
    onDismiss = { way ->
      val action = if (way == SwipeToDismissBoxValue.StartToEnd) leading else trailing
      if (action?.removes == true) haptics.performHapticFeedback(HapticFeedbackType.Confirm)
      action?.onCommit()
      // The row comes back; one the act removes leaves the list swiped out, and comes back only
      // if it is still here a moment later (the act refused).
      scope.launch {
        if (action?.removes == true) delay(1_500)
        state.reset()
      }
    },
    backgroundContent = {
      val action = when (state.dismissDirection) {
        SwipeToDismissBoxValue.StartToEnd -> leading
        SwipeToDismissBoxValue.EndToStart -> trailing
        SwipeToDismissBoxValue.Settled -> null
      }
      if (action != null) {
        Box(
          Modifier.fillMaxSize().background(action.colour).padding(horizontal = Space.x6),
          contentAlignment = if (action === leading) Alignment.CenterStart else Alignment.CenterEnd,
        ) { Icon(painterResource(action.icon), contentDescription = null, tint = glyphOn(action.colour), modifier = Modifier.size(Marks.icon)) }
      }
    },
  ) { content() }
}
