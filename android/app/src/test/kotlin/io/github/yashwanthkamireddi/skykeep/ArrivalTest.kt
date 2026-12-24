package io.github.yashwanthkamireddi.skykeep

import io.github.yashwanthkamireddi.skykeep.ui.shell.linkFor
import io.github.yashwanthkamireddi.skykeep.widgets.WidgetLaunchTarget
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * How MainActivity reads an intent, the same for one that starts it and one that reaches it open
 * (singleTop, #378: a notification's intent then arrives through onNewIntent, which once read
 * only widgets, so "Sign in to Skykeep again" tapped with Skykeep open did nothing).
 */
class ArrivalTest {
  private val widget = linkFor(null, WidgetLaunchTarget(1, "today", null, null, null))

  @Test fun aSignInTapIsReadOpenOrStarting() {
    assertTrue(arrival(signIn = true, link = null, rebuilt = false).signIn)
    // Rebuilt from the notification's intent: still asked, and checked against the session.
    assertTrue(arrival(signIn = true, link = null, rebuilt = true).signIn)
  }

  /**
   * Opened from a Reminders widget, then turned or switched to dark: the tab the person moved to
   * since stays. Before, every rebuild read the widget's intent again and went back to Reminders.
   */
  @Test fun aWidgetsTargetIsReadOnce() {
    assertEquals(widget, arrival(signIn = false, link = widget, rebuilt = false).link)
    assertNull(arrival(signIn = false, link = widget, rebuilt = true).link)
  }
}
