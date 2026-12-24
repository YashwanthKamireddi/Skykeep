package io.github.yashwanthkamireddi.skykeep.ui.notes

import uniffi.quince_mobile.NSpan

/** Notes' paragraph styles, as the engine numbers them (NSpan.style). */
internal object Para {
  const val TITLE = 0
  const val HEADING = 1
  const val SUBHEADING = 2
  const val MONO = 4
  const val BULLET = 100
  const val DASH = 101
  const val NUMBER = 102
  const val CHECK = 103

  fun isList(style: Int?) = style == BULLET || style == DASH || style == NUMBER || style == CHECK
}

/** The character that stands for an attachment in a note's text. */
internal const val ATTACHMENT = '\uFFFC'

/**
 * A note's formatting kept on its text while it is typed, the way the engine carries it when the
 * text is saved (quince-icloud `ckdocument::carry_runs`), so what the editor draws as you type is
 * what the note is once saved: never a heading that jumps or a checklist that vanishes.
 *
 * The spans are the engine's runs: back to back, covering the whole text, each character set by
 * exactly one. UTF-16 positions throughout, as Kotlin counts a string and the engine sends them.
 */
internal object RichSpans {
  /** Where `old` and `new` differ: the position, how many were removed there and how many put in. */
  fun change(old: String, new: String): Triple<Int, Int, Int> {
    val most = minOf(old.length, new.length)
    var prefix = 0
    while (prefix < most && old[prefix] == new[prefix]) prefix++
    val maxSuffix = minOf(old.length - prefix, new.length - prefix)
    var suffix = 0
    while (suffix < maxSuffix && old[old.length - 1 - suffix] == new[new.length - 1 - suffix]) suffix++
    return Triple(prefix, old.length - prefix - suffix, new.length - prefix - suffix)
  }

  /**
   * [runs], which set `from`, laid over `to`: the same text with one stretch changed. What is new
   * takes the setting of the character just before it (the one after, at the very start), as the
   * engine does: Return at the end of a checklist item makes another item. No formatting at all
   * (a new note): one plain run over `to`. Runs that don't cover `from` give none, as the engine's.
   */
  fun carry(from: String, runs: List<NSpan>, to: String): List<NSpan> {
    if (runs.isEmpty()) return if (to.isEmpty()) emptyList() else listOf(plain(to.length))
    val (at, removed, inserted) = change(from, to)
    val total = runs.sumOf { it.length.toInt() }
    if (at + removed > total) return emptyList()
    val fill = when {
      at > 0 -> runAt(runs, at - 1)
      else -> runAt(runs, at + removed) ?: 0
    } ?: 0
    val out = ArrayList<NSpan>(runs.size + 2)
    var start = 0
    for (r in runs) {
      val end = start + r.length.toInt()
      if (start < at) out.add(r.copy(length = (minOf(end, at) - start).toUInt()))
      start = end
    }
    if (inserted > 0) out.add(runs[fill].copy(length = inserted.toUInt()))
    start = 0
    val tail = at + removed
    for (r in runs) {
      val end = start + r.length.toInt()
      if (end > tail) out.add(r.copy(length = (end - maxOf(start, tail)).toUInt()))
      start = end
    }
    return merged(out)
  }

  /**
   * The checklist item holding position [at] ticked or unticked, at once on screen, before the
   * engine's own tick (noteCheck) is read back. Only that line changes, even inside a run that
   * covers several items set alike.
   */
  fun tick(text: String, runs: List<NSpan>, at: Int, checked: Boolean): List<NSpan> {
    val from = text.lastIndexOf('\n', (at - 1).coerceAtLeast(0)).let { if (at == 0 || it < 0) 0 else it + 1 }
    val newline = text.indexOf('\n', at)
    // The line's own newline goes with it, as Notes keeps a paragraph's setting on its break.
    val to = if (newline < 0) text.length else newline + 1
    val split = splitAt(splitAt(runs, from), to)
    var start = 0
    return merged(
      split.map { r ->
        val s = start
        start += r.length.toInt()
        if (s >= from && s < to && r.style?.toInt() == Para.CHECK) r.copy(checked = checked) else r
      },
    )
  }

  /** The run setting position [pos], by index, or none past the end. */
  private fun runAt(runs: List<NSpan>, pos: Int): Int? {
    var start = 0
    runs.forEachIndexed { i, r ->
      val end = start + r.length.toInt()
      if (pos in start until end) return i
      start = end
    }
    return null
  }

  private fun splitAt(runs: List<NSpan>, pos: Int): List<NSpan> {
    val out = ArrayList<NSpan>(runs.size + 1)
    var start = 0
    for (r in runs) {
      val end = start + r.length.toInt()
      if (pos in (start + 1) until end) {
        out.add(r.copy(length = (pos - start).toUInt()))
        out.add(r.copy(length = (end - pos).toUInt()))
      } else {
        out.add(r)
      }
      start = end
    }
    return out
  }

  /** Runs set alike joined, empty ones dropped, and each one's start counted again. */
  private fun merged(runs: List<NSpan>): List<NSpan> {
    val out = ArrayList<NSpan>(runs.size)
    for (r in runs) {
      if (r.length == 0u) continue
      val last = out.lastOrNull()
      if (last != null && alike(last, r)) out[out.lastIndex] = last.copy(length = last.length + r.length)
      else out.add(r)
    }
    var at = 0u
    return out.map { r -> r.copy(start = at).also { at += r.length } }
  }

  private fun alike(a: NSpan, b: NSpan) = a.copy(start = 0u, length = 0u) == b.copy(start = 0u, length = 0u)

  private fun plain(length: Int) = NSpan(
    start = 0u, length = length.toUInt(), style = null, indent = 0u, checked = null,
    bold = false, italic = false, underline = false, strike = false, link = null, attachment = null, quote = false, emphasis = null,
  )
}

/** One line of a note as the editor draws it: where it is, its paragraph's setting, its list number. */
internal class EditLine(val start: Int, val end: Int, val para: NSpan?, val number: Int)

/** A note's lines, each with the run that sets its first character (its paragraph's setting). */
internal fun editLines(text: String, runs: List<NSpan>): List<EditLine> {
  val out = ArrayList<EditLine>()
  var ri = 0
  var runStart = 0
  var numbered = 0
  var at = 0
  while (true) {
    val nl = text.indexOf('\n', at)
    val end = if (nl < 0) text.length else nl
    while (ri < runs.size && runStart + runs[ri].length.toInt() <= at) { runStart += runs[ri].length.toInt(); ri++ }
    // An empty last line has no character of its own yet: it shows the setting the first one
    // typed will take (the break before it), so Return on a checklist item shows the next circle.
    val para = runs.getOrNull(ri) ?: if (at > 0 && at == text.length) runs.lastOrNull() else null
    numbered = if (para?.style?.toInt() == Para.NUMBER) numbered + 1 else 0
    out.add(EditLine(at, end, para, numbered))
    if (nl < 0) break
    at = nl + 1
  }
  return out
}

/**
 * Room made at the start of lines (a list's mark, its indent) in the editor's view of the text,
 * with every cursor position mapped across, so what is typed is the note's own text. Each entry
 * is (where in the note's text, how many characters of room shown before it), in order.
 */
internal class Room(private val at: IntArray, private val width: IntArray) {
  /** A position in the note's text to where it shows: after any room made at it. */
  fun shown(original: Int): Int {
    var extra = 0
    for (i in at.indices) { if (at[i] <= original) extra += width[i] else break }
    return original + extra
  }

  /** A position on screen to the note's text: anywhere inside room made is the line's start. */
  fun original(shown: Int): Int {
    var extra = 0
    for (i in at.indices) {
      val roomStart = at[i] + extra
      if (shown < roomStart) break
      if (shown < roomStart + width[i]) return at[i]
      extra += width[i]
    }
    return shown - extra
  }
}
