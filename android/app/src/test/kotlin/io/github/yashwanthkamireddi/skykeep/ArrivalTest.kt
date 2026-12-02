package io.github.yashwanthkamireddi.skykeep

import io.github.yashwanthkamireddi.skykeep.widgets.WidgetLaunchTarget
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * How MainActivity reads an intent, the same for one that starts it and one that reaches it open
 * (singleTop since the launcher entries, #378: a notification's intent then arrives through
 * onNewIntent, which read only widgets and launcher entries, so "Sign in to Skykeep again"
 * tapped with Skykeep open did nothing).
 */
class ArrivalTest {
  private val widget = WidgetLaunchTarget(1, "today", null, null, null)

  @Test fun aSignInTapIsReadOpenOrStarting() {
    assertTrue(arrival(signIn = true, app = null, widget = null, rebuilt = false).signIn)
    // Rebuilt from the notification's intent: still asked, and checked against the session.
    assertTrue(arrival(signIn = true, app = null, widget = null, rebuilt = true).signIn)
  }

  @Test fun anAppsEntryIsReadOnce() {
    assertEquals("notes", arrival(signIn = false, app = "notes", widget = null, rebuilt = false).app)
    assertNull(arrival(signIn = false, app = "notes", widget = null, rebuilt = true).app)
  }

  @Test fun aWidgetsTargetIsReadWhenAsked() {
    assertEquals(widget, arrival(signIn = false, app = null, widget = widget, rebuilt = false).widget)
  }
}
