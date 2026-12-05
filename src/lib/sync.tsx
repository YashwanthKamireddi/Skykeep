import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { api, messageOf, SYNCED, type ItemChanges, type Refresh } from "./ipc";
import { useScreenActive } from "./screen";
import { t } from "./i18n";

/**
 * One refresh for the whole account, shared by every screen.
 *
 * Screens read the local library and never the network, so they do not need to know a
 * refresh is happening — only that one finished. `revision` is that signal: it ticks once
 * per completed pass, from the button or from the background timer alike, and a screen
 * re-reads by listing it as a dependency.
 */
type SyncState = {
  /** What the last pass did, per service. */
  report: Refresh | null;
  /** A pass is in flight. */
  syncing: boolean;
  /** Ticks once per completed pass. Screens re-read when it changes. */
  revision: number;
  /** Ticks per service whose rows a pass changed; `all` for a change not placed. */
  revisions: Readonly<Record<string, number>>;
  /** The last refresh that failed outright, rather than a single service reporting trouble. */
  error: string | null;
  /** The services being refreshed on their own right now. */
  updating: readonly string[];
  /** Why a service's own refresh failed outright, by service. */
  serviceErrors: Readonly<Record<string, string>>;
  /** When the whole-account pass in flight began (unix seconds), or null. */
  passStartedAt: number | null;
  /** Like `revisions`, but only for changes whose items could not be named (`useItemChanges`). */
  wholeRevisions: Readonly<Record<string, number>>;
};

type SyncActions = {
  /** Ask for a pass now. Safe to call while one is running; it will not start a second. */
  /** `asked`: the person pressed Sync Now (see `api.syncAll`). */
  refresh: (asked?: boolean) => Promise<void>;
  /** Refresh one service alone — one app's "update now". Never starts a second pass of it. */
  refreshService: (service: string, asked?: boolean) => Promise<void>;
  /** Be told the items each pass changes in a service, when they are known. */
  subscribe: (service: string, told: (items: ItemChanges) => void) => () => void;
};

type Sync = SyncState & SyncActions;

/**
 * The sync state, kept outside React so each screen reads only the part it shows. Held in a
 * context value, every pass that landed handed every screen root in every window a new value
 * and drew it again — even a pass that changed nothing, and with it each long list measured
 * its rows again. Read through `useSyncSelect`, a screen draws again only when what it reads
 * did change.
 */
class SyncStore {
  private state: SyncState = {
    report: null,
    syncing: false,
    revision: 0,
    revisions: {},
    error: null,
    updating: [],
    serviceErrors: {},
    passStartedAt: null,
    wholeRevisions: {},
  };
  private readonly watchers = new Set<() => void>();
  get = () => this.state;
  watch = (watcher: () => void) => {
    this.watchers.add(watcher);
    return () => {
      this.watchers.delete(watcher);
    };
  };
  /** Changes what differs, and tells no one when nothing does. */
  set(change: Partial<SyncState> | ((was: SyncState) => Partial<SyncState>)) {
    const was = this.state;
    const part = typeof change === "function" ? change(was) : change;
    // The same report arriving again (each background pass that stored nothing sends one)
    // keeps the object already held, so nobody reading it draws again for it.
    if ("report" in part && part.report !== was.report && sameReport(part.report ?? null, was.report)) part.report = was.report;
    if ((Object.keys(part) as (keyof SyncState)[]).every((k) => Object.is(part[k], was[k]))) return;
    this.state = { ...was, ...part };
    for (const watcher of [...this.watchers]) watcher();
  }
}

/** Whether two reports say the same thing, field for field. */
function sameReport(a: Refresh | null, b: Refresh | null): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  return JSON.stringify(a) === JSON.stringify(b);
}

const Context = createContext<{ store: SyncStore; actions: SyncActions } | null>(null);

/** The least time between refreshes brought on by coming back to the window. */
const RETURN_THROTTLE_MS = 30_000;

/**
 * The service an app's screen is kept by, as the backend names it (`sync_some`). Drive's screen
 * is "drivews" (its web service) and its service "drive": asked for by its screen's name, the
 * backend matched nothing, and Drive's window never updated on opening or coming back.
 */
export const serviceOf = (screen: string) => (screen === "drivews" ? "drive" : screen);

/**
 * The service this window is the app for (`?app=notes`), or null in Skykeep's own window. An
 * app's window opening or coming to the front asks for its own service only: it asked for all
 * six, so opening Notes fetched Photos, Drive and Calendar's whole months too, once per window
 * and again on every return (desktop audit M1). Skykeep's window, which shows every service's
 * state, still asks for all of them.
 */
const OWN_SERVICE = (() => {
  if (typeof window === "undefined") return null;
  const app = new URLSearchParams(window.location.search).get("app");
  return app && ["notes", "reminders", "calendar", "contacts", "drivews", "photos"].includes(app) ? serviceOf(app) : null;
})();

/** Each named service's count moved on by one. */
const ticked = (was: Readonly<Record<string, number>>, services: readonly string[]) => {
  const next = { ...was };
  for (const s of services) next[s] = (next[s] ?? 0) + 1;
  return next;
};

export function SyncProvider({ children }: { children: ReactNode }) {
  const store = useMemo(() => new SyncStore(), []);
  /** Who is told of each service's items, as `useItemChanges` asks. */
  const listeners = useRef(new Map<string, Set<(items: ItemChanges) => void>>());
  const subscribe = useCallback((service: string, told: (items: ItemChanges) => void) => {
    const mine = listeners.current.get(service) ?? new Set();
    listeners.current.set(service, mine);
    mine.add(told);
    return () => {
      mine.delete(told);
    };
  }, []);
  /**
   * A pass landed. With the services it changed named, only their screens read again — and
   * none, when it stored nothing new: a clean pass landing every service told every open
   * screen to read its whole list seven times. Unnamed, every screen reads again.
   */
  const bump = useCallback((changed?: readonly string[], items?: Readonly<Record<string, ItemChanges>>) => {
    if (Array.isArray(changed) && changed.length === 0) return;
    const services = Array.isArray(changed) ? changed : ["all"];
    // A service whose items are named: those who take them redraw just those rows. The rest —
    // and every screen that reads by `revisions` — read whole, as before.
    const whole: string[] = [];
    for (const s of services) {
      const named = items?.[s];
      const told = listeners.current.get(s);
      if (named && told?.size) for (const tell of told) tell(named);
      else if (!named) whole.push(s);
    }
    store.set((was) => ({
      revision: was.revision + 1,
      revisions: ticked(was.revisions, services),
      ...(whole.length ? { wholeRevisions: ticked(was.wholeRevisions, whole) } : {}),
    }));
  }, [store]);
  // A second click while a pass is running would mean two walks of the same zones.
  const inFlight = useRef(false);
  const serviceInFlight = useRef(new Set<string>());

  const refresh = useCallback(async (asked?: boolean) => {
    if (inFlight.current) return;
    inFlight.current = true;
    store.set({ syncing: true, passStartedAt: Math.floor(Date.now() / 1000), error: null });
    // Each service that stored something says so as it lands (the backend's event); a pass
    // that cannot say so has every screen read again, as before.
    let told = false;
    try {
      const done = await api.syncAll(asked);
      told = Array.isArray(done?.changed);
      store.set({ report: done });
    } catch (e) {
      store.set({ error: messageOf(e) });
    } finally {
      inFlight.current = false;
      store.set({ syncing: false, passStartedAt: null });
      if (!told) bump();
    }
  }, [bump, store]);

  const refreshService = useCallback(async (service: string, asked?: boolean) => {
    if (serviceInFlight.current.has(service)) return;
    serviceInFlight.current.add(service);
    store.set(({ serviceErrors: { [service]: _gone, ...rest } }) => ({
      updating: [...serviceInFlight.current],
      ...(_gone === undefined ? {} : { serviceErrors: rest }),
    }));
    let told = false;
    try {
      const part = await api.syncSome([service], asked);
      told = Array.isArray(part?.changed);
      // The backend's event brings the whole picture; this keeps the answer on screen even
      // where no event arrives, by folding this service's own report into the last one.
      // A reply with no report in it leaves the last one as it was.
      if (Array.isArray(part?.services))
        store.set(({ report: was }) => ({
          report: was
            ? {
                ...was,
                services: [
                  ...was.services.filter((s) => !part.services.some((p) => p.service === s.service)),
                  ...part.services,
                ],
              }
            : part,
        }));
    } catch (e) {
      const reason = messageOf(e);
      store.set((was) => ({ serviceErrors: { ...was.serviceErrors, [service]: reason } }));
    } finally {
      serviceInFlight.current.delete(service);
      store.set({ updating: [...serviceInFlight.current] });
      if (!told) bump();
    }
  }, [bump, store]);

  useEffect(() => {
    let cancelled = false;
    const pass = () => (OWN_SERVICE ? refreshService(OWN_SERVICE) : refresh());

    // Show the freshness the library already knows before asking Apple anything, so the
    // window is never blank while the first pass runs.
    api
      .syncStatus()
      .then((known) => {
        if (!cancelled) store.set({ report: known });
      })
      .catch(() => {
        /* the refresh below will say what is wrong */
      })
      // Opening the window is itself a request for current data, so a pass always runs.
      // Showing the stored freshness first means the wait happens behind real content.
      .finally(() => {
        if (!cancelled) void pass();
      });

    // Background passes finish without anyone asking, and every open screen has to notice.
    // A pass that stored nothing changes nothing here, so nothing on screen draws again.
    const stop = listen<Refresh>(SYNCED, (event) => {
      if (cancelled) return;
      store.set({ report: event.payload });
      bump(event.payload?.changed, event.payload?.items);
    });

    /*
     * Coming back to the window is when somebody looks for a change they just made on their
     * phone. Between the five-minute background passes it could be up to five minutes stale
     * at exactly that moment, which reads as sync not working at all. So returning to the
     * window refreshes — but not more than once in half a minute, because switching back and
     * forth between two windows is not a reason to ask Apple the same question again.
     */
    let lastFocusPass = Date.now();
    const onReturn = () => {
      if (document.visibilityState === "hidden") return;
      if (Date.now() - lastFocusPass < RETURN_THROTTLE_MS) return;
      lastFocusPass = Date.now();
      void pass();
    };
    window.addEventListener("focus", onReturn);
    document.addEventListener("visibilitychange", onReturn);

    return () => {
      cancelled = true;
      void stop.then((off) => off());
      window.removeEventListener("focus", onReturn);
      document.removeEventListener("visibilitychange", onReturn);
    };
  }, [refresh, refreshService, bump, store]);

  // Never changes, so the context itself draws nobody again; each reader watches the store.
  const value = useMemo(
    () => ({ store, actions: { refresh, refreshService, subscribe } }),
    [store, refresh, refreshService, subscribe],
  );
  return <Context.Provider value={value}>{children}</Context.Provider>;
}

function useSyncContext() {
  const found = useContext(Context);
  if (!found) throw new Error("useSync must be used inside a SyncProvider");
  return found;
}

/**
 * The part of the sync state `select` picks, drawing the caller again only when that part
 * changes (by `same`, `Object.is` unless asked otherwise). `select` must not make a new object
 * each time unless `same` can tell two of them apart by their contents.
 */
function useSyncSelect<T>(select: (state: SyncState) => T, same: (a: T, b: T) => boolean = Object.is): T {
  const { store } = useSyncContext();
  const last = useRef<{ value: T } | null>(null);
  const pick = () => {
    const value = select(store.get());
    if (last.current && same(last.current.value, value)) return last.current.value;
    last.current = { value };
    return value;
  };
  return useSyncExternalStore(store.watch, pick);
}

/** Starting a pass, from a key or a button: never draws its caller again. */
export function useSyncActions(): SyncActions {
  return useSyncContext().actions;
}

/**
 * The whole sync state and its actions, for the account's own views (the sidebar's footer,
 * Settings), which show all of it. A screen reads the part it needs with the hooks below.
 */
export function useSync(): Sync {
  const actions = useSyncActions();
  const state = useSyncSelect((s) => s);
  return useMemo(() => ({ ...state, ...actions }), [state, actions]);
}

/** A revision for these services out of the counts kept for them. */
const revisionOf = (revisions: Readonly<Record<string, number>>, services: readonly string[]) =>
  services.reduce((n, s) => n + (revisions[s] ?? 0), revisions.all ?? 0);

/**
 * A revision for the screen that shows these services: it moves when a pass changed one of
 * them (or changed something it could not name), and stays put for passes that changed only
 * what another screen shows.
 */
export function useRevision(...services: string[]): number {
  return useSyncSelect((s) => revisionOf(s.revisions, services));
}

/**
 * `useRevision`, for a screen kept out of sight: it holds still while another screen is in
 * front, and catches up once when this one comes back. Each pass that landed used to have every
 * kept screen read its whole list again behind the one being looked at (lib/screen).
 */
export function useShownRevision(...services: string[]): number {
  const revision = useRevision(...services);
  const active = useScreenActive();
  const seen = useRef(revision);
  if (active) seen.current = revision;
  return seen.current;
}

/**
 * For a screen that redraws only what a pass changed. `apply` is handed the ids of the items a
 * pass added, changed and removed in `service`, as each lands; the revision returned moves only
 * for a change whose items could not be named, which the screen reads whole. A screen kept out
 * of sight holds both until it comes back, then takes them once — the items put together.
 *
 * Every other screen keeps reading by `useRevision`, which moves for both.
 */
export function useItemChanges(service: string, apply: (items: ItemChanges) => void): number {
  const { subscribe } = useSyncActions();
  const whole = useSyncSelect((s) => revisionOf(s.wholeRevisions, [service]));
  const active = useScreenActive();
  const seen = useRef(whole);
  if (active) seen.current = whole;
  const latest = useRef({ apply, active });
  latest.current = { apply, active };
  const waiting = useRef<ItemChanges | null>(null);
  useEffect(
    () =>
      subscribe(service, (items) => {
        if (latest.current.active) latest.current.apply(items);
        else waiting.current = joinItems(waiting.current, items);
      }),
    [service, subscribe],
  );
  useEffect(() => {
    if (!active || !waiting.current) return;
    const items = waiting.current;
    waiting.current = null;
    latest.current.apply(items);
  }, [active]);
  return seen.current;
}

/** Two passes' items as one: an id named twice is read again once, as changed. */
function joinItems(a: ItemChanges | null, b: ItemChanges): ItemChanges {
  if (!a) return b;
  const named = new Set([...a.added, ...a.changed, ...a.removed]);
  const twice = new Set([...b.added, ...b.changed, ...b.removed].filter((id) => named.has(id)));
  const keep = (ids: string[]) => ids.filter((id) => !twice.has(id));
  return {
    added: [...keep(a.added), ...keep(b.added)],
    changed: [...new Set([...a.changed, ...b.changed, ...twice])],
    removed: [...keep(a.removed), ...keep(b.removed)],
  };
}

/** "just now", "4 min ago", "yesterday" — how old the library is, in words. */
export function freshness(asOf: number | null): string {
  if (asOf === null) return t("sync.notSyncedYet");
  const seconds = Math.max(0, Math.floor(Date.now() / 1000) - asOf);
  if (seconds < 60) return t("sync.updatedJustNow");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return t("sync.updatedMinAgo", { count: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("sync.updatedHrAgo", { count: hours });
  const days = Math.floor(hours / 24);
  return days === 1 ? t("sync.updatedYesterday") : t("sync.updatedDaysAgo", { count: days });
}

/** "checked just now", "checked 4 min ago" — when an update check was last run. */
export function checkedFreshness(asOf: number | null): string {
  if (asOf === null) return t("sync.notCheckedYet");
  const seconds = Math.max(0, Math.floor(Date.now() / 1000) - asOf);
  if (seconds < 60) return t("sync.checkedJustNow");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return t("sync.checkedMinAgo", { count: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("sync.checkedHrAgo", { count: hours });
  const days = Math.floor(hours / 24);
  return days === 1 ? t("sync.checkedYesterday") : t("sync.checkedDaysAgo", { count: days });
}

/**
 * Whether a service's first copy is still on its way: never synced here, and a pass running
 * (or not yet reported). An empty screen then means "coming", not "you have none" — saying the
 * second while the first is true told a person with years of reminders that they had none.
 */
export function useArriving(service: string): boolean {
  return useSyncSelect((s) => arrivingOf(s, service));
}

function arrivingOf({ report, syncing, error }: SyncState, service: string): boolean {
  if (error) return false;
  const mine = report?.services.find((s) => s.service === service);
  if (
    mine?.outcome === "failed" ||
    mine?.outcome === "unavailable" ||
    mine?.outcome === "paused" ||
    mine?.outcome === "preparing"
  )
    return false;
  if (mine?.lastSyncedAt) return false;
  return syncing || report === null;
}

/** Said while Apple prepares a library, where the pass did not say it in its own words. */
const PREPARING = "Apple is still preparing your photo library. It will appear here when it's ready.";

/** One service as an app shows it: whether it is being fetched, and how it last went. */
type ServiceState = {
  /** Being fetched now — on its own, or as part of a whole-account pass it has not landed from. */
  working: boolean;
  /** Why it did not update, when it did not. */
  failure: string | null;
  lastSyncedAt: number | null;
  unavailable: boolean;
  /** What Apple said while it is still preparing the service (Photos), in its words: not
   * empty, not failed. */
  preparing: string | null;
};

/**
 * One service's own state, for the app showing it. During a whole-account pass a service
 * counts as working only until its own part has landed — the passes run side by side, and
 * Reminders is done long before Photos is.
 */
export function useServiceState(service: string): ServiceState {
  return useSyncSelect((s) => serviceStateOf(s, service), sameServiceState);
}

/**
 * What Apple said while preparing a service, alone: a screen showing only that is not drawn
 * again each time a pass lands and moves the service's other state on.
 */
export function usePreparing(service: string): string | null {
  return useSyncSelect((s) => serviceStateOf(s, service).preparing);
}

const sameServiceState = (a: ServiceState, b: ServiceState) =>
  (Object.keys(a) as (keyof ServiceState)[]).every((k) => Object.is(a[k], b[k]));

function serviceStateOf(
  { report, syncing, passStartedAt, updating, serviceErrors }: SyncState,
  service: string,
): ServiceState {
  const mine = report?.services.find((s) => s.service === service);
  const lastSyncedAt = mine?.lastSyncedAt ?? null;
  const landed = passStartedAt !== null && lastSyncedAt !== null && lastSyncedAt >= passStartedAt;
  const preparing = mine?.outcome === "preparing" ? (mine.detail ?? PREPARING) : null;
  const working =
    updating.includes(service) ||
    (syncing && !landed && mine?.outcome !== "unavailable" && mine?.outcome !== "paused" && !preparing);
  const failure = serviceErrors[service] ?? (mine?.outcome === "failed" ? (mine.detail ?? t("sync.didntUpdate")) : null);
  return { working, failure, lastSyncedAt, unavailable: mine?.outcome === "unavailable", preparing };
}
