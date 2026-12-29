/**
 * The backend's words for Connections in the reader's language (connections.ts holds the rest):
 * read in with the pane and the card, not with Settings' first frame.
 */
import { messageOf } from "./ipc.ts";
import { t, type Key, type Words } from "./i18n.ts";
import type { About, Act, Action, ActivityLine, Approval, Fact, Others, Words as LineWords } from "./connections.ts";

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
  "What was changed again since stays as it is now.": "connections.said.changedAgain",
  "iCloud already has this change, and Skykeep can't take it back.":
    "connections.said.sentForGood",
  "This isn't there any more, so there is nothing to change back.":
    "connections.said.goneSince",
  "This reminder is already back.": "connections.said.alreadyBack",
  "The list this was in is gone, so it can't be brought back.": "connections.said.listGone",
  "This event can't be changed back from here: it has guests now, or its calendar can't be changed.":
    "connections.said.eventHeld",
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
  reminderUpdate: ["connections.words.act.reminderUpdateOne", "connections.words.act.reminderUpdateMany"],
  reminderDelete: ["connections.words.act.reminderDeleteOne", "connections.words.act.reminderDeleteMany"],
  eventUpdate: ["connections.words.act.eventUpdate", "connections.words.act.eventUpdate"],
  eventUpdateFuture: ["connections.words.act.eventUpdateFuture", "connections.words.act.eventUpdateFuture"],
  eventUpdateAll: ["connections.words.act.eventUpdateAll", "connections.words.act.eventUpdateAll"],
  eventDelete: ["connections.words.act.eventDelete", "connections.words.act.eventDelete"],
  eventDeleteFuture: ["connections.words.act.eventDeleteFuture", "connections.words.act.eventDeleteFuture"],
  eventDeleteAll: ["connections.words.act.eventDeleteAll", "connections.words.act.eventDeleteAll"],
};
const DID: Record<Act, [Key, Key]> = {
  reminderAdd: ["connections.words.did.reminderAddOne", "connections.words.did.reminderAddMany"],
  reminderComplete: ["connections.words.did.reminderCompleteOne", "connections.words.did.reminderCompleteMany"],
  reminderUncomplete: ["connections.words.did.reminderUncompleteOne", "connections.words.did.reminderUncompleteMany"],
  noteAdd: ["connections.words.did.noteAdd", "connections.words.did.noteAdd"],
  noteAppend: ["connections.words.did.noteAppend", "connections.words.did.noteAppend"],
  eventAdd: ["connections.words.did.eventAdd", "connections.words.did.eventAdd"],
  reminderUpdate: ["connections.words.did.reminderUpdateOne", "connections.words.did.reminderUpdateMany"],
  reminderDelete: ["connections.words.did.reminderDeleteOne", "connections.words.did.reminderDeleteMany"],
  eventUpdate: ["connections.words.did.eventUpdate", "connections.words.did.eventUpdate"],
  eventUpdateFuture: ["connections.words.did.eventUpdateFuture", "connections.words.did.eventUpdateFuture"],
  eventUpdateAll: ["connections.words.did.eventUpdateAll", "connections.words.did.eventUpdateAll"],
  eventDelete: ["connections.words.did.eventDelete", "connections.words.did.eventDelete"],
  eventDeleteFuture: ["connections.words.did.eventDeleteFuture", "connections.words.did.eventDeleteFuture"],
  eventDeleteAll: ["connections.words.did.eventDeleteAll", "connections.words.did.eventDeleteAll"],
};
const READ: Record<NonNullable<Extract<LineWords, { key: "read" }>["noun"]>, [Key, Key]> = {
  note: ["connections.words.read.noteOne", "connections.words.read.noteMany"],
  reminder: ["connections.words.read.reminderOne", "connections.words.read.reminderMany"],
  event: ["connections.words.read.eventOne", "connections.words.read.eventMany"],
  contact: ["connections.words.read.contactOne", "connections.words.read.contactMany"],
  file: ["connections.words.read.fileOne", "connections.words.read.fileMany"],
  photo: ["connections.words.read.photoOne", "connections.words.read.photoMany"],
};
const OTHERS: Record<Others["from"] | "noteSharedBy" | "fileSharedBy", Key> = {
  note: "connections.words.others.note",
  noteShared: "connections.words.others.noteShared",
  noteSharedBy: "connections.words.others.noteSharedBy",
  reminder: "connections.words.others.reminder",
  eventTheirs: "connections.words.others.eventTheirs",
  eventInvite: "connections.words.others.eventInvite",
  file: "connections.words.others.file",
  fileShared: "connections.words.others.fileShared",
  fileSharedBy: "connections.words.others.fileSharedBy",
  photo: "connections.words.others.photo",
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

/** A day or a time. A day's reminder is kept at that day's midnight UTC: the day is read there. */
function daySaid({ dateText }: Words, at: number, allDay: boolean): string {
  const date = new Date(at * 1000);
  return allDay ? dateText(date, { dateStyle: "medium", timeZone: "UTC" }) : dateText(date, { dateStyle: "medium", timeStyle: "short" });
}

/** When an event is. Whole days run to the midnight after the last one, which is not a day of
 *  the event. */
function spanSaid({ t, rangeText }: Words, a: { start: number; end: number; allDay: boolean }): string {
  return a.allDay
    ? t("connections.words.allDay", { date: rangeText(new Date(a.start * 1000), new Date((a.end - 1) * 1000), { dateStyle: "medium" }) })
    : rangeText(new Date(a.start * 1000), new Date(a.end * 1000), { dateStyle: "medium", timeStyle: "short" });
}

/** What a field holds, before a change or after it. */
function factSaid(w: Words, f: Fact): string {
  const { t } = w;
  switch (f.key) {
    case "text":
      return quoted(w, f.text);
    case "day":
      return daySaid(w, f.at, f.allDay);
    case "span":
      return spanSaid(w, f);
    case "flag":
      return t(f.on ? "connections.words.fact.on" : "connections.words.fact.off");
    case "priority":
      return t(`connections.words.priority.${f.level}`);
    default:
      return t("connections.words.fact.none");
  }
}

/** The lines under an item on the card: when it is due, its list, how much text it adds, when
 *  the event is, or, for an update, each field from what it is to what it will be. */
export function aboutSaid(w: Words, item: { detail: string | null; about?: About | null }): string[] {
  const { t } = w;
  const a = item.about;
  if (a?.key === "changes") {
    return a.changes.map((c) => t("connections.words.change", { field: t(`connections.words.field.${c.field}`), from: factSaid(w, c.from), to: factSaid(w, c.to) }));
  }
  const line = lineAbout(w, item);
  return line ? [line] : [];
}

function lineAbout(w: Words, item: { detail: string | null; about?: About | null }): string | null {
  const { t, plural } = w;
  const a = item.about;
  switch (a?.key) {
    case "due":
      return t("connections.words.due", { date: daySaid(w, a.at, a.allDay) });
    case "goes":
      return a.subtasks > 0 ? t(`connections.words.goes${plural(a.subtasks)}`, { place: a.place, count: counted(w, a.subtasks) }) : a.place;
    case "inList":
      return a.place;
    case "adds":
      return t(`connections.words.adds${plural(a.characters)}`, { count: counted(w, a.characters) });
    case "when":
      return spanSaid(w, a);
    default:
      return item.detail;
  }
}

/** Why a change asks: what the app read lately that someone else may have written. */
export function whySaid(w: Words, a: Approval): string | null {
  const { t } = w;
  const o = a.others;
  const from = o && ((o.from === "noteShared" || o.from === "fileShared") && o.owner ? (`${o.from}By` as const) : o.from);
  const key = from && OTHERS[from];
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

/** Whether the change can be taken back, where that is worth knowing before allowing it. */
export function consequenceSaid({ t }: Words, a: Approval): string | null {
  return a.consequenceKey ? t(`connections.card.${a.consequenceKey}`) : a.consequence;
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
