package io.github.yashwanthkamireddi.skykeep.ui.notes

/** Apple's id for Recently Deleted (quince-core's TRASH_FOLDER). */
internal const val TRASH = "TrashFolder-CloudKit"

/** The engine calls a note's swipe and menu acts need; the engine's account is one, a test another. */
internal interface NoteWrites {
  /** Deleted, as shown in [shownIn] (Delete Now only when that is Recently Deleted). */
  fun delete(guid: String, shownIn: String?)
  fun undelete(guid: String, folder: String?)
}

internal object NoteActions {
  /**
   * A note deleted, as Notes deletes one: to Recently Deleted, recorded and shown at once and sent
   * behind. Answers its Undo, which brings it back to the folder it was in through the engine
   * (noteUndelete): a delete not sent yet is taken off the queue, so Apple never hears of it;
   * one already sent is followed by a move back.
   * A note deleted from Recently Deleted is gone for good, as in Notes: no Undo (that delete is
   * asked for first).
   */
  fun delete(w: NoteWrites, guid: String, folder: String?): (() -> Unit)? {
    w.delete(guid, folder)
    if (folder == TRASH) return null
    return { w.undelete(guid, folder) }
  }
}
