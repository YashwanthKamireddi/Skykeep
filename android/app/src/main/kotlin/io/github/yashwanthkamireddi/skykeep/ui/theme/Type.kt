package io.github.yashwanthkamireddi.skykeep.ui.theme

import androidx.compose.material3.Typography
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import io.github.yashwanthkamireddi.skykeep.R
import kotlin.math.exp

/**
 * Inter, the desktop's own face (tokens.css --font-ui), bundled as one variable font: Latin,
 * Greek and Cyrillic, weights 400 to 700 (res/font/inter.ttf, about 240 kB in the APK). Chinese
 * falls back to the phone's own CJK face, as it does on the desktop. Sizes stay in sp, so the
 * person's font size still scales every line.
 *
 * Two optical sizes: Inter's text cut under 20 sp, its display cut (tighter, finer) for titles,
 * as Apple's SF Text and SF Display split.
 */
private fun inter(opsz: Float) = FontFamily(
  listOf(FontWeight.Normal, FontWeight.Medium, FontWeight.SemiBold, FontWeight.Bold).map { w ->
    Font(
      R.font.inter, weight = w,
      variationSettings = FontVariation.Settings(FontVariation.weight(w.weight), FontVariation.Setting("opsz", opsz)),
    )
  },
)

val InterText = inter(14f)
val InterDisplay = inter(32f)

/**
 * Inter's own tracking curve (rsms.me/inter/dynmetrics): tighter as text grows, a touch looser
 * under 12 sp, so a large title doesn't sit loose and a caption doesn't clot.
 */
internal fun tracking(size: Float): Float = (-0.0223f + 0.185f * exp(-0.1745f * size))

private fun style(size: Int, line: Int, weight: FontWeight = FontWeight.Normal) = TextStyle(
  fontFamily = if (size >= 20) InterDisplay else InterText,
  fontSize = size.sp, lineHeight = line.sp, fontWeight = weight,
  letterSpacing = tracking(size.toFloat()).em,
  // Each paragraph runs the way its own words do: Arabic or Hebrew from the right, whatever
  // language the phone is in, as iOS sets it.
  textDirection = TextDirection.Content,
)

/**
 * Apple's ramp (Large Title, Title 1–3, Headline, Body, Subhead, Footnote, Caption) in Material's
 * roles, one step smaller than iOS points because Inter's x-height is larger than SF's. Every
 * line height at least 1.25 times its size, so text still reads at a 200% font scale.
 *
 * displayLarge 34/42 a big number · displaySmall 32/40 Bold the large bar's expanded title (the
 * style Material's large flexible bar reads, kept the same as headlineLarge) · headlineLarge
 * 32/40 Bold a screen's large title ·
 * headlineMedium 28/36 Bold the Welcome headline · headlineSmall 22/28 SemiBold a sheet's title ·
 * titleLarge 20/26 SemiBold a section ("My Lists") · titleMedium 16/22 SemiBold a row's headline ·
 * titleSmall 15/20 SemiBold · bodyLarge 16/22 text · bodyMedium 15/20 secondary text ·
 * bodySmall 13/18 footnotes and captions · labelLarge 16/22 SemiBold buttons · labelMedium 13/18
 * Medium · labelSmall 11/14 Medium the tab bar, nothing smaller.
 */
val Typography = Typography(
  displayLarge = style(34, 42, FontWeight.Bold),
  displayMedium = style(30, 38, FontWeight.Bold),
  displaySmall = style(32, 40, FontWeight.Bold),
  headlineLarge = style(32, 40, FontWeight.Bold),
  headlineMedium = style(28, 36, FontWeight.Bold),
  headlineSmall = style(22, 28, FontWeight.SemiBold),
  titleLarge = style(20, 26, FontWeight.SemiBold),
  titleMedium = style(16, 22, FontWeight.SemiBold),
  titleSmall = style(15, 20, FontWeight.SemiBold),
  bodyLarge = style(16, 22),
  bodyMedium = style(15, 20),
  bodySmall = style(13, 18),
  labelLarge = style(16, 22, FontWeight.SemiBold),
  labelMedium = style(13, 18, FontWeight.Medium),
  labelSmall = style(11, 14, FontWeight.Medium),
)

/**
 * Figures all one width ("tnum"), for counts, times, sizes and storage: "12 of 340" holds still
 * while it counts instead of jittering as each digit changes.
 */
val TextStyle.tabular: TextStyle get() = copy(fontFeatureSettings = "tnum")
