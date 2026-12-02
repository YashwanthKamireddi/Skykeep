package io.github.yashwanthkamireddi.skykeep.ui.theme

import android.provider.Settings
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.snap
import androidx.compose.animation.core.spring
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext

/**
 * The motions Skykeep has, each answering an action. Material 3's spring tokens (stiffness /
 * damping ratio), the standard scheme: spatial springs move things, effects springs (never
 * overshooting) carry opacity and colour, so a fade never shimmers past full.
 *
 * On the phone a screen slides in as the system's own do; the desktop's "no open/close
 * animation" rule answers a WebKitGTK flicker on Linux that Compose doesn't have.
 */
object Motion {
  /** Standard fast spatial 1400 / 0.9: a press, a row settling. */
  fun <T> fast(): AnimationSpec<T> = spring(dampingRatio = 0.9f, stiffness = 1400f)
  /** Standard default spatial 700 / 0.9: a sheet or panel settling. */
  fun <T> settle(): AnimationSpec<T> = spring(dampingRatio = 0.9f, stiffness = 700f)
  /** Fast effects 3800 / 1.0 (about 150 ms): colour and opacity, never overshooting. */
  fun <T> effect(): AnimationSpec<T> = spring(dampingRatio = 1f, stiffness = 3800f)
  /** Expressive fast spatial 800 / 0.6: the reminder tick, and nothing else. */
  fun <T> tick(): AnimationSpec<T> = spring(dampingRatio = 0.6f, stiffness = 800f)
  /**
   * A screen pushed or popped: the default spatial stiffness, critically damped (a screen edge
   * that overshoots shows a seam of the one below), about 350 ms as iOS pushes.
   */
  fun <T> slide(): FiniteAnimationSpec<T> = spring(dampingRatio = 1f, stiffness = 700f)
  /** Default effects 1600 / 1.0: the fade that goes with a slide. */
  fun <T> fade(): FiniteAnimationSpec<T> = spring(dampingRatio = 1f, stiffness = 1600f)
}

/** Animations off in the system (Remove animations): every motion becomes an instant change. */
@Composable
fun reducedMotion(): Boolean {
  val resolver = LocalContext.current.contentResolver
  return remember { Settings.Global.getFloat(resolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
}

/** [spec], or an instant change when the person has turned animations off. */
@Composable
fun <T> motion(spec: AnimationSpec<T>): AnimationSpec<T> = if (reducedMotion()) snap() else spec

/** [spec] for a transition that must end (a crossfade, a slide), or instant when animations are off. */
@Composable
fun <T> finite(spec: FiniteAnimationSpec<T>): FiniteAnimationSpec<T> = if (reducedMotion()) snap() else spec
