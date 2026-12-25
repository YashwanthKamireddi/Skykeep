package io.github.yashwanthkamireddi.skykeep.ui.contacts

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Contacts sorts and names people as iPhone's does by default: shown first name first, sorted by last name. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class SectionsTest {
  private fun c(id: Long, first: String? = null, last: String? = null, company: String? = null, phone: String? = null) =
    ContactSummary(id, first, last, company, listOfNotNull(phone))

  @Test fun theLastNameLeadsAndIsBold() {
    val n = named(c(1, "Zoya", "Ahuja"), "No Name")
    assertEquals("Zoya Ahuja", n.shown)
    assertEquals("Ahuja", n.shown.substring(n.strong!!))
    assertEquals("Northfield", named(c(2, company = "Northfield"), "No Name").shown)
    assertEquals("+91 90000 11111", named(c(3, phone = "+91 90000 11111"), "No Name").shown)
    assertEquals("No Name", named(c(4), "No Name").shown)
  }

  @Test fun sectionsAreLettersInOrderWithTheRestLast() {
    val s = sections(listOf(c(1, "Zoya", "Ahuja"), c(2, "Amma"), c(3, company = "Northfield"), c(4, phone = "+91 90000"), c(5, "Émile", "Zola"), c(6, "Bea", "álvarez")), "No Name", Locale.ENGLISH)
    assertEquals(listOf("A", "N", "Z", "#"), s.map { it.first })
    assertEquals(listOf(1L, 6L, 2L), s[0].second.map { it.first.rawId })
  }
}
