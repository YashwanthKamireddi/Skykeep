package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.shape.ZeroCornerSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.IntOffset
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading
import io.github.yashwanthkamireddi.skykeep.ui.theme.moving

/**
 * One level of a stack (folders, a folder, a note): going deeper slides the new level in from
 * the trailing edge over the one it leaves, which drifts a third of the way and fades, as iOS
 * pushes; going back reverses it. Both on the critically damped push spring. `depth` says which
 * way. With animations off nothing slides, and the levels only cross-fade, briefly.
 * A level gone back to is where it was left (its scroll, its search), as iOS's stacks are; one
 * left by going back is forgotten, so the next folder opened at that depth starts at its top.
 */
@Composable
fun <T> Pushed(state: T, depth: (T) -> Int, modifier: Modifier = Modifier, content: @Composable (T) -> Unit) {
  val slide = moving(Motion.push<IntOffset>())
  val fade = fading(Motion.effectsDefault<Float>())
  val levels = rememberSaveableStateHolder()
  val now = depth(state)
  val was = remember { intArrayOf(now) }
  SideEffect {
    if (now < was[0]) for (gone in now + 1..was[0]) levels.removeState(gone)
    was[0] = now
  }
  AnimatedContent(
    targetState = state, modifier = modifier, label = "push",
    transitionSpec = { push(depth(targetState) >= depth(initialState), slide, fade) },
    contentKey = { depth(it) },
  ) { levels.SaveableStateProvider(depth(it)) { content(it) } }
}

private fun <T> AnimatedContentTransitionScope<T>.push(forward: Boolean, slide: FiniteAnimationSpec<IntOffset>, fade: FiniteAnimationSpec<Float>): ContentTransform =
  if (forward) {
    (slideInHorizontally(slide) { it } + fadeIn(fade, 0.6f)) togetherWith (slideOutHorizontally(slide) { -it / 3 } + fadeOut(fade, 0.4f))
  } else {
    (slideInHorizontally(slide) { -it / 3 } + fadeIn(fade, 0.4f)) togetherWith (slideOutHorizontally(slide) { it } + fadeOut(fade, 0.6f))
  }.apply { targetContentZIndex = if (forward) 1f else -1f }

/**
 * A sheet from the foot of the screen (a reminder's details): Material's, with its drag handle,
 * on the grouped background so the inset groups inside it read as they do on a page, the sheet's
 * corners from the shape scale.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SkySheet(
  onDismissRequest: () -> Unit,
  state: SheetState = rememberModalBottomSheetState(),
  content: @Composable ColumnScope.() -> Unit,
) {
  ModalBottomSheet(
    onDismissRequest = onDismissRequest, sheetState = state,
    containerColor = MaterialTheme.colorScheme.background,
    shape = MaterialTheme.shapes.extraLarge.copy(bottomStart = ZeroCornerSize, bottomEnd = ZeroCornerSize),
    content = content,
  )
}
