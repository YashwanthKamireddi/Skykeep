package io.github.yashwanthkamireddi.skykeep.sync

import org.junit.Assert.assertEquals
import org.junit.Test

/** What an upload from Photos' Upload button shows, read from what has gone and what waits. */
class UploadTallyTest {
  /** Part way: each line is one done, the files waiting are still to go. */
  @Test
  fun partWayCountsWhatWentAndWhatWaits() {
    val t = Tally.of(listOf("P\ta.jpg", "F\tb.heic: iCloud Photos doesn't take x files."), waiting = 3)
    assertEquals(1, t.uploaded)
    assertEquals(2, t.through)
    assertEquals(5, t.total)
    assertEquals(0, t.again)
  }

  /** A file that couldn't go for now waits to be tried again, counted once, never as two. */
  @Test
  fun oneToTryAgainIsCountedOnce() {
    val t = Tally.of(listOf("P\ta.jpg", "R\tb.jpg: You're offline."), waiting = 1)
    assertEquals(2, t.total)
    assertEquals(1, t.again)
    assertEquals(listOf("b.jpg: You're offline."), t.failed)
  }

  /** Tried again: the earlier failure is let go of, and what went is counted once. */
  @Test
  fun anotherTryForgetsTheEarlierFailure() {
    val lines = Tally.forAnotherTry(listOf("P\ta.jpg", "R\tb.jpg: You're offline.")) + "P\tb.jpg"
    val t = Tally.of(lines, waiting = 0)
    assertEquals(2, t.uploaded)
    assertEquals(2, t.total)
    assertEquals(emptyList<String>(), t.failed)
  }

  /** A Send to iPhone batch written before names were kept ("P" alone) still counts. */
  @Test
  fun anOlderLineStillCounts() {
    assertEquals(2, Tally.of(listOf("P", "D"), waiting = 0).uploaded)
  }
}
