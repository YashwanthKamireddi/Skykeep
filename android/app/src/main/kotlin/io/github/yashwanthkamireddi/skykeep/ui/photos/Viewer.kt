package io.github.yashwanthkamireddi.skykeep.ui.photos

import android.app.Activity
import android.content.ContextWrapper
import android.widget.VideoView
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.util.lerp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import coil3.ImageLoader
import coil3.compose.AsyncImage
import io.github.yashwanthkamireddi.skykeep.Clock
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.FullScreen
import io.github.yashwanthkamireddi.skykeep.ui.theme.Motion
import io.github.yashwanthkamireddi.skykeep.ui.theme.Palette
import io.github.yashwanthkamireddi.skykeep.ui.theme.fading
import io.github.yashwanthkamireddi.skykeep.ui.theme.moving
import io.github.yashwanthkamireddi.skykeep.ui.theme.reducedMotion
import java.io.File
import java.time.Instant
import java.time.ZoneId
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.PFlag
import uniffi.quince_mobile.PSize

/**
 * A photo moving between its cell and the screen: its frame from one place to another, the black
 * behind it and the photo itself from one strength to another.
 */
private class Flight(
  val from: Rect, val to: Rect,
  val dimFrom: Float, val dimTo: Float,
  val shownFrom: Float = 1f, val shownTo: Float = 1f,
)

/**
 * A photo dragged down to close: where the finger has taken it. At 40% of the screen's height it
 * is down to 0.7 of its size and the black behind it is gone.
 */
@Stable
private class Swipe {
  var drag by mutableStateOf(Offset.Zero)
  var height = 1f
  val fraction get() = (drag.y / (0.4f * height)).coerceIn(0f, 1f)
  val scale get() = 1f - 0.3f * fraction
}

/** What a page tells the viewer of a drag down on its photo. */
private interface Dismiss {
  fun start()
  fun drag(delta: Offset)
  fun end(velocityY: Float)
}

/**
 * A photo full screen, grown out of its cell in the grid. Swipe for the next, pinch or double-tap
 * to zoom, tap to show or hide the bars, drag down to put it back into its cell (the grid shows
 * through as it goes); Share, Favorite and Delete (with Undo) at the bottom; a film plays where
 * it is. [from] is the cell it was opened from, in the window; none after a rotation, when it is
 * simply there.
 */
@Composable
internal fun Viewer(
  engine: AccountInterface, shown: Shown, start: Int, from: Rect?, readOnly: Boolean, spot: GridSpot,
  onPage: (Int) -> Unit, onLift: (String?) -> Unit, onClosed: () -> Unit, onFlag: (String, PFlag, Boolean, Int?) -> Unit,
) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  val loader = remember { Pictures.loader(context) }
  FullScreen()
  LightSystemBars()
  val now by rememberUpdatedState(shown)
  val idx = shown.idx
  val pager = rememberPagerState(initialPage = start) { idx.ids.size }
  // The viewer's pictures: as sharp as the screen's long side.
  val px = remember { context.resources.displayMetrics.let { maxOf(it.widthPixels, it.heightPixels) } }
  var bars by remember { mutableStateOf(true) }
  var origin by remember { mutableStateOf(Offset.Zero) }
  var box by remember { mutableStateOf(IntSize.Zero) }
  // Waiting for its first layout to grow out of the cell: nothing drawn yet.
  var pending by remember { mutableStateOf(from != null) }
  var flight by remember { mutableStateOf<Flight?>(null) }
  val t = remember { Animatable(1f) }
  val swipe = remember { Swipe() }
  var dragging by remember { mutableStateOf(false) }
  var closing by remember { mutableStateOf(false) }
  val reduced = reducedMotion()
  val fly = moving(Motion.spatialSlow<Float>())
  val springBack = moving(Motion.spatialDefault<Offset>())
  val crossfade = fading(Motion.effectsDefault<Float>())

  /** Where the photo sits fitted to the screen, from its proportions. */
  fun fitted(id: String): Rect {
    val w = box.width.toFloat()
    val h = box.height.toFloat()
    val a = Pictures.aspect(context, id) ?: (w / h)
    return if (w / h > a) {
      val fw = h * a
      Rect((w - fw) / 2, 0f, (w + fw) / 2, h)
    } else {
      val fh = w / a
      Rect(0f, (h - fh) / 2, w, (h + fh) / 2)
    }
  }

  /**
   * Back into its cell from wherever it is (dragged down, or fitted): with animations off it
   * fades; with its cell out of sight it shrinks away where it is.
   */
  fun close() {
    if (closing) return
    closing = true
    scope.launch {
      val id = now.idx.ids.getOrNull(pager.currentPage)
      if (id == null || box == IntSize.Zero) {
        onClosed()
        return@launch
      }
      val fit = fitted(id)
      val s = swipe.scale
      val centre = Offset(box.width / 2f, box.height / 2f)
      val at = Rect(centre + (fit.topLeft - centre) * s + swipe.drag, fit.size * s)
      val dim = 1f - swipe.fraction
      val cell = spot.cell(id)?.translate(-origin)
      flight = when {
        reduced -> Flight(at, at, dim, 0f, 1f, 0f)
        cell != null -> Flight(at, cell, dim, 0f)
        else -> Flight(at, Rect(at.center - Offset(at.width * 0.3f, at.height * 0.3f), at.size * 0.6f), dim, 0f, 1f, 0f)
      }
      swipe.drag = Offset.Zero
      dragging = false
      t.snapTo(0f)
      t.animateTo(1f, if (reduced) crossfade else fly)
      onClosed()
    }
  }
  BackHandler(onBack = ::close)

  val dismiss = remember {
    object : Dismiss {
      override fun start() { dragging = true }
      override fun drag(delta: Offset) { swipe.drag += delta }
      override fun end(velocityY: Float) {
        // Past 15% of the height, or flicked down: it goes back; otherwise it springs back.
        if (swipe.drag.y > 0.15f * box.height || velocityY > 1000f * context.resources.displayMetrics.density) close()
        else scope.launch {
          animate(Offset.VectorConverter, swipe.drag, Offset.Zero, animationSpec = springBack) { v, _ -> swipe.drag = v }
          dragging = false
        }
      }
    }
  }

  // Grown out of its cell once the screen is measured.
  LaunchedEffect(Unit) {
    if (!pending) return@LaunchedEffect
    snapshotFlow { box }.first { it != IntSize.Zero }
    val id = idx.ids[pager.currentPage]
    val fit = fitted(id)
    val cell = from?.translate(-origin) ?: fit
    flight = if (reduced) Flight(fit, fit, 0f, 1f, 0f, 1f) else Flight(cell, fit, 0f, 1f)
    pending = false
    t.snapTo(0f)
    t.animateTo(1f, if (reduced) crossfade else fly)
    flight = null
  }

  // The photo shown is out of the grid (its cell left empty), and the grid follows it, so its
  // cell is in sight to close into; the page opened on is left where it was tapped.
  LaunchedEffect(pager) {
    var first = true
    snapshotFlow { now.idx.ids.getOrNull(pager.settledPage) }.collect { id ->
      if (id == null) return@collect
      val page = pager.settledPage
      onPage(page)
      onLift(id)
      if (!first) spot.show(id, now.rowOf[page] + spot.lead)
      first = false
    }
  }

  Box(
    Modifier.fillMaxSize()
      .onGloballyPositioned {
        origin = it.positionInRoot()
        box = it.size
        swipe.height = it.size.height.toFloat()
      }
      .drawBehind {
        val f = flight
        val dim = when {
          pending -> 0f
          f != null -> lerp(f.dimFrom, f.dimTo, t.value)
          else -> 1f - swipe.fraction
        }
        drawRect(Color(Palette.VIEWER), alpha = dim)
      },
  ) {
    HorizontalPager(
      pager, key = { idx.ids[it] }, beyondViewportPageCount = 1,
      modifier = Modifier.fillMaxSize().graphicsLayer { alpha = if (pending || flight != null) 0f else 1f },
    ) { page ->
      val current = pager.currentPage == page
      Page(engine, loader, idx.ids[page], video = (idx.marks[page].toInt() and 3) == 1, current = current, px = px, swipe = if (current) swipe else null, dismiss = dismiss) { bars = !bars }
    }
    flight?.let { f ->
      val id = idx.ids.getOrNull(pager.currentPage)
      if (id != null) {
        Box(
          Modifier
            .layout { m, c ->
              val r = lerp(f.from, f.to, t.value)
              val p = m.measure(Constraints.fixed(r.width.roundToInt().coerceAtLeast(1), r.height.roundToInt().coerceAtLeast(1)))
              layout(c.maxWidth, c.maxHeight) { p.place(r.left.roundToInt(), r.top.roundToInt()) }
            }
            .graphicsLayer { alpha = lerp(f.shownFrom, f.shownTo, t.value) }
            .clipToBounds(),
        ) {
          Picture(engine, loader, id, px, ContentScale.Crop, null, Modifier.fillMaxSize())
        }
      }
    }
    val at = pager.currentPage.coerceIn(0, maxOf(0, idx.ids.size - 1))
    if (idx.ids.isNotEmpty()) {
      val id = idx.ids[at]
      val favorite = (idx.marks[at].toInt() and 4) != 0
      val chrome = bars && !pending && flight == null && !dragging
      AnimatedVisibility(chrome, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.TopStart)) {
        Row(Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Black.copy(alpha = 0.55f), Color.Transparent))).statusBarsPadding().padding(start = 8.dp, end = 8.dp, top = 4.dp, bottom = 24.dp), verticalAlignment = Alignment.CenterVertically) {
          ViewerButton(R.drawable.ic_back, stringResource(R.string.action_back), ::close)
          Spacer(Modifier.width(8.dp))
          Text(
            Instant.ofEpochSecond(idx.taken[at]).atZone(ZoneId.systemDefault()).format(Clock.dateAndTime(context, "yMMMd")),
            style = MaterialTheme.typography.titleSmall, color = Color.White,
          )
        }
      }
      AnimatedVisibility(chrome, enter = fadeIn(), exit = fadeOut(), modifier = Modifier.align(Alignment.BottomCenter)) {
        Row(
          Modifier.fillMaxWidth().background(Brush.verticalGradient(listOf(Color.Transparent, Color.Black.copy(alpha = 0.55f)))).navigationBarsPadding().padding(start = 24.dp, end = 24.dp, top = 28.dp, bottom = 10.dp),
          horizontalArrangement = Arrangement.SpaceBetween,
        ) {
          ViewerButton(R.drawable.ic_share, stringResource(R.string.action_share), { scope.launch { share(context, engine, listOf(id)) } })
          // A shared album's photo is looked at and shared, never changed from here.
          if (!readOnly) {
            ViewerButton(if (favorite) R.drawable.ic_heart_fill else R.drawable.ic_heart, stringResource(if (favorite) R.string.photos_unfavorite else R.string.photos_favorite), { onFlag(id, PFlag.FAVORITE, !favorite, null) })
            ViewerButton(R.drawable.ic_trash, stringResource(R.string.action_delete), { onFlag(id, PFlag.DELETED, true, R.string.photos_moved_to_deleted); if (idx.ids.size <= 1) close() })
          }
        }
      }
    }
  }
}

/** Light status and navigation bar icons while the viewer's black is behind them, as they were after. */
@Composable
private fun LightSystemBars() {
  val view = LocalView.current
  DisposableEffect(view) {
    val window = generateSequence(view.context) { (it as? ContextWrapper)?.baseContext }.filterIsInstance<Activity>().firstOrNull()?.window
      ?: return@DisposableEffect onDispose {}
    val controller = WindowCompat.getInsetsController(window, view)
    val status = controller.isAppearanceLightStatusBars
    val nav = controller.isAppearanceLightNavigationBars
    controller.isAppearanceLightStatusBars = false
    controller.isAppearanceLightNavigationBars = false
    onDispose {
      controller.isAppearanceLightStatusBars = status
      controller.isAppearanceLightNavigationBars = nav
    }
  }
}

/**
 * One photo in the viewer: fitted to the screen, its thumbnail until the sharper picture comes.
 * At its own size one finger swipes to the next (the pager's) or drags it down to close; two
 * pinch. Zoomed, a finger pans within the photo's edges. A double tap zooms to where it was
 * tapped, or back out.
 */
@Composable
private fun Page(engine: AccountInterface, loader: ImageLoader, id: String, video: Boolean, current: Boolean, px: Int, swipe: Swipe?, dismiss: Dismiss, onTap: () -> Unit) {
  val context = LocalContext.current
  val scope = rememberCoroutineScope()
  var film by remember { mutableStateOf<File?>(null) }
  var playing by remember { mutableStateOf(false) }
  LaunchedEffect(current) { if (!current) playing = false }
  LaunchedEffect(playing) {
    if (playing && film == null) film = fetched(context, engine, id, PSize.VIDEO, video = true)
  }
  var scale by remember { mutableFloatStateOf(1f) }
  var offset by remember { mutableStateOf(Offset.Zero) }
  LaunchedEffect(current) { if (!current) { scale = 1f; offset = Offset.Zero } }
  val swiping by rememberUpdatedState(swipe)
  val zoomSpec = moving(Motion.spatialDefault<Float>())
  BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
    val w = constraints.maxWidth.toFloat()
    val h = constraints.maxHeight.toFloat()
    val centre = Offset(w / 2, h / 2)
    fun fit(): Size {
      val a = Pictures.aspect(context, id) ?: (w / h)
      return if (w / h > a) Size(h * a, h) else Size(w, w / a)
    }
    /** An offset kept within the photo's edges at scale [s]: no black beyond them comes into view. */
    fun bound(o: Offset, s: Float): Offset {
      val f = fit()
      val mx = maxOf(0f, (f.width * s - w) / 2)
      val my = maxOf(0f, (f.height * s - h) / 2)
      return Offset(o.x.coerceIn(-mx, mx), o.y.coerceIn(-my, my))
    }
    fun zoomTo(target: Float, at: Offset) {
      val s0 = scale
      val o0 = offset
      val p = at - centre
      val o1 = if (target <= 1f) Offset.Zero else bound(p - (p - o0) * (target / s0), target)
      scope.launch { animate(0f, 1f, animationSpec = zoomSpec) { v, _ -> scale = lerp(s0, target, v); offset = lerp(o0, o1, v) } }
    }
    val f = film
    if (playing && f != null) {
      AndroidView({ c -> VideoView(c).apply { setVideoPath(f.path); setOnPreparedListener { it.isLooping = false; start() } } }, Modifier.fillMaxSize())
    } else {
      Picture(
        engine, loader, id, px, ContentScale.Fit, stringResource(if (video) R.string.photos_video else R.string.photos_photo),
        Modifier.fillMaxSize()
          .pointerInput(id, w, h) {
            detectTapGestures(onTap = { onTap() }, onDoubleTap = { p -> zoomTo(if (scale > 1f) 1f else 2.5f, p) })
          }
          .pointerInput(id, w, h) {
            val slop = viewConfiguration.touchSlop
            awaitEachGesture {
              val first = awaitFirstDown(requireUnconsumed = false)
              // 0: not yet known; 1: pinching or panning a zoomed photo; 2: dragging down to close; 3: the pager's.
              var mode = if (scale > 1f) 1 else 0
              var moved = Offset.Zero
              val tracker = VelocityTracker().apply { addPosition(first.uptimeMillis, first.position) }
              while (true) {
                val event = awaitPointerEvent()
                val pressed = event.changes.filter { it.pressed }
                if (pressed.isEmpty()) break
                if (pressed.size >= 2 && mode != 2) mode = 1
                when (mode) {
                  1 -> {
                    val z = event.calculateZoom()
                    val pan = event.calculatePan()
                    val c = event.calculateCentroid(useCurrent = true) - centre
                    val s = (scale * z).coerceIn(1f, 5f)
                    offset = if (s > 1f) bound(c - (c - offset) * (s / scale) + pan, s) else Offset.Zero
                    scale = s
                    event.changes.forEach { it.consume() }
                  }
                  0, 2 -> {
                    val change = event.changes.firstOrNull { it.id == first.id && it.pressed } ?: break
                    tracker.addPosition(change.uptimeMillis, change.position)
                    if (mode == 0) {
                      moved += change.positionChange()
                      if (moved.getDistance() > slop) {
                        mode = if (swiping != null && moved.y > 0 && abs(moved.y) > abs(moved.x)) 2.also { dismiss.start() } else 3
                      }
                    }
                    if (mode == 2) {
                      dismiss.drag(change.positionChange())
                      change.consume()
                    }
                  }
                }
              }
              if (mode == 2) dismiss.end(tracker.calculateVelocity().y)
            }
          }
          .graphicsLayer {
            // Its own zoom, then the drag down to close, which only a photo at its own size has.
            val d = swiping?.scale ?: 1f
            val g = swiping?.drag ?: Offset.Zero
            scaleX = scale * d
            scaleY = scale * d
            translationX = offset.x * d + g.x
            translationY = offset.y * d + g.y
          },
      )
      if (video) IconButton(onClick = { playing = true }, modifier = Modifier.size(72.dp).background(Color.Black.copy(alpha = 0.4f), CircleShape)) {
        Icon(painterResource(R.drawable.ic_play), contentDescription = stringResource(R.string.photos_play), tint = Color.White, modifier = Modifier.size(36.dp))
      }
    }
  }
}

/**
 * A photo as the viewer draws it: its thumbnail at once, and the sharper picture over it once it
 * comes (and if it can't be had, offline, the thumbnail stays).
 */
@Composable
private fun Picture(engine: AccountInterface, loader: ImageLoader, id: String, px: Int, scale: ContentScale, description: String?, modifier: Modifier) {
  val context = LocalContext.current
  val thumb = remember(id) { thumbRequest(context, engine, id, 360) }
  val sharp = remember(id, px) { pictureRequest(context, engine, id, px) }
  Box(modifier) {
    AsyncImage(thumb, contentDescription = null, imageLoader = loader, contentScale = scale, modifier = Modifier.fillMaxSize())
    AsyncImage(sharp, contentDescription = description, imageLoader = loader, contentScale = scale, modifier = Modifier.fillMaxSize())
  }
}

/** A control over a photo: a white glyph on a sheer dark disc, legible on any picture. */
@Composable
private fun ViewerButton(icon: Int, label: String, onClick: () -> Unit) {
  Box(
    Modifier.size(48.dp).clip(CircleShape).clickable(onClick = onClick, role = Role.Button).semantics { contentDescription = label },
    contentAlignment = Alignment.Center,
  ) {
    Box(Modifier.size(42.dp).background(Color.Black.copy(alpha = 0.32f), CircleShape).border(1.dp, Color.White.copy(alpha = 0.18f), CircleShape), contentAlignment = Alignment.Center) {
      Icon(painterResource(icon), contentDescription = null, tint = Color.White, modifier = Modifier.size(21.dp))
    }
  }
}
