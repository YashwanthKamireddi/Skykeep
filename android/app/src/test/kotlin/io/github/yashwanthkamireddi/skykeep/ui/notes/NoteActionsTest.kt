package io.github.yashwanthkamireddi.skykeep.ui.notes

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** A note deleted with a swipe is truly back where it was after Undo, through the engine's own calls. */
class NoteActionsTest {
  private class Engine : NoteWrites {
    val calls = mutableListOf<String>()
    override fun delete(guid: String, shownIn: String?) { calls += "delete $guid shown in $shownIn" }
    override fun undelete(guid: String, folder: String?) { calls += "undelete $guid to $folder" }
  }

  @Test fun undoBringsTheNoteBackToItsFolderThroughTheEngine() {
    val e = Engine()
    val undo = NoteActions.delete(e, "n1", "Folder-A")!!
    assertEquals(listOf("delete n1 shown in Folder-A"), e.calls)
    undo()
    assertEquals(listOf("delete n1 shown in Folder-A", "undelete n1 to Folder-A"), e.calls)
  }

  @Test fun undoOfANoteInNotesOwnFolderPutsItBackThere() {
    val e = Engine()
    NoteActions.delete(e, "n2", null)!!()
    assertEquals("undelete n2 to null", e.calls.last())
  }

  @Test fun aNoteDeletedFromRecentlyDeletedIsGoneForGood() {
    val e = Engine()
    assertNull(NoteActions.delete(e, "n3", TRASH))
    assertEquals(listOf("delete n3 shown in $TRASH"), e.calls)
  }
}
