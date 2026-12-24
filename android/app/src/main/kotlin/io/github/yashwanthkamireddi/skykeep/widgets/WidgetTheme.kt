package io.github.yashwanthkamireddi.skykeep.widgets

import android.os.Build
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.glance.GlanceTheme
import androidx.glance.color.DynamicThemeColorProviders
import androidx.glance.material3.ColorProviders
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.toColorScheme

private val SkykeepColors = ColorProviders(
  light = Palette.light.toColorScheme(dark = false),
  dark = Palette.dark.toColorScheme(dark = true),
)

/**
 * The widget sits in the launcher's world, so on Android 12 and later its surface takes the
 * wallpaper's colours as the launcher and the phone's own widgets do (spec C.1); before 12, which
 * has no such colours, Skykeep's palette. The list's own colour stays on its name and ticks either
 * way, as on an iPhone.
 */
@Composable
internal fun SkykeepWidgetTheme(content: @Composable () -> Unit) {
  GlanceTheme(
    colors = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) DynamicThemeColorProviders else SkykeepColors,
    content = content,
  )
}

internal fun parseHexColour(hex: String?, fallback: Color = Color(Palette.Smart.TODAY)): Color =
  hex?.removePrefix("#")?.takeIf { it.length == 6 }?.toLongOrNull(16)
    ?.let { Color(0xFF000000L or it) } ?: fallback
