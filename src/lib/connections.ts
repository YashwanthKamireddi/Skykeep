/**
 * Connections (src-tauri/src/connections.rs, crates/quince-connect): programs on this computer
 * — an AI app over MCP, so far — using the library through Skykeep, as Settings › Connections
 * shows them. Every answer is the broker's own: what a level lets an app do, what waits for the
 * person, what each app did and where each change stands. Nothing about a connection is
 * decided on this side; the screen says what the backend holds and asks it to change.
 */
import { useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ASKED } from "./inUse.ts";

/** The services a connection can be given, in the order Settings lists them (core SERVICES). */
export const SERVICES = ["notes", "reminders", "calendar", "contacts", "drive", "photos"] as const;
export type Service = (typeof SERVICES)[number];

/** What an app may do with one service, named after what happens, as Apple names Calendar's access. */
export const LEVELS = ["off", "read", "add", "full"] as const;
export type Level = (typeof LEVELS)[number];
/** Levels offered for local CalDAV connections while the server is read-only. */
export const DAV_LEVELS = ["off", "read"] as const;

/** The services an app can only read (core READ_ONLY). */
const READ_ONLY: ReadonlySet<Service> = new Set<Service>(["contacts", "drive", "photos"]);

/** The levels `service` can be given: Off or Read Only for one an app can only read. */
export const levelsFor = (service: Service): readonly Level[] => (READ_ONLY.has(service) ? ["off", "read"] : LEVELS);

/** What a level lets an app do with a service, said under it, where it isn't what the level
 *  says of every other: the tools of each are not the same. */
const OWN_MEANING = {
  "drive.read": "connections.meaning.readDrive",
  "photos.read": "connections.meaning.readPhotos",
  "notes.full": "connections.meaning.fullNotes",
  "calendar.full": "connections.meaning.fullCalendar",
} as const;
export const meaningOf = (service: Service, level: Level) => {
  const own: `${Service}.${Level}` = `${service}.${level}`;
  return own in OWN_MEANING ? OWN_MEANING[own as keyof typeof OWN_MEANING] : (`connections.meaning.${level}` as const);
};

/** One connected app, as `connections_list` gives it. */
export type Connection = {
  id: string;
  /** The person's own name for it, never one the app claims. */
  name: string;
  kind: "mcp" | "dav" | "cli";
  createdAt: number;
  lastUsedAt: number | null;
  /** Removed: its key no longer works; kept so Activity still names it. */
  removedAt: number | null;
  pausedAt: number | null;
  /** By the person, over its limit, or unused for three months. */
  pausedWhy: "you" | "limit" | "unused" | null;
  askChanges: boolean;
  askAfterOthers: boolean;
  /** Changes allowed in ten minutes before it pauses itself; 0 is no limit. */
  changeLimit: number;
  pauseUnused: boolean;
  /** When a removed connection's old key was last tried. */
  oldKeyAt: number | null;
  /** Each service it may use; one not here is Off. */
  access: [string, Level][];
};

/** What an AI app is given to run `skykeep mcp`, shown once: the key is in it. */
export type Setup = {
  command: string;
  args: string[];
  env: Record<string, string>;
  /** The `mcpServers` shape most apps read (Claude Desktop, Cursor, LM Studio and others). */
  json: string;
  /** Claude Code's one line. */
  claudeCode: string;
  /** Codex's one line. */
  codex: string;
  /** Gemini CLI's one line. */
  gemini: string;
  /** VS Code's own shape (`servers`), for its profile's mcp.json. */
  vscode: string;
};

/** What a CalDAV app is given to connect on this computer, shown once: the password is in it. */
export type DavSetup = {
  url: string;
  username: string;
  password: string;
  port: number;
  error: string | null;
};

/** Status of the loopback-only CalDAV server. */
export type DavStatus = {
  port: number;
  running: boolean;
  url: string;
  error: string | null;
};

/**
 * What a connection did, asks to do or read, in parts (quince-connect words.rs): a key and
 * typed facts, said in the reader's language by connectionWords.ts. The English sentences
 * beside them are the AI app's.
 */
export type Act =
  | "reminderAdd"
  | "reminderComplete"
  | "reminderUncomplete"
  | "reminderUpdate"
  | "reminderDelete"
  | "noteAdd"
  | "noteAppend"
  | "eventAdd"
  | "eventUpdate"
  | "eventUpdateFuture"
  | "eventUpdateAll"
  | "eventDelete"
  | "eventDeleteFuture"
  | "eventDeleteAll";
/** One change: what it does, to how many items, the one item's title, and where it goes. */
export type Action = { act: Act; service: string; verb: string; count: number; title?: string; place?: string };
/** A line of Activity in parts. */
export type Words =
  | ({ key: "did" | "wanted" } & Action)
  | { key: "read"; noun?: "note" | "reminder" | "event" | "contact" | "file" | "photo"; count: number; title?: string }
  | { key: "triedRead" | "triedChange" | "couldntChange"; service: string };
/** One line under an item on the card. Times are unix seconds; a day's reminder is that day's
 *  midnight UTC; an all-day event runs local midnight to the midnight after its last day. */
export type About =
  | { key: "due"; at: number; allDay: boolean }
  | { key: "inList"; place: string }
  | { key: "adds"; characters: number }
  | { key: "when"; start: number; end: number; allDay: boolean }
  | { key: "changes"; changes: { field: "title" | "notes" | "due" | "flag" | "priority" | "list" | "when" | "location" | "calendar"; from: Fact; to: Fact }[] }
  | { key: "goes"; place: string; subtasks: number };
/** What a field holds, before a change or after it. */
export type Fact =
  | { key: "none" }
  | { key: "text"; text: string }
  | { key: "day"; at: number; allDay: boolean }
  | { key: "span"; start: number; end: number; allDay: boolean }
  | { key: "flag"; on: boolean }
  | { key: "priority"; level: "none" | "low" | "medium" | "high" };
/** What a connection read lately that others may have written. */
/** Whom one place reaches besides the person (quince-core sharing.rs): people, how many
 *  where Apple said, or anyone with its link. */
type Reach = { key: "people"; count?: number | null } | { key: "public" };

export type Others = {
  from: "note" | "noteShared" | "reminder" | "eventTheirs" | "eventInvite" | "file" | "fileShared" | "photo";
  title: string;
  owner?: string;
};

/** One item a waiting change touches, as the card lists it. */
type ApprovalItem = { title: string; detail: string | null; about?: About | null; full: string | null };

/** A change waiting for the person: the card (quince-connect broker.rs ApprovalView). */
export type Approval = {
  id: number;
  clientId: string;
  clientName: string;
  service: string;
  verb: string;
  /** "Claude wants to add 3 reminders to Groceries", in English: the screen says `action`. */
  title: string;
  /** The change in parts; null only on a card kept before cards had them. */
  action?: Action | null;
  items: ApprovalItem[];
  /** It read lately what others may have written, in English; `others` in parts. */
  why: string | null;
  others?: Others | null;
  /** Where it writes is shared with others, or may be, in English; `sharedIn` in parts: the
   *  lists, folder or calendar, or the note (`note`), which is named in quotes, and for one
   *  place the library knows of, whom it reaches (`reach`). */
  shared: string | null;
  sharedIn?: { places: string[]; note?: boolean; reach?: Reach | null } | null;
  /** Whether it can be undone, in English; `consequenceKey` names it for the screen. */
  consequence: string | null;
  consequenceKey?: "undoInActivity" | "cantUndo" | null;
  destructive: boolean;
  defaultButton: "allow" | "deny";
  /** "Allow adding to Groceries for the next 30 minutes", where that may be offered, in
   *  English; `allowFor` in parts. */
  allowForAWhile: string | null;
  allowFor?: { place: string; minutes: number } | null;
  createdAt: number;
  expiresAt: number;
};

/** One outbox entry a write made, and where it is now. */
type Change = { id: number; outboxId: number | null; service: string; record: string; kind: string; state: string };

/** One line of Activity (connections.rs ActivityView). */
export type ActivityLine = {
  id: number;
  clientId: string;
  at: number;
  service: string;
  tool: string;
  /** `read`, `write`, `denied` or `failed`. */
  what: string;
  /** What it did, after the app's name, in English: "added “Milk” to Groceries". The screen
   *  says `words`; this only for a line kept before lines had parts. */
  sentence: string;
  words?: Words | null;
  /** JSON: the items read or written, `{ id, title }` each. */
  items: string;
  count: number;
  /** Why a request was turned down. */
  reason: string | null;
  changes: Change[];
  clientName: string;
  clientRemoved: boolean;
  /** Where a write stands; null for a read or a request turned down. */
  state: "waiting" | "synced" | "refused" | "undone" | null;
  canUndo: boolean;
};

/** A change waiting for the person: the card's contents. */
const APPROVAL = "quince://connections-approval";
/** A change no longer waiting: `{ id }`. */
const SETTLED = "quince://connections-settled";
/** The connections or their activity changed: read again. */
export const CHANGED = "quince://connections-changed";
/** A notification's Review: show this change's card. `{ id }`. */
const REVIEW = "quince://connections-review";

/** Arrays as given; anything else (a stub, a missing command) as none. */
const listed = <T>(x: unknown): T[] => (Array.isArray(x) ? (x as T[]) : []);

export const connectionsApi = {
  /** Every connection, removed ones too, oldest first. */
  list: () => invoke<Connection[]>("connections_list").then((x) => listed<Connection>(x)),
  /** A new AI or CalDAV app, every service Off, with its one-time setup. */
  add: (name: string, kind: "mcp" | "dav" = "mcp") =>
    invoke<{ connection: Connection; setup: Setup | null; dav: DavSetup | null }>("connections_add", { name, kind }),
  davStatus: () => invoke<DavStatus>("connections_dav_status"),
  setDavPort: (port: number) => invoke<DavStatus>("connections_dav_set_port", { port }),
  rename: (id: string, name: string) => invoke<Connection>("connections_rename", { id, name }),
  setLevel: (id: string, service: Service, level: Level) => invoke<Connection>("connections_set_level", { id, service, level }),
  setOptions: (id: string, options: Partial<Pick<Connection, "askChanges" | "askAfterOthers" | "changeLimit" | "pauseUnused">>) =>
    invoke<Connection>("connections_set_options", { id, options }),
  pause: (id: string) => invoke<Connection>("connections_pause", { id }),
  resume: (id: string) => invoke<Connection>("connections_resume", { id }),
  remove: (id: string) => invoke<void>("connections_remove", { id }),
  approvals: () => invoke<Approval[]>("connections_approvals").then((x) => listed<Approval>(x)),
  /** `forAWhile`: allow adds into the same place for the next 30 minutes (adds only). */
  decide: (id: number, allow: boolean, forAWhile: boolean) => invoke<void>("connections_decide", { id, allow, forAWhile }),
  /** Newest first: one connection's or everyone's; `before` pages back. */
  activity: (client: string | null, before: number | null, limit: number) =>
    invoke<ActivityLine[]>("connections_activity", { client, before, limit }).then((x) => listed<ActivityLine>(x)),
  /** Answers what was done, in words. */
  undo: (activity: number) => invoke<string>("connections_undo", { activity }),
  clearActivity: () => invoke<void>("connections_clear_activity"),
};

/**
 * `run` once for a burst of calls: the first starts a short wait, the rest within it join that
 * one. The broker says "changed" after every request, and an app reading page after page sends
 * a burst of them: each window reads once for the burst, at its end, not once per request.
 */
export function coalesced(run: () => void, ms = 200): () => void {
  let timer = 0;
  return () => {
    if (timer) return;
    timer = window.setTimeout(() => {
      timer = 0;
      run();
    }, ms);
  };
}

/** A connection's level for `service`: Off where it has none. */
export function levelOf(c: Connection, service: Service): Level {
  return c.access.find(([s]) => s === service)?.[1] ?? "off";
}

/* ---- the changes waiting for the person --------------------------------------------------
 *
 * One store per window, shared by the sidebar's badge, the pane's Waiting for You and the card:
 * what waits is read from the broker when the window starts and again whenever it says
 * something changed, so a change answered in its notification, timed out or withdrawn by the
 * app leaves every one of them at once. `shown` is the card asked for: the person pressed
 * Review, a notification's Review opened this window, or a change asked while the person was
 * here — a window in the background never pops a card over what someone comes back to.
 */
type Waiting = { list: Approval[]; shown: number | null; read: boolean };
let waiting: Waiting = { list: [], shown: null, read: false };
const watchers = new Set<() => void>();
const set = (next: Waiting) => {
  waiting = next;
  watchers.forEach((w) => w());
};
let watching = false;

function readWaiting(then?: (list: Approval[]) => number | null) {
  connectionsApi.approvals().then(
    (list) => {
      const kept = waiting.shown !== null && list.some((a) => a.id === waiting.shown) ? waiting.shown : null;
      set({ list, shown: then ? then(list) : kept, read: true });
    },
    () => set({ ...waiting, read: true }),
  );
}

function watchWaiting() {
  if (watching) return;
  watching = true;
  readWaiting();
  void listen<Approval>(APPROVAL, (e) => {
    const a = e.payload;
    if (!a || typeof a.id !== "number") return readWaiting();
    const list = [...waiting.list.filter((x) => x.id !== a.id), a].sort((x, y) => x.id - y.id);
    // Asked while the person is here, the card comes up at once, as an alert does.
    const here = document.hasFocus() && !document.hidden;
    set({ list, shown: waiting.shown ?? (here ? a.id : null), read: true });
  }).catch(() => {});
  void listen<{ id: number }>(SETTLED, (e) => {
    const id = e.payload?.id;
    set({ ...waiting, list: waiting.list.filter((a) => a.id !== id) });
  }).catch(() => {});
  void listen<{ id: number }>(REVIEW, (e) => showApproval(e.payload?.id ?? null)).catch(() => {});
  void listen(CHANGED, coalesced(() => readWaiting())).catch(() => {});
}

const subscribeWaiting = (w: () => void) => {
  watchWaiting();
  watchers.add(w);
  return () => watchers.delete(w);
};

/** Every change waiting, oldest first, and the one whose card is asked for. */
export function useWaiting(): Waiting {
  return useSyncExternalStore(subscribeWaiting, () => waiting, () => waiting);
}

/** Show this change's card; null for the oldest waiting. One not read yet (a notification's
 *  Review opening this window) is shown once it is. */
export function showApproval(id: number | null) {
  if (id !== null && !waiting.list.some((a) => a.id === id)) {
    readWaiting((list) => (list.some((a) => a.id === id) ? id : (list[0]?.id ?? null)));
    return;
  }
  set({ ...waiting, shown: id ?? waiting.list[0]?.id ?? null });
}

/** The card put away: answered, or ended. */
export function hideApproval() {
  set({ ...waiting, shown: null });
}

/* ---- where Settings opens ----------------------------------------------------------------
 *
 * The in-use line in any window opens Settings › Connections on Activity. In Skykeep's own
 * window that is a word to the pane; from an app's window it is left in the storage every
 * window shares (inUse.ts), then Skykeep's window is opened — which takes it as it starts, or
 * hears it if it is already open (a storage event reaches every other window).
 */
export type ConnectionsPage = { kind: "list" } | { kind: "detail"; id: string } | { kind: "activity"; client: string | null };
let asked: ConnectionsPage | null = null;
const askWatchers = new Set<() => void>();

/** Ask Settings to show Connections on `page`. */
export function showConnections(page: ConnectionsPage) {
  asked = page;
  askWatchers.forEach((w) => w());
}

/** Hear Settings asked to show Connections: the page, taken once by whoever hears it first. */
export function onConnectionsAsked(heard: (page: ConnectionsPage) => void): () => void {
  const take = () => {
    if (!asked) return;
    const page = asked;
    asked = null;
    heard(page);
  };
  askWatchers.add(take);
  take();
  return () => askWatchers.delete(take);
}

/** Skykeep's window: a word left by another window taken now, and any left later as it comes. */
export function takeAskedFromOtherWindows(): () => void {
  const take = () => {
    try {
      const raw = window.localStorage.getItem(ASKED);
      if (!raw) return;
      window.localStorage.removeItem(ASKED);
      // Fresh only: a word left by a window long closed is not acted on at the next start.
      const at = Number(JSON.parse(raw)?.at);
      if (Number.isFinite(at) && Date.now() - at < 15_000) showConnections({ kind: "activity", client: null });
    } catch {
      /* nothing kept here */
    }
  };
  const onStorage = (e: StorageEvent) => {
    if (e.key === ASKED && e.newValue) take();
  };
  window.addEventListener("storage", onStorage);
  take();
  return () => window.removeEventListener("storage", onStorage);
}
