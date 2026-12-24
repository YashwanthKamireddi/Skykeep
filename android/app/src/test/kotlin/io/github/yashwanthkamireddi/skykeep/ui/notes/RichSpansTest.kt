package io.github.yashwanthkamireddi.skykeep.ui.notes

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.quince_mobile.NSpan

/**
 * The editor keeps a note's formatting on its text while it is typed exactly as the engine
 * carries it on save (ckdocument::carry_runs): if the two differed, a heading or checklist would
 * jump the moment the save was read back, or the screen would show a note that isn't the one saved.
 */
class RichSpansTest {
  private fun run(length: Int, style: Int? = null, checked: Boolean? = null, bold: Boolean = false) = NSpan(
    start = 0u, length = length.toUInt(), style = style?.toUInt(), indent = 0u, checked = checked,
    bold = bold, italic = false, underline = false, strike = false, link = null, attachment = null, quote = false, emphasis = null,
  )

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
}
