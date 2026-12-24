package io.github.yashwanthkamireddi.skykeep.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

internal fun Palette.Roles.toColorScheme(dark: Boolean): ColorScheme {
  fun c(v: Long) = Color(v)
  // Skykeep has no third hue: tertiary takes the secondary roles. No surface tint, so tonal
  // elevation never washes a surface blue. Bright and dim are real ends of the range: the
  // Expressive bars and toolbars read them.
  val s = if (dark) darkColorScheme() else lightColorScheme()
  return s.copy(
    primary = c(primary), onPrimary = c(onPrimary),
    primaryContainer = c(primaryContainer), onPrimaryContainer = c(onPrimaryContainer),
    inversePrimary = c(inversePrimary),
    secondary = c(secondary), onSecondary = c(onSecondary),
    secondaryContainer = c(secondaryContainer), onSecondaryContainer = c(onSecondaryContainer),
    tertiary = c(secondary), onTertiary = c(onSecondary),
    tertiaryContainer = c(secondaryContainer), onTertiaryContainer = c(onSecondaryContainer),
    background = c(background), onBackground = c(onBackground),
    surface = c(surface), onSurface = c(onSurface),
    surfaceVariant = c(surfaceVariant), onSurfaceVariant = c(onSurfaceVariant),
    surfaceTint = c(surface),
    inverseSurface = c(inverseSurface), inverseOnSurface = c(inverseOnSurface),
    error = c(error), onError = c(onError), errorContainer = c(errorContainer), onErrorContainer = c(onErrorContainer),
    outline = c(outline), outlineVariant = c(outlineVariant), scrim = Color.Black,
    surfaceBright = c(surfaceBright), surfaceDim = c(surfaceDim),
    surfaceContainerLowest = c(surfaceContainerLowest), surfaceContainerLow = c(surfaceContainerLow),
    surfaceContainer = c(surfaceContainer), surfaceContainerHigh = c(surfaceContainerHigh),
    surfaceContainerHighest = c(surfaceContainerHighest),
  )
}

/** The brand sky, for icons and graphics: `SkykeepTheme.accent`. */
val LocalAccent = staticCompositionLocalOf { Color(Palette.SKY) }

/**
 * Material 3 Expressive's corner scale, the steps nesting as the desktop's do (an inner radius is
 * the outer one less the gap between): 4 the inner corners of a segmented group and selection
 * checks, 8 chips and thumbnails in lists, 12 fields, the search field, album covers and menus,
 * 16 cards and notices, 20 ([GroupShape]) an inset group's outer corners and floating bars, 28
 * sheets and dialogs. Buttons are pills (CircleShape). A photo in the grid has none, as Apple
 * draws them.
 */
internal val SkykeepShapes = Shapes(
  extraSmall = RoundedCornerShape(4.dp),
  small = RoundedCornerShape(8.dp),
  medium = RoundedCornerShape(12.dp),
  large = RoundedCornerShape(16.dp),
  extraLarge = RoundedCornerShape(28.dp),
)

/**
 * Expressive's largeIncreased step, 20: an inset group's outer corners and floating bars. Its own
 * token because the Material 3 in use (1.4) keeps that step internal; it becomes
 * MaterialTheme.shapes.largeIncreased once the Compose BOM moves to Material 3 1.5.
 */
val GroupShape = RoundedCornerShape(20.dp)

/**
 * The few colours Material's roles don't name, from the desktop's tokens: the hairline between
 * rows (--separator), the quiet fill a control sits on at rest (--fill), and the frost chrome is
 * drawn in while content scrolls under it (--veil-frost: nearly opaque, never a live blur); and
 * [caution], amber for passing trouble (Palette.Roles.caution), so red keeps meaning real risk.
 */
data class Extras(val separator: Color, val fill: Color, val frost: Color, val rim: Color, val shadow: Color, val caution: Color)

private val lightExtras = Extras(
  separator = Color(0x1C151A22), fill = Color(0x12151A22), frost = Color(0xFAF6F8FC),
  rim = Color(0x14151A22), shadow = Color(0x26000000), caution = Color(Palette.light.caution),
)
private val darkExtras = Extras(
  separator = Color(0x21EEF2F7), fill = Color(0x1AEEF2F7), frost = Color(0xF71E242E),
  rim = Color(0x1FEEF2F7), shadow = Color(0x66000000), caution = Color(Palette.dark.caution),
)

val LocalExtras = staticCompositionLocalOf { lightExtras }

/**
 * Skykeep's look: Material 3 underneath (Android's own bars, sheets, switches and back), the
 * fixed brand palette on top, the same on every phone so a status colour always means the same
 * thing; Inter for every word, as on the desktop. Material's standard motion, the calm one meant
 * for utilities; the few expressive moments (a reminder ticked) use Motion's own springs.
 */
@Composable
fun SkykeepTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
  val roles = if (dark) Palette.dark else Palette.light
  CompositionLocalProvider(LocalAccent provides Color(roles.accent), LocalExtras provides if (dark) darkExtras else lightExtras) {
    MaterialTheme(colorScheme = roles.toColorScheme(dark), shapes = SkykeepShapes, typography = Typography, content = content)
  }
}

/** An app's own colour (its mark), for the current light or dark. */
@Composable
fun mark(app: Palette.App): Color = Color(if (isSystemInDarkTheme()) app.dark else app.light)

/**
 * An app's screens in its own theme, as on the desktop: Notes in yellow, Calendar in red, the
 * rest in Skykeep's blue. Only the accent roles change; surfaces and text stay the same.
 */
@Composable
fun AppTheme(app: Palette.App, content: @Composable () -> Unit) {
  val accent = Palette.accent(app, isSystemInDarkTheme()) ?: return content()
  val scheme = MaterialTheme.colorScheme.copy(
    primary = Color(accent.primary), onPrimary = Color(accent.onPrimary),
    primaryContainer = Color(accent.primaryContainer), onPrimaryContainer = Color(accent.onPrimaryContainer),
  )
  MaterialTheme(colorScheme = scheme, shapes = MaterialTheme.shapes, typography = MaterialTheme.typography, content = content)
}
