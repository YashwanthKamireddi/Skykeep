package io.github.yashwanthkamireddi.skykeep.ui.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.adaptive.ExperimentalMaterial3AdaptiveApi
import androidx.compose.material3.adaptive.currentWindowAdaptiveInfoV2
import androidx.compose.material3.adaptive.layout.ListDetailPaneScaffoldRole
import androidx.compose.material3.adaptive.layout.PaneAdaptedValue
import androidx.compose.material3.adaptive.layout.calculatePaneScaffoldDirective
import androidx.compose.material3.adaptive.layout.calculatePaneScaffoldDirectiveWithTwoPanesOnMediumWidth
import androidx.compose.material3.adaptive.navigation.BackNavigationBehavior
import androidx.compose.material3.adaptive.navigation3.ListDetailSceneStrategy
import androidx.compose.material3.adaptive.navigation3.LocalListDetailSceneScope
import androidx.compose.material3.adaptive.navigation3.rememberListDetailSceneStrategy
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.navigation3.runtime.NavKey
import androidx.navigation3.scene.SceneStrategy
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBeside
import kotlin.math.floor

/*
 * Tablets and open foldables: an app's list and what it opens side by side, as iPad apps and
 * Material's list-detail layout show them. Notes: folders | notes | the note (the folders step
 * aside for the note where only two fit); Reminders: lists | a list; Drive: iCloud Drive | a
 * folder; Calendar: the calendar | an event; Contacts: everyone | a card. Each page stays a page on its tab's back stack, so the same stack is a phone's pushes on
 * a narrow window and panes on a wide one, and resizing between them keeps what is open, and
 * where each list was scrolled.
 */

/** Where a page goes when list and detail share the window. */
internal enum class Pane { List, Detail, Extra }

/**
 * The pane a page takes on [stack]: each app's root is the list, what it opens the detail. A note
 * opened from a folder is the third pane beside that folder; one opened with no folder under it
 * (from Search, or a shortcut) is the detail beside Notes' folders.
 */
internal fun paneOf(stack: List<NavKey>, key: Key): Pane? = when (key) {
  Key.NotesHome, Key.RemindersHome, Key.DriveHome, Key.ContactsHome -> Pane.List
  is Key.NotesFolder, is Key.RemindersList, is Key.DriveFolder, is Key.Contact, is Key.CalendarEvent -> Pane.Detail
  // The calendar takes the whole window until an event opens beside it: a month squeezed into a
  // list's width beside a blank pane would show nothing a whole one doesn't.
  Key.CalendarHome -> if (stack.lastIndexOf(key) in 0 until stack.lastIndex) Pane.List else null
  // Editing an event takes its place beside the calendar; a new one opens beside it.
  is Key.EventEdit -> {
    val at = stack.lastIndexOf(key).let { if (it < 0) stack.size else it }
    if ((0 until at).any { stack[it] is Key.CalendarEvent }) Pane.Extra else Pane.Detail
  }
  // A card's editor takes its place beside everyone, as an event's does.
  is Key.ContactEdit -> {
    val at = stack.lastIndexOf(key).let { if (it < 0) stack.size else it }
    if ((0 until at).any { stack[it] is Key.Contact }) Pane.Extra else Pane.Detail
  }
  is Key.Note -> {
    val at = stack.lastIndexOf(key).let { if (it < 0) stack.size else it }
    if ((0 until at).any { stack[it] is Key.NotesFolder }) Pane.Extra else Pane.Detail
  }
  else -> null
}

/**
 * How wide each pane would be in an area [width] wide that fits [parts] of them: the list narrow
 * (an iPad's sidebar and list columns), the page shown last taking the rest. Whole dp, so a window
 * being resized only lays the panes out again when they change.
 */
@Immutable
internal data class PaneWidths(val list: Dp, val detail: Dp, val extra: Dp)

internal fun paneWidths(width: Dp, parts: Int, fontScale: Float = 1f): PaneWidths {
  fun whole(d: Dp) = Dp(floor(d.value))
  // Larger text widens the list, so its words never break mid-word.
  val grow = fontScale.coerceIn(1f, 1.5f)
  return if (parts >= 3) {
    val list = whole((width * 0.24f).coerceIn(240.dp * grow, 300.dp * grow))
    val detail = whole((width * 0.3f).coerceIn(300.dp * grow, 380.dp * grow))
    PaneWidths(list, detail, (width - list - detail).coerceAtLeast(0.dp))
  } else {
    val list = whole((width * 0.38f).coerceIn(260.dp * grow, 360.dp * grow).coerceAtMost(width / 2))
    PaneWidths(list, list, (width - list).coerceAtLeast(0.dp))
  }
}

/**
 * Navigation 3 metadata for a page in [pane]: Material's list-detail roles and the width it would
 * like. A list with nothing open beside it leaves the detail blank, as an iPad does.
 */
@OptIn(ExperimentalMaterial3AdaptiveApi::class)
internal fun paneMetadata(pane: Pane?, widths: PaneWidths): Map<String, Any> = when (pane) {
  null -> emptyMap()
  Pane.List -> ListDetailSceneStrategy.listPane(detailPlaceholder = { Hairline(Modifier) }) +
    ListDetailSceneStrategy.preferredPaneSize(width = widths.list)
  Pane.Detail -> ListDetailSceneStrategy.detailPane() + ListDetailSceneStrategy.preferredPaneSize(width = widths.detail)
  Pane.Extra -> ListDetailSceneStrategy.extraPane() + ListDetailSceneStrategy.preferredPaneSize(width = widths.extra)
}

/**
 * The scene strategy for a tab's pages, and how many panes fit side by side: two from a medium
 * window (an open foldable, a tablet upright), three from a large one, one on a phone (where the
 * pages push as they always have). Clear of a fold's hinge when it separates the screen (a book
 * held half open), so no pane is ever split by it.
 */
@OptIn(ExperimentalMaterial3AdaptiveApi::class)
@Composable
internal fun rememberPanes(): Pair<SceneStrategy<NavKey>, Int> {
  val info = currentWindowAdaptiveInfoV2()
  // With the largest text a medium window keeps one pane (Material's own default there): two
  // would break every word in half.
  val large = androidx.compose.ui.platform.LocalDensity.current.fontScale > 1.3f
  val directive = (if (large) calculatePaneScaffoldDirective(info) else calculatePaneScaffoldDirectiveWithTwoPanesOnMediumWidth(info))
    // Panes meet at a hairline, as an iPad's columns do, rather than across a gap.
    .copy(horizontalPartitionSpacerSize = 0.dp)
  // Back takes one page off, as on a phone: the folder opened inside a folder, not both.
  val strategy = rememberListDetailSceneStrategy<NavKey>(backNavigationBehavior = BackNavigationBehavior.PopLatest, directive = directive)
  return strategy to directive.maxHorizontalPartitions
}

/**
 * The page open beside a list (the folder, list or note it opened), for the list to mark its row;
 * null when nothing of it is shown beside the list.
 */
internal val LocalOpenBeside = compositionLocalOf<Key?> { null }

/**
 * A page as a pane: whether it sits beside the page it was opened from ([LocalBeside], which takes
 * its Back away and draws the hairline at its edge), and which of its rows is open beside it
 * ([LocalOpenBeside], [above] being the page over it on the stack).
 */
@OptIn(ExperimentalMaterial3AdaptiveApi::class)
@Composable
internal fun PaneFrame(pane: Pane?, above: Key?, content: @Composable () -> Unit) {
  val value = LocalListDetailSceneScope.current?.scaffoldTransitionScope?.scaffoldStateTransition?.targetState
  fun shown(p: Pane?) = value != null && p != null && value[
    when (p) {
      Pane.List -> ListDetailPaneScaffoldRole.List
      Pane.Detail -> ListDetailPaneScaffoldRole.Detail
      Pane.Extra -> ListDetailPaneScaffoldRole.Extra
    },
  ] == PaneAdaptedValue.Expanded
  val parent = when (pane) { Pane.Detail -> Pane.List; Pane.Extra -> Pane.Detail; else -> null }
  val child = when (pane) { Pane.List -> Pane.Detail; Pane.Detail -> Pane.Extra; else -> null }
  val beside = shown(parent)
  CompositionLocalProvider(LocalBeside provides beside, LocalOpenBeside provides above?.takeIf { shown(child) }) {
    Box(Modifier.fillMaxSize()) {
      content()
      if (beside) Hairline(Modifier.align(Alignment.CenterStart))
    }
  }
}

/** The hairline between two panes, at the leading edge of the one on the trailing side. */
@Composable
private fun Hairline(modifier: Modifier) {
  VerticalDivider(modifier.fillMaxHeight(), thickness = Dp.Hairline, color = MaterialTheme.colorScheme.outlineVariant)
}
