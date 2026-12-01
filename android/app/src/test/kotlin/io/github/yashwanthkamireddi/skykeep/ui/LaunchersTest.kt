package io.github.yashwanthkamireddi.skykeep.ui

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.w3c.dom.Element

/**
 * Each app's launcher entry opens that app's tab, and Skykeep's own entry opens no tab of its
 * own (the person stays where they were). Read from AndroidManifest.xml itself, so an entry added
 * there with a value [tabFor] doesn't know fails here rather than opening Home on a phone.
 */
class LaunchersTest {
  private val android = "http://schemas.android.com/apk/res/android"

  /** Each activity-alias in the manifest: its name to the app its meta-data names. */
  private fun aliases(): Map<String, String?> {
    val factory = DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
    val doc = factory.newDocumentBuilder().parse(File("src/main/AndroidManifest.xml"))
    val list = doc.getElementsByTagName("activity-alias")
    return (0 until list.length).associate { i ->
      val alias = list.item(i) as Element
      val meta = alias.getElementsByTagName("meta-data")
      val app = (0 until meta.length).map { meta.item(it) as Element }
        .firstOrNull { it.getAttributeNS(android, "name") == LAUNCHER_APP }?.getAttributeNS(android, "value")
      alias.getAttributeNS(android, "name") to app
    }
  }

  @Test fun eachAppsEntryOpensItsTab() {
    assertEquals(
      mapOf(".Reminders" to Tab.Reminders, ".Notes" to Tab.Notes, ".Photos" to Tab.Photos, ".Drive" to Tab.Drive),
      aliases().mapValues { (_, app) -> tabFor(app) },
    )
  }

  @Test fun eachTabButHomeHasAnEntry() {
    assertEquals(Tab.entries - Tab.Home, aliases().values.map { tabFor(it) })
  }

  @Test fun skykeepsOwnEntryLeavesTheTabAsItWas() {
    assertNull(tabFor(null))
    assertNull(tabFor(""))
    assertNull(tabFor("home"))
    assertNull(tabFor("calendar"))
    assertNull(tabFor("Notes"))
  }
}
