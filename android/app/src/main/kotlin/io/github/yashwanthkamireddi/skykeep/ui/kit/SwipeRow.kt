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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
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
  // Whether this row was swiped here, now: set as a swipe crosses into committing (felt once, not
  // on the way back). A row that comes back already swiped out (its saved position restored when
  // Undo brings it back into the list) was not, and is put back without acting.
  val swiped = remember(state) { booleanArrayOf(false) }
  LaunchedEffect(state) {
    snapshotFlow { state.targetValue }.drop(1).collect {
      if (it != SwipeToDismissBoxValue.Settled) {
        swiped[0] = true
        haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
      }
    }
  }
  // One swipe, one act. Material calls onDismiss from an effect keyed on the lambda and on the
  // row's settled position, so it called it again for a new lambda (any recomposition while the
  // row was still swiped out) and for a row whose swiped-out position was restored (brought back
  // by Undo): a Delete swiped once was sent twice, and the second, finding the note already in
  // Recently Deleted, deleted it for good; an Undo was followed at once by another Delete. So the
  // lambda is made once, reads the row's current actions, and acts only for a swipe made here,
  // once, until the row is back.
  val current by rememberUpdatedState(leading to trailing)
  val onDismiss = remember(state) {
    val acted = booleanArrayOf(false)
    val dismiss: (SwipeToDismissBoxValue) -> Unit = { way ->
      if (!swiped[0]) {
        scope.launch { state.reset() }
      } else if (!acted[0]) {
        acted[0] = true
        val action = if (way == SwipeToDismissBoxValue.StartToEnd) current.first else current.second
        if (action?.removes == true) haptics.performHapticFeedback(HapticFeedbackType.Confirm)
        action?.onCommit()
        // The row comes back; one the act removes leaves the list swiped out, and comes back
        // only if it is still here a moment later (the act refused).
        scope.launch {
          if (action?.removes == true) delay(1_500)
          state.reset()
          acted[0] = false
          swiped[0] = false
        }
      }
    }
    dismiss
  }
  SwipeToDismissBox(
    state = state,
    modifier = modifier.semantics {
      customActions = listOfNotNull(leading, trailing).map { a -> CustomAccessibilityAction(a.label) { a.onCommit(); true } }
    },
    enableDismissFromStartToEnd = leading != null,
    enableDismissFromEndToStart = trailing != null,
    onDismiss = onDismiss,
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
