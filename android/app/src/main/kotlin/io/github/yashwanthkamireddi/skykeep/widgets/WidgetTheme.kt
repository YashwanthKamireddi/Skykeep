package io.github.yashwanthkamireddi.skykeep.widgets

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.glance.GlanceTheme
import androidx.glance.material3.ColorProviders
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.toColorScheme

private val SkykeepColors = ColorProviders(
  light = Palette.light.toColorScheme(dark = false),
  dark = Palette.dark.toColorScheme(dark = true),
)

/**
 * The widgets in Skykeep's own palette, light and dark, as the app is: brand first, the same on
 * every phone, so a widget reads as Skykeep's beside the app it opens. (Taken from the
 * wallpaper, they differed from phone to phone.)
 */
@Composable
internal fun SkykeepWidgetTheme(content: @Composable () -> Unit) {
  GlanceTheme(colors = SkykeepColors, content = content)
}

internal fun parseHexColour(hex: String?, fallback: Color = Color(Palette.Smart.TODAY)): Color =
  hex?.removePrefix("#")?.takeIf { it.length == 6 }?.toLongOrNull(16)
    ?.let { Color(0xFF000000L or it) } ?: fallback
