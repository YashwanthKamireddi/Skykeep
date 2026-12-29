package io.github.yashwanthkamireddi.skykeep.ui.notes

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.quince_mobile.NFormat
import uniffi.quince_mobile.NMark

/** What is pasted keeps how it was set where it was copied, and plain text is never dressed up. */
class PasteTest {
  /** Each part as (the words it sets, its style, its marks). */
  private fun set(r: Paste.Rich?) = r!!.parts.map { p ->
    val words = r.text.substring(p.start.toInt(), p.end.toInt())
    p.formats.joinToString(" ", "$words: ") { f ->
      when (f) {
        is NFormat.Style -> "style ${f.style}"
        is NFormat.Indent -> "in ${f.by}"
        is NFormat.Mark -> f.mark.name.lowercase()
      }
    }
  }

  @Test fun markdownFromAChat() {
    val r = Paste.markdown("## Plan\n\nBuy **two** *ripe* pears\n- one\n  - two\n1. first\n- [x] done")
    assertEquals("Plan\n\nBuy two ripe pears\none\ntwo\nfirst\ndone", r?.text)
    assertEquals(
      listOf("Plan: style 1", "Buy two ripe pears: style null", "one: style 100", "two: style 100 in 1", "first: style 102", "done: style 103", "two: bold", "ripe: italic"),
      set(r),
    )
  }

  /** Chinese puts no space around what is bold. */
  @Test fun boldInsideChinese() {
    val r = Paste.markdown("保留**粗体**文字")
    assertEquals("保留粗体文字", r?.text)
    assertEquals(listOf("保留粗体文字: style null", "粗体: bold"), set(r))
  }

  @Test fun textThatOnlyLooksLikeIt() {
    for (plain in listOf("# a comment\nrun --fast\n", "2 * 3 * 4 = 24", "- milk\n- eggs", "snake_case and __init__ stay", "https://example.com/a**b", "2**8 + 3**2 = 265", "# servers\nhosts:\n- one\n- two", "f(**kw) and g(**kw)")) assertNull(plain, Paste.markdown(plain))
  }

  @Test fun htmlFromAPage() {
    val r = Paste.html("<!DOCTYPE html><html><body><!--StartFragment--><h2>Plan</h2>\n<p>Buy <strong>two</strong> &amp; <em>ripe</em>&nbsp;pears</p><ul><li>one<ul><li>two</li></ul></li></ul><ol><li>first</li></ol><style>p{}</style></body></html>")
    assertEquals("Plan\nBuy two & ripe pears\none\ntwo\nfirst", r?.text)
    assertEquals(
      listOf("Plan: style 1", "Buy two & ripe pears: style null", "one: style 100", "two: style 100 in 1", "first: style 102", "two: bold", "ripe: italic"),
      set(r),
    )
  }

  /** Google Docs wraps all it copies in a <b> that isn't bold, and says bold by its weight. */
  @Test fun htmlFromGoogleDocs() {
    val r = Paste.html("<b style=\"font-weight:normal;\"><p><span style=\"font-weight:400\">One </span><span style=\"font-weight:700\">two</span></p></b>")
    assertEquals("One two", r?.text)
    assertEquals(listOf("One two: style null", "two: bold"), set(r))
    assertNull(Paste.html("<meta charset=\"utf-8\"><span>only words</span>"))
  }

  /** Pasted into a line with words in it, that line keeps its own style. */
  @Test fun aLineItJoinsKeepsItsStyle() {
    val r = Paste.markdown("# Big **one**\n- next")!!
    val placed = Paste.placed(r, "Say Big one\nnext\n", 4)
    assertEquals(listOf(12u to 16u, 8u to 11u), placed.map { it.start to it.end })
    assertEquals(NMark.BOLD, (placed[1].formats.single() as NFormat.Mark).mark)
  }
}
