package io.github.yashwanthkamireddi.skykeep.ui.photos

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animate
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.interaction.collectIsDraggedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import coil3.ImageLoader
import coil3.compose.AsyncImage
import coil3.request.Disposable
import coil3.request.ImageRequest
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalFullScreen
import io.github.yashwanthkamireddi.skykeep.ui.kit.frost
import io.github.yashwanthkamireddi.skykeep.ui.theme.LocalExtras
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.Space
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading
import io.github.yashwanthkamireddi.skykeep.ui.theme.moving
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sqrt
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import uniffi.quince_mobile.AccountInterface

/** How many photos a row holds: the steps a pinch moves between, as Photos has a few. */
internal val LEVELS = intArrayOf(3, 5, 8)

/** The steps on a wide window (an open foldable, a tablet), as Photos on an iPad fits more to a row. */
internal val WIDE_LEVELS = intArrayOf(5, 7, 10)

/** The steps for the window shown in: [WIDE_LEVELS] from a medium window, [LEVELS] on a phone. */
@OptIn(androidx.compose.material3.adaptive.ExperimentalMaterial3AdaptiveApi::class)
@Composable
internal fun gridLevels(): IntArray =
  if (androidx.compose.material3.adaptive.currentWindowAdaptiveInfoV2().windowSizeClass
      .isWidthAtLeastBreakpoint(androidx.window.core.layout.WindowSizeClass.WIDTH_DP_MEDIUM_LOWER_BOUND)) WIDE_LEVELS else LEVELS

/**
 * Where the grid's cells are on the screen, for a photo opening out of its cell and closing back
 * into it: the grid's place, what its bars cover at the top and foot (pixels), and how many
 * items come before its first row.
 */
@Stable
internal class GridSpot(val state: LazyGridState) {
  var origin = Offset.Zero
  var top = 0
  var bottom = 0
  var lead = 0

  /** Where the photo's cell is drawn now, in the window, or null when it is scrolled out of sight. */
  fun cell(id: String): Rect? {
    val info = state.layoutInfo
    val item = info.visibleItemsInfo.firstOrNull { it.key == id } ?: return null
    val y = item.offset.y - info.viewportStartOffset
    return Rect(origin + Offset(item.offset.x.toFloat(), y.toFloat()), item.size.toSize())
  }

  /**
   * The photo's cell (grid item [item]) scrolled clear of the bars if it isn't, about the middle,
   * so the photo shown in the viewer always has its cell to go back to.
   */
  suspend fun show(id: String, item: Int) {
    val info = state.layoutInfo
    val h = info.viewportSize.height
    val shown = info.visibleItemsInfo.firstOrNull { it.key == id }
    if (shown != null) {
      val y = shown.offset.y - info.viewportStartOffset
      if (y >= top && y + shown.size.height <= h - bottom) return
    }
    val cell = shown?.size?.height ?: info.visibleItemsInfo.lastOrNull()?.size?.height ?: 0
    val before = -info.viewportStartOffset
    state.scrollToItem(item, before - top - (h - top - bottom - cell) / 2)
  }
}

/**
 * The grid: months headed, photos square and edge to edge with a hairline between, as Photos
 * draws them. Two fingers scale it with the fingers, and past halfway to the next step it flows
 * into that many a row, the photo under the fingers staying there; let go, it settles. Hold a
 * photo to select it and drag on to select every photo between. A long library gets a scrubber
 * on the right edge that names the month under the thumb, and the month in view floats at the
 * top while it scrolls. [notices] sit at the foot of a view in Apple's order, at the top of one
 * newest first.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun Grid(
  engine: AccountInterface, shown: Shown, columns: Int, levels: IntArray, selected: Set<String>, spot: GridSpot, lifted: State<String?>,
  notices: @Composable () -> Unit, top: Dp,
  onColumns: (Int) -> Unit, onTap: (Int) -> Unit, onSelected: (Set<String>) -> Unit, modifier: Modifier,
) {
  val state = spot.state
  val idx = shown.idx
  val rows = shown.rows
  val lead = if (shown.oldestFirst) 0 else 1
  spot.lead = lead
  val context = LocalContext.current
  val loader = remember { Pictures.loader(context) }
  // Each month's row and its name, in order.
  val months = remember(rows) { rows.withIndex().filter { it.value is Cell.Month }.map { it.index to (it.value as Cell.Month).label } }
  val scope = rememberCoroutineScope()
  val density = LocalDensity.current
  val haptics = LocalHapticFeedback.current
  val scrollLabel = stringResource(R.string.photos_scroll_by_date)
  // The tab bar steps aside while a photo is open over the grid; the grid keeps its foot as it
  // was, so nothing under the photo moves and closing lands on the cell it came from.
  val full = LocalFullScreen.current.value
  val bar = LocalBottomBar.current
  val held = remember { floatArrayOf(bar.value) }
  if (!full) held[0] = bar.value
  val bottom = held[0].dp + Space.x4

  // The pinch: the grid's scale with the fingers, about where they are.
  var zoom by remember { mutableFloatStateOf(1f) }
  var focus by remember { mutableStateOf(Offset.Zero) }
  var pinching by remember { mutableStateOf(false) }
  val settling = remember { arrayOfNulls<Job>(1) }
  val stepped = remember { longArrayOf(0L) }
  // A held drag selecting: the photo it began on, and what was selected before it.
  var dragFrom by remember { mutableStateOf<Int?>(null) }
  val dragBase = remember { arrayOf<Set<String>>(emptySet()) }
  val now by rememberUpdatedState(shown)
  val cols by rememberUpdatedState(columns)
  val steps by rememberUpdatedState(levels)
  val picked by rememberUpdatedState(selected)
  val setColumns by rememberUpdatedState(onColumns)
  val select by rememberUpdatedState(onSelected)
  val settle = moving(Motion.spatialDefault<Float>())
  val place = moving(Motion.spatialDefault<IntOffset>())
  val fade = fading(Motion.effectsFast<Float>())

  /** The photo (its place as shown) under a point of the grid, if one is. */
  fun photoAt(p: Offset): Int? {
    val info = state.layoutInfo
    val before = -info.viewportStartOffset
    val item = info.visibleItemsInfo.firstOrNull {
      p.x >= it.offset.x && p.x < it.offset.x + it.size.width && p.y >= it.offset.y + before && p.y < it.offset.y + before + it.size.height
    } ?: return null
    val s = now
    return (s.rows.getOrNull(item.index - (if (s.oldestFirst) 0 else 1)) as? Cell.Photo)?.at
  }

  /** A drag selecting reached [p]: every photo from where it began to here selected. */
  fun dragTo(p: Offset) {
    val from = dragFrom ?: return
    val at = photoAt(p) ?: return
    val ids = now.idx.ids
    if (from !in ids.indices || at !in ids.indices) return
    val range = (minOf(from, at)..maxOf(from, at)).map { ids[it] }
    select(dragBase[0] + range)
  }

  /**
   * Past halfway (by ratio) to the next step, the grid takes it: the scale is rebased so nothing
   * jumps, and the row under the fingers is scrolled to stay under them; the other photos glide
   * to their new places.
   */
  fun step(time: Long) {
    // One step a moment: the grid is laid out at the new count before the next is weighed.
    if (time - stepped[0] < 150) return
    val c = cols
    val at = steps
    val i = at.indexOf(c).takeIf { it >= 0 } ?: at.indices.minBy { abs(at[it] - c) }
    val wide = c / zoom
    // A little past halfway, so a step just taken isn't undone by the fingers trembling there.
    val next = when {
      i > 0 && wide < sqrt(c * at[i - 1].toFloat()) / 1.08f -> at[i - 1]
      i < at.lastIndex && wide > sqrt(c * at[i + 1].toFloat()) * 1.08f -> at[i + 1]
      else -> return
    }
    stepped[0] = time
    val info = state.layoutInfo
    val before = -info.viewportStartOffset
    val anchor = info.visibleItemsInfo.minByOrNull {
      val dx = it.offset.x + it.size.width / 2f - focus.x
      val dy = it.offset.y + before + it.size.height / 2f - focus.y
      dx * dx + dy * dy
    }
    if (anchor != null) {
      val y = (anchor.offset.y + before).toFloat()
      val to = focus.y + (y - focus.y) * c / next
      state.requestScrollToItem(anchor.index, before - to.roundToInt())
    }
    zoom *= next / c.toFloat()
    setColumns(next)
  }

  // A view in Apple's order stays at its foot while it is there: new photos, or a notice, coming
  // in below keep the newest in sight, as Photos does, until the person scrolls up.
  if (shown.oldestFirst) LaunchedEffect(state) {
    var pinned: Boolean? = null
    snapshotFlow { Triple(state.canScrollForward, state.isScrollInProgress, state.layoutInfo.totalItemsCount) }.collect { (more, scrolling, n) ->
      if (n == 0) return@collect
      val steering = pinching || dragFrom != null || lifted.value != null
      if (pinned == true && more && !scrolling && !steering) state.scrollToItem(n - 1)
      else pinned = !more
    }
  }

  BoxWithConstraints(modifier.fillMaxWidth().onGloballyPositioned { spot.origin = it.positionInRoot() }) {
    val px = with(density) { (maxWidth / columns).roundToPx() }
    spot.top = with(density) { top.roundToPx() }
    spot.bottom = with(density) { bottom.roundToPx() }

    // The next two rows' thumbnails asked for ahead, the way the grid is scrolling, so a fling
    // meets pictures already in memory; asked again (and the last ask let go) each new row.
    LaunchedEffect(shown, columns, px) {
      var ahead: List<Disposable> = emptyList()
      var lastFirst = -1
      try {
        snapshotFlow { state.layoutInfo.visibleItemsInfo.takeIf { it.isNotEmpty() }?.let { it.first().index to it.last().index } }
          .filterNotNull().distinctUntilChanged()
          .collect { (first, last) ->
            val forward = first >= lastFirst
            lastFirst = first
            val range = if (forward) (last + 1)..(last + 2 * columns) else (first - 2 * columns) until first
            ahead.forEach { it.dispose() }
            ahead = range.mapNotNull { (rows.getOrNull(it - lead) as? Cell.Photo)?.let { c -> loader.enqueue(thumbRequest(context, engine, idx.ids[c.at], px)) } }
          }
      } finally {
        ahead.forEach { it.dispose() }
      }
    }

    LazyVerticalGrid(
      GridCells.Fixed(columns), state = state,
      horizontalArrangement = Arrangement.spacedBy(2.dp), verticalArrangement = Arrangement.spacedBy(2.dp),
      contentPadding = PaddingValues(top = top, bottom = bottom),
      modifier = Modifier.fillMaxSize()
        .graphicsLayer {
          scaleX = zoom
          scaleY = zoom
          transformOrigin = if (size.width > 0f && size.height > 0f) TransformOrigin(focus.x / size.width, focus.y / size.height) else TransformOrigin.Center
        }
        .pointerInput(Unit) {
          // Seen before the grid scrolls: two fingers pinch (one still scrolls); a held photo's
          // drag selects, scrolling by itself near the top or the foot.
          awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false)
            var pinch = false
            var edge = 0f
            var last = Offset.Zero
            var rolling: Job? = null
            try {
              while (true) {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                val down = event.changes.filter { it.pressed }
                if (down.isEmpty()) break
                if (!pinch && down.size >= 2 && dragFrom == null) {
                  pinch = true
                  pinching = true
                  settling[0]?.cancel()
                  // A pinch begun while the last settles keeps its point, so nothing jumps.
                  if (zoom == 1f) focus = event.calculateCentroid(useCurrent = true)
                }
                if (pinch) {
                  val c = cols
                  zoom = (zoom * event.calculateZoom()).coerceIn(c / (steps.last() * 1.3f), c * 1.3f / steps.first())
                  step(event.changes.first().uptimeMillis)
                  event.changes.forEach { it.consume() }
                } else if (dragFrom != null) {
                  last = down.first().position
                  dragTo(last)
                  val zone = 64.dp.toPx()
                  val h = size.height
                  edge = when {
                    last.y < spot.top + zone -> -(1f - ((last.y - spot.top) / zone).coerceIn(0f, 1f))
                    last.y > h - spot.bottom - zone -> 1f - ((h - spot.bottom - last.y) / zone).coerceIn(0f, 1f)
                    else -> 0f
                  }
                  if (rolling == null) rolling = scope.launch {
                    while (true) {
                      withFrameNanos { }
                      if (edge != 0f) {
                        state.scrollBy(edge * 28.dp.toPx())
                        dragTo(last)
                      }
                    }
                  }
                  event.changes.forEach { it.consume() }
                }
              }
            } finally {
              rolling?.cancel()
              dragFrom = null
              if (pinch) settling[0] = scope.launch {
                animate(zoom, 1f, animationSpec = settle) { v, _ -> zoom = v }
                pinching = false
              }
            }
          }
        },
    ) {
      if (lead == 1) item(key = "notices", span = { GridItemSpan(maxLineSpan) }, contentType = "notices") { notices() }
      items(
        rows.size,
        key = { i -> when (val c = rows[i]) { is Cell.Month -> "m${c.first}"; is Cell.Photo -> idx.ids[c.at] } },
        span = { i -> if (rows[i] is Cell.Month) GridItemSpan(maxLineSpan) else GridItemSpan(1) },
        contentType = { i -> if (rows[i] is Cell.Month) 0 else 1 },
      ) { i ->
        val motion = Modifier.animateItem(fadeInSpec = fade, placementSpec = place, fadeOutSpec = fade)
        when (val c = rows[i]) {
          is Cell.Month -> Text(
            c.label, style = MaterialTheme.typography.titleLarge,
            modifier = motion.padding(start = Space.inset, top = if (c.first == 0) 4.dp else 24.dp, bottom = 10.dp),
          )
          is Cell.Photo -> {
            val id = idx.ids[c.at]
            val m = idx.marks[c.at].toInt()
            Thumb(
              loader, rememberThumb(engine, id, px), id, video = (m and 3) == 1, favorite = (m and 4) != 0, picked = id in selected, lifted = lifted,
              onTap = { onTap(c.at) },
              onHold = {
                dragBase[0] = picked
                dragFrom = c.at
                select(picked + id)
              },
              modifier = motion,
            )
          }
        }
      }
      if (lead == 0) item(key = "notices", span = { GridItemSpan(maxLineSpan) }, contentType = "notices") { notices() }
    }

    var scrubbing by remember { mutableStateOf<String?>(null) }
    var scrubY by remember { mutableFloatStateOf(0f) }
    if (idx.ids.size > 300) {
      // The scrubber: drag the right edge to move through the years; the month shows beside it,
      // with a tick each time it changes.
      Box(
        Modifier.align(Alignment.CenterEnd).width(36.dp).fillMaxHeight()
          .semantics { contentDescription = scrollLabel }
          .pointerInput(rows) {
            detectVerticalDragGestures(
              onDragStart = { scrubY = it.y },
              onDragEnd = { scrubbing = null },
              onDragCancel = { scrubbing = null },
            ) { change, _ ->
              scrubY = change.position.y.coerceIn(0f, size.height.toFloat())
              val target = ((scrubY / size.height) * (rows.size - 1)).roundToInt()
              val month = months.lastOrNull { it.first <= target }?.second
              if (month != null && scrubbing != null && month != scrubbing) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
              scrubbing = month
              scope.launch { state.scrollToItem(target + lead) }
            }
          },
      )
      scrubbing?.let { label ->
        Surface(
          color = MaterialTheme.colorScheme.inverseSurface, contentColor = MaterialTheme.colorScheme.inverseOnSurface,
          shape = MaterialTheme.shapes.medium,
          modifier = Modifier.align(Alignment.TopEnd).offset { IntOffset(-with(density) { 48.dp.roundToPx() }, scrubY.roundToInt() - 40) },
        ) { Text(label, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) }
      }
    }
    DatePill(state, months, lead, visible = scrubbing == null && lifted.value == null && !pinching, modifier = Modifier.align(Alignment.TopCenter).padding(top = top + Space.x2))
  }
}

/**
 * The month in view, floating at the top while the person scrolls the grid and for a second
 * after, as Photos names where you are.
 */
@Composable
private fun DatePill(state: LazyGridState, months: List<Pair<Int, String>>, lead: Int, visible: Boolean, modifier: Modifier) {
  if (months.isEmpty()) return
  val dragged by state.interactionSource.collectIsDraggedAsState()
  val scrolling = state.isScrollInProgress
  var showing by remember { mutableStateOf(false) }
  LaunchedEffect(dragged, scrolling) {
    if (dragged) showing = true
    else if (!scrolling) { delay(1_000); showing = false }
  }
  val label by remember(months, lead) {
    derivedStateOf {
      val row = state.firstVisibleItemIndex - lead
      var lo = 0
      var hi = months.lastIndex
      while (lo < hi) {
        val mid = (lo + hi + 1) / 2
        if (months[mid].first <= row) lo = mid else hi = mid - 1
      }
      months[lo].second
    }
  }
  val fade = fading(Motion.effectsDefault<Float>())
  AnimatedVisibility(showing && visible, enter = fadeIn(fade), exit = fadeOut(fade), modifier = modifier) {
    Text(
      label, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurface,
      modifier = Modifier.frost(CircleShape, LocalExtras.current).padding(horizontal = 14.dp, vertical = 8.dp),
    )
  }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Thumb(
  loader: ImageLoader, request: ImageRequest, id: String, video: Boolean, favorite: Boolean, picked: Boolean, lifted: State<String?>,
  onTap: () -> Unit, onHold: () -> Unit, modifier: Modifier,
) {
  Box(
    modifier.aspectRatio(1f)
      // Out of the grid while it is open in the viewer: its cell is left empty, as Photos does.
      .drawWithContent { if (lifted.value != id) drawContent() }
      .background(MaterialTheme.colorScheme.surfaceContainerHigh)
      .combinedClickable(onClick = onTap, onLongClick = onHold, onLongClickLabel = stringResource(R.string.photos_select)),
  ) {
    AsyncImage(
      request, contentDescription = stringResource(if (video) R.string.photos_video else R.string.photos_photo), imageLoader = loader,
      contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize(),
    )
    if (favorite) Icon(painterResource(R.drawable.ic_heart_fill), contentDescription = stringResource(R.string.photos_favorite), tint = Color.White, modifier = Modifier.align(Alignment.BottomStart).padding(5.dp).size(14.dp))
    if (video) Icon(painterResource(R.drawable.ic_play), contentDescription = null, tint = Color.White, modifier = Modifier.align(Alignment.BottomEnd).padding(5.dp).size(14.dp))
    if (picked) {
      Box(Modifier.fillMaxSize().background(Color.White.copy(alpha = 0.18f)))
      Box(
        Modifier.align(Alignment.BottomEnd).padding(6.dp).size(22.dp).background(MaterialTheme.colorScheme.primary, CircleShape).border(1.5.dp, Color.White, CircleShape),
        contentAlignment = Alignment.Center,
      ) { Icon(painterResource(R.drawable.ic_check), contentDescription = stringResource(R.string.photos_selected_mark), tint = MaterialTheme.colorScheme.onPrimary, modifier = Modifier.size(14.dp)) }
    }
  }
}
