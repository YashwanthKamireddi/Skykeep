package io.github.yashwanthkamireddi.skykeep.ui.notes

import uniffi.quince_mobile.NFormat
import uniffi.quince_mobile.NMark
import uniffi.quince_mobile.NSpan

/** Notes' paragraph styles, as the engine numbers them (NSpan.style). */
internal object Para {
  const val TITLE = 0
  const val HEADING = 1
  const val SUBHEADING = 2
  /** Body as Apple sometimes stores it; none is body too. */
  const val BODY = 3
  const val MONO = 4
  const val BULLET = 100
  const val DASH = 101
  const val NUMBER = 102
  const val CHECK = 103

  /** How far in a line goes, as the engine allows (note_style::MAX_INDENT). */
  const val MAX_INDENT = 8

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
   * takes the setting of the character just before it (at the start of a line, that line's; at
   * the very start, the one after), as the engine does: Return at the end of a checklist item
   * makes another item. A line Return makes takes what Notes gives a new line ([newLine]); Return
   * in the middle of a line keeps both halves as they were. No formatting at all (a new note): one
   * plain run over `to`. Runs that don't cover `from` give none, as the engine's.
   */
  fun carry(from: String, runs: List<NSpan>, to: String): List<NSpan> {
    if (runs.isEmpty()) return if (to.isEmpty()) emptyList() else listOf(plain(to.length))
    val (at, removed, inserted) = change(from, to)
    val total = runs.sumOf { it.length.toInt() }
    if (at + removed > total) return emptyList()
    // At the start of a line: that line's own setting (an empty line's is its newline), never an
    // attachment's; on the empty last line, which has none, the line before's as a new line takes it.
    val own = runAt(runs, at + removed)?.takeIf { runs[it].attachment == null }
    val fill = when {
      at == 0 -> runs[runAt(runs, at + removed) ?: 0]
      to[at - 1] == '\n' -> own?.let { runs[it] } ?: newLine(runs[runAt(runs, at - 1) ?: 0])
      else -> runs[runAt(runs, at - 1) ?: 0]
    }
    val out = ArrayList<NSpan>(runs.size + 2)
    var start = 0
    for (r in runs) {
      val end = start + r.length.toInt()
      if (start < at) out.add(r.copy(length = (minOf(end, at) - start).toUInt()))
      start = end
    }
    if (inserted > 0) out.add(fill.copy(length = inserted.toUInt()))
    start = 0
    val tail = at + removed
    for (r in runs) {
      val end = start + r.length.toInt()
      if (end > tail) out.add(r.copy(length = (end - maxOf(start, tail)).toUInt()))
      start = end
    }
    // Each line a newline typed here starts, when it holds nothing that was there before but its
    // break: a new line, newline included.
    val stop = at + inserted
    var each: MutableList<NSpan>? = null
    for (k in at until stop) {
      if (to[k] != '\n') continue
      val lineEnd = lineEnd(to, k + 1)
      if (lineEnd > stop && to.getOrNull(stop) != '\n') continue
      val units = each ?: unitsOf(merged(out)).also { each = it }
      for (i in k + 1 until minOf(lineEnd, units.size)) units[i] = newLine(units[i])
    }
    return merged(each ?: out)
  }

  /**
   * The setting Notes gives a new line made after one set as [p]: Body after a Title, Heading or
   * Subheading; an unticked item after a checklist item, ticked or not. Lists, quotes, marks and
   * the rest go on as they are.
   */
  fun newLine(p: NSpan): NSpan = p.copy(
    style = p.style?.takeIf { it.toInt() !in Para.TITLE..Para.SUBHEADING },
    checked = if (p.checked == true) false else p.checked,
  )

  /** One run of length 1 per character. */
  private fun unitsOf(runs: List<NSpan>): MutableList<NSpan> {
    val out = ArrayList<NSpan>(runs.sumOf { it.length.toInt() })
    for (r in runs) repeat(r.length.toInt()) { out.add(r.copy(start = 0u, length = 1u)) }
    return out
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

  /**
   * [runs] over [text] with [formats] set over `start..end`, as the engine sets them
   * (quince-icloud `note_style::restyle`), shown at once before the engine's own answer is read
   * back. Paragraph changes reach every line the stretch touches, newline included; marks reach
   * its letters only, never a newline, a line break or an attachment. Null when [runs] don't
   * cover [text].
   */
  fun format(text: String, runs: List<NSpan>, start: Int, end: Int, formats: List<NFormat>): List<NSpan>? {
    val total = text.length
    if (runs.sumOf { it.length.toInt() } != total) return null
    if (total == 0) return emptyList()
    val s = minOf(start, end).coerceIn(0, total)
    val e = maxOf(start, end).coerceIn(0, total)
    val each = unitsOf(runs)
    if (formats.any { it !is NFormat.Mark }) {
      val last = if (e > s) e - 1 else s
      var at = lineStart(text, s)
      val to = if (last < total) lineEnd(text, last) else total
      while (at < to) {
        val stop = lineEnd(text, at)
        // A line's setting is its last character's (its newline), as Apple reads it.
        var p = each[stop - 1]
        for (f in formats) p = when (f) {
          is NFormat.Style -> restyled(p, f.style?.toInt())
          is NFormat.Indent -> p.copy(indent = (p.indent.toInt() + f.by).coerceIn(0, Para.MAX_INDENT).toUInt())
          is NFormat.Mark -> p
        }
        for (i in at until stop) each[i] = each[i].copy(style = p.style, indent = p.indent, checked = p.checked, quote = p.quote)
        at = stop
      }
    }
    for (f in formats) {
      if (f !is NFormat.Mark) continue
      for (i in s until e) {
        if (!isLetter(text[i])) continue
        each[i] = when (f.mark) {
          NMark.BOLD -> each[i].copy(bold = f.on)
          NMark.ITALIC -> each[i].copy(italic = f.on)
          NMark.UNDERLINE -> each[i].copy(underline = f.on)
          NMark.STRIKE -> each[i].copy(strike = f.on)
        }
      }
    }
    return merged(each)
  }

  /** A line set in [style]: a checklist item keeps its tick (a new one is unticked); out of a list it is not indented. */
  private fun restyled(p: NSpan, style: Int?) = p.copy(
    style = style?.toUInt(),
    checked = if (style == Para.CHECK) (if (p.style?.toInt() == Para.CHECK) p.checked ?: false else false) else null,
    indent = if (Para.isList(style)) p.indent else 0u,
  )

  /** A character marks reach: not a newline, a line break or an attachment's. */
  private fun isLetter(c: Char) = c != '\n' && c != '\u2028' && c != ATTACHMENT

  /** Where the line holding [at] starts. */
  fun lineStart(text: String, at: Int) = if (at <= 0) 0 else text.lastIndexOf('\n', at - 1) + 1

  /** Where the line holding [at] ends: just past its newline, or at the end of the text. */
  fun lineEnd(text: String, at: Int) = text.indexOf('\n', at).let { if (it < 0) text.length else it + 1 }

  /** Whether the cursor is on an empty last line, which has no character to hold a style until one is typed. */
  fun onEmptyLastLine(text: String, start: Int, end: Int) =
    start == end && start == text.length && (text.isEmpty() || text.last() == '\n')

  /**
   * The setting the empty last line shows, and what is typed there takes, with [typing]'s line
   * changes laid on: none when there are none (it shows the line before's, as typing carries it).
   */
  fun tail(text: String, runs: List<NSpan>, typing: Typing): NSpan? {
    if (typing.para.isEmpty()) return null
    val base = (if (text.isEmpty()) null else runs.lastOrNull())?.let(::newLine)?.copy(start = 0u, length = 1u) ?: plain(1)
    return format("x", listOf(base), 0, 1, typing.para)?.singleOrNull()
  }

  /** The lines the stretch `start..end` touches, as [format] reaches them. */
  fun linesTouched(text: String, runs: List<NSpan>, start: Int, end: Int, tail: NSpan? = null): List<EditLine> {
    val s = minOf(start, end); val e = maxOf(start, end)
    val from = lineStart(text, s)
    val to = lineStart(text, if (e > s) e - 1 else s)
    return editLines(text, runs, tail).filter { it.start in from..to }
  }

  /** The formatting where the cursor is, or across what is selected, as the format bar shows it. */
  fun formatAt(text: String, runs: List<NSpan>, start: Int, end: Int, typing: Typing): FormatAt {
    val s = minOf(start, end).coerceIn(0, text.length)
    val e = maxOf(start, end).coerceIn(0, text.length)
    val tail = tail(text, runs, typing)
    val para = linesTouched(text, runs, s, s, tail).firstOrNull()?.para
    fun has(mark: NMark, of: NSpan) = when (mark) { NMark.BOLD -> of.bold; NMark.ITALIC -> of.italic; NMark.UNDERLINE -> of.underline; NMark.STRIKE -> of.strike }
    fun on(mark: NMark): Boolean {
      if (s == e) {
        typing.marks[mark]?.let { return it }
        // What is typed takes the setting just before it, as the engine carries it.
        val r = runAt(runs, if (s > 0) s - 1 else 0)?.let { runs[it] } ?: return false
        return has(mark, r)
      }
      var any = false
      var at = 0
      for (r in runs) {
        val from = maxOf(at, s); val to = minOf(at + r.length.toInt(), e)
        for (i in from until to) if (isLetter(text[i])) { if (!has(mark, r)) return false; any = true }
        at += r.length.toInt()
      }
      return any
    }
    return FormatAt(
      style = para?.style?.toInt()?.takeIf { it != Para.BODY },
      indent = para?.indent?.toInt() ?: 0,
      bold = on(NMark.BOLD), italic = on(NMark.ITALIC), underline = on(NMark.UNDERLINE), strike = on(NMark.STRIKE),
    )
  }

  private fun alike(a: NSpan, b: NSpan) = a.copy(start = 0u, length = 0u) == b.copy(start = 0u, length = 0u)

  private fun plain(length: Int) = NSpan(
    start = 0u, length = length.toUInt(), style = null, indent = 0u, checked = null,
    bold = false, italic = false, underline = false, strike = false, link = null, attachment = null, quote = false, emphasis = null,
  )
}

/**
 * What is typed next takes when nothing is selected, as Notes keeps it: B, I, U or S tapped with
 * the cursor in the text, and a style chosen on the empty last line, which has no character to
 * hold one yet. Let go of when the cursor moves.
 */
internal data class Typing(val marks: Map<NMark, Boolean> = emptyMap(), val para: List<NFormat> = emptyList()) {
  val isEmpty get() = marks.isEmpty() && para.isEmpty()
  val formats: List<NFormat> get() = para + marks.map { (m, on) -> NFormat.Mark(m, on) }
}

/** The formatting at the cursor, as the format bar shows it: the line's style (none is body), its indent, the marks. */
internal data class FormatAt(val style: Int?, val indent: Int, val bold: Boolean, val italic: Boolean, val underline: Boolean, val strike: Boolean) {
  fun has(mark: NMark) = when (mark) { NMark.BOLD -> bold; NMark.ITALIC -> italic; NMark.UNDERLINE -> underline; NMark.STRIKE -> strike }
}

/** One line of a note as the editor draws it: where it is, its paragraph's setting, its list number. */
internal class EditLine(val start: Int, val end: Int, val para: NSpan?, val number: Int)

/**
 * A note's lines, each with the run that sets its first character (its paragraph's setting).
 * [tail]: what the empty last line is set as, when a style was chosen there before typing.
 */
internal fun editLines(text: String, runs: List<NSpan>, tail: NSpan? = null): List<EditLine> {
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
    // typed will take (the break before it, as a new line takes it), so Return on a checklist
    // item shows the next, empty circle and Return after a Title shows Body.
    val para = runs.getOrNull(ri) ?: (if (at == text.length) tail else null) ?: if (at > 0 && at == text.length) runs.lastOrNull()?.let(RichSpans::newLine) else null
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
