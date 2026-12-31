package io.github.yashwanthkamireddi.skykeep.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.quince_mobile.NFolder

/** The folder list is a tree: a child under its parent, at its depth, and nothing lost. */
class FolderTreeTest {
  private fun f(guid: String, title: String, parent: String? = null) =
    NFolder(guid, title, parent, 0u, false)

  @Test
  fun childrenSitUnderTheirParentsOneDeeper() {
    val tree = folderTree(listOf(f("a", "Archive"), f("b", "English", "a"), f("c", "Project"), f("d", "AIESEC: AFL", "a")))
    assertEquals(listOf("Archive" to 0, "English" to 1, "AIESEC: AFL" to 1, "Project" to 0), tree.map { it.first.title to it.second })
  }

  @Test
  fun aFolderWhoseParentIsGoneShowsAtTheTop() {
    val tree = folderTree(listOf(f("b", "English", "deleted-elsewhere"), f("c", "Project")))
    assertEquals(setOf("English", "Project"), tree.map { it.first.title }.toSet())
    assertEquals(listOf(0, 0), tree.map { it.second })
  }

  @Test
  fun aCycleIsDroppedRatherThanHung() {
    // Not data Apple would send, but nothing promises it cannot: walk() must still finish.
    val tree = folderTree(listOf(f("a", "A", "b"), f("b", "B", "a")))
    assertEquals(2, tree.size)
    assertEquals(2, tree.map { it.first.guid }.toSet().size)
  }
}
