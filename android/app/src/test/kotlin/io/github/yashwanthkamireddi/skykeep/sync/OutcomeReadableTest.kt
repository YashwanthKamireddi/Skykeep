package io.github.yashwanthkamireddi.skykeep.sync

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The reason shown under "only on this phone": words, never a token (#310). */
class OutcomeReadableTest {
  @Test
  fun wordsAreShown() {
    assertEquals("iCloud doesn't take a card this large.", Outcome.readable(" iCloud doesn't take a card this large. "))
  }

  @Test
  fun anEncodedReasonIsNot() {
    assertNull(Outcome.readable("HwoECJTPARgAIhUIoZaZzP+WrJZMENamj4S++4y3rwEoAA=="))
    assertNull(Outcome.readable("refused: C=1795784347@U=9f4bd1c2e5a64bd0a7c1d3f2b6e8a9c0"))
    assertNull(Outcome.readable("CONFLICT"))
    assertNull(Outcome.readable("  "))
    assertNull(Outcome.readable(null))
  }

  /**
   * A failed sync's own words reach Home's card (#374: every failure said "Apple didn't answer",
   * so a report could never tell a timeout from a refused session), each as its own sentence.
   */
  @Test
  fun aFailureIsSaidInItsOwnWords() {
    val timeout = "iCloud took too long to answer. Check your connection and try again."
    assertEquals(timeout, Outcome.readable(timeout)?.let(Outcome::sentence))
    assertEquals("This needs a fresh sign-in.", Outcome.readable("this needs a fresh sign-in")?.let(Outcome::sentence))
  }
}
