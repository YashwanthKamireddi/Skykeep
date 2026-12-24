package io.github.yashwanthkamireddi.skykeep.ui.theme

import androidx.compose.ui.unit.dp

/**
 * The spacing scale: a 4 dp grid, so every gap is one of a few steps and screens line up with
 * each other. Named by their place where a screen needs the same one everywhere (the page's
 * margin, the gap between groups, a row's least height).
 */
object Space {
  val x1 = 4.dp
  val x2 = 8.dp
  val x3 = 12.dp
  val x4 = 16.dp
  val x5 = 20.dp
  val x6 = 24.dp
  val x8 = 32.dp
  val x10 = 40.dp

  /** The page's side margin on a phone. */
  val page = x4
  /** A group's own text (its label, its footer, a large title) sits this far in from the page. */
  val inset = x4 + x1
  /** Between two groups, as Settings spaces them. */
  val group = 28.dp
  /** A row's least height; its touch target is never under [touch]. */
  val row = 52.dp
  val touch = 48.dp
  /** Between two segments of an inset group. */
  val segment = 2.dp
}

/**
 * Elevation by tone: surfaces are flat and told apart by colour. Only chrome that floats over
 * content casts a shadow, and only these two depths, so a lifted thing always means the same.
 */
object Elevation {
  /** The floating bars, the selection toolbar, the create button (Material's level 2). */
  val floating = 3.dp
  /** Sheets and menus (level 3). */
  val sheet = 6.dp
}

/** Sizes of the few marks every screen shares. */
object Marks {
  /** A glyph in a row or a bar. */
  val icon = 24.dp
  /** A small glyph beside a line of text (a status, a chevron). */
  val small = 16.dp
  /** A row's leading tile, as Settings marks its rows. */
  val tile = 30.dp
  /** A row's avatar or thumbnail. */
  val avatar = 40.dp
}
