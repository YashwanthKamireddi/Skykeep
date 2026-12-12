/**
 * The backend's words for Connections in the reader's language (connections.ts holds the rest):
 * read in with the pane and the card, not with Settings' first frame.
 */
import { messageOf } from "./ipc.ts";
import { t, type Key } from "./i18n.ts";

/**
 * What the backend says in English and the screen says in the reader's language: its answers
 * and refusals word for word (connections.rs, quince-connect broker.rs and writes.rs). Anything
 * not here — Apple's own reasons, a library error — is shown as it was said, as ipc.ts does.
 */
const SAID: Record<string, Key> = {
  "Undone before it was sent: iCloud never had it.": "connections.said.undoneBeforeSent",
  "Undone: the opposite change is on its way to iCloud.": "connections.said.undoneOnItsWay",
  "There is no change to undo there.": "connections.said.nothingThere",
  "This change is already undone.": "connections.said.alreadyUndone",
  "Apple refused this change, so nothing changed in iCloud.": "connections.said.appleRefused",
  "A later change to the same item took this one's place before it was sent.": "connections.said.replaced",
  "Skykeep can't tell how to undo this change.": "connections.said.cantTell",
  "This was changed after it was added, so Undo won't delete it: that would take the later changes with it.":
    "connections.said.changedSince",
  "This repeating reminder has moved on to its next date, and that can't be taken back from here.":
    "connections.said.repeatingMoved",
  "The note has changed since, and the added text is no longer at its end.": "connections.said.noteChanged",
  "Connections aren't running yet. Try again in a moment.": "connections.said.notRunning",
  "This request is no longer waiting: it was answered, it timed out, or the AI app stopped it.": "connections.said.notWaiting",
  "A connection needs a name of 1 to 60 characters.": "connections.said.nameLength",
  "That connection was removed.": "connections.said.removed",
};

/** A backend answer or refusal, in the reader's language where it is one the screen knows. */
export function said(e: unknown): string {
  const text = messageOf(e);
  const key = SAID[text];
  if (key) return t(key);
  // A partly done undo names what stopped the rest.
  const partly = /^Partly undone\. (.*)$/s.exec(text);
  if (partly) return t("connections.said.partly", { reason: said(partly[1]) });
  return text;
}
