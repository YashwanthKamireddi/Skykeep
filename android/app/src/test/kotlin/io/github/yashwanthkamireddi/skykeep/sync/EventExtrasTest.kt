package io.github.yashwanthkamireddi.skykeep.sync

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * What an edit in Skykeep's Calendar sets beyond the row's columns reaches the sync as it was set:
 * alerts cleared stay cleared (never read as "not changed"), a repeat set to Never is a change,
 * and two edits before a sync add up to what the later one said.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class EventExtrasTest {
  @Test fun extrasComeBackAsKept() {
    for (x in listOf(EventExtras(alerts = listOf(15, 0)), EventExtras(alerts = emptyList()), EventExtras(repeat = ""), EventExtras(repeat = "FREQ=DAILY", future = true))) {
      assertEquals(x, EventExtras.parse(x.json()))
    }
    assertNull(EventExtras().json())
    assertTrue(EventExtras.parse("not json").empty)
    assertTrue(EventExtras.parse(null).empty)
  }

  @Test fun aLaterEditWinsWhatItSet() {
    val first = EventExtras(alerts = listOf(15), repeat = "FREQ=WEEKLY")
    assertEquals(EventExtras(alerts = emptyList(), repeat = "FREQ=WEEKLY", future = true), first.then(EventExtras(alerts = emptyList(), future = true)))
  }

  /** "This Event Only" after an unsent "All Future Events": one event's delete took every later one. */
  @Test fun whichEventsAChangeIsForIsTheLastOneSaid() {
    val all = EventExtras(alerts = listOf(15), future = true)
    assertEquals(false, EventExtras.parse(all.then(EventExtras(future = false)).json()).future)
    assertEquals(true, EventExtras(future = false).then(EventExtras(future = true)).future)
    assertEquals(true, all.then(EventExtras(url = "")).future)
  }

  @Test fun anOccurrenceNamesItsSeries() {
    assertEquals("ABC", seriesOf("ABC__20261102T073300Z"))
    assertNull(seriesOf("ABC"))
    assertNull(seriesOf(null))
  }
}
