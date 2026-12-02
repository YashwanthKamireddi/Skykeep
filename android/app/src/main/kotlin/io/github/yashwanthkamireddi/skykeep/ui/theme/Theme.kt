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
  // elevation never washes a surface blue. Bright and dim: the plain surface.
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
    surfaceBright = c(surface), surfaceDim = c(surface),
    surfaceContainerLowest = c(surfaceContainerLowest), surfaceContainerLow = c(surfaceContainerLow),
    surfaceContainer = c(surfaceContainer), surfaceContainerHigh = c(surfaceContainerHigh),
    surfaceContainerHighest = c(surfaceContainerHighest),
  )
}

/** The brand sky, for icons and graphics: `SkykeepTheme.accent`. */
val LocalAccent = staticCompositionLocalOf { Color(Palette.SKY) }

/**
 * Corners that nest, as the desktop's do (an inner radius is the outer one less the gap between):
 * 8 a chip or thumbnail, 10 a field or tile glyph, 14 a button's square cousins and album
 * covers, 18 an inset group or card, 28 a sheet's top and dialogs.
 */
private val SkykeepShapes = Shapes(
  extraSmall = RoundedCornerShape(8.dp),
  small = RoundedCornerShape(10.dp),
  medium = RoundedCornerShape(14.dp),
  large = RoundedCornerShape(18.dp),
  extraLarge = RoundedCornerShape(28.dp),
)

/**
 * The few colours Material's roles don't name, from the desktop's tokens: the hairline between
 * rows (--separator), the quiet fill a control sits on at rest (--fill), and the frost chrome is
 * drawn in while content scrolls under it (--veil-frost: nearly opaque, never a live blur).
 */
data class Extras(val separator: Color, val fill: Color, val frost: Color, val rim: Color, val shadow: Color)

val LocalExtras = staticCompositionLocalOf {
  Extras(Color(0x1C151A22), Color(0x12151A22), Color(0xF5F6F8FC), Color(0x14151A22), Color(0x22000000))
}

private val lightExtras = Extras(
  separator = Color(0x1C151A22), fill = Color(0x12151A22), frost = Color(0xFAF6F8FC),
  rim = Color(0x14151A22), shadow = Color(0x26000000),
)
private val darkExtras = Extras(
  separator = Color(0x21EEF2F7), fill = Color(0x1AEEF2F7), frost = Color(0xF71E242E),
  rim = Color(0x1FEEF2F7), shadow = Color(0x66000000),
)

/**
 * Skykeep's look: Material 3 underneath (Android's own navigation, sheets, switches and back),
 * the fixed brand palette on top, the same on every phone so a status colour always means the
 * same thing; Inter for every word, as on the desktop. Material 3's standard motion scheme, the
 * calm one meant for utilities; the one expressive moment (a reminder ticked) uses Motion.tick.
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
