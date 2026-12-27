package io.github.yashwanthkamireddi.skykeep.ui.calendar

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MeetingsTest {
  /** Join opens what an invitation's sender wrote: only a service's own address may wear its name. */
  @Test fun `Join is offered for a service's own link only`() {
    assertEquals(Meeting("https://acme.zoom.us/j/123?pwd=x", "Zoom"), meetingOf(null, "Room 4", "Join: https://acme.zoom.us/j/123?pwd=x."))
    assertEquals("Google Meet", meetingOf("https://meet.google.com/abc-defg-hij")?.service)
    for (other in listOf("https://zoom.us.example.com/j/123", "https://notzoom.us/j/123", "http://zoom.us/j/123", "https://zoom.us@example.com/j/123", "https://zoom.us/pricing")) assertNull(other, meetingOf(other))
  }
}
