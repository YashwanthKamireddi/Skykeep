package io.github.yashwanthkamireddi.skykeep.ui.search

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.quince_mobile.SGroup
import uniffi.quince_mobile.SHit
import uniffi.quince_mobile.SMark

/**
 * A contact or an event is found as the engine finds a note (every word begins a word, in any
 * order, case and accents aside), and every app's results are listed in the desktop's order with
 * the words marked where they are.
 */
class FoundTest {
  @Test fun everyWordHasToBeginAWord() {
    val w = words("ann LIS")
    assertTrue(holdsAll("Lisbon trip with Anna", w))
    assertFalse(holdsAll("Lisbon trip with Joanna", w))
    assertTrue(holdsAll("Zoë Martín", words("zoe martin")))
    assertFalse(holdsAll("anything", words("  - & ")))
  }

  @Test fun marksFallOnTheShownText() {
    assertEquals(listOf(0..2, 7..9), marksIn("Zoë in Zürich", words("zoe zur")))
    assertEquals(emptyList<IntRange>(), marksIn("Meeting", words("eet")))
  }

  @Test fun engineGroupsBecomeRowsInTheDesktopsOrder() {
    val engine = fromEngine(
      listOf(
        SGroup("photos", 1u, listOf(SHit("p", null, "IMG_1.jpg", emptyList(), null, emptyList(), 5, true, false))),
        SGroup("notes", 4u, listOf(SHit("n", null, "Trip", listOf(SMark(0u, 4u)), "pack", emptyList(), 9, false, false))),
        SGroup("elsewhere", 1u, emptyList()),
      ),
    )
    val contacts = Found(SearchApp.Contacts, 1, listOf(Hit("1", "Anna")))
    val events = Found(SearchApp.Calendar, 0, emptyList())
    val all = inOrder(engine + contacts + events)
    assertEquals(listOf(SearchApp.Notes, SearchApp.Contacts, SearchApp.Photos), all.map { it.app })
    assertEquals(4, all[0].count)
    assertEquals(listOf(0 until 4), all[0].hits[0].titleMarks)
  }
}
