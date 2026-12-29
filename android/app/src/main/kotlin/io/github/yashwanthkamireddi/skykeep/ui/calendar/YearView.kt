package io.github.yashwanthkamireddi.skykeep.ui.calendar

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.tabular
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.format.TextStyle
import kotlinx.coroutines.flow.distinctUntilChanged

private const val FIRST_YEAR = 1900
private const val YEARS = 300

/**
 * The years one under another, twelve small months each, as iPhone's Calendar shows them: today
 * marked, this month's name in the app's red. A month tapped opens it.
 */
@Composable
internal fun Years(year: Int, first: DayOfWeek, today: LocalDate, onYear: (Int) -> Unit, onMonth: (YearMonth) -> Unit) {
  val list = rememberLazyListState(year - FIRST_YEAR)
  LaunchedEffect(year) { if (list.firstVisibleItemIndex != year - FIRST_YEAR && !list.isScrollInProgress) list.animateScrollToItem(year - FIRST_YEAR) }
  LaunchedEffect(list) { snapshotFlow { list.firstVisibleItemIndex }.distinctUntilChanged().collect { onYear(FIRST_YEAR + it) } }
  LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(start = Space.page, end = Space.page, bottom = LocalBottomBar.current + Space.x6)) {
    items(YEARS, key = { it }) { i ->
      val y = FIRST_YEAR + i
      Column(Modifier.padding(top = Space.x3, bottom = Space.x4), verticalArrangement = Arrangement.spacedBy(Space.x3)) {
        Text(
          y.toString(), style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(start = Space.x1).semantics { heading() },
          color = if (y == today.year) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
        )
        HorizontalDivider(color = LocalExtras.current.separator)
        for (row in 0 until 4) Row(horizontalArrangement = Arrangement.spacedBy(Space.x4)) {
          for (c in 1..3) SmallMonth(YearMonth.of(y, row * 3 + c), first, today, Modifier.weight(1f), onMonth)
        }
      }
    }
  }
}

@Composable
private fun SmallMonth(month: YearMonth, first: DayOfWeek, today: LocalDate, modifier: Modifier, onMonth: (YearMonth) -> Unit) {
  val locale = LocalConfiguration.current.locales[0]
  val scheme = MaterialTheme.colorScheme
  val measurer = rememberTextMeasurer(cacheSize = 32)
  // Fixed to its seventh of a third of the width, whatever the text size: a map of the year, not text to read.
  val style = MaterialTheme.typography.labelSmall.tabular.copy(fontSize = 9.5.sp / LocalDensity.current.fontScale, letterSpacing = 0.sp, lineHeight = 11.sp / LocalDensity.current.fontScale)
  val current = YearMonth.from(today) == month
  Column(modifier.clip(MaterialTheme.shapes.small).clickable(role = Role.Button) { onMonth(month) }.semantics(mergeDescendants = true) {}.padding(vertical = Space.x1)) {
    Text(
      month.month.getDisplayName(TextStyle.SHORT_STANDALONE, locale).replaceFirstChar { it.titlecase() },
      style = MaterialTheme.typography.titleSmall, maxLines = 1, color = if (current) scheme.primary else scheme.onSurface, modifier = Modifier.padding(start = 2.dp, bottom = 2.dp),
    )
    Canvas(Modifier.fillMaxWidth().aspectRatio(1.1f)) {
      val w = size.width / 7
      val h = size.height / 6
      val lead = Math.floorMod(month.atDay(1).dayOfWeek.value - first.value, 7)
      for (d in 1..month.lengthOfMonth()) {
        val at = lead + d - 1
        val centre = Offset(w * (at % 7 + 0.5f), h * (at / 7 + 0.5f))
        val isToday = current && d == today.dayOfMonth
        if (isToday) drawCircle(scheme.primary, minOf(w, h) / 2 + 1.dp.toPx(), centre)
        val text = measurer.measure(d.toString(), if (isToday) style.copy(fontWeight = FontWeight.Bold) else style, maxLines = 1, softWrap = false)
        drawText(text, if (isToday) scheme.onPrimary else scheme.onSurface, Offset(centre.x - text.size.width / 2f, centre.y - text.size.height / 2f))
      }
    }
  }
}
