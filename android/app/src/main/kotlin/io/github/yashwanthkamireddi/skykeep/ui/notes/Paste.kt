package io.github.yashwanthkamireddi.skykeep.ui.notes

import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import uniffi.quince_mobile.NFormat
import uniffi.quince_mobile.NMark
import uniffi.quince_mobile.NSet

/**
 * What was copied, as Notes sets it: bold, headings, lists and ticks kept, from another app's HTML
 * (a web page, Google Docs, a chat) or from Markdown copied as plain text. The text field pastes
 * plain text only, whichever way it was asked (its menu, a keyboard's clipboard), so the paste is
 * recognised as it lands ([pasted]) and what it was copied with is laid on it.
 */
internal object Paste {
  /** Text as copied, and what sets it: [parts] over UTF-16 positions in [text]. */
  data class Rich(val text: String, val parts: List<NSet>)

  /** Longer than this is a file, not a paste: kept as the plain text it came as. */
  private const val MOST = 400_000

  /**
   * The formatting of [inserted], when it is what the clipboard holds. The clipboard is looked at
   * only for more than a word at once, so ordinary typing and a keyboard's suggestions never are.
   */
  fun pasted(context: Context, inserted: String): Rich? {
    val words = inserted.trim()
    if (words.length < 12 && words.none { it.isWhitespace() }) return null
    val board = context.getSystemService(ClipboardManager::class.java) ?: return null
    val html = board.primaryClipDescription?.hasMimeType(ClipDescription.MIMETYPE_TEXT_HTML) == true
    if (!html) return markdown(inserted)
    val item = runCatching { board.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0) }.getOrNull() ?: return null
    fun bare(s: CharSequence?) = s?.filterNot { it.isWhitespace() }?.toString().orEmpty()
    if (bare(item.text) != bare(inserted)) return markdown(inserted)
    return item.htmlText?.let(::html) ?: markdown(inserted)
  }

  /**
   * [rich] put at [at] of a text ending [text], as parts over the whole of it. A line it only joins
   * (text already before its first line, or after its last) keeps its own style.
   */
  fun placed(rich: Rich, text: String, at: Int): List<NSet> {
    val end = at + rich.text.length
    return rich.parts.mapNotNull { p ->
      val from = at + p.start.toInt(); val to = at + p.end.toInt()
      val joins = (from == at && at > 0 && text[at - 1] != '\n') || (to >= end && end < text.length && text[end] != '\n')
      val formats = if (joins) p.formats.filterIsInstance<NFormat.Mark>() else p.formats
      if (formats.isEmpty()) null else NSet(from.toUInt(), to.toUInt(), formats)
    }
  }

  private data class Marks(val bold: Boolean = false, val italic: Boolean = false, val underline: Boolean = false, val strike: Boolean = false) {
    val formats get() = listOfNotNull(
      NMark.BOLD.takeIf { bold }, NMark.ITALIC.takeIf { italic }, NMark.UNDERLINE.takeIf { underline }, NMark.STRIKE.takeIf { strike },
    ).map { NFormat.Mark(it, true) }
  }

  /** Lines written one after another, each letter's marks and each line's style beside it. */
  private class Out {
    val text = StringBuilder()
    private val marks = ArrayList<Marks>()
    private class Line(val start: Int, val style: Int?, val indent: Int, val ticked: Boolean)
    private val lines = ArrayList<Line>()
    private var start = 0

    val lineEmpty get() = text.length == start
    fun put(c: Char, m: Marks) { text.append(c); marks.add(m) }
    fun put(s: String, m: Marks) = s.forEach { put(it, m) }
    fun endLine(style: Int?, indent: Int = 0, ticked: Boolean = false, last: Boolean = false) {
      while (text.length > start && text.last() == ' ') { text.setLength(text.length - 1); marks.removeAt(marks.lastIndex) }
      lines.add(Line(start, style, indent, ticked))
      if (!last) { put('\n', Marks()); start = text.length }
    }

    /** Null when nothing is set: plain text, better as it was pasted. */
    fun rich(): Rich? {
      while (lines.isNotEmpty() && lines.last().start >= text.trimEnd('\n').length) lines.removeAt(lines.lastIndex)
      val s = text.trimEnd('\n').toString()
      if (s.isBlank() || (lines.all { it.style == null } && marks.all { it == Marks() })) return null
      val parts = ArrayList<NSet>()
      lines.forEachIndexed { i, l ->
        val end = if (i + 1 < lines.size) lines[i + 1].start - 1 else s.length
        if (end <= l.start) return@forEachIndexed
        val set = arrayListOf<NFormat>(NFormat.Style(l.style?.toUInt()))
        if (l.indent > 0) set += NFormat.Indent(l.indent)
        parts += NSet(l.start.toUInt(), end.toUInt(), set)
      }
      var at = 0
      while (at < s.length) {
        var to = at + 1
        while (to < s.length && marks[to] == marks[at]) to++
        marks[at].formats.takeIf { it.isNotEmpty() }?.let { parts += NSet(at.toUInt(), to.toUInt(), it) }
        at = to
      }
      return Rich(s, parts)
    }
  }

  // --- Markdown.

  private val HEADING = Regex("""^ {0,3}(#{1,6}) +(.+?) *#*$""")
  private val TICK = Regex("""^( *)[-*+] \[([ xX])] +(.*)$""")
  private val BULLET = Regex("""^( *)[-*+] +(.+)$""")
  private val NUMBER = Regex("""^( *)\d{1,3}[.)] +(.+)$""")
  private val PAIR = Regex("""(?<![A-Za-z0-9*])\*\*(?=\S)(.+?)(?<=\S)\*\*(?![A-Za-z0-9*])|(?<!\w)__(?=\S)(.+?)(?<=\S)__(?!\w)|~~(?=\S)(.+?)(?<=\S)~~|(?<![\w*])\*(?=[^\s*])([^*\n]+?)(?<=[^\s*])\*(?![\w*])""")
  private val STRONG = Regex("""(?<![A-Za-z0-9*])\*\*(?=\S)[^\n]+?(?<=\S)\*\*(?![A-Za-z0-9*])""")

  /**
   * Markdown set as Notes sets it, or null for text that only happens to hold a mark: it takes a
   * bold pair, or two kinds of line (a heading and a list, say). A script's "# comment" is left.
   */
  fun markdown(text: String): Rich? {
    if (text.length > MOST) return null
    val lines = text.replace("\r\n", "\n").split('\n')
    var kinds = 0
    if (lines.any { it.startsWith("```") }) kinds++
    var fenced = false
    val outside = lines.filter { l -> if (l.startsWith("```")) { fenced = !fenced; false } else !fenced }
    // "# " begins a comment as often as a title: a title stands apart, with a blank line after it.
    if (outside.indices.any { i -> HEADING.matchEntire(outside[i])?.let { it.groupValues[1].length > 1 || outside.getOrNull(i + 1)?.isBlank() == true } == true }) kinds++
    if (outside.any(TICK::matches)) kinds += 2
    if (outside.any { BULLET.matches(it) || NUMBER.matches(it) }) kinds++
    if (kinds < 2 && outside.none { STRONG.containsMatchIn(it) }) return null
    val out = Out()
    fenced = false
    lines.forEachIndexed { i, line ->
      val last = i == lines.lastIndex
      if (line.startsWith("```")) { fenced = !fenced; return@forEachIndexed }
      if (fenced) { out.put(line, Marks()); out.endLine(Para.MONO, last = last); return@forEachIndexed }
      val h = HEADING.matchEntire(line); val t = TICK.matchEntire(line)
      val b = BULLET.matchEntire(line); val n = NUMBER.matchEntire(line)
      fun deep(m: MatchResult) = (m.groupValues[1].length / 2).coerceAtMost(Para.MAX_INDENT)
      when {
        h != null -> { inline(out, h.groupValues[2], Marks()); out.endLine(h.groupValues[1].length.let(::headed), last = last) }
        t != null -> { inline(out, t.groupValues[3], Marks()); out.endLine(Para.CHECK, deep(t), t.groupValues[2] != " ", last) }
        b != null -> { inline(out, b.groupValues[2], Marks()); out.endLine(Para.BULLET, deep(b), last = last) }
        n != null -> { inline(out, n.groupValues[2], Marks()); out.endLine(Para.NUMBER, deep(n), last = last) }
        else -> { inline(out, line, Marks()); out.endLine(null, last = last) }
      }
    }
    return out.rich()
  }

  /** As the desktop writes Markdown out: # the title, ## a heading, ### and under a subheading. */
  private fun headed(level: Int) = when (level) { 1 -> Para.TITLE; 2 -> Para.HEADING; else -> Para.SUBHEADING }

  private fun inline(out: Out, s: String, m: Marks) {
    var at = 0
    for (f in PAIR.findAll(s)) {
      out.put(s.substring(at, f.range.first), m)
      val (b1, b2, strike, italic) = f.destructured
      when {
        b1.isNotEmpty() || b2.isNotEmpty() -> inline(out, b1.ifEmpty { b2 }, m.copy(bold = true))
        strike.isNotEmpty() -> inline(out, strike, m.copy(strike = true))
        else -> inline(out, italic, m.copy(italic = true))
      }
      at = f.range.last + 1
    }
    out.put(s.substring(at), m)
  }

  // --- HTML.

  private class Frame(val tag: String, val marks: Marks, val style: Int?, val depth: Int, val list: String?, val pre: Boolean, val skip: Boolean)

  private val BLOCKS = setOf("p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "li", "ul", "ol", "tr", "table", "blockquote", "pre", "section", "article", "header", "footer", "body", "dt", "dd")
  private val ALONE = setOf("br", "img", "hr", "input", "meta", "link", "wbr", "col", "source")
  private val UNSEEN = setOf("script", "style", "head", "title", "template", "svg", "noscript")
  private val TAG = Regex("""<(/?)([a-zA-Z][a-zA-Z0-9]*)((?:[^>"']|"[^"]*"|'[^']*')*)>""")
  private val WEIGHT = Regex("""font-weight\s*:\s*([a-z0-9]+)""", RegexOption.IGNORE_CASE)
  private val SLANT = Regex("""font-style\s*:\s*([a-z]+)""", RegexOption.IGNORE_CASE)
  private val LINES = Regex("""text-decoration(?:-line)?\s*:\s*([^;"']+)""", RegexOption.IGNORE_CASE)
  private val ENTITY = Regex("""&(#x?[0-9a-fA-F]{1,6}|[a-zA-Z]{2,8});""")
  private val NAMED = mapOf(
    "amp" to "&", "lt" to "<", "gt" to ">", "quot" to "\"", "apos" to "'", "nbsp" to " ", "mdash" to "—", "ndash" to "–", "hellip" to "…",
    "lsquo" to "‘", "rsquo" to "’", "ldquo" to "“", "rdquo" to "”", "bull" to "•", "middot" to "·", "copy" to "©", "reg" to "®", "trade" to "™", "euro" to "€", "times" to "×", "deg" to "°",
  )

  private fun plain(s: String) = ENTITY.replace(s) { m ->
    val e = m.groupValues[1]
    val code = when {
      !e.startsWith("#") -> return@replace NAMED[e] ?: m.value
      e[1] == 'x' || e[1] == 'X' -> e.drop(2).toIntOrNull(16)
      else -> e.drop(1).toIntOrNull()
    }
    if (code != null && Character.isValidCodePoint(code) && code > 0) String(Character.toChars(code)) else m.value
  }

  /** A page's or a document's HTML, its styles as Notes has them; null when it sets nothing. */
  fun html(source: String): Rich? {
    if (source.length > MOST) return null
    val s = source.replace(Regex("<!--.*?-->|<[!?][^>]*>", RegexOption.DOT_MATCHES_ALL), "")
    val out = Out()
    val open = ArrayList<Frame>().apply { add(Frame("", Marks(), null, 0, null, pre = false, skip = false)) }
    var box: Boolean? = null // a checkbox met in the line being written, and whether it is ticked
    fun endLine() {
      if (out.lineEmpty) return
      val f = open.last { it.tag == "li" || it === open.first() || it.style != null }
      out.endLine(if (box != null) Para.CHECK else f.style, (f.depth - 1).coerceIn(0, Para.MAX_INDENT), box == true)
      box = null
    }
    fun write(raw: String) {
      val f = open.last()
      if (f.skip) return
      for (c in plain(raw)) when {
        f.pre && c == '\n' -> if (out.lineEmpty) out.endLine(f.style) else endLine()
        f.pre -> out.put(c, f.marks)
        c.isWhitespace() || c == '\u00A0' -> if (!out.lineEmpty && out.text.last() != ' ') out.put(' ', f.marks)
        c != '\u200B' && c != ATTACHMENT -> out.put(c, f.marks)
      }
    }
    var at = 0
    for (t in TAG.findAll(s)) {
      write(s.substring(at, t.range.first))
      at = t.range.last + 1
      val closing = t.groupValues[1].isNotEmpty(); val tag = t.groupValues[2].lowercase(); val attrs = t.groupValues[3]
      val f = open.last()
      if (closing) {
        val i = open.indexOfLast { it.tag == tag }
        if (i > 0) {
          if (tag in BLOCKS && !f.skip) endLine()
          while (open.size > i) open.removeAt(open.lastIndex)
        }
        continue
      }
      if (tag in ALONE) {
        if (f.skip) continue
        if (tag == "br") { if (out.lineEmpty) out.endLine(null) else endLine() }
        if (tag == "input" && attrs.contains("checkbox", ignoreCase = true)) box = Regex("""\bchecked\b""", RegexOption.IGNORE_CASE).containsMatchIn(attrs)
        continue
      }
      if (tag in BLOCKS && !f.skip) endLine()
      if ((tag == "td" || tag == "th") && !out.lineEmpty) out.put('\t', Marks())
      var m = when (tag) {
        "b", "strong" -> f.marks.copy(bold = true)
        "i", "em" -> f.marks.copy(italic = true)
        "u", "ins" -> f.marks.copy(underline = true)
        "s", "strike", "del" -> f.marks.copy(strike = true)
        else -> f.marks
      }
      // What the page says of it wins over the tag: Google Docs wraps all it copies in a <b> that isn't.
      WEIGHT.find(attrs)?.let { w -> m = m.copy(bold = w.groupValues[1].lowercase().let { it == "bold" || it == "bolder" || (it.toIntOrNull() ?: 0) >= 600 }) }
      SLANT.find(attrs)?.let { m = m.copy(italic = it.groupValues[1].lowercase() in setOf("italic", "oblique")) }
      LINES.find(attrs)?.let { d -> m = m.copy(underline = tag != "a" && "underline" in d.groupValues[1], strike = "line-through" in d.groupValues[1]) }
      val list = tag == "ul" || tag == "ol"
      val style = when {
        tag.length == 2 && tag[0] == 'h' && tag[1] in '1'..'6' -> { m = m.copy(bold = false); headed(tag[1] - '0') }
        tag == "li" -> if (f.list == "ol") Para.NUMBER else Para.BULLET
        tag == "pre" -> Para.MONO
        else -> f.style
      }
      open.add(Frame(tag, m, style, f.depth + if (list) 1 else 0, if (list) tag else f.list, f.pre || tag == "pre", f.skip || tag in UNSEEN))
    }
    write(s.substring(at))
    endLine()
    return out.rich()
  }
}
