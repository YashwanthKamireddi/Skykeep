package io.github.yashwanthkamireddi.skykeep.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.ParagraphStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.ResolvedTextDirection
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextIndent
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import io.github.yashwanthkamireddi.skykeep.R
import io.github.yashwanthkamireddi.skykeep.ui.kit.LocalBottomBar
import io.github.yashwanthkamireddi.skykeep.ui.notes.ATTACHMENT
import io.github.yashwanthkamireddi.skykeep.ui.notes.Para
import io.github.yashwanthkamireddi.skykeep.ui.notes.Room
import io.github.yashwanthkamireddi.skykeep.ui.notes.editLines
import kotlin.math.roundToInt
import uniffi.quince_mobile.AccountInterface
import uniffi.quince_mobile.NSpan

/** What the editor draws over its text where the text only makes room: a list's mark, a quote's bar, attachments. */
private class Mark(
  /** Where the line starts on screen, and in the note's text (a checklist's tick names it by that). */
  val shownStart: Int,
  val start: Int,
  /** Where the line ends on screen: a quote's bar runs to it. */
  val shownEnd: Int,
  val style: Int?,
  /** Room characters before the list's mark (its indent and a quote's bar). */
  val before: Int,
  val number: Int,
  val checked: Boolean,
  val quote: Boolean,
  val attachments: List<String>,
)

/** The editor's view of a note: its text drawn with its formatting, and what is drawn over it. */
private class NoteView(val shown: AnnotatedString, val room: Room, val marks: List<Mark>)

/** The type the editor sets each paragraph style in, from the theme. */
private data class NoteStyles(val body: TextStyle, val title: TextStyle, val heading: TextStyle, val subheading: TextStyle, val mono: TextStyle, val link: Color)

/** A line height for [style] that leaves its letters room: as the reading view lays them. */
private fun roomy(style: TextStyle): TextUnit = (style.fontSize.value * 1.35f).sp

private const val EM = '\u2003'
private const val EN = '\u2002'

/**
 * The note laid out for the editor: each line in its paragraph's type (title, heading,
 * subheading, monospaced), its characters as set (bold, italic, underline, strikethrough, links,
 * Notes' five colours), and room made at the start of list lines for their marks, which are
 * drawn over that room ([Mark]); a line holding attachments is made tall enough for their cards.
 * The room is not the note's: [Room] maps every cursor position across it.
 */
private fun noteView(text: String, runs: List<NSpan>, tail: NSpan?, s: NoteStyles, cards: Map<String, Int>, density: Density): NoteView {
  val lines = editLines(text, runs, tail)
  val at = ArrayList<Int>(); val width = ArrayList<Int>()
  val marks = ArrayList<Mark>()
  val b = AnnotatedString.Builder(text.length + 16)
  var ri = 0; var runStart = 0
  lines.forEachIndexed { li, line ->
    val style = line.para?.style?.toInt()
    val indent = line.para?.indent?.toInt() ?: 0
    val quote = line.para?.quote == true
    val list = Para.isList(style)
    val room = buildString {
      repeat(indent) { append(EM) }
      if (quote) append(EM)
      when {
        style == Para.CHECK -> append("$EM$EM")
        list -> append("$EM$EN")
      }
    }
    if (room.isNotEmpty()) { at.add(line.start); width.add(room.length) }
    val shownStart = b.length
    b.append(room)
    val words = text.substring(line.start, line.end)
    // An attachment's character draws nothing; its card is drawn over the room its line makes.
    b.append(words.replace(ATTACHMENT, '\u200B'))
    val shownEnd = b.length
    if (li < lines.lastIndex) b.append('\n')
    val offset = shownStart + room.length - line.start

    // Characters as set, run by run, clipped to the line.
    val attachments = ArrayList<String>()
    while (ri < runs.size && runStart + runs[ri].length.toInt() <= line.start) { runStart += runs[ri].length.toInt(); ri++ }
    var j = ri; var js = runStart
    while (j < runs.size && js < line.end) {
      val r = runs[j]
      val from = maxOf(js, line.start); val to = minOf(js + r.length.toInt(), line.end)
      if (to > from) {
        val decoration = when {
          r.underline && r.strike -> TextDecoration.combine(listOf(TextDecoration.Underline, TextDecoration.LineThrough))
          r.underline || r.link != null -> TextDecoration.Underline
          r.strike -> TextDecoration.LineThrough
          else -> null
        }
        val colour = emphasisColour(r.emphasis) ?: if (r.link != null) s.link else Color.Unspecified
        if (r.bold || r.italic || decoration != null || colour != Color.Unspecified) {
          b.addStyle(
            SpanStyle(fontWeight = if (r.bold) FontWeight.Bold else null, fontStyle = if (r.italic) FontStyle.Italic else null, textDecoration = decoration, color = colour),
            from + offset, to + offset,
          )
        }
        r.attachment?.let { id -> for (k in from until to) if (text[k] == ATTACHMENT) attachments.add(id) }
      }
      js += r.length.toInt(); j++
    }

    // The paragraph's type, and its room: a list's wrapped lines start under its words, as in Notes.
    val type = when (style) {
      Para.TITLE -> s.title
      Para.HEADING -> s.heading
      Para.SUBHEADING -> s.subheading
      Para.MONO -> s.mono
      else -> null
    }
    if (type != null && shownEnd > shownStart) {
      b.addStyle(SpanStyle(fontSize = type.fontSize, fontWeight = type.fontWeight, fontFamily = type.fontFamily), shownStart, shownEnd)
    }
    if (shownEnd > shownStart) {
      val cardsHigh = attachments.sumOf { cards[it] ?: with(density) { 68.dp.roundToPx() } }
      val textHigh = with(density) { roomy(type ?: s.body).toPx() }
      val roomEms = room.sumOf { if (it == EM) 2 else 1 } / 2f
      val lineHeight = when {
        attachments.isNotEmpty() -> with(density) { (cardsHigh + if (words.any { it != ATTACHMENT && !it.isWhitespace() }) textHigh else 0f).toSp() }
        type != null -> roomy(type)
        else -> TextUnit.Unspecified
      }
      if (roomEms > 0f || lineHeight != TextUnit.Unspecified) {
        b.addStyle(
          ParagraphStyle(
            textIndent = if (roomEms > 0f) TextIndent(firstLine = 0.sp, restLine = roomEms.em) else null,
            lineHeight = lineHeight,
            lineHeightStyle = if (attachments.isNotEmpty()) LineHeightStyle(LineHeightStyle.Alignment.Bottom, LineHeightStyle.Trim.None) else null,
          ),
          // With its break: a paragraph's style ends after its newline, or Compose starts a
          // paragraph of its own at the break and the line is followed by an empty one.
          shownStart, if (li < lines.lastIndex) shownEnd + 1 else shownEnd,
        )
      }
    }
    if (list || quote || attachments.isNotEmpty()) {
      marks.add(
        Mark(
          shownStart, line.start, shownEnd, style, before = indent + if (quote) 1 else 0, number = line.number,
          checked = line.para?.checked == true, quote = quote, attachments = attachments,
        ),
      )
    }
  }
  return NoteView(b.toAnnotatedString(), Room(at.toIntArray(), width.toIntArray()), marks)
}

/**
 * A note open to read and type in at once, as Notes opens one: no switch between reading and
 * editing, so headings, lists, checklists and formatting stay as they are while typing.
 * Checklist circles tick in place; attachments show as their cards in the text. What is typed
 * takes the setting of what is just before it, as the engine saves it ([RichSpans.carry]);
 * [tail] is what the empty last line is set as when a style was chosen there before typing.
 */
@Composable
internal fun NoteEditor(
  value: TextFieldValue,
  runs: List<NSpan>,
  tail: NSpan?,
  engine: AccountInterface,
  focus: FocusRequester,
  onValueChange: (TextFieldValue) -> Unit,
  onFocus: (Boolean) -> Unit,
  onCheck: (Int, Boolean) -> Unit,
  modifier: Modifier = Modifier,
) {
  val type = MaterialTheme.typography
  val body = type.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface).let { it.copy(lineHeight = roomy(it)) }
  val styles = NoteStyles(
    body = body,
    title = type.headlineMedium.copy(fontWeight = FontWeight.Bold),
    heading = type.titleLarge.copy(fontWeight = FontWeight.Bold),
    subheading = type.titleMedium.copy(fontWeight = FontWeight.SemiBold),
    mono = type.bodyMedium.copy(fontFamily = FontFamily.Monospace),
    link = MaterialTheme.colorScheme.primary,
  )
  val density = LocalDensity.current
  // Each attachment card's height once drawn, so its line makes exactly that much room.
  val cards = remember { mutableStateMapOf<String, Int>() }
  val view = remember(value.text, runs, tail, styles, cards.toMap(), density) { noteView(value.text, runs, tail, styles, cards, density) }
  var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
  val transformation = remember(view) {
    VisualTransformation {
      TransformedText(
        view.shown,
        object : OffsetMapping {
          override fun originalToTransformed(offset: Int) = view.room.shown(offset).coerceIn(0, view.shown.length)
          override fun transformedToOriginal(offset: Int) = view.room.original(offset).coerceIn(0, value.text.length)
        },
      )
    }
  }
  Column(modifier.verticalScroll(rememberScrollState())) {
    Box(Modifier.fillMaxWidth().padding(horizontal = 22.dp).padding(top = 8.dp)) {
      BasicTextField(
        value = value,
        onValueChange = onValueChange,
        textStyle = body,
        cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
        visualTransformation = transformation,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
        onTextLayout = { layout = it },
        modifier = Modifier.fillMaxWidth().focusRequester(focus).onFocusChanged { onFocus(it.isFocused) },
      )
      val l = layout
      // Drawn only over the layout of the text it was made for (a frame after typing, the next).
      if (l != null && l.layoutInput.text.length == view.shown.length) {
        // Placed by the text's own measures, left to right whatever the phone's language.
        CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) { for (m in view.marks) MarkView(m, l, styles, engine, onCheck = { onCheck(m.start, it) }) { id, h -> if (cards[id] != h) cards[id] = h } }
      }
    }
    // Below the note, a tap puts the cursor at its end, as Notes does.
    Spacer(
      Modifier.fillMaxWidth().height(LocalBottomBar.current + 160.dp)
        .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {
          onValueChange(value.copy(selection = TextRange(value.text.length)))
          runCatching { focus.requestFocus() }
        },
    )
  }
}

/** Placed at [y] where [room] starts: its left, or its right in a line read from there. */
private fun Modifier.startOf(room: Rect, y: Float, rtl: Boolean) = layout { m, c ->
  val p = m.measure(c)
  layout(p.width, p.height) { p.place(if (rtl) (room.right - p.width).roundToInt() else room.left.roundToInt(), y.roundToInt()) }
}

/** One line's marks drawn over the room its text made: the tick circle, bullet, dash or number, a quote's bar, cards. */
@Composable
private fun MarkView(m: Mark, l: TextLayoutResult, s: NoteStyles, engine: AccountInterface, onCheck: (Boolean) -> Unit, onCard: (String, Int) -> Unit) {
  val end = l.layoutInput.text.length
  val line = l.getLineForOffset(m.shownStart.coerceIn(0, end))
  val top = l.getLineTop(line)
  val bottom = l.getLineBottom(line)
  val density = LocalDensity.current
  // Where the list's mark goes: past the indent and a quote's bar.
  val markAt = (m.shownStart + m.before).coerceIn(0, maxOf(0, end - 1))
  val room = if (end == 0) Rect.Zero else l.getBoundingBox(markAt)
  // An Arabic or Hebrew line starts at the right, its mark at the outer edge there.
  val rtl = l.getParagraphDirection(markAt) == ResolvedTextDirection.Rtl
  if (m.quote) {
    val bar = if (end == 0) Rect.Zero else l.getBoundingBox((m.shownStart + m.before - 1).coerceIn(0, maxOf(0, end - 1)))
    val last = l.getLineBottom(l.getLineForOffset(m.shownEnd.coerceIn(0, end)))
    Box(
      Modifier.startOf(bar, top, rtl)
        .size(3.dp, with(density) { (last - top).toDp() })
        .background(MaterialTheme.colorScheme.outline),
    )
  }
  if (m.attachments.isNotEmpty()) {
    Column(Modifier.offset { IntOffset(0, top.roundToInt()) }.fillMaxWidth()) {
      for (id in m.attachments) {
        Box(Modifier.fillMaxWidth().onSizeChanged { onCard(id, it.height) }) { NoteAttachmentView(id, engine) }
      }
    }
  }
  when (m.style) {
    Para.CHECK -> {
      val size = 20.dp
      val ticked = m.checked
      val accent = MaterialTheme.colorScheme.primaryContainer
      val y = top + ((bottom - top) - with(density) { size.toPx() }) / 2f
      Box(
        Modifier.startOf(room, y, rtl).size(size)
          .border(1.75.dp, if (ticked) accent else MaterialTheme.colorScheme.outline, CircleShape)
          .background(if (ticked) accent else Color.Transparent, CircleShape)
          .toggleable(ticked, role = Role.Checkbox, onValueChange = onCheck),
      ) {
        if (ticked) Icon(
          painterResource(R.drawable.ic_check), contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer,
          modifier = Modifier.padding(3.5.dp).size(13.dp),
        )
      }
    }
    Para.BULLET, Para.DASH, Para.NUMBER -> {
      val glyph = when (m.style) { Para.BULLET -> "•"; Para.DASH -> "–"; else -> "${m.number}." }
      Text(glyph, style = s.body, modifier = Modifier.startOf(room, top, rtl))
    }
  }
}
