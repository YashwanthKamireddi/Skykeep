package io.github.yashwanthkamireddi.skykeep.ui.notes

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.quince_mobile.NFormat
import uniffi.quince_mobile.NMark
import uniffi.quince_mobile.NSpan

/**
 * The editor keeps a note's formatting on its text while it is typed exactly as the engine
 * carries it on save (ckdocument::carry_runs): if the two differed, a heading or checklist would
 * jump the moment the save was read back, or the screen would show a note that isn't the one saved.
 */
class RichSpansTest {
  private fun run(length: Int, style: Int? = null, checked: Boolean? = null, bold: Boolean = false, indent: Int = 0, attachment: String? = null, link: String? = null) = NSpan(
    start = 0u, length = length.toUInt(), style = style?.toUInt(), indent = indent.toUInt(), checked = checked,
    bold = bold, italic = false, underline = false, strike = false, link = link, attachment = attachment, quote = false, emphasis = null,
  )

  private fun style(s: Int?) = listOf(NFormat.Style(s?.toUInt()))

  /** Each character's (style, checked, bold), for comparing what sets what. */
  private fun each(runs: List<NSpan>) = runs.flatMap { r -> List(r.length.toInt()) { Triple(r.style?.toInt(), r.checked, r.bold) } }

  private fun startsCounted(runs: List<NSpan>) {
    var at = 0u
    for (r in runs) { assertEquals(at, r.start); at += r.length }
  }

  @Test fun returnAtTheEndOfAChecklistItemMakesAnotherItem() {
    val runs = listOf(run(6, style = Para.TITLE), run(4, style = Para.CHECK, checked = false))
    val returned = RichSpans.carry("Title\nMilk", runs, "Title\nMilk\n")
    // The break takes the checklist of the character before it; the empty line after it shows
    // the circle the next character will take.
    assertEquals(Triple(Para.CHECK, false, false), each(returned)[10])
    assertEquals(Para.CHECK, editLines("Title\nMilk\n", returned)[2].para?.style?.toInt())
    val typed = RichSpans.carry("Title\nMilk\n", returned, "Title\nMilk\nEggs")
    val lines = editLines("Title\nMilk\nEggs", typed)
    assertEquals(listOf(Para.TITLE, Para.CHECK, Para.CHECK), lines.map { it.para?.style?.toInt() })
    startsCounted(typed)
  }

  // What Return gives the new line, the same cases as the engine's (ckdocument::carry_runs tests).

  @Test fun returnAfterATitleOrHeadingMakesBody() {
    for (heading in listOf(Para.TITLE, Para.HEADING, Para.SUBHEADING)) {
      // Return at the end of the last line: the empty line shows Body, and what is typed there is Body.
      val returned = RichSpans.carry("Hello", listOf(run(5, style = heading)), "Hello\n")
      assertEquals(null, editLines("Hello\n", returned)[1].para?.style)
      assertEquals(null, RichSpans.formatAt("Hello\n", returned, 6, 6, Typing()).style)
      val typed = RichSpans.carry("Hello\n", returned, "Hello\nWorld")
      assertTrue(each(typed).subList(0, 6).all { it.first == heading })
      assertTrue(each(typed).subList(6, 11).all { it.first == null })
      // The same in the middle of a note, key by key or in one save.
      val runs = listOf(run(6, style = heading), run(4))
      val mid = RichSpans.carry("Hello\nNext", runs, "Hello\n\nNext")
      assertEquals(Triple(null as Int?, null as Boolean?, false), each(mid)[6])
      val keyed = "World".fold("Hello\n\nNext" to mid) { (t, r), c ->
        val next = t.substring(0, t.indexOf("\nNext")) + c + "\nNext"
        next to RichSpans.carry(t, r, next)
      }.second
      val atOnce = RichSpans.carry("Hello\nNext", runs, "Hello\nWorld\nNext")
      assertEquals(atOnce, keyed)
      assertTrue(each(atOnce).subList(0, 6).all { it.first == heading })
      assertTrue(each(atOnce).subList(6, 16).all { it.first == null })
      startsCounted(atOnce)
    }
    // Return in the middle of a Title keeps both halves Title; lists go on.
    assertTrue(each(RichSpans.carry("Hello", listOf(run(5, style = Para.TITLE)), "Hel\nlo")).all { it.first == Para.TITLE })
    assertTrue(each(RichSpans.carry("Milk", listOf(run(4, style = Para.BULLET)), "Milk\nEggs")).all { it.first == Para.BULLET })
  }

  @Test fun aNewChecklistItemIsUnticked() {
    val done = run(4, style = Para.CHECK, checked = true)
    val returned = RichSpans.carry("Milk", listOf(done), "Milk\n")
    assertEquals(Triple(Para.CHECK, true, false), each(returned)[4])
    val circle = editLines("Milk\n", returned)[1].para!!
    assertEquals(Para.CHECK to false, circle.style?.toInt() to circle.checked)
    val typed = RichSpans.carry("Milk\n", returned, "Milk\nEggs")
    assertEquals(List(4) { Triple(Para.CHECK, false, false) }, each(typed).subList(5, 9))
    // In the middle of a list: the item's break stays ticked, the new item's is not.
    val runs = listOf(run(5, style = Para.CHECK, checked = true), run(4, style = Para.CHECK, checked = false))
    val mid = RichSpans.carry("Milk\nTea\n", runs, "Milk\n\nTea\n")
    assertEquals(Triple(Para.CHECK, true, false), each(mid)[4])
    assertEquals(Triple(Para.CHECK, false, false), each(mid)[5])
    val eggs = RichSpans.carry("Milk\n\nTea\n", mid, "Milk\nE\nTea\n")
    assertEquals(RichSpans.carry("Milk\nTea\n", runs, "Milk\nE\nTea\n"), eggs)
    assertEquals(List(2) { Triple(Para.CHECK, false, false) }, each(eggs).subList(5, 7))
  }

  @Test fun typingAtTheStartOfALineTakesThatLinesSetting() {
    val typed = RichSpans.carry("Hello\nWorld", listOf(run(6, style = Para.TITLE), run(5)), "Hello\nA World")
    assertTrue(each(typed).subList(6, 13).all { it.first == null })
  }

  @Test fun typingAtTheVeryStartTakesTheSettingAfterIt() {
    val after = RichSpans.carry("Hi", listOf(run(2, style = Para.HEADING)), "Oh Hi")
    assertEquals(listOf(run(5, style = Para.HEADING)), after)
  }

  @Test fun aStretchDeletedAcrossRunsLeavesTheRestWhereTheyWere() {
    val runs = listOf(run(3, bold = true), run(3), run(3, bold = true))
    val after = RichSpans.carry("aaabbbccc", runs, "aacc")
    assertEquals(listOf(true, true, true, true), each(after).map { it.third })
    assertEquals(1, after.size)
    startsCounted(after)
  }

  @Test fun replacingTextGivesTheNewTheSettingBeforeIt() {
    val runs = listOf(run(3, bold = true), run(3))
    val after = RichSpans.carry("abcdef", runs, "abXYZef")
    assertEquals(listOf(true, true, true, true, true, false, false), each(after).map { it.third })
  }

  @Test fun aNewNoteIsOnePlainRun() {
    assertEquals(listOf(run(5)), RichSpans.carry("", emptyList(), "Hello"))
    assertTrue(RichSpans.carry("a", emptyList(), "").isEmpty())
  }

  @Test fun runsThatDontCoverTheTextGiveNoneAsTheEngines() {
    assertTrue(RichSpans.carry("abcdef", listOf(run(2)), "abcdeX").isEmpty())
  }

  @Test fun tickingOneItemLeavesTheOthersInItsRunAlone() {
    val text = "a\nb\nc"
    val runs = listOf(run(5, style = Para.CHECK, checked = false))
    val after = RichSpans.tick(text, runs, at = 2, checked = true)
    assertEquals(listOf(false, false, true, true, false), each(after).map { it.second })
    startsCounted(after)
  }

  @Test fun roomBeforeLinesMapsEveryCursorAcross() {
    // Two characters of room at 0 ("a"), two at 2 ("b"): shown as "  a\n  b".
    val room = Room(intArrayOf(0, 2), intArrayOf(2, 2))
    assertEquals(listOf(2, 3, 6, 7), (0..3).map(room::shown))
    assertEquals(listOf(0, 0, 0, 1, 2, 2, 2, 3), (0..7).map(room::original))
  }

  // The format bar's changes, set on screen exactly as the engine sets them
  // (quince-icloud note_style::restyle; the same cases as its tests).

  @Test fun aStyleSetsTheWholeLineWithItsNewlineAndOnlyIt() {
    val out = RichSpans.format("Groceries\nMilk\nEggs", listOf(run(19)), 12, 12, style(Para.CHECK))!!
    val units = each(out)
    assertTrue(units.subList(0, 10).all { it.first == null })
    assertTrue(units.subList(10, 15).all { it == Triple(Para.CHECK, false, false) })
    assertTrue(units.subList(15, 19).all { it.first == null })
    startsCounted(out)
  }

  @Test fun aSelectionEndingPastANewlineStopsAtThatLine() {
    val units = each(RichSpans.format("One\nTwo\nThree", listOf(run(13)), 0, 4, style(Para.TITLE))!!)
    assertTrue(units.subList(0, 4).all { it.first == Para.TITLE })
    assertTrue(units.subList(4, 13).all { it.first == null })
  }

  @Test fun aTickIsKeptThroughAChecklistRestyleAndDroppedOutOfOne() {
    val item = run(5, style = Para.CHECK, checked = true, indent = 2)
    assertEquals(listOf(item), RichSpans.format("Milk\n", listOf(item), 0, 0, style(Para.CHECK)))
    val bulleted = RichSpans.format("Milk\n", listOf(item), 0, 0, style(Para.BULLET))!!.single()
    assertEquals(Triple(Para.BULLET, null as Boolean?, 2u), Triple(bulleted.style?.toInt(), bulleted.checked, bulleted.indent))
    val body = RichSpans.format("Milk\n", listOf(item), 0, 0, style(null))!!.single()
    assertEquals(Triple(null as Int?, null as Boolean?, 0u), Triple(body.style?.toInt(), body.checked, body.indent))
  }

  @Test fun marksReachLettersOnlyAndLeaveAttachmentsAsTheyWere() {
    val text = "ab\u2028c\uFFFC\nd"
    val picture = run(1, attachment = "Media/1")
    val runs = listOf(run(4), picture, run(2))
    val out = RichSpans.format(text, runs, 0, 7, listOf(NFormat.Mark(NMark.BOLD, true)))!!
    assertEquals(listOf(true, true, false, true, false, false, true), each(out).map { it.third })
    assertEquals(listOf("Media/1"), out.mapNotNull { it.attachment })
    assertEquals(1u, out.single { it.attachment != null }.length)
    val back = RichSpans.format(text, out, 0, 7, listOf(NFormat.Mark(NMark.BOLD, false)))!!
    assertEquals(runs.map { it.copy(start = 0u) }, back.map { it.copy(start = 0u) })
  }

  @Test fun indentStaysBetweenNoneAndTheMost() {
    val line = listOf(run(3, style = Para.BULLET))
    assertEquals(0u, RichSpans.format("Ada", line, 1, 1, listOf(NFormat.Indent(-1)))!!.single().indent)
    assertEquals(Para.MAX_INDENT.toUInt(), RichSpans.format("Ada", line, 1, 1, listOf(NFormat.Indent(20)))!!.single().indent)
  }

  @Test fun theEmptyLastLineWaitsForWhatIsTyped() {
    assertEquals(listOf(run(5)), RichSpans.format("Milk\n", listOf(run(5)), 5, 5, style(Para.CHECK)))
    assertTrue(RichSpans.onEmptyLastLine("Milk\n", 5, 5))
    assertTrue(RichSpans.onEmptyLastLine("", 0, 0))
    // A checklist chosen there shows its circle before anything is typed, and the bar says so.
    val typing = Typing(para = style(Para.CHECK))
    val tail = RichSpans.tail("Milk\n", listOf(run(5)), typing)
    assertEquals(Para.CHECK, editLines("Milk\n", listOf(run(5)), tail).last().para?.style?.toInt())
    assertEquals(Para.CHECK, RichSpans.formatAt("Milk\n", listOf(run(5)), 5, 5, typing).style)
  }

  @Test fun theBarShowsTheFormatAtTheCursor() {
    // "Plan" a title; "Buy milk" a checklist item with "milk" bold.
    val runs = listOf(run(5, style = Para.TITLE), run(4, style = Para.CHECK, checked = false), run(4, style = Para.CHECK, checked = false, bold = true), run(1, style = Para.CHECK, checked = false))
    val text = "Plan\nBuy milk\n"
    assertEquals(Para.TITLE, RichSpans.formatAt(text, runs, 2, 2, Typing()).style)
    val inMilk = RichSpans.formatAt(text, runs, 11, 11, Typing())
    assertEquals(Para.CHECK, inMilk.style)
    assertTrue(inMilk.bold)
    // Just after "Buy ": what is typed there is not bold.
    assertTrue(!RichSpans.formatAt(text, runs, 9, 9, Typing()).bold)
    // B tapped with nothing selected: kept for what is typed next.
    assertTrue(RichSpans.formatAt(text, runs, 9, 9, Typing(marks = mapOf(NMark.BOLD to true))).bold)
    // A selection is bold only when all its letters are.
    assertTrue(RichSpans.formatAt(text, runs, 9, 13, Typing()).bold)
    assertTrue(!RichSpans.formatAt(text, runs, 5, 13, Typing()).bold)
  }

  /** Text typed with a mark kept for it: carried as the engine carries it, then the mark set on just what was typed. */
  @Test fun typingWithAKeptMarkSetsItOnWhatIsTyped() {
    val before = "Hi "
    val runs = listOf(run(3))
    val after = "Hi there"
    val carried = RichSpans.carry(before, runs, after)
    val (at, _, inserted) = RichSpans.change(before, after)
    val out = RichSpans.format(after, carried, at, at + inserted, Typing(marks = mapOf(NMark.BOLD to true)).formats)!!
    assertEquals(listOf(false, false, false, true, true, true, true, true), each(out).map { it.third })
  }
}
