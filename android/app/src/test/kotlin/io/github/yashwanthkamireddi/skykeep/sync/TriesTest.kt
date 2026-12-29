package io.github.yashwanthkamireddi.skykeep.sync

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** Photo backup's count of failed tries, kept across runs in one preference. */
class TriesTest {
  private val key = "phone|1a2b|content://media/external/images/media/42"

  /** What is kept is read back the same, keys with ':' and '|' and all. */
  @Test
  fun aCountRoundTrips() {
    val tries = mutableMapOf(key to 2, "$key/2" to 4)
    assertEquals(tries, Tries.decode(Tries.encode(tries)))
    assertEquals(emptyMap<String, Int>(), Tries.decode(""))
  }

  /** A damaged entry is passed over, never a crash of the backup. */
  @Test
  fun aDamagedEntryIsPassedOver() {
    assertEquals(mapOf(key to 1), Tries.decode("$key=1,nonsense,other=x"))
  }

  /** After the last try the photo is let go of (it stays on the phone). */
  @Test
  fun theLastTryLetsGo() {
    val tries = mutableMapOf<String, Int>()
    repeat(Tries.MOST - 1) { assertEquals(it + 1, Tries.failed(tries, key)) }
    assertEquals(Tries.MOST, Tries.failed(tries, key))
    assertFalse(key in tries)
  }

  /** An outage costs no photo a try, and ends the run: it is not the photos that failed. */
  @Test
  fun anOutageCountsAgainstNoPhoto() {
    val tries = mutableMapOf<String, Int>()
    repeat(20) {
      val run = RunTries(tries)
      listOf("a", "b", "c").forEach(run::failed)
      assertEquals(true, run.nothingThrough())
    }
    assertEquals(emptyMap<String, Int>(), tries)
  }

  /** With others getting through, a photo that keeps failing is counted once a run, then let go of. */
  @Test
  fun aPhotoThatFailsAmongOthersIsCountedOnceARun() {
    val tries = mutableMapOf<String, Int>()
    repeat(Tries.MOST - 1) {
      val run = RunTries(tries)
      run.failed("bad")
      assertEquals(emptyList<String>(), run.through())
      assertEquals(emptyList<String>(), run.through())
      assertFalse(run.nothingThrough())
      assertEquals(it + 1, tries["bad"])
    }
    val last = RunTries(tries)
    last.failed("bad")
    assertEquals(listOf("bad"), last.through())
  }
}
