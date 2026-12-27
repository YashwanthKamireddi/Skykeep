package io.github.yashwanthkamireddi.skykeep.ui.kit

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.unit.dp
import io.github.yashwanthkamireddi.skykeep.ui.theme.Elevation
import io.github.yashwanthkamireddi.skykeep.ui.theme.Extras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette

/*
 * Skykeep's phone kit: the few parts every screen is built from, so the same thing looks the
 * same everywhere (the desktop's rule). Apple's structure (large titles, inset groups, Apple's
 * order and defaults), drawn with Android's own bars, insets, back, touch sizes and springs.
 */

/** How much the floating tab bar covers at the foot of a screen: a list pads its end by it. */
val LocalBottomBar = compositionLocalOf { 0.dp }

/**
 * How many times the tab shown was tapped again at its root: each tap sends its list back to the
 * top, as iOS and Material do ([TitledList], the Photos grid).
 */
val LocalTopTaps = compositionLocalOf { 0 }

/**
 * Whether a page sits beside the one it was opened from (list and detail side by side on a tablet
 * or an open foldable): its bar has no Back then, as an iPad's detail column has none while its
 * list shows.
 */
val LocalBeside = compositionLocalOf { false }

/**
 * Whether a screen is showing something full screen (the photo viewer): the bottom bar steps
 * aside while it does. A screen sets it with [FullScreen].
 */
val LocalFullScreen = staticCompositionLocalOf { mutableStateOf(false) }

/** Marks the caller as full screen for as long as it is shown. */
@Composable
fun FullScreen() {
  val full = LocalFullScreen.current
  DisposableEffect(Unit) {
    full.value = true
    onDispose { full.value = false }
  }
}

/** A glyph that stays readable on [fill]: white where white holds 3:1, ink where it doesn't. */
fun glyphOn(fill: Color): Color =
  if ((1.05f / (fill.luminance() + 0.05f)) >= 3f) Color.White else Color(Palette.INK)

/**
 * The floating surface chrome sits on (the tab bar, a selection's actions, the quick-add field):
 * frost, a lit rim and the one shadow floating things cast, the desktop's veil recipe.
 */
fun Modifier.frost(shape: Shape, extras: Extras): Modifier =
  this.shadow(Elevation.floating, shape, ambientColor = extras.shadow, spotColor = extras.shadow)
    .background(extras.frost, shape)
    .border(1.dp, extras.rim, shape)

/** A row chosen in a list whose detail is open beside it: tinted in the app's colour, as an iPad marks it. */
@Composable
fun Modifier.chosen(on: Boolean): Modifier =
  if (on) background(androidx.compose.material3.MaterialTheme.colorScheme.primary.copy(alpha = 0.16f)) else this
