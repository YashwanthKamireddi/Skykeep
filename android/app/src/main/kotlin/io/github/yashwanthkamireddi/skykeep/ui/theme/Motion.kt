package io.github.yashwanthkamireddi.skykeep.ui.theme

import android.provider.Settings
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

/**
 * The motions Skykeep has, each answering an action: Material 3's spring tokens (damping ratio /
 * stiffness) from the standard scheme, so every move settles the same way. Spatial springs move
 * things; effects springs (never overshooting) carry opacity and colour, so a fade never shimmers
 * past full. Springs only: a spring picks up from wherever an interrupted motion was.
 *
 * On the phone a screen slides in as the system's own do; the desktop's "no open/close
 * animation" rule answers a WebKitGTK flicker on Linux that Compose doesn't have.
 */
object Motion {
  /** Spatial fast 0.9 / 1400 (about 200 ms): a press, a row settling, a check appearing. */
  fun <T> spatialFast(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.9f, stiffness = 1400f)
  /** Spatial default 0.9 / 700 (about 350 ms): a sheet, a bar collapsing, a list item placed. */
  fun <T> spatialDefault(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.9f, stiffness = 700f)
  /**
   * A screen pushed or popped: the default spatial stiffness, critically damped (a screen edge
   * that overshoots shows a seam of the one below), about 350 ms as iOS pushes.
   */
  fun <T> push(): FiniteAnimationSpec<T> = spring(dampingRatio = 1f, stiffness = 700f)
  /** Spatial slow 0.9 / 300 (about 500 ms): a photo opening from its cell and closing to it. */
  fun <T> spatialSlow(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.9f, stiffness = 300f)
  /** Effects fast 1.0 / 3800 (about 150 ms): colour, opacity, the selected tab's mark. */
  fun <T> effectsFast(): FiniteAnimationSpec<T> = spring(dampingRatio = 1f, stiffness = 3800f)
  /** Effects default 1.0 / 1600 (about 250 ms): a fade between tabs, the fade paired with a slide. */
  fun <T> effectsDefault(): FiniteAnimationSpec<T> = spring(dampingRatio = 1f, stiffness = 1600f)
  /** Effects slow 1.0 / 800 (about 400 ms): the status line changing its words. */
  fun <T> effectsSlow(): FiniteAnimationSpec<T> = spring(dampingRatio = 1f, stiffness = 800f)
  /**
   * Expressive spatial fast 0.6 / 800 (about 300 ms), the one spring that bounces: the reminder
   * tick, the create button's morph, the pull-to-refresh mark. Nothing else.
   */
  fun <T> expressiveFast(): FiniteAnimationSpec<T> = spring(dampingRatio = 0.6f, stiffness = 800f)
}

/** Animations off in the system (Remove animations). */
@Composable
fun reducedMotion(): Boolean {
  val resolver = LocalContext.current.contentResolver
  return remember { Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
}

/** A spatial [spec] (something moving), or an instant change when animations are off. */
@Composable
fun <T> moving(spec: FiniteAnimationSpec<T>): FiniteAnimationSpec<T> = if (reducedMotion()) snap() else spec

/**
 * An effects [spec] (a fade, a colour), or a short 100 ms fade when animations are off: a change
 * of what is shown still reads as one, where nothing moves.
 */
@Composable
fun <T> fading(spec: FiniteAnimationSpec<T>): FiniteAnimationSpec<T> = if (reducedMotion()) tween(100) else spec
