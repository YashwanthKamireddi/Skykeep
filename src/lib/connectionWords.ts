/**
 * The backend's words for Connections in the reader's language (connections.ts holds the rest):
 * read in with the pane and the card, not with Settings' first frame.
 */
import { messageOf } from "./ipc.ts";
import { t, type Key, type Words } from "./i18n.ts";
import type { About, Act, Action, ActivityLine, Approval, Others, Words as LineWords } from "./connections.ts";

/**
 * What the backend says in English and the screen says in the reader's language: its answers
 * and refusals word for word (connections.rs, quince-connect broker.rs and writes.rs). Anything
 * not here — Apple's own reasons, a library error — is shown as it was said, as ipc.ts does.
 *
 * What is drawn takes the window's words (`useI18n`) as its first argument, so a card or a line
 * drawn in one language is drawn again in the next. `said` answers a press, so reads them as it
 * is called.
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
  "Only AI apps and CalDAV apps can be connected so far.": "connections.said.davOnly",
  "CalDAV connections only access Reminders.": "connections.said.davRemindersOnly",
  "CalDAV connections are read-only for now.": "connections.said.davReadOnly",
  "Choose a port between 1024 and 65535.": "connections.said.davPortRange",
};

/** A backend answer or refusal, in the reader's language where it is one the screen knows. */
export function said(e: unknown): string {
  const text = messageOf(e);
  const key = SAID[text];
  if (key) return t(key);
  // A partly done undo names what stopped the rest.
  const partly = /^Partly undone\. (.*)$/s.exec(text);
  if (partly) return t("connections.said.partly", { reason: said(partly[1]) });
  const portTaken = /^Port (\d+) is already in use by another program\. Choose another port\.$/.exec(text);
  if (portTaken) return t("connections.said.davPortInUse", { port: portTaken[1] });
  const listenFailed = /^Could not listen on port (\d+): (.*)$/s.exec(text);
  if (listenFailed) return t("connections.said.davListenFailed", { port: listenFailed[1], reason: listenFailed[2] });
  return text;
}

/*
 * What a connection did, asks to do or read, said from its parts (quince-connect words.rs): a
 * key and typed facts, so no sentence reaches the reader in a language they didn't choose.
 * Where a part is missing (a card or line kept before they had parts, or one a newer Skykeep
 * wrote), the backend's English sentence is shown as it was said.
 */

/** A title in the reader's quotation marks: “Milk”, „Milch“, « Lait », 「牛奶」. */
const quoted = ({ t }: Words, title: string) => t("connections.words.quoted", { title });

/** A count as the reader writes numbers: 12,404, 12.404, 12 404. */
const counted = ({ dateLocale }: Words, n: number) => new Intl.NumberFormat(dateLocale()).format(n);

/** Names joined as the language joins them: "Groceries and Home", "Groceries und Home". */
const joined = ({ lang }: Words, names: string[]) => new Intl.ListFormat(lang, { type: "conjunction" }).format(names);

/** Each change's words: one item, by its title, and several, by their count. */
const WANTS: Record<Act, [Key, Key]> = {
  reminderAdd: ["connections.words.act.reminderAddOne", "connections.words.act.reminderAddMany"],
  reminderComplete: ["connections.words.act.reminderCompleteOne", "connections.words.act.reminderCompleteMany"],
  reminderUncomplete: ["connections.words.act.reminderUncompleteOne", "connections.words.act.reminderUncompleteMany"],
  noteAdd: ["connections.words.act.noteAdd", "connections.words.act.noteAdd"],
  noteAppend: ["connections.words.act.noteAppend", "connections.words.act.noteAppend"],
  eventAdd: ["connections.words.act.eventAdd", "connections.words.act.eventAdd"],
};
const DID: Record<Act, [Key, Key]> = {
  reminderAdd: ["connections.words.did.reminderAddOne", "connections.words.did.reminderAddMany"],
  reminderComplete: ["connections.words.did.reminderCompleteOne", "connections.words.did.reminderCompleteMany"],
  reminderUncomplete: ["connections.words.did.reminderUncompleteOne", "connections.words.did.reminderUncompleteMany"],
  noteAdd: ["connections.words.did.noteAdd", "connections.words.did.noteAdd"],
  noteAppend: ["connections.words.did.noteAppend", "connections.words.did.noteAppend"],
  eventAdd: ["connections.words.did.eventAdd", "connections.words.did.eventAdd"],
};
const READ: Record<NonNullable<Extract<LineWords, { key: "read" }>["noun"]>, [Key, Key]> = {
  note: ["connections.words.read.noteOne", "connections.words.read.noteMany"],
  reminder: ["connections.words.read.reminderOne", "connections.words.read.reminderMany"],
  event: ["connections.words.read.eventOne", "connections.words.read.eventMany"],
  contact: ["connections.words.read.contactOne", "connections.words.read.contactMany"],
};
const OTHERS: Record<Others["from"] | "noteSharedBy", Key> = {
  note: "connections.words.others.note",
  noteShared: "connections.words.others.noteShared",
  noteSharedBy: "connections.words.others.noteSharedBy",
  reminder: "connections.words.others.reminder",
  eventTheirs: "connections.words.others.eventTheirs",
  eventInvite: "connections.words.others.eventInvite",
};

/** A change's facts, ready for its words. One item is said by its title, several by count. */
function facts(w: Words, a: Action) {
  return { count: counted(w, a.count), title: quoted(w, a.title ?? ""), place: a.place ?? "" };
}

/** What a change does, as the rest of "Claude wants to …"; null for one with no words here. */
function wants(w: Words, a: Action): string | null {
  const keys = WANTS[a.act];
  return keys ? w.t(keys[a.count === 1 ? 0 : 1], facts(w, a)) : null;
}

/** The card's title, and its row under Waiting for You: "Claude wants to add 3 reminders to
 *  Groceries". */
export function cardTitle(w: Words, a: Approval): string {
  const action = a.action ? wants(w, a.action) : null;
  return action ? w.t("connections.words.wants", { name: a.clientName, action }) : a.title;
}

/** The line under an item on the card: when it is due, its list, how much text it adds, or
 *  when the event is. */
export function aboutSaid(w: Words, item: { detail: string | null; about?: About | null }): string | null {
  const { t, plural, dateText, rangeText } = w;
  const a = item.about;
  switch (a?.key) {
    case "due": {
      const at = new Date(a.at * 1000);
      // A day's reminder is kept at that day's midnight UTC: the day is read there.
      const date = a.allDay ? dateText(at, { dateStyle: "medium", timeZone: "UTC" }) : dateText(at, { dateStyle: "medium", timeStyle: "short" });
      return t("connections.words.due", { date });
    }
    case "inList":
      return a.place;
    case "adds":
      return t(`connections.words.adds${plural(a.characters)}`, { count: counted(w, a.characters) });
    case "when":
      // Whole days run to the midnight after the last one, which is not a day of the event.
      return a.allDay
        ? t("connections.words.allDay", { date: rangeText(new Date(a.start * 1000), new Date((a.end - 1) * 1000), { dateStyle: "medium" }) })
        : rangeText(new Date(a.start * 1000), new Date(a.end * 1000), { dateStyle: "medium", timeStyle: "short" });
    default:
      return item.detail;
  }
}

/** Why a change asks: what the app read lately that someone else may have written. */
export function whySaid(w: Words, a: Approval): string | null {
  const { t } = w;
  const o = a.others;
  const key = o && OTHERS[o.from === "noteShared" && o.owner ? "noteSharedBy" : o.from];
  if (!o || !key) return a.why;
  const what = t(key, { title: quoted(w, o.title), owner: o.owner ?? "" });
  return t("connections.words.why", { name: a.clientName, what });
}

/** Where the change writes is shared with others, or may be: whom one place reaches, where
 *  the library knows. */
export function sharedSaid(w: Words, a: Approval): string | null {
  const { t, plural } = w;
  const s = a.sharedIn;
  if (!s || s.places.length === 0) return a.shared;
  const facts = { place: joined(w, s.places), title: joined(w, s.places.map((place) => quoted(w, place))) };
  const r = s.reach;
  if (r?.key === "public") return t(s.note ? "connections.card.publishedNote" : "connections.card.published", facts);
  if (r?.key === "people" && r.count != null) {
    const n = plural(r.count);
    return t(s.note ? `connections.card.sharedNoteWith${n}` : `connections.card.sharedWith${n}`, { ...facts, count: counted(w, r.count) });
  }
  if (r?.key === "people") return t(s.note ? "connections.card.sharedNoteOthers" : "connections.card.sharedOthers", facts);
  return t(s.note ? "connections.card.sharedNote" : "connections.card.shared", facts);
}

/** "Allow adding to Groceries for the next 30 minutes", where adds may go on for a while. */
export function forAWhileSaid({ t, plural }: Words, a: Approval): string | null {
  const f = a.allowFor;
  return f ? t(`connections.card.forAWhile${plural(f.minutes)}`, { place: f.place, count: f.minutes }) : a.allowForAWhile;
}

/** What can't be taken back once the change syncs. */
export function consequenceSaid({ t }: Words, a: Approval): string | null {
  return a.consequenceKey === "noRecentlyDeleted" ? t("connections.card.noRecentlyDeleted") : a.consequence;
}

/** A line of Activity, the app named as `name`: "Claude added “Milk” to Groceries". */
export function lineSaid(w: Words, line: ActivityLine, name: string): string {
  return (line.words && wordsSaid(w, line.words, name)) || w.t("connections.line", { name, sentence: line.sentence });
}

function wordsSaid(words: Words, w: LineWords, name: string): string | null {
  const { t, plural, appName } = words;
  switch (w.key) {
    case "did": {
      const keys = DID[w.act];
      return keys ? t(keys[w.count === 1 ? 0 : 1], { name, ...facts(words, w) }) : null;
    }
    case "wanted": {
      const action = wants(words, w);
      return action ? t("connections.words.wanted", { name, action }) : null;
    }
    case "read": {
      const keys = w.noun && READ[w.noun];
      if (keys) return t(keys[plural(w.count) === "One" ? 0 : 1], { name, count: counted(words, w.count) });
      return w.title === undefined ? null : t("connections.words.read.title", { name, title: quoted(words, w.title) });
    }
    case "triedRead":
    case "triedChange":
    case "couldntChange":
      return t(`connections.words.${w.key}`, { name, service: appName(w.service) ?? w.service });
    default:
      return null;
  }
}
