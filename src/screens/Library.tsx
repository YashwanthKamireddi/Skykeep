import { listenHere } from "../lib/listenHere";
import { ToastHost, dismissToast, toast } from "../components/Toast";
import { UpdateNotice } from "../components/UpdateNotice";
import { EmptyState } from "../components/EmptyState";
import { StatusLine } from "../components/StatusLine";
import { later } from "../lib/later";
import { lazy, Suspense, useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { api, DATA_ACCESS, messageOf, NEW_EVENT, SYNCED, type AccountInfo, type DataAccess } from "../lib/ipc";
import { ApprovalNotice, ApprovalScreen, awaitsApproval } from "../components/DeviceApproval";
import { SyncProvider, serviceOf, useSync, useSyncActions } from "../lib/sync";
import { SyncTrouble } from "../components/Account";
import { InUse } from "../components/InUse";
import { openActivityElsewhere } from "../lib/inUse";
import { AppFootContext } from "../components/AppFoot";
import { useSidePane } from "../components/SidePane";
import { reveal, revealInAddress, takeWaiting, type Reveal } from "../lib/reveal";
import { rich, useI18n } from "../lib/i18n";

/*
 * Each app is its own chunk, so the window opens on the code for the app it shows, not all
 * seven — Notes' editor alone is a few hundred kilobytes. Each app is its own window now and a
 * window only ever shows its own (`choose` opens any other in its window), so the others are
 * never fetched here: fetched 300 ms after opening, as they were when one window switched
 * between apps, each window parsed and held about 700 KB it could never show (audit H9).
 */
/**
 * An app's code, fetched once. Once it is here, the screen is drawn in the same frame as the
 * click that opens it: `lazy` alone suspends on first use even when the code arrived long ago
 * (a promise answers a tick later), and that tick was a frame with nothing in the content —
 * the old screen gone, the new one not yet drawn. Handed back at once, it never suspends.
 */
function screen<P extends object>(load: () => Promise<React.ComponentType<P>>) {
  let mod: { default: React.ComponentType<P> } | null = null;
  let loading: Promise<{ default: React.ComponentType<P> }> | null = null;
  const fetch = () =>
    (loading ??= load().then(
      (c) => (mod = { default: c }),
      (e) => {
        // Asked again next time: a chunk that failed to arrive once is not gone for good.
        loading = null;
        throw e;
      },
    ));
  const Screen = lazy(() =>
    mod
      ? // A thenable that answers straight away: `lazy` takes it as already resolved.
        ({ then: (done: (m: { default: React.ComponentType<P> }) => void) => done(mod!) } as unknown as Promise<{ default: React.ComponentType<P> }>)
      : fetch(),
  );
  return { Screen, fetch };
}
const apps = {
  calendar: screen(() => import("./calendar/CalendarView").then((m) => m.CalendarView)),
  reminders: screen(() => import("./RemindersView").then((m) => m.RemindersView)),
  notes: screen(() => import("./NotesView").then((m) => m.NotesView)),
  contacts: screen(() => import("./ContactsView").then((m) => m.ContactsView)),
  drivews: screen(() => import("./DriveView").then((m) => m.DriveView)),
  photos: screen(() => import("./PhotosView").then((m) => m.PhotosView)),
  settings: screen(() => import("./SettingsView").then((m) => m.SettingsView)),
};
const CalendarView = apps.calendar.Screen;
const RemindersView = apps.reminders.Screen;
const NotesView = apps.notes.Screen;
const ContactsView = apps.contacts.Screen;
const DriveView = apps.drivews.Screen;
const PhotosView = apps.photos.Screen;
const SettingsView = apps.settings.Screen;
import { ScreenBoundary } from "../components/ScreenBoundary";
import { modalOpen } from "../lib/screen";
import { windowLabel } from "../lib/platform";
// Only when asked for (Ctrl-/): the window opens without its code.
const ShortcutsSheet = later(() => import("../components/ShortcutsSheet").then((m) => m.ShortcutsSheet));

/**
 * What the sidebar holds: the services with a real screen behind them, most used first.
 *
 * Apple advertises thirty-odd services for an account — "CloudKit data", "Push", "Account
 * gateway" — and they were all listed, behind "Show 23 more", along with Photos, Mail and Find
 * My, which opened onto a page saying they were not built. None of that is something a person
 * can use here, so none of it is shown. A service joins this list when it works.
 */
const SCREENS: { key: string; name: string }[] = [
  { key: "reminders", name: "Reminders" },
  { key: "notes", name: "Notes" },
  { key: "drivews", name: "Drive" },
  { key: "photos", name: "Photos" },
  { key: "calendar", name: "Calendar" },
  { key: "contacts", name: "Contacts" },
];

/**
 * Ctrl+R and F5 update the app in front, as they reload a page in a browser — and never
 * reload the window itself, which would throw away every open screen. In Settings they
 * update the whole account.
 */
function UpdateKeys({ screen }: { screen: string | null }) {
  const { refresh, refreshService } = useSyncActions();
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const reload = e.key === "F5" || ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "r");
      if (!reload) return;
      e.preventDefault();
      if (e.repeat) return;
      if (screen && SCREENS.some((s) => s.key === screen)) void refreshService(serviceOf(screen), true);
      else void refresh(true);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [screen, refresh, refreshService]);
  return null;
}

/**
 * Ctrl+, opens Settings and Ctrl+/ (or Ctrl+?) the Keyboard Shortcuts sheet, from any app —
 * as ⌘, and the Help menu's shortcuts do on a Mac. Typing in a field keeps its own Ctrl+/.
 */
function AppKeys({ screen, onSettings }: { screen: string | null; onSettings: () => void }) {
  const [sheet, setSheet] = useState(false);
  // Read as each key is pressed: whether the sheet is open, and what opens Settings.
  const onKey = useEffectEvent((e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey || e.defaultPrevented) return;
    // The key that opened the shortcuts closes them, as a toggle does.
    if ((e.key === "/" || e.key === "?") && sheet) {
      e.preventDefault();
      setSheet(false);
      return;
    }
    if ((e.key === "," || e.key === "/" || e.key === "?") && modalOpen()) {
      e.preventDefault();
      return;
    }
    if (e.key === ",") {
      e.preventDefault();
      onSettings();
    } else if (e.key === "/" || e.key === "?") {
      e.preventDefault();
      setSheet(true);
    }
  });
  useEffect(() => {
    const listener = (e: KeyboardEvent) => onKey(e);
    window.addEventListener("keydown", listener);
    return () => window.removeEventListener("keydown", listener);
  }, []);
  return sheet ? <ShortcutsSheet front={screen} onClose={() => setSheet(false)} /> : null;
}

/**
 * The first time a library arrives on this computer, one line on what to try: change
 * something on the phone and watch it land here — the moment that shows what Skykeep is.
 * Once per computer, only for a library that had nothing synced when the window opened.
 */
const FIRST_HINT_KEY = "quince.firstSyncHint";
function FirstSyncHint() {
  const { t } = useI18n();
  const { report } = useSync();
  const startedEmpty = useRef<boolean | null>(null);
  useEffect(() => {
    if (!report) return;
    const synced = report.services.some((s) => s.lastSyncedAt);
    if (startedEmpty.current === null) startedEmpty.current = !synced;
    // Said once both apps it names have arrived, not with the first of six.
    const named = report.services.filter((s) => s.service === "notes" || s.service === "reminders");
    if (!startedEmpty.current || !synced || named.some((s) => !s.lastSyncedAt)) return;
    startedEmpty.current = false;
    try {
      if (window.localStorage.getItem(FIRST_HINT_KEY)) return;
      window.localStorage.setItem(FIRST_HINT_KEY, "1");
    } catch {
      return;
    }
    toast({ message: t("library.firstSyncHint"), duration: 9000 });
  }, [report, t]);
  return null;
}

/*
 * A result picked in the desktop's own search (GNOME Shell, KRunner) arrives as an event for
 * this window: the item is handed to its screen (which takes it when it is up), and the
 * screen is brought to the front. Listened for from the moment the code loads, so a window
 * opened for the result does not miss it.
 */
const REVEAL = "quince://reveal";
let revealedScreen: string | null = null;
void listenHere<Reveal>(REVEAL, (e) => {
  revealedScreen = e.payload.screen;
  reveal(e.payload);
  window.dispatchEvent(new CustomEvent("quince:revealed"));
}).catch(() => {});

/*
 * "New Event" from the taskbar's jump list (`skykeep --new event`, src-tauri/src/apps.rs):
 * Calendar brought to the front with a new event started, as its + button does. A Calendar
 * window made for it is asked in its address; one already open is told.
 */
const startNewEvent = () => {
  revealedScreen = "calendar";
  reveal({ screen: "calendar", id: "", startNew: true });
  window.dispatchEvent(new CustomEvent("quince:revealed"));
};
if (new URLSearchParams(window.location.search).get("new") === "event") startNewEvent();
// An item asked for from another app's window, carried in this window's address as it was made
// (apps.rs `app_reveal`): taken as the desktop's search hands one over.
{
  const asked = new URLSearchParams(window.location.search).get("reveal");
  // A request that can't be read opens the app as asked, at its start.
  const r = asked ? revealInAddress(asked) : null;
  if (r) {
    revealedScreen = r.screen;
    reveal(r);
  }
}
void listenHere(NEW_EVENT, startNewEvent).catch(() => {});


/** The app this window opens on, when it was opened as one (`?app=notes`, from its launcher
 * entry or the tray). */
const ONLY = new URLSearchParams(window.location.search).get("app");
/**
 * Every window is one thing, as on a Mac (ARCHITECTURE.md, Desktop shell). An app's own window
 * is that app alone: its own folders are the window's sidebar, with the account and sync status
 * at their foot, and no switcher of the six. Skykeep's own window, signed in, is Settings alone.
 * Another app asked for from either (a link, Calendar's Show in Reminders) opens in its own
 * window, and Settings in Skykeep's.
 */
const SOLO: string = ONLY && ONLY in apps ? ONLY : "settings";
/** A note's own window (`?app=notes&float=<id>`, apps.rs `note_window_open`): the note alone,
 *  with no sidebar to show or hide, named for the note by Notes itself. */
const NOTE_WINDOW = SOLO === "notes" && new URLSearchParams(window.location.search).has("float");

/**
 * The code for the screen this window will most likely open on, asked for as this file loads —
 * beside the session check, rather than after the sidebar's list has come back.
 */
const LIKELY = ONLY && ONLY in apps ? (ONLY as keyof typeof apps) : "settings" in apps ? ("settings" as keyof typeof apps) : null;
if (LIKELY) void apps[LIKELY].fetch().catch(() => {});

/** Mounted beside a screen under its Suspense, so it mounts in the commit that draws the
 *  screen itself — once its code is in, never while the pane is still blank. */
function Drawn({ then }: { then: () => void }) {
  useEffect(() => then(), [then]);
  return null;
}

/** Apple wants the person before anything syncs again: what is said, and what Sign In opens. */
export type NeedsSignIn = {
  message: string;
  /** Apple ended the session, rather than asking for a code. */
  ended?: boolean;
  run: () => void;
};

export function Library({
  onSignOut,
  onShown,
  needsSignIn = null,
}: {
  onSignOut: (keep: boolean) => Promise<void>;
  onShown?: () => void;
  needsSignIn?: NeedsSignIn | null;
}) {
  const { t, appName } = useI18n();
  const [services, setServices] = useState<string[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [ready, setReady] = useState(false);
  /** False when the account keeps its data from the web: nothing here can be read. */
  const [webAccess, setWebAccess] = useState<boolean | null>(null);
  const content = useRef<HTMLElement | null>(null);

  /**
   * Apple waiting on something at icloud.com — new iCloud terms to agree to, or the account to
   * finish — before it opens a whole web session: every service fails until then, Calendar and
   * Contacts too (issue #5). Read again after every pass, so it clears by itself once done.
   */
  const [atIcloud, setAtIcloud] = useState<"terms" | "repair" | null>(null);
  const takeAccount = useCallback((a: AccountInfo | null | undefined) => {
    setWebAccess(a?.webAccessAllowed ?? null);
    setAtIcloud(a?.termsUpdateNeeded ? "terms" : a?.repairNeeded ? "repair" : null);
  }, []);
  useEffect(() => {
    api.accountInfo().then(takeAccount, () => {});
    const off = listen(SYNCED, () => {
      api.accountInfo().then(takeAccount, () => {});
    });
    return () => {
      void off.then((f) => f());
    };
  }, [takeAccount]);
  // In an app's own screen it is said over the foot of the content, until put away. Settings
  // says it on the account itself, where it stays for as long as it is so.
  const inApp = selected !== null && selected !== "settings";
  useEffect(() => {
    if (!needsSignIn || !inApp) return undefined;
    const id = toast({
      message: needsSignIn.message,
      tone: needsSignIn.ended ? "error" : "info",
      duration: null,
      action: { label: t("signin.signIn"), run: needsSignIn.run },
    });
    return () => dismissToast(id);
  }, [needsSignIn, inApp, t]);
  const [checking, setChecking] = useState(false);
  const [checkError, setCheckError] = useState<string | null>(null);
  const checkAgain = () => {
    setChecking(true);
    setCheckError(null);
    api
      .accountRefresh()
      .then(takeAccount, (e) => setCheckError(messageOf(e)))
      .finally(() => setChecking(false));
  };

  /** Advanced Data Protection: which services wait on an approval on the person's devices. */
  const [access, setAccess] = useState<DataAccess | null>(null);
  useEffect(() => {
    let live = true;
    api.dataAccess().then((a) => live && setAccess(a), () => {});
    const off = listen<DataAccess>(DATA_ACCESS, (e) => setAccess(e.payload));
    return () => {
      live = false;
      void off.then((f) => f());
    };
  }, []);
  // Apple saying web access is off, as the session found it, is the same screen as at sign-in.
  useEffect(() => {
    if (access?.state === "webAccessOff") setWebAccess(false);
  }, [access]);
  /** When each service last synced, while an approval is awaited: one with a copy here keeps it.
   *  Null until first read. */
  const [lastSynced, setLastSynced] = useState<Record<string, number | null> | null>(null);
  useEffect(() => {
    if (!access || access.state === "open") return undefined;
    const read = () =>
      api
        .syncStatus()
        .then((r) => setLastSynced(Object.fromEntries(r.services.map((s) => [s.service, s.lastSyncedAt ?? null]))), () => {});
    void read();
    const off = listen(SYNCED, () => void read());
    return () => {
      void off.then((f) => f());
    };
  }, [access]);

  useEffect(() => {
    // The screen's code (asked for as this file loaded, LIKELY) is in before it is chosen, so it
    // draws in the same commit and never puts up a Suspense fallback: React 19 holds the content
    // of every boundary back for 300 ms after a fallback (lib/later.tsx).
    Promise.all([api.services(), apps[SOLO as keyof typeof apps]?.fetch().catch(() => {})])
      .then(([list]) => {
        const offered = SCREENS.map((s) => s.key).filter((k) => list.includes(k));
        setServices(offered);
        setSelected(SOLO);
        setReady(true);
      })
      .catch((e) => setError(messageOf(e)));
  }, []);

  // The open app's accent belongs to the whole window — menus and popovers drawn over it
  // too — as each Mac app colours itself: Notes yellow, Calendar red, the rest blue.
  useEffect(() => {
    document.documentElement.dataset.app = selected ?? "";
    return () => {
      delete document.documentElement.dataset.app;
    };
  }, [selected]);

  // The window is named for what it shows: an app's own window that has moved on to Photos
  // is not "Notes" any more. Outside Tauri, or where not permitted, the title simply stays.
  useEffect(() => {
    if (!selected || NOTE_WINDOW) return;
    // Skykeep's own window is Skykeep (the account, sync, Backup and settings), as its icon
    // and the tray name it; an app's window is the app.
    const title = selected === "settings" ? "Skykeep" : appName(selected);
    if (!title) return;
    document.title = title;
    // Asked of the window plugin by itself: `@tauri-apps/api/window` for this one call was a
    // quarter of the code the window had to read before it could draw anything.
    const label = windowLabel();
    if (label) void invoke("plugin:window|set_title", { label, value: title }).catch(() => {});
  }, [selected, appName]);

  // The window is shown once there is something in it: the sidebar's apps, and the screen in
  // front drawn with its code in (`Drawn`, beside it under its Suspense) — so it maps on the
  // app, not on a blank pane that fills a moment later. With no screen to draw it is said as
  // soon as that is known. (The backend shows the window anyway after three seconds.)
  const told = useRef(false);
  const onShownRef = useRef(onShown);
  useLayoutEffect(() => {
    onShownRef.current = onShown;
  });
  const drawn = useCallback(() => {
    if (told.current) return;
    told.current = true;
    onShownRef.current?.();
  }, []);
  /**
   * The screen in front waits on an approval: drawn in its place when there is nothing of it on
   * this computer yet, or as a card over it when there is — its copy stays readable meanwhile.
   */
  const frontService = selected && selected !== "settings" ? serviceOf(selected) : null;
  const waits = Boolean(frontService && access && awaitsApproval(access, frontService));
  /*
   * Until it is known whether this computer has a copy, what was in front stays — the approval
   * screen as the window opens, the app once it has shown. The app is not drawn under the
   * approval screen (out of sight it would still answer keys and draw menus), so putting the
   * approval screen up for the moment that answer takes would throw away the app's place and
   * selection when Apple begins waiting on an approval while it is open.
   */
  const [lastApproval, setLastApproval] = useState<"screen" | "notice" | null>("screen");
  const approval: "screen" | "notice" | null = !waits
    ? null
    : lastSynced
      ? lastSynced[frontService!]
        ? "notice"
        : "screen"
      : lastApproval;
  // Only once Apple's answer on approvals is in: before it, nothing has been decided.
  if (access && approval !== lastApproval) setLastApproval(approval);
  const noScreen =
    Boolean(error) || (ready && (!selected || webAccess === false || approval === "screen" || atIcloud !== null));
  useEffect(() => {
    if (noScreen) drawn();
  }, [noScreen, drawn]);

  // This window's app, drawn unless the approval screen stands in its place.
  const app = selected && SCREENS.some((s) => s.key === selected) && approval !== "screen" ? selected : null;
  /**
   * The app's element, made once for as long as it shows and handed back the same: React passes
   * over an element it has already drawn, so the sidebar pane moving, an approval's status being
   * read again or the window's title changing here never draws the whole app again. What it
   * reads from context (the sync) still reaches it.
   */
  const appScreen = useMemo(
    () =>
      app === null ? null : app === "calendar" ? (
        <CalendarView />
      ) : app === "reminders" ? (
        <RemindersView />
      ) : app === "notes" ? (
        <NotesView />
      ) : app === "contacts" ? (
        <ContactsView />
      ) : app === "photos" ? (
        <PhotosView />
      ) : (
        <DriveView />
      ),
    [app],
  );

  /** This window's one thing, or another app's window, or Settings in Skykeep's window. */
  const choose = (key: string) => {
    if (key !== SOLO) {
      if (key === "settings") void invoke("settings_open").catch(() => {});
      else {
        const asked = takeWaiting(key);
        void (asked ? invoke("app_reveal", { key, reveal: asked }) : invoke("app_open", { key })).catch(() => {});
      }
      return;
    }
    setSelected(key);
  };

  // Every app's own sidebar moves with the arrows, as a Mac's does: Up and Down step through its
  // rows, Home and End go to the ends; Return or Space opens the row, as a click does. One rule
  // for all six sidebars, so none moves differently.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
      const at = (e.target as HTMLElement | null)?.closest?.<HTMLElement>(".source-row");
      const side = at?.closest<HTMLElement>("aside");
      if (!at || !side) return;
      const rows = [...side.querySelectorAll<HTMLElement>(".source-row")].filter((r) => r.offsetParent !== null);
      const i = rows.indexOf(at);
      const to = { ArrowDown: i + 1, ArrowUp: i - 1, Home: 0, End: rows.length - 1 }[e.key];
      if (to === undefined || i < 0) return;
      e.preventDefault();
      // A row that is a label (Calendar's calendars) is reached by the box it holds.
      const row = rows[Math.max(0, Math.min(rows.length - 1, to))];
      (row?.matches("label") ? row.querySelector<HTMLElement>("input, button") : row)?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // A request for an item (a link, the desktop's search, another app's Show in…): this
  // window's own is taken by its screen; another app's is handed to that app's window.
  const chooseRevealed = useEffectEvent((screen: string) => choose(screen));
  useEffect(() => {
    const front = (e?: Event) => {
      const screen = revealedScreen ?? (e as CustomEvent<{ screen?: string }> | undefined)?.detail?.screen ?? null;
      revealedScreen = null;
      if (screen && services.includes(screen)) chooseRevealed(screen);
    };
    front();
    window.addEventListener("quince:revealed", front);

    return () => {
      window.removeEventListener("quince:revealed", front);
    };
  }, [services]);

  // Asking Apple again, once the person has done what a page below says.
  const tryAgain = (
    <>
      <p className="device-approval-status" role="status" aria-live="polite">
        <span>{checkError ?? (checking ? t("library.checkingWithApple") : "")}</span>
      </p>
      <button className="primary" onClick={checkAgain} disabled={checking}>
        {t("library.tryAgain")}
      </button>
    </>
  );

  // Apple waiting on something at icloud.com (new terms, an account to finish): every service
  // fails until then, so an app's window says so in its place, and Skykeep's window above its
  // page. One plain answer, with where to do it.
  const icloudNotice =
    atIcloud && webAccess !== false ? (
  <div className="web-access-off icloud-com-waiting" role="alert">
    <h1>{atIcloud === "terms" ? t("library.agreeTermsTitle") : t("library.finishSetupTitle")}</h1>
    <p>
      {atIcloud === "terms"
        ? t("library.agreeTermsDesc")
        : t("library.finishSetupDesc")}
    </p>
    <p>
      {rich(t(atIcloud === "terms" ? "library.signinBrowserActionTerms" : "library.signinBrowserAction"))}
    </p>
    {tryAgain}
  </div>
    ) : null;

  // Advanced Data Protection with web access off: every read would fail, and each screen would
  // say so its own way. One plain answer, with Apple's own switch.
  const webAccessNotice = (
    <div className="web-access-off" role="alert">
      <h1>{t("library.webAccessOffTitle")}</h1>
      <p>{t("library.webAccessOffDesc1")}</p>
      <p>{rich(t("library.webAccessOffDesc2"))}</p>
      {tryAgain}
    </div>
  );

  // The sidebar button: in an app's own window, over an app (not a notice in its place).
  const side = useSidePane(SOLO !== "settings" && !NOTE_WINDOW && !icloudNotice && webAccess !== false ? SOLO : null);

  // An app's own window: at the foot of the app's own sidebar, only while there is something to
  // say, an app connected through Skykeep at work (opening Connections' Activity in the main
  // window) and this app's sync gone wrong (opening Settings there, see `choose`).
  const soloFoot = SOLO !== "settings" ? (
    <>
      <InUse onOpen={openActivityElsewhere} />
      <SyncTrouble
        onOpen={() => choose("settings")}
        app={(() => {
          const app = SCREENS.find((s) => s.key === SOLO);
          return app && webAccess !== false ? { service: serviceOf(app.key), name: appName(app.key) ?? app.name } : null;
        })()}
      />
    </>
  ) : null;

  return (
    <SyncProvider>
      <UpdateKeys screen={selected} />
      <AppKeys screen={selected} onSettings={() => choose("settings")} />
      <FirstSyncHint />
      <AppFootContext.Provider value={soloFoot}>
      <div className={`library enter-library is-solo${side.className}${NOTE_WINDOW ? " is-note-window" : ""}`} data-app={SOLO}>
        {side.button}

        {/* Which screen is in front, for its layout (each screen's CSS keys on it): asked with
            :has() across the whole content instead, WebKit checked it again on every change
            anywhere inside — every tile's selection in a 20,000-photo grid. */}
        <main className="content" ref={content} data-screen={selected}>
          {/* The apps Apple offers this account could not be read: said here, where the
              screen would be. */}
          {error && !ready && <StatusLine tone="error">{error}</StatusLine>}
          {/* In Skykeep's own window the same notice sits above the page, and Settings stay
              usable beneath it (Sign Out, Try Again). */}
          {icloudNotice && selected === "settings" && icloudNotice}
          {webAccess === false && selected === "settings" && webAccessNotice}
          {icloudNotice && selected !== "settings" ? (
            icloudNotice
          ) : webAccess === false && selected !== "settings" ? (
            webAccessNotice
          ) : (
            <>
              {selected === "settings" && (
                <ScreenBoundary key="settings" name={t("sidebar.settings")}>
                  <Suspense fallback={null}>
                    <SettingsView onSignOut={onSignOut} needsSignIn={needsSignIn} />
                    <Drawn then={drawn} />
                  </Suspense>
                </ScreenBoundary>
              )}
              {approval === "screen" && access && frontService && (
                <ApprovalScreen access={access} onAccess={setAccess} />
              )}
              {app && (
                <ScreenBoundary key={app} name={appName(app) ?? app}>
                  <Suspense fallback={null}>
                    {appScreen}
                    <Drawn then={drawn} />
                  </Suspense>
                </ScreenBoundary>
              )}
            </>
          )}
          {ready && services.length === 0 && (
            <EmptyState title={t("empty.noApps")}>
              {t("library.emptyServices")}
            </EmptyState>
          )}
        </main>
        <ToastHost>
          {approval === "notice" && access && frontService && (
            <ApprovalNotice access={access} lastSyncedAt={lastSynced?.[frontService] ?? null} onAccess={setAccess} />
          )}
          <UpdateNotice />
        </ToastHost>
      </div>
      </AppFootContext.Provider>
    </SyncProvider>
  );
}
