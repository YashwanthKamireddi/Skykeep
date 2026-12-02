package io.github.yashwanthkamireddi.skykeep.sync

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

/**
 * Reminders' alerts ring on the minute, and are set again whenever the time they were set for can
 * have moved. Before: only SCHEDULE_EXACT_ALARM was declared, which Android 14+ denies by default,
 * so canScheduleExactAlarms() was false and every alert went inexact (minutes late in Doze); and
 * only a restart set alerts again, so a reminder set before a time-zone or clock change rang at
 * the old moment.
 */
class ReminderAlarmsTest {
  private val android = "http://schemas.android.com/apk/res/android"
  private val manifest by lazy {
    DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
      .newDocumentBuilder().parse(File("src/main/AndroidManifest.xml"))
  }

  private fun elements(tag: String) =
    manifest.getElementsByTagName(tag).let { list -> (0 until list.length).map { list.item(it) as Element } }

  /** Each permission declared, with its maxSdkVersion ("" when none). */
  private fun permissions(): Map<String, String> =
    elements("uses-permission").associate { it.getAttributeNS(android, "name") to it.getAttributeNS(android, "maxSdkVersion") }

  /** The actions the alert receiver is sent by Android, from its manifest filter. */
  private fun receiverActions(): List<String> {
    val receiver = elements("receiver").single { it.getAttributeNS(android, "name") == ".sync.ReminderAlertReceiver" }
    val actions = receiver.getElementsByTagName("action")
    return (0 until actions.length).map { (actions.item(it) as Element).getAttributeNS(android, "name") }
  }

  @Test fun exactAlarmsAreGrantedOnEveryVersion() {
    val declared = permissions()
    // Android 13+: given without asking to apps whose alarms are reminders.
    assertEquals("", declared["android.permission.USE_EXACT_ALARM"])
    // Android 12 and before only: granted at install there.
    assertEquals("32", declared["android.permission.SCHEDULE_EXACT_ALARM"])
  }

  @Test fun alertsAreSetAgainWheneverTheirMomentCanMove() {
    val actions = receiverActions()
    for (needed in listOf(
      "android.intent.action.BOOT_COMPLETED",
      "android.intent.action.MY_PACKAGE_REPLACED",
      "android.intent.action.TIME_SET",
      "android.intent.action.TIMEZONE_CHANGED",
      "android.app.action.SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED",
    )) {
      assertTrue("$needed not in the receiver's filter", needed in actions)
    }
    // Every action the manifest sends it is one the receiver acts on, never ignored.
    for (action in actions) assertEquals(action, ReminderAlerts.Handling.Alert, ReminderAlerts.handling(action))
  }

  @Test fun theReceiversOwnActionsAndNothingElse() {
    assertEquals(ReminderAlerts.Handling.Done, ReminderAlerts.handling(ReminderAlerts.DONE))
    assertEquals(ReminderAlerts.Handling.Alert, ReminderAlerts.handling(ReminderAlerts.FIRE))
    assertEquals(ReminderAlerts.Handling.Ignore, ReminderAlerts.handling("android.intent.action.SCREEN_ON"))
    assertEquals(ReminderAlerts.Handling.Ignore, ReminderAlerts.handling(null))
  }

  @Test fun exactWhereAndroidAllowsIt() {
    // Before Android 12 every app may; Android isn't asked.
    assertTrue(ReminderAlerts.exactAllowed(30) { error("asked before Android 12") })
    assertTrue(ReminderAlerts.exactAllowed(34) { true })
    // Taken away in Settings: the inexact alert, within minutes.
    assertFalse(ReminderAlerts.exactAllowed(34) { false })
  }
}
