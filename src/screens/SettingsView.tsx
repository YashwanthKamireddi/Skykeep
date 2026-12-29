import { MOVE_CHECKED_KEY } from "./notes/model";
import type { NeedsSignIn } from "./Library";
import { setSortBy, sortBy, type SortBy } from "./contacts/search";
import { ConfirmSheet } from "../components/Confirm";
import { toast, useErrorToast } from "../components/Toast";
import { Progress } from "../components/Spinner";
import { useEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { Archive, ArrowDownCircle, Bell, ChevronLeft, LayoutGrid, Laptop, Plug, Settings as Gear, ShieldCheck, type LucideIcon } from "lucide-react";
import { icon } from "../components/icon";
import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { pickOpen } from "../lib/pick";
import { UnlockSheet } from "./photos/UnlockSheet";
import { RecordingBanner } from "../components/RecordingBanner";
import {
  api,
  EXPORT_CANCELLED,
  EXPORT_PROGRESS,
  exportApi,
  backupApi,
  type BackupStatus,
  type AccountInfo,
  type ICloudStorage,
  type DriveFolder, type KeepAll,
  type ExportProgress,
  type LocalStorage,
  type LoginItem,
  messageOf,
  PHOTO_CACHE,
  photoCacheApi,
  reportApi,
  type RecordStatus,
  type PhotoCache,
  settingsApi,
  SYNCED,
  type Calendar,
  type ServiceReport,
  type SyncApp,
} from "../lib/ipc";
import { checkedFreshness, useSync } from "../lib/sync";
import { useUpdateStatus } from "../lib/updates";
import { setTheme, storedTheme, type Theme } from "../lib/theme";
import { onZoom, stepZoom, storedZoom, ZOOM_STEPS } from "../lib/zoom";
import { onHourCycle, setTimeFormat, storedTimeFormat } from "../lib/hourCycle";
import remindersIcon from "../assets/apps/reminders.png";
import driveIcon from "../assets/apps/drive.png";
import photosIcon from "../assets/apps/photos.png";
import calendarIcon from "../assets/apps/calendar.png";
import { APPS, Launcher } from "../components/Launcher";
import { HomeSearch } from "../components/HomeSearch";
import { AccountAvatar, useNotKept } from "../components/Account";
import { Picker } from "../components/Picker";
import { alternateCalendar, daysPerWeek, hourLabel, localeFirstDay, setAlternateCalendar, setDaysPerWeek, setWeekStart, setWorkingDay, weekStartChoice, workingDay, type DaysPerWeek, type WeekStartChoice } from "./calendar/model";
import { ALTERNATE_CALENDARS, type AlternateCalendar } from "./calendar/alternate";
import { icloudSize } from "../lib/icloudSize";
import { FreeUpEntry } from "../components/FreeUp";
import { useI18n, LANGUAGES, type Key, type LanguageChoice, type Translate, type Words, systemLanguage, languageName } from "../lib/i18n";
import { problemText } from "../lib/problem";
import { InUse } from "../components/InUse";
import {
  CHANGED as CONNECTIONS_CHANGED,
  coalesced,
  connectionsApi,
  onConnectionsAsked,
  showConnections,
  takeAskedFromOtherWindows,
  useWaiting,
  type Connection,
  type ConnectionsPage,
} from "../lib/connections";
import { useTick } from "../lib/inUse";
import { later } from "../lib/later";

// Its licence texts are some 400 kB: loaded when the sheet is first opened, not with Settings.
// Opened only when asked for: its code is not part of Settings' own.
const ReportSheet = later(() => import("../components/ReportProblem").then((m) => m.ReportSheet));
const LicencesSheet = later(() => import("../components/LicencesSheet").then((m) => m.LicencesSheet));
// Connections' pages and its card: read in as Settings opens (every section is made then), not
// part of the code Settings needs to draw its first frame.
const ConnectionsPane = later(() => import("../components/Connections").then((m) => m.ConnectionsPane));
const ApprovalHost = later(() => import("../components/ApprovalCard").then((m) => m.ApprovalHost));

/** The Drive folder's line when it is up: up to date, uploading, or why something is waiting. */
function folderState(words: Words, f: DriveFolder): string {
  const { t, plural } = words;
  const w = f.waiting;
  if (!w || w.files === 0) return t("settings.driveUpToDate", { path: f.path });
  if (w.failure) {
    // In the reader's language by its kind; a refusal is Apple's reason, as it gave it.
    const failure = problemText({ kind: w.failureKind, params: { reason: w.failure }, detail: w.failure }, words);
    return t(`settings.driveFilesWaiting${plural(w.files)}`, { count: w.files, failure });
  }
  // Open in a program that lets no one change them (Word): each goes once it is closed.
  if (w.held && w.held === w.files) return t(`settings.driveFilesHeld${plural(w.held)}`, { count: w.held });
  if (w.sending > 0) return t(`settings.driveFilesUploading${plural(w.files)}`, { count: w.files });
  return t(`settings.driveFilesWaitingToUpload${plural(w.files)}`, { count: w.files });
}

/** Where keeping all of iCloud Drive stands: only while it is on, and never more than one line. */
function keepState(words: Words, k: KeepAll): string {
  const { t, plural } = words;
  if (k.listing && k.files === 0) return t("settings.keepAllChecking");
  if (k.short !== null) return t("settings.keepAllShort", { size: size(words, k.short) });
  if (k.metered) return t("settings.keepAllMetered");
  if (k.doneFiles + k.failed < k.files) return t("settings.keepAllDownloading", { done: size(words, k.doneBytes), total: size(words, k.bytes) });
  if (k.listing) return t("settings.keepAllChecking");
  if (k.failed > 0) return t(`settings.keepAllFailed${plural(k.failed)}`, { count: k.failed });
  return t("settings.keepAllDone", { size: size(words, k.bytes) });
}

/** A size on this computer, with the system's decimal mark: "6.8 GB", "6,8 GB". */
function size({ t }: Words, bytes: number): string {
  const gb = bytes / 1024 ** 3;
  const places = gb >= 10 ? 0 : 1;
  if (gb >= 1) return `${gb.toLocaleString(undefined, { minimumFractionDigits: places, maximumFractionDigits: places })} GB`;
  if (bytes < 1024 ** 2) return bytes < 1024 ? t("settings.zeroKB") : `${Math.round(bytes / 1024)} KB`;
  return `${Math.round(bytes / 1024 ** 2)} MB`;
}

/**
 * Settings, as macOS System Settings lays it out: the account at the head, then grouped
 * sections of rows, a label on the left and its control on the right. Only what really
 * changes something is here — every switch is one the backend obeys, every figure is read
 * from Apple or from this computer's library.
 */
/** What removing the account's copy here would lose. `unknown`: it couldn't be read, so the
 *  sheet says that rather than nothing, which read as nothing to lose. */
type Unsent = { changes: number; files: number; photos: number; local: number; unknown?: boolean };

/** What has not reached iCloud yet, as a sentence's subject: "2 changes and 1 file". */
function unsentPhrase({ t, plural }: Words, u: Unsent): string | null {
  const parts = [
    u.changes > 0 && t(`settings.unsentChange${plural(u.changes)}`, { count: u.changes }),
    u.files > 0 && t(`settings.unsentFile${plural(u.files)}`, { count: u.files }),
    u.photos > 0 && t(`settings.unsentPhoto${plural(u.photos)}`, { count: u.photos }),
  ].filter((p): p is string => Boolean(p));
  if (parts.length === 0) return null;
  return parts.length === 1
    ? parts[0]
    : t("settings.unsentJoin", {
        first: parts.slice(0, -1).join(t("settings.unsentComma")),
        last: parts[parts.length - 1],
      });
}

/**
 * Signing out asks what macOS asks: keep a copy here, or remove it. Kept, everything is here
 * again on signing back in — and another Apple ID signing in meanwhile finds it set aside, never
 * mixed with its own. What has not reached iCloud yet is said plainly, since removing loses it.
 */
function SignOutSheet({
  unsent,
  onCancel,
  onChoose,
}: {
  unsent: Unsent;
  onCancel: () => void;
  onChoose: (keep: boolean) => void;
}) {
  const words = useI18n();
  const { t, plural } = words;
  const waiting = unsentPhrase(words, unsent);
  const total = unsent.changes + unsent.files + unsent.photos;
  return (
    <ConfirmSheet<boolean>
      title={t("settings.signOutTitle")}
      body={t("settings.signOutBody")}
      choices={[
        { label: t("settings.keepCopy"), value: true, primary: true, focus: true },
        { label: t("settings.removeFromComputer"), value: false, danger: true },
      ]}
      onAnswer={onChoose}
      onCancel={onCancel}
    >
      {unsent.unknown && <p className="signout-unsent">{t("settings.unsentUnknown")}</p>}
      {waiting && (
        <p className="signout-unsent">
          {total === 1
            ? t("settings.unsentWarning", { waiting })
            : t("settings.unsentWarningPlural", { waiting })}
        </p>
      )}
      {unsent.local > 0 && (
        <p className="signout-unsent">{t(`settings.localOnly${plural(unsent.local)}`, { count: unsent.local })}</p>
      )}
    </ConfirmSheet>
  );
}


/** A folder of iCloud on this computer, as a row: where it is or why it is not, Open, and its switch. */
function FolderRow({
  app,
  label,
  folder,
  busy,
  line,
  onOpen,
  onSet,
  onMove,
  unread,
}: {
  app: string;
  label: string;
  folder: DriveFolder | null;
  /** Why the folder's state couldn't be read, when it couldn't: said, never a switch left grey. */
  unread?: string | null;
  busy: boolean;
  line: (f: DriveFolder) => string;
  onOpen: () => Promise<unknown>;
  onSet: (on: boolean) => void;
  /** Choose where it goes: set in advance while off, moved there (and on again) while on. */
  onMove: () => void;
}) {
  const { t } = useI18n();
  // Why the folder could not be opened, said on its own row until it is tried again.
  const [openFailed, setOpenFailed] = useState<string | null>(null);
  const problem = openFailed ?? folder?.problem ?? (folder ? null : unread) ?? null;
  const trouble = Boolean(problem || folder?.waiting?.failure);
  return (
    <div className="settings-row">
      <AppMark app={app} />
      <span className="settings-label settings-stack">
        {label}
        {(problem || folder?.on || folder?.chosen) && (
          <span className={`settings-hint${trouble ? " is-trouble" : ""}`} title={folder?.on || folder?.chosen ? folder.path : undefined}>
            {problem ?? (folder?.on ? line(folder) : t("settings.folderGoesIn", { path: folder!.path }))}
          </span>
        )}
        {folder?.left && <span className="settings-hint">{t("settings.folderLeftAt", { path: folder.left })}</span>}
      </span>
      <button
        className="quiet"
        disabled={!folder || busy}
        onClick={() => {
          setOpenFailed(null);
          onMove();
        }}
      >
        {folder?.on ? t("settings.changeFolder") : t("settings.chooseFolder")}
      </button>
      {folder?.on && (
        <button
          className="quiet"
          onClick={() => {
            setOpenFailed(null);
            onOpen().catch((e) => setOpenFailed(messageOf(e)));
          }}
        >
          {t("common.open")}
        </button>
      )}
      <button
        className="switch"
        role="switch"
        aria-checked={folder?.on ?? false}
        aria-label={label}
        disabled={!folder || busy}
        onClick={() => {
          setOpenFailed(null);
          if (folder) onSet(!folder.on);
        }}
      >
        <span className="switch-knob" />
      </button>
    </div>
  );
}

/**
 * Export a Copy, kept outside the screen: an export runs on while Settings is closed, and
 * coming back finds it where it is, not idle. Photos are Back Up Photos' (every original, kept up
 * to date); a copy of only the photos on this computer read as a backup and wasn't one.
 */
type ExportState =
  | { phase: "idle" }
  | { phase: "running"; progress: ExportProgress | null; cancelling: boolean }
  | { phase: "done"; path: string; photosMissing: number };
let exportState: ExportState = { phase: "idle" };
const exportListeners = new Set<() => void>();
const setExportState = (s: ExportState) => {
  exportState = s;
  exportListeners.forEach((l) => l());
};
const subscribeExport = (l: () => void) => {
  exportListeners.add(l);
  return () => exportListeners.delete(l);
};


/** How far the whole export is, 0 to 1: services done, and the share of the one under way. */
function exportShare(p: ExportProgress | null): number | null {
  if (!p || p.steps === 0) return null;
  const within = p.total > 0 ? p.done / p.total : p.done === p.total ? 1 : 0;
  return (p.step - 1 + within) / p.steps;
}

async function runExport(onError: (m: string) => void, t: Translate) {
  const dest = (await pickOpen({ directory: true, multiple: false, title: t("settings.chooseExportLocation") }))?.[0];
  if (!dest) return;
  setExportState({ phase: "running", progress: null, cancelling: false });
  const stop = listen<ExportProgress>(EXPORT_PROGRESS, (e) => {
    if (exportState.phase === "running") setExportState({ ...exportState, progress: e.payload });
  });
  try {
    const summary = await exportApi.start(dest, false);
    setExportState({ phase: "done", path: summary.path, photosMissing: summary.photosMissing });
    toast({
      message: t("settings.exportedTo", { folder: folderName(summary.path) }),
      tone: "done",
      action: { label: t("common.showInFolder"), run: () => void exportApi.reveal().catch((e) => onError(messageOf(e))) },
    });
  } catch (e) {
    const message = messageOf(e);
    setExportState({ phase: "idle" });
    if (message === EXPORT_CANCELLED) toast(t("settings.exportCancelled"));
    else onError(message);
  } finally {
    void stop.then((unlisten) => unlisten()).catch(() => {});
  }
}

const folderName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

/** The row: what goes out and where, Export, then the bar and Cancel, then Show in Folder. */
/**
 * Back Up iCloud: every photo and video, and iCloud Drive's files, copied as originals into a
 * folder the person chooses and kept up to date (src-tauri/src/backup.rs). Off until a folder is
 * chosen. iCloud Drive is in unless switched off; the Hidden album is offered always, and
 * included only once unlocked, with the sheet Photos unlocks it with.
 */
function BackupRow({ onError }: { onError: (m: string) => void }) {
  const words = useI18n();
  const { t, plural } = words;
  const [state, setState] = useState<BackupStatus | null>(null);
  const [unlocking, setUnlocking] = useState(false);
  useEffect(() => {
    let live = true;
    void backupApi.status().then((s) => live && setState(s), () => {});
    const off = listen<BackupStatus>("quince://backup", (e) => live && setState(e.payload));
    return () => {
      live = false;
      void off.then((f) => f());
    };
  }, []);
  const set = (folder: string | null, hidden: boolean, drive?: boolean) =>
    backupApi.set(folder, hidden, drive ?? state?.drive ?? true).then(setState, (e) => onError(messageOf(e)));
  const choose = async () => {
    const picked = await pickOpen({ directory: true, title: t("settings.chooseBackupLocation") }).catch((e) => {
      onError(messageOf(e));
      return null;
    });
    if (picked) await set(picked[0], state?.hidden ?? false);
  };
  const hidden = () => {
    if (!state) return;
    if (!state.hidden && state.hiddenLocked) setUnlocking(true);
    else void set(state.folder, !state.hidden);
  };
  const on = Boolean(state?.folder);
  const photosCopying = Boolean(state && state.running && state.copied < state.total);
  const photosLine = !state
    ? ""
    : photosCopying
      ? t("settings.photosCountOfTotal", {
          copied: state.copied.toLocaleString(),
          total: state.total.toLocaleString(),
          copiedSize: size(words, state.photosBytes),
          totalSize: size(words, state.photosBytesTotal),
        })
      : t(`settings.photosCountAndSize${plural(state.total)}`, {
          count: state.total.toLocaleString(),
          size: size(words, state.photosBytesTotal),
        });
  const driveLine = !state
    ? ""
    : !state.drive
      ? ""
      : state.driveRunning
        ? state.driveFilesTotal > 0
          ? t("settings.driveFilesOfTotal", {
              copied: state.driveFiles.toLocaleString(),
              total: state.driveFilesTotal.toLocaleString(),
              copiedSize: size(words, state.driveBytes),
              totalSize: size(words, state.driveBytesTotal),
            })
          : t("settings.readingDrive")
        : state.driveFiles > 0
          ? t(`settings.driveFilesCountAndSize${plural(state.driveFiles)}`, {
              count: state.driveFiles.toLocaleString(),
              size: size(words, state.driveBytes),
            })
          : t("settings.driveHint");
  return (
    <div className="settings-row is-stacked backup" aria-label={t("settings.backupTitle")} role="group">
      <div className="settings-row-line" style={{ alignItems: "center" }}>
        <span className="settings-label settings-stack">
          {t("settings.backup")}
          <span className={`settings-hint${state?.problem ? " is-trouble" : ""}`} aria-live="polite" title={state?.folder ?? undefined}>
            {!state ? "" : state.problem ? state.problem : on ? (
              <>
                {t("settings.inFolder", { folder: folderName(state.folder!) })}
                <button className="link" onClick={() => void backupApi.reveal().catch((e) => onError(messageOf(e)))}>
                  {t("common.showInFolder")}
                </button>
              </>
            ) : null}
          </span>
        </span>
        <button className="quiet" onClick={() => void choose()} disabled={!state}>
          {on ? t("settings.changeFolder") : t("settings.chooseFolder")}
        </button>
        {on && (
          <button className="switch" role="switch" aria-checked aria-label={t("settings.backup")} onClick={() => void set(null, state?.hidden ?? false)}>
            <span className="switch-knob" />
          </button>
        )}
      </div>
      <div className="backup-source" aria-label={t("settings.photosInBackup")} role="group">
        <AppMark app="photos" />
        <span className="settings-label settings-stack">
          {t("sidebar.photos")}
          <span className="settings-hint" aria-live="polite">{photosLine}</span>
          {on && state?.albumsNote && <span className="settings-hint is-trouble">{state.albumsNote}</span>}
        </span>
      </div>
      {on && photosCopying && state && state.total > 0 && <Progress value={state.copied / state.total} label={t("settings.photosBackupProgress")} />}
      <div className="backup-option">
        <span className="settings-label">{t("settings.includeHidden")}</span>
        <button className="switch" role="switch" aria-checked={state?.hidden ?? false} aria-label={t("settings.includeHidden")} disabled={!state} onClick={hidden}>
          <span className="switch-knob" />
        </button>
      </div>
      <div className="backup-option">
        <span className="settings-label settings-stack">
          {t("settings.includeShared")}
          <span className="settings-hint" aria-live="polite">
            {!state?.shared
              ? null
              : on && state.sharedTotal > 0
                ? t(`settings.sharedProgress${plural(state.sharedTotal)}`, {
                    copied: state.sharedCopied.toLocaleString(),
                    total: state.sharedTotal.toLocaleString(),
                  })
                : t("settings.sharedIncluded")}
          </span>
        </span>
        <button
          className="switch"
          role="switch"
          aria-checked={state?.shared ?? false}
          aria-label={t("settings.includeShared")}
          disabled={!state}
          onClick={() => state && void backupApi.setShared(!state.shared).then(setState, (e) => onError(messageOf(e)))}
        >
          <span className="switch-knob" />
        </button>
      </div>
      <div className="backup-source" aria-label={t("settings.driveInBackup")} role="group">
        <AppMark app="drivews" />
        <span className="settings-label settings-stack">
          {t("settings.icloudDrive")}
          <span className={`settings-hint${state?.driveNote ? " is-trouble" : ""}`} aria-live="polite">
            {state?.driveNote ?? driveLine}
          </span>
        </span>
        <button
          className="switch"
          role="switch"
          aria-checked={state?.drive ?? false}
          aria-label={t("settings.includeDrive")}
          disabled={!state}
          onClick={() => state && void set(state.folder, state.hidden, !state.drive)}
        >
          <span className="switch-knob" />
        </button>
      </div>
      {on && state?.driveRunning && state.driveFilesTotal > 0 && (
        <Progress value={state.driveFiles / state.driveFilesTotal} label={t("settings.driveBackupProgress")} />
      )}
      {unlocking && (
        <UnlockSheet
          onCancel={() => setUnlocking(false)}
          onUnlocked={() => {
            setUnlocking(false);
            void set(state?.folder ?? null, true);
          }}
        />
      )}
    </div>
  );
}

function ExportRow({ onError }: { onError: (m: string) => void }) {
  const { t, appName } = useI18n();
  const state = useSyncExternalStore(subscribeExport, () => exportState);
  const running = state.phase === "running";
  const p = running ? state.progress : null;
  const hint = running
    ? state.cancelling
      ? t("common.cancelling")
      : p
        ? `${appName(p.service) ?? p.service} · ${p.total > 0 ? t("settings.exportProgressCount", { done: Math.min(p.done, p.total).toLocaleString(), total: p.total.toLocaleString() }) : t("settings.nothingToExport")}`
        : t("common.gettingReady")
    : state.phase === "done"
      ? t("settings.exportedTo", { folder: folderName(state.path) })
      : "";
  return (
    <div className="settings-row is-stacked" aria-label={t("settings.exportCopy")} role="group">
      <div className="settings-row-line" style={{ alignItems: "center" }}>
        <span className="settings-label settings-stack">
          {t("settings.exportCopy")}
          {hint && (
            <span className="settings-hint" aria-live="polite" title={state.phase === "done" ? state.path : undefined}>
              {hint}
            </span>
          )}
        </span>
        {state.phase === "done" && !running && (
          <button className="quiet" onClick={() => void exportApi.reveal().catch((e) => onError(messageOf(e)))}>
            {t("common.showInFolder")}
          </button>
        )}
        {running ? (
          <button
            className="quiet"
            disabled={state.cancelling}
            onClick={() => {
              setExportState({ ...state, cancelling: true });
              void exportApi.cancel().catch(() => {});
            }}
          >
            {t("common.cancel")}
          </button>
        ) : (
          <button className="quiet" onClick={() => void runExport(onError, t)}>
            {t("settings.export")}
          </button>
        )}
      </div>
      {running && <Progress value={exportShare(p)} label={t("settings.exportProgress")} />}
    </div>
  );
}

/** A cap as Settings says it: "512 MB", "2 GB". */
const capWords = (bytes: number) => (bytes < 1024 ** 3 ? `${Math.round(bytes / 1024 ** 2)} MB` : `${Math.round(bytes / 1024 ** 3)} GB`);

/** How much room photos opened here may keep on this computer: one choice, the backend's
 *  steps, sent as it is picked. */
function PhotoCacheCap({ onError }: { onError: (m: string) => void }) {
  const words = useI18n();
  const { t } = words;
  const [cache, setCache] = useState<PhotoCache | null>(null);
  useEffect(() => {
    photoCacheApi.status().then(setCache, () => {});
    const stop = listen<PhotoCache>(PHOTO_CACHE, (e) => setCache(e.payload));
    return () => void stop.then((un) => un()).catch(() => {});
  }, []);
  if (!cache) return null;
  return (
    <div className="settings-row">
      <span className="settings-label settings-stack">
        {t("settings.keepPhotosUpTo")}
        <span className="settings-hint">
          {cache.limit < cache.cap
            ? t("settings.diskRoomHint", { size: size(words, cache.limit) })
            : t("settings.photosOfflineHint", { size: size(words, cache.used) })}
        </span>
      </span>
      <Picker
        label={t("settings.keepPhotosUpTo")}
        value={String(cache.cap)}
        options={cache.steps.map((b) => ({ value: String(b), label: capWords(b) }))}
        onChange={(v) =>
          photoCacheApi.set(Number(v)).then(setCache, (e) => onError(messageOf(e)))
        }
      />
    </div>
  );
}

/** The kinds Skykeep names itself, in the person's language; any other keeps Apple's own name. */
const STORAGE_KINDS: Record<string, Key> = {
  photos: "settings.storagePhotos",
  backup: "settings.storageBackups",
  docs: "settings.storageDocs",
  mail: "settings.storageMail",
  messages: "settings.storageMessages",
  family: "settings.storageFamily",
};

/**
 * iCloud storage as Apple's own bar shows it: one part per kind of what fills it, in Apple's
 * colours, and their names and sizes under it. Without Apple's split, one part for all of it.
 * Full, or nearly, said in words: nothing more goes up to iCloud once it is full.
 */
function StorageBar({ storage, used }: { storage: ICloudStorage | null; used: number }) {
  const { t } = useI18n();
  const total = storage?.totalBytes ?? 0;
  const kinds = storage && total > 0 ? (storage.kinds ?? []) : [];
  const named = (k: ICloudStorage["kinds"][number]) => (STORAGE_KINDS[k.key] ? t(STORAGE_KINDS[k.key]) : k.label);
  return (
    <>
      <div
        className="storage-bar"
        role="meter"
        aria-label={t("settings.storageAria")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(used * 100)}
        aria-valuetext={kinds.map((k) => `${named(k)} ${icloudSize(k.bytes)}`).join(", ") || undefined}
      >
        {kinds.length === 0 ? (
          <span style={{ width: `${used * 100}%` }} />
        ) : (
          kinds.map((k) => (
            <span
              key={k.key}
              className="storage-part"
              style={{ width: `${Math.min(100, (k.bytes / total) * 100)}%`, background: k.color ?? undefined }}
            />
          ))
        )}
      </div>
      {kinds.length > 0 && (
        <ul className="storage-legend">
          {kinds.map((k) => (
            <li key={k.key}>
              <span className="storage-dot" style={{ background: k.color ?? undefined }} aria-hidden="true" />
              {named(k)}
              <span className="storage-size">{icloudSize(k.bytes)}</span>
            </li>
          ))}
        </ul>
      )}
      {storage && (storage.full || storage.almostFull) && (
        <span className="settings-hint is-trouble" role="status">
          {t(storage.full ? "settings.storageFull" : "settings.storageAlmostFull")}
        </span>
      )}
    </>
  );
}

export function SettingsView({
  onSignOut,
  needsSignIn = null,
}: {
  onSignOut: (keep: boolean) => Promise<void>;
  needsSignIn?: NeedsSignIn | null;
}) {
  const words = useI18n();
  const { t, plural, lang } = words;
  const [account, setAccount] = useState<AccountInfo | null>(null);
  const [storage, setStorage] = useState<ICloudStorage | null>(null);
  const [storageUnread, setStorageUnread] = useState(false);
  const [local, setLocal] = useState<LocalStorage | null>(null);
  const [clearing, setClearing] = useState(false);
  const [freed, setFreed] = useState<number | null>(null);
  const [alerts, setAlerts] = useState<{ reminderAlerts: boolean; eventAlerts: boolean } | null>(null);
  const [alertsShown, setAlertsShown] = useState<boolean | null>(null);
  const [trayShown, setTrayShown] = useState(true);
  const [theme, chooseTheme] = useState<Theme>(storedTheme);
  const [version, setVersion] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const [signingOut, setSigningOut] = useState<Unsent | null>(null);
  const [folder, setFolder] = useState<DriveFolder | null>(null);
  const [folderBusy, setFolderBusy] = useState(false);
  const [photosFolder, setPhotosFolder] = useState<DriveFolder | null>(null);
  const [folderUnread, setFolderUnread] = useState<string | null>(null);
  const [photosFolderUnread, setPhotosFolderUnread] = useState<string | null>(null);
  const [photosBusy, setPhotosBusy] = useState(false);
  const [login, setLogin] = useState<LoginItem | null>(null);
  const [loginBusy, setLoginBusy] = useState(false);
  const [licences, setLicences] = useState(false);
  // Report a Problem's sheet, and its recording, which outlives the sheet: asked again when
  // Settings opens and when the 30 minutes are up, so the line goes when the backend stops.
  const [reporting, setReporting] = useState(false);
  const [recording, setRecording] = useState<RecordStatus | null>(null);
  useEffect(() => {
    reportApi.recordStatus().then(setRecording, () => setRecording(null));
  }, []);
  useEffect(() => {
    if (!recording?.on || recording.secondsLeft == null) return;
    const id = window.setTimeout(
      () => void reportApi.recordStatus().then(setRecording, () => setRecording(null)),
      Math.min(recording.secondsLeft, 60) * 1000 + 500,
    );
    return () => window.clearTimeout(id);
  }, [recording]);
  const { report, syncing, refresh } = useSync();
  const notKept = useNotKept();
  const [pane, setPane] = useState<PaneId>("home");
  const navRef = useRef<HTMLElement>(null);
  const mainRef = useRef<HTMLDivElement>(null);
  // A section is opened at its top, never somewhere down the last one's scroll.
  // In a narrow window Settings is a list of sections, each opened in full with a way back, as
  // Settings on an iPhone; `atList` is which of the two is shown. Wide, both are always shown.
  const [atList, setAtList] = useState(false);
  const choose = (next: PaneId) => {
    setPane(next);
    setAtList(false);
    mainRef.current?.scrollTo({ top: 0 });
  };
  // Connections asked for — by the in-use line, or by another window's — on the page asked.
  const [connectionsAsked, setConnectionsAsked] = useState<{ page: ConnectionsPage; at: number } | null>(null);
  useEffect(
    () =>
      onConnectionsAsked((page) => {
        setPane("connections");
        mainRef.current?.scrollTo({ top: 0 });
        setConnectionsAsked({ page, at: Date.now() });
      }),
    [],
  );
  useEffect(() => takeAskedFromOtherWindows(), []);
  const waiting = useWaiting();

  useEffect(() => {
    api.accountInfo().then(setAccount, () => setAccount({ name: null, email: null }));
    // Apple refusing the question (a lapsed sign-in, offline) is said as that, never left
    // reading for ever.
    api.storageInfo().then(setStorage, () => setStorageUnread(true));
    api.settingsGet().then(setAlerts, (e) => setError(messageOf(e)));
    settingsApi.alertsShown().then(setAlertsShown, () => {});
    settingsApi.trayShown().then(setTrayShown, () => {});
    settingsApi.localStorage().then(setLocal, () => {});
    getVersion().then(setVersion, () => {});
    // A folder's state that couldn't be read is said on its row, never a switch left grey for
    // no reason.
    api.driveFolderStatus().then(setFolder, (e) => setFolderUnread(messageOf(e)));
    api.photosFolderStatus().then(setPhotosFolder, (e) => setPhotosFolderUnread(messageOf(e)));
    api.loginItem().then(setLogin, () => {});
  }, []);
  // Storage that couldn't be read (offline, signed out) is read again once a pass has landed.
  const landed = report?.services.some((s) => s.outcome === "ok") ?? false;
  useEffect(() => {
    if (!storageUnread || needsSignIn || !landed) return;
    api.storageInfo().then(
      (s) => {
        setStorage(s);
        setStorageUnread(false);
      },
      () => {},
    );
  }, [storageUnread, needsSignIn, landed, report]);
  // While the Drive folder is up, what it has still to send is read every two seconds (a
  // local question; nothing asked of Apple), so nothing ever waits unseen. Not while the
  // window is out of sight, where no one reads it: it is read again the moment it is back.
  const folderOn = folder?.on ?? false;
  useEffect(() => {
    if (!folderOn) return undefined;
    // Kept only when it changed: a new object every two seconds re-rendered all of Settings,
    // and a re-render landing mid-scroll was a dropped frame — the stutter while scrolling.
    const read = () => {
      if (document.hidden) return;
      api
        .driveFolderStatus()
        .then((next) => setFolder((was) => (JSON.stringify(was) === JSON.stringify(next) ? was : next)), () => {});
    };
    const t = window.setInterval(read, 2000);
    document.addEventListener("visibilitychange", read);
    return () => {
      window.clearInterval(t);
      document.removeEventListener("visibilitychange", read);
    };
  }, [folderOn]);

  // A switch moves the moment it is pressed, and goes back with the reason if it could not
  // be kept.
  const toggle = (key: "reminderAlerts" | "eventAlerts") => {
    if (!alerts) return;
    const on = !alerts[key];
    setAlerts({ ...alerts, [key]: on });
    api.settingsSet(key, on).catch((e) => {
      setAlerts((now) => (now ? { ...now, [key]: !on } : now));
      setError(messageOf(e));
    });
  };

  // A folder's switch moves at once; Apple's answer only matters when it could not come up,
  // and then the reason is said on the folder's own row, where the eye already is.
  const setFolderOn = (
    current: DriveFolder,
    on: boolean,
    put: (f: DriveFolder) => void,
    busy: (b: boolean) => void,
    ask: (on: boolean) => Promise<DriveFolder>,
  ) => {
    put({ ...current, on, problem: null });
    busy(true);
    ask(on)
      .then(put, (e) => put({ ...current, problem: messageOf(e) }))
      .finally(() => busy(false));
  };

  // Where a folder goes: chosen in the system's dialog, then set (off) or moved to (on). A place
  // it can't have is refused with the reason on its row, and the folder stays where it was.
  const moveFolder = async (
    current: DriveFolder,
    title: string,
    put: (f: DriveFolder) => void,
    busy: (b: boolean) => void,
    ask: (path: string) => Promise<DriveFolder>,
  ) => {
    const picked = await pickOpen({ directory: true, title }).catch((e) => {
      put({ ...current, problem: messageOf(e) });
      return null;
    });
    if (!picked) return;
    busy(true);
    await ask(picked[0])
      .then(put, (e) => put({ ...current, problem: messageOf(e) }))
      .finally(() => busy(false));
  };

  const clearPictures = () => {
    if (!local) return;
    const before = local.total;
    setClearing(true);
    setFreed(null);
    settingsApi
      .localStorageClear()
      .then(
        (after) => {
          setLocal(after);
          setFreed(Math.max(0, before - after.total));
        },
        (e) => setError(messageOf(e)),
      )
      .finally(() => setClearing(false));
  };

  const used = storage && storage.totalBytes > 0 ? Math.min(1, storage.usedBytes / storage.totalBytes) : 0;
  const showDrive = folder?.available !== false;
  const showPhotos = photosFolder?.available !== false;
  const MB = 1024 ** 2;

  // In System Settings' order: how Skykeep behaves, then the apps' own settings, then this
  // computer and the iPhone, then who can reach your iCloud, then Skykeep itself.
  const nav: { id: Exclude<PaneId, "home">; label: string }[][] = [
    [
      { id: "general", label: t("settings.general") },
      { id: "notifications", label: t("settings.notifications") },
      { id: "apps", label: t("settings.apps") },
    ],
    [
      { id: "computer", label: t("settings.thisComputer") },
      { id: "backup", label: t("settings.backupTitle") },
    ],
    [
      { id: "connections", label: t("connections.title") },
      { id: "privacy", label: t("settings.privacy") },
    ],
    [{ id: "updates", label: t("settings.softwareUpdate") }],
  ];
  const order: PaneId[] = ["home", ...nav.flat().map((n) => n.id)];
  // Up and down move through the sections, as in a list; Home and End to either end.
  const onNavKey = (e: React.KeyboardEvent) => {
    const at = order.indexOf(pane);
    const next =
      e.key === "ArrowDown" ? order[Math.min(order.length - 1, at + 1)]
      : e.key === "ArrowUp" ? order[Math.max(0, at - 1)]
      : e.key === "Home" ? order[0]
      : e.key === "End" ? order[order.length - 1]
      : null;
    if (!next) return;
    e.preventDefault();
    choose(next);
    navRef.current?.querySelector<HTMLElement>(`[data-pane="${next}"]`)?.focus();
  };

  return (
    <div className="settings prefs" data-at={atList ? "list" : "pane"}>
      <h1 className="visually-hidden">Skykeep</h1>
      <nav className="prefs-side" ref={navRef} onKeyDown={onNavKey}>
        {/* The sections, as tabs; the line under them (an app at work) is not one of them. */}
        <div className="prefs-tabs" role="tablist" aria-orientation="vertical" aria-label={t("settings.sections")}>
          <div className="prefs-group">
            <button
              className="source-row prefs-account"
              role="tab"
              data-pane="home"
              id="tab-home"
              aria-controls="pane-home"
              aria-selected={pane === "home"}
              tabIndex={pane === "home" ? 0 : -1}
              onClick={() => choose("home")}
              title={account?.name ?? t("settings.yourAppleAccount")}
            >
              <AccountAvatar account={account} />
              <span className="prefs-account-text">
                <span className="source-name">{account?.name ?? t("settings.yourAppleAccount")}</span>
                <span className={`prefs-account-sub${needsSignIn ? " is-trouble" : ""}`}>
                  {needsSignIn ? t("ui.signInAgain") : t("settings.appleAccount")}
                </span>
              </span>
            </button>
          </div>
          {nav.map((group, i) => (
            <div className="prefs-group" key={i}>
              {group.map((n) => (
                <button
                  key={n.id}
                  className="source-row"
                  role="tab"
                  data-pane={n.id}
                  id={`tab-${n.id}`}
                  aria-controls={`pane-${n.id}`}
                  aria-selected={pane === n.id}
                  aria-describedby={n.id === "connections" && waiting.list.length > 0 ? "connections-waiting" : undefined}
                  tabIndex={pane === n.id ? 0 : -1}
                  onClick={() => choose(n.id)}
                  title={n.label}
                >
                  <NavTile pane={n.id} />
                  <span className="source-name">{n.label}</span>
                  {/* Changes waiting for the person, counted in the system's red capsule; said
                      in words as the tab's description (below), so its name stays "Connections". */}
                  {n.id === "connections" && waiting.list.length > 0 && (
                    <span className="prefs-badge" aria-hidden="true">
                      {waiting.list.length.toLocaleString(lang)}
                    </span>
                  )}
                </button>
              ))}
            </div>
          ))}
        </div>
        {waiting.list.length > 0 && (
          <span id="connections-waiting" className="visually-hidden">
            {t(`connections.waitingBadge${plural(waiting.list.length)}`, { count: waiting.list.length })}
          </span>
        )}
        {/* An app at work through Connections, said while it happens. */}
        <div className="prefs-foot">
          <InUse onOpen={() => showConnections({ kind: "activity", client: null })} />
        </div>
      </nav>
      <div className="prefs-main" ref={mainRef}>
        <div className="prefs-column">
        {/* Only drawn in a narrow window (app.css): back to the list of sections. */}
        <button className="prefs-back link" onClick={() => setAtList(true)}>
          <ChevronLeft {...icon("md")} aria-hidden="true" />
          {t("sidebar.settings")}
        </button>
        {recording?.on && (
          <RecordingBanner
            status={recording}
            onStop={() => void reportApi.recordStop().then(setRecording, (e) => setError(messageOf(e)))}
          />
        )}
        <Pane id="home" shown={pane === "home"} title={t("settings.home")} hideTitle>
            <HomeSearch onSummon={() => choose("home")}>
              <div className="prefs-hero">
                <AccountAvatar account={account} large />
                <div className="prefs-hero-text">
                  <strong>{account?.name ?? t("settings.yourAppleAccount")}</strong>
                  <span className="prefs-hero-mail">{account?.email ?? ""}</span>
                  {notKept && <span className="settings-account-note">{t("account.notKeptNotice")}</span>}
                  {needsSignIn ? (
                    <span className="settings-account-note" role="status">{needsSignIn.message}</span>
                  ) : (
                    <div className="prefs-storage">
                      <div className="settings-row-line">
                        <span>
                          {storage
                            ? t("settings.storageUsed", { used: icloudSize(storage.usedBytes), total: icloudSize(storage.totalBytes) })
                            : t(storageUnread ? "settings.storageUnread" : "settings.readingStorage")}
                        </span>
                        {storage && (
                          <span className="settings-value">
                            {t("settings.storageAvailable", { available: icloudSize(Math.max(0, storage.totalBytes - storage.usedBytes)) })}
                          </span>
                        )}
                      </div>
                      <StorageBar storage={storage} used={used} />
                    </div>
                  )}
                </div>
                <div className="prefs-hero-actions">
                  {needsSignIn ? (
                    <button className="primary" onClick={needsSignIn.run}>
                      {t("signin.signIn")}
                    </button>
                  ) : (
                    <button className="quiet" onClick={() => void refresh(true)} disabled={syncing}>
                      {syncing ? t("sync.syncing") : t("launcher.syncNow")}
                    </button>
                  )}
                  <button
                    className="quiet"
                    onClick={() =>
                      api.unsent().then(setSigningOut, () => setSigningOut({ changes: 0, files: 0, photos: 0, local: 0, unknown: true }))
                    }
                  >
                    {t("settings.signOut")}
                  </button>
                </div>
              </div>
              <Launcher
                services={report?.services ?? []}
                syncing={syncing}
                driveFree={storage ? icloudSize(Math.max(0, storage.totalBytes - storage.usedBytes)) : null}
              />
              <SyncAppsGroup services={report?.services ?? []} onError={setError} />
            </HomeSearch>
          </Pane>
        <Pane id="backup" shown={pane === "backup"} title={t("settings.backupTitle")}>
            <div className="settings-group">
              <BackupRow onError={setError} />
            </div>
            <div className="settings-group">
              <ExportRow onError={setError} />
            </div>
            {/* Free Up Space lives beside the backup it depends on: it offers only what the
                backup already holds, checked against Apple's own copy. */}
            <FreeUpEntry storage={storage} onFreed={() => void api.storageInfo().then(setStorage, () => {})} />
          </Pane>
        <Pane id="computer" shown={pane === "computer"} title={t("settings.thisComputer")}>
            {(showDrive || showPhotos) && (
              <div className="settings-group">
                {showDrive && (
                  <FolderRow
                    app="drivews"
                    label={t("settings.driveFolder")}
                    folder={folder}
                    busy={folderBusy}
                    line={(f) => folderState(words, f)}
                    onOpen={api.driveFolderOpen}
                    unread={folderUnread}
                    onSet={(on) => folder && setFolderOn(folder, on, setFolder, setFolderBusy, api.driveFolderSet)}
                    onMove={() =>
                      folder &&
                      void moveFolder(folder, t("settings.chooseDriveFolderPlace"), setFolder, setFolderBusy, api.driveFolderMove)
                    }
                  />
                )}
                {showDrive && folder?.on && folder.keepAll && (
                  <div className="settings-row settings-row-under">
                    <span className="settings-label settings-stack">
                      {t("settings.keepAll")}
                      {folder.keepAll.on && (
                        <span className={`settings-hint${folder.keepAll.short !== null || folder.keepAll.failed > 0 ? " is-trouble" : ""}`} role="status">
                          {keepState(words, folder.keepAll)}
                        </span>
                      )}
                    </span>
                    <button
                      className="switch"
                      role="switch"
                      aria-checked={folder.keepAll.on}
                      aria-label={t("settings.keepAll")}
                      disabled={folderBusy}
                      onClick={() => void api.driveKeepAll(!folder.keepAll!.on).then(setFolder, (e: unknown) => setError(messageOf(e)))}
                    >
                      <span className="switch-knob" />
                    </button>
                  </div>
                )}
                {showPhotos && (
                  <FolderRow
                    app="photos"
                    label={t("settings.photosFolder")}
                    folder={photosFolder}
                    busy={photosBusy}
                    line={(f) => f.path}
                    onOpen={api.photosFolderOpen}
                    unread={photosFolderUnread}
                    onSet={(on) =>
                      photosFolder && setFolderOn(photosFolder, on, setPhotosFolder, setPhotosBusy, api.photosFolderSet)
                    }
                    onMove={() =>
                      photosFolder &&
                      void moveFolder(
                        photosFolder,
                        t("settings.choosePhotosFolderPlace"),
                        setPhotosFolder,
                        setPhotosBusy,
                        api.photosFolderMove,
                      )
                    }
                  />
                )}
              </div>
            )}
            <div className="settings-group">
              <div className="settings-row">
                <span className="settings-label settings-stack">
                  {t("settings.cachedPictures")}
                  {freed != null && (
                    <span className="settings-hint" aria-live="polite">
                      {t("settings.clearedHint", { size: size(words, freed) })}
                    </span>
                  )}
                </span>
                {local && local.clearable >= MB && <span className="settings-value">{size(words, local.clearable)}</span>}
                <button className="quiet" onClick={clearPictures} disabled={!local || clearing || local.clearable < MB}>
                  {clearing ? t("common.clearing") : t("common.clear")}
                </button>
              </div>
              <PhotoCacheCap onError={setError} />
            </div>
          </Pane>
        <Pane id="notifications" shown={pane === "notifications"} title={t("settings.notifications")}>
            <div className="settings-group">
              {(
                [
                  ["reminderAlerts", t("settings.reminderAlerts"), "reminders"],
                  ["eventAlerts", t("settings.calendarAlerts"), "calendar"],
                ] as const
              ).map(([key, label, icon]) => (
                <div className="settings-row" key={key}>
                  <img className="prefs-app-icon" src={icon === "reminders" ? remindersIcon : calendarIcon} alt="" draggable={false} />
                  <span className="settings-label">{label}</span>
                  <button
                    className="switch"
                    role="switch"
                    aria-checked={alerts?.[key] ?? false}
                    aria-label={label}
                    disabled={!alerts}
                    onClick={() => toggle(key)}
                  >
                    <span className="switch-knob" />
                  </button>
                </div>
              ))}
              {/* Asked of the desktop itself: without a notification service every alert is dropped. */}
              {alertsShown === false && (
                <div className="settings-row">
                  <span className="settings-label settings-hint is-trouble">{t("settings.noNotificationService")}</span>
                </div>
              )}
              {/* With no tray to go behind, closing the last window quits Skykeep. */}
              {!trayShown && alertsShown !== false && (
                <div className="settings-row">
                  <span className="settings-label settings-hint is-trouble">{t("settings.noTray")}</span>
                </div>
              )}
            </div>
          </Pane>
        <Pane id="connections" shown={pane === "connections"} title={t("connections.title")} hideTitle>
            <ConnectionsPane asked={connectionsAsked} />
          </Pane>
        <Pane id="general" shown={pane === "general"} title={t("settings.general")}>
            <div className="settings-group">
              <div className="settings-row">
                <span className="settings-label">{t("settings.appearance")}</span>
                <div className="segmented" role="group" aria-label={t("settings.appearance")}>
                  {(["auto", "light", "dark"] as const).map((tOpt) => (
                    <button
                      key={tOpt}
                      className="segment"
                      aria-pressed={theme === tOpt}
                      onClick={() => {
                        chooseTheme(tOpt);
                        setTheme(tOpt);
                      }}
                    >
                      {tOpt === "auto" ? t("settings.auto") : tOpt === "light" ? t("settings.light") : t("settings.dark")}
                    </button>
                  ))}
                </div>
              </div>
              <ZoomRow />
              <LanguageRow />
              <TimeFormatRow />
            </div>
            <div className="settings-group">
              {login?.available === false ? (
                <div className="settings-row">
                  <span className="settings-label settings-stack">
                    {t("settings.openAtLogin")}
                    <span className="settings-hint">{t("settings.openAtLoginUnavailable")}</span>
                  </span>
                </div>
              ) : (
                <div className="settings-row">
                  <span className="settings-label settings-stack">
                    {t("settings.openAtLogin")}
                    {(login?.elsewhere || (login?.on && !login.honoured)) && (
                      <span className="settings-hint">{login.elsewhere ?? t("settings.openAtLoginUnsupported")}</span>
                    )}
                    {login?.on && !login.honoured && <code className="settings-command">{login.command}</code>}
                  </span>
                  <button
                    className="switch"
                    role="switch"
                    aria-checked={login?.on ?? false}
                    aria-label={t("settings.openAtLogin")}
                    disabled={!login || loginBusy || Boolean(login.elsewhere)}
                    onClick={() => {
                      if (!login) return;
                      const was = login;
                      setLogin({ ...login, on: !login.on });
                      setLoginBusy(true);
                      api
                        .loginItemSet(!was.on)
                        .then(setLogin, (e) => {
                          setLogin(was);
                          setError(messageOf(e));
                        })
                        .finally(() => setLoginBusy(false));
                    }}
                  >
                    <span className="switch-knob" />
                  </button>
                </div>
              )}
              {/* Only where Skykeep starts itself at login, with the flag this setting is read for. */}
              {login?.available !== false && login?.on && (
                <div className="settings-row">
                  <span className="settings-label settings-stack">
                    {t("settings.startInTray")}
                  </span>
                  <button
                    className="switch"
                    role="switch"
                    aria-checked={login.startInTray !== false}
                    aria-label={t("settings.startInTray")}
                    disabled={loginBusy}
                    onClick={() => {
                      const was = login;
                      const on = was.startInTray === false;
                      setLogin({ ...was, startInTray: on });
                      setLoginBusy(true);
                      api
                        .loginStartInTraySet(on)
                        .then(setLogin, (e) => {
                          setLogin(was);
                          setError(messageOf(e));
                        })
                        .finally(() => setLoginBusy(false));
                    }}
                  >
                    <span className="switch-knob" />
                  </button>
                </div>
              )}
            </div>
          </Pane>
        <Pane id="apps" shown={pane === "apps"} title={t("settings.apps")}>
          {/* Calendar's own settings, as Apple keeps them in Calendar's Settings › General. */}
            <h2 className="settings-heading">{t("sidebar.calendar")}</h2>
            <div className="settings-group">
              <WeekStartRow />
              <WorkWeekRows />
              <AlternateCalendarRow />
              <DefaultCalendarRow />
            </div>
          {/* Notes' own setting, as Apple keeps it in Notes' settings on the iPhone and the Mac. */}
            <h2 className="settings-heading">{t("sidebar.notes")}</h2>
            <div className="settings-group">
              <MoveCheckedRow />
            </div>
          {/* Contacts' own setting, as Apple keeps it in Contacts' settings on the Mac. */}
            <h2 className="settings-heading">{t("sidebar.contacts")}</h2>
            <div className="settings-group">
              <ContactsSortRow />
            </div>
          </Pane>
        {/* What Skykeep talks to and what stays here, a fact to a row in plain sight; the hosts and
            the rest of each open in place, never behind a link to somewhere else. */}
        <Pane id="privacy" shown={pane === "privacy"} title={t("settings.privacy")}>
            <ReachGroup onConnections={() => choose("connections")} onError={setError} />
          </Pane>
        <Pane id="updates" shown={pane === "updates"} title={t("settings.softwareUpdate")}>
            <UpdatesGroup />
            <div className="settings-group">
              <div className="settings-row">
                <span className="settings-label settings-stack">
                  Skykeep {version ?? ""}
                  <span className="settings-hint">Copyright (C) 2026 Yashwanth Kamireddi. {t("settings.licence")}</span>
                </span>
              </div>
              <div className="settings-row">
                <span className="settings-label settings-stack">
                  {t("report.row")}
                </span>
                <button className="quiet" aria-label={t("report.row")} onClick={() => setReporting(true)}>
                  {t("common.open")}
                </button>
              </div>
              {/* Where Skykeep is made, in the open: most who install it from a store never see it. */}
              <div className="settings-row">
                <span className="settings-label settings-stack">
                  {t("settings.githubRepo")}
                </span>
                <a className="quiet" href="https://github.com/YashwanthKamireddi/Skykeep" target="_blank" rel="noreferrer">
                  {t("common.open")}
                </a>
              </div>
              <div className="settings-row">
                <span className="settings-label">{t("settings.openSourceLicences")}</span>
                <button className="quiet" onClick={() => setLicences(true)}>
                  {t("common.show")}
                </button>
              </div>
            </div>
          </Pane>
        </div>
      </div>
      {reporting && (
        <ReportSheet
          recording={recording}
          onRecord={() => {
            setReporting(false);
            reportApi.recordStart().then(setRecording, (e) => setError(messageOf(e)));
          }}
          onSaved={() => void reportApi.recordStatus().then(setRecording, () => setRecording(null))}
          onClose={() => setReporting(false)}
        />
      )}
      {licences && <LicencesSheet onClose={() => setLicences(false)} />}
      {/* A change an app asks to make, as Skykeep's own alert, over whatever section is open. */}
      <ApprovalHost />
      {signingOut && (
        <SignOutSheet
          unsent={signingOut}
          onCancel={() => setSigningOut(null)}
          onChoose={(keep) => {
            setSigningOut(null);
            onSignOut(keep).catch((e) => setError(messageOf(e)));
          }}
        />
      )}
    </div>
  );
}

/** Apps Using iCloud, in a Mac's order: Photos, iCloud Drive, Notes, Reminders, Contacts, Calendars. */
const SYNC_APPS: readonly SyncApp[] = ["photos", "drive", "notes", "reminders", "contacts", "calendar"];

/**
 * Apps Using iCloud, as System Settings has it on a Mac: a switch per app. Off, the app is not
 * read from Apple and its changes wait here; on again, it syncs at once. Each tile in Home and
 * the app's own window say so from the next report the backend sends.
 */
function SyncAppsGroup({ services, onError }: { services: ServiceReport[]; onError: (m: string) => void }) {
  const { t } = useI18n();
  const [on, setOn] = useState<Record<SyncApp, boolean> | null>(null);
  // Read again with every report: an app turned on from its own window (its Sync Off line) is
  // said here too.
  const offNow = services
    .filter((r) => r.outcome === "off")
    .map((r) => r.service)
    .join();
  useEffect(() => {
    api.syncApps().then(setOn, (e) => onError(messageOf(e)));
  }, [onError, offNow]);
  // What Apple doesn't offer this account has no switch, as it has no tile.
  const shown = SYNC_APPS.filter((s) => !services.some((r) => r.service === s && r.outcome === "unavailable"));
  const flip = (service: SyncApp) => {
    if (!on) return;
    const next = !on[service];
    setOn({ ...on, [service]: next });
    api.syncAppSet(service, next).catch((e) => {
      setOn((now) => (now ? { ...now, [service]: !next } : now));
      onError(messageOf(e));
    });
  };
  return (
    <>
      <h2 className="settings-heading">{t("settings.appsUsingICloud")}</h2>
      <div className="settings-group">
        {shown.map((service) => {
          const app = APPS.find((a) => a.service === service);
          const label = t(`settings.syncApp.${service}` as Key);
          return (
            <div className="settings-row" key={service}>
              {app && <img className="prefs-app-icon" src={app.icon} alt="" draggable={false} />}
              <span className="settings-label">{label}</span>
              <button
                className="switch"
                role="switch"
                aria-checked={on?.[service] ?? false}
                aria-label={label}
                disabled={!on}
                onClick={() => flip(service)}
              >
                <span className="switch-knob" />
              </button>
            </div>
          );
        })}
      </div>
    </>
  );
}

/** An app's own icon, the one on its tile in Home and in the launcher. */
const MARKS: Record<string, string> = { drivews: driveIcon, photos: photosIcon, reminders: remindersIcon, calendar: calendarIcon };
function AppMark({ app }: { app: string }) {
  const src = MARKS[app];
  return src ? <img className="prefs-app-icon" src={src} alt="" draggable={false} /> : null;
}

type PaneId = "home" | "backup" | "computer" | "notifications" | "connections" | "general" | "apps" | "privacy" | "updates";

/** Each section's mark in the sidebar: one plain glyph, as a Mac's own sidebars have them. */
const TILES: Record<Exclude<PaneId, "home">, LucideIcon> = {
  backup: Archive,
  computer: Laptop,
  notifications: Bell,
  apps: LayoutGrid,
  connections: Plug,
  general: Gear,
  privacy: ShieldCheck,
  updates: ArrowDownCircle,
};

function NavTile({ pane }: { pane: Exclude<PaneId, "home"> }) {
  const Icon = TILES[pane];
  return <Icon className="prefs-icon" {...icon("md")} aria-hidden="true" />;
}

/** One section's pane: its title, then its groups. */
function Pane({
  id,
  title,
  hideTitle,
  shown,
  children,
}: {
  id: PaneId;
  title: string;
  hideTitle?: boolean;
  shown: boolean;
  children: ReactNode;
}) {
  // Every section is made once, when Settings opens, and kept: hidden while another is shown, it
  // has its answers ready, so showing it again draws what is true at once, never a first frame
  // of placeholders that then flips (a switch on, then off).
  return (
    <section className="prefs-pane" id={`pane-${id}`} role="tabpanel" aria-labelledby={`card-${id}`} hidden={!shown}>
      <h2 id={`card-${id}`} className={hideTitle ? "visually-hidden" : "prefs-title"}>
        {title}
      </h2>
      {children}
    </section>
  );
}

/** Interface language: the system's preferred language, or one chosen here. */

/** How large everything is drawn, in every window (lib/zoom.ts). */
function ZoomRow() {
  const { t } = useI18n();
  const [zoom, setShown] = useState(storedZoom);
  useEffect(() => onZoom(setShown), []);
  const at = ZOOM_STEPS.indexOf(zoom as (typeof ZOOM_STEPS)[number]);
  return (
    <div className="settings-row">
      <span className="settings-label settings-stack">
        {t("settings.zoom")}
      </span>
      <div className="segmented" role="group" aria-label={t("settings.zoom")}>
        <button className="segment" aria-label={t("settings.zoomOut")} disabled={at <= 0} onClick={() => stepZoom(-1)}>
          −
        </button>
        <button className="segment" aria-label={t("settings.actualSize")} aria-pressed={zoom === 1} onClick={() => stepZoom(0)}>
          {Math.round(zoom * 100)}%
        </button>
        <button className="segment" aria-label={t("settings.zoomIn")} disabled={at >= ZOOM_STEPS.length - 1} onClick={() => stepZoom(1)}>
          +
        </button>
      </div>
    </div>
  );
}

function LanguageRow() {
  const { choice, setLanguage, t } = useI18n();
  const sysLang = systemLanguage();
  const sysName = languageName(sysLang);
  return (
    <div className="settings-row">
      <span className="settings-label">{t("settings.language")}</span>
      <Picker
        label={t("settings.language")}
        value={choice}
        onChange={(v) => {
          setLanguage(v as LanguageChoice);
        }}
        options={[
          { value: "auto", label: `${t("settings.auto")} (${sysName})` },
          ...LANGUAGES.map((l) => ({ value: l, label: languageName(l) })),
        ]}
      />
    </div>
  );
}

/**
 * Time Format: every time in every app on a 12- or 24-hour clock (lib/hourCycle). Automatic
 * follows this computer's own setting, as a Mac's apps follow its 24-hour switch; the hint is a
 * time written as it now reads, so what Automatic gives is plain without words.
 */
function TimeFormatRow() {
  const { t, timeText } = useI18n();
  const chosen = useSyncExternalStore(onHourCycle, storedTimeFormat, storedTimeFormat);
  const example = timeText(new Date(2026, 0, 1, 13, 30), { hour: "numeric", minute: "2-digit" });
  return (
    <div className="settings-row">
      <span className="settings-label settings-stack">
        {t("settings.timeFormat")}
        <span className="settings-hint" data-time-example>{example}</span>
      </span>
      <div className="segmented" role="group" aria-label={t("settings.timeFormat")}>
        {(["auto", "12", "24"] as const).map((o) => (
          <button key={o} className="segment" aria-pressed={chosen === o} onClick={() => setTimeFormat(o)}>
            {t(o === "auto" ? "settings.auto" : o === "12" ? "settings.timeFormat12" : "settings.timeFormat24")}
          </button>
        ))}
      </div>
    </div>
  );
}

/** Calendar's first day of the week: the locale's, or one chosen here, as Calendar on a Mac. */
function WeekStartRow() {
  const { t, dateLocale } = useI18n();
  const [choice, setChoice] = useState<WeekStartChoice>(weekStartChoice);
  const day = (n: number) => new Intl.DateTimeFormat(dateLocale(), { weekday: "long" }).format(new Date(2026, 0, 4 + n));
  // The locale's own day, named in Automatic, so it is clear what Automatic gives.
  const locale = localeFirstDay();
  return (
    <div className="settings-row">
      <span className="settings-label">{t("settings.firstDayOfWeek")}</span>
      <Picker
        label={t("settings.firstDayOfWeek")}
        value={choice}
        onChange={(v) => {
          const next = v as WeekStartChoice;
          setChoice(next);
          setWeekStart(next);
        }}
        options={[
          { value: "auto", label: `${t("settings.auto")} (${day(locale)})` },
          { value: "0", label: day(0) },
          { value: "1", label: day(1) },
          { value: "6", label: day(6) },
        ]}
      />
    </div>
  );
}

/** The calendar new events go in, as Calendar on a Mac has it in Settings › General. It is
 *  Apple's, kept in iCloud for every device: chosen here it shows at once and is set at Apple
 *  behind; turned down, it goes back to the one Apple still has. Only iCloud's own calendars
 *  that new events can go in are offered. */
function DefaultCalendarRow() {
  const { t } = useI18n();
  const [calendars, setCalendars] = useState<Calendar[]>([]);
  const [chosen, setChosen] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const read = () =>
      api.calendarList().then((all) => {
        if (!live) return;
        setCalendars(all.filter((c) => c.writable && !c.guid.startsWith("quince:")));
        setChosen(null);
      }, () => {});
    read();
    const stop = listen(SYNCED, read);
    return () => {
      live = false;
      void stop.then((f) => f());
    };
  }, []);
  if (calendars.length < 2) return null;
  const apple = calendars.find((c) => c.isDefault)?.guid ?? calendars[0].guid;
  return (
    <div className="settings-row">
      <span className="settings-label">{t("settings.defaultCalendar")}</span>
      <Picker
        label={t("settings.defaultCalendar")}
        value={chosen ?? apple}
        onChange={(guid) => {
          if (guid === (chosen ?? apple)) return;
          setChosen(guid);
          api.calendarSetDefault(guid).catch((e) => {
            setChosen(null);
            toast({ message: messageOf(e), tone: "error" });
          });
        }}
        options={calendars.map((c) => ({ value: c.guid, label: c.title }))}
      />
    </div>
  );
}

/** Calendar's days per week and working day, as Calendar on a Mac has them in Settings ›
 *  General: Week shows seven days or Monday to Friday, and Day and Week open at the day's start
 *  and shade the hours outside it. Kept on this computer, as the Mac keeps them. */
function WorkWeekRows() {
  const words = useI18n();
  const { t, dateLocale } = words;
  const [days, setDays] = useState<DaysPerWeek>(daysPerWeek);
  const [day, setDay] = useState(workingDay);
  const hours = (from: number, to: number) =>
    Array.from({ length: to - from + 1 }, (_, i) => from + i).map((h) => ({
      value: String(h),
      label: h === 0 || h === 24 ? t("settings.midnight") : hourLabel(words, h),
    }));
  const choose = (starts: number, ends: number) => {
    // A day that would end before it starts moves its end along, as Calendar's pickers do.
    const next = { starts, ends: ends > starts ? ends : Math.min(24, starts + 1) };
    setDay(next);
    setWorkingDay(next.starts, next.ends);
  };
  return (
    <>
      <div className="settings-row">
        <span className="settings-label">{t("settings.daysPerWeek")}</span>
        <Picker
          label={t("settings.daysPerWeek")}
          value={String(days)}
          onChange={(v) => {
            const next: DaysPerWeek = v === "5" ? 5 : 7;
            setDays(next);
            setDaysPerWeek(next);
          }}
          options={[
            { value: "5", label: new Intl.NumberFormat(dateLocale()).format(5) },
            { value: "7", label: new Intl.NumberFormat(dateLocale()).format(7) },
          ]}
        />
      </div>
      <div className="settings-row">
        <span className="settings-label">{t("settings.dayStartsAt")}</span>
        <Picker
          label={t("settings.dayStartsAt")}
          value={String(day.starts)}
          onChange={(v) => choose(Number(v), day.ends)}
          options={hours(0, 23)}
        />
      </div>
      <div className="settings-row">
        <span className="settings-label">{t("settings.dayEndsAt")}</span>
        <Picker
          label={t("settings.dayEndsAt")}
          value={String(day.ends)}
          onChange={(v) => choose(day.starts, Number(v))}
          options={hours(day.starts + 1, 24)}
        />
      </div>
    </>
  );
}

/** Calendar's alternate calendar, as the Mac has it in Settings › General ("Show alternate
 *  calendar") and the iPhone in Settings › Calendar: the Chinese, Hebrew or Islamic date beside
 *  each day in Month and over each day in Week and Day. Kept on this computer, as the Mac keeps it. */
function AlternateCalendarRow() {
  const { t } = useI18n();
  const [kind, setKind] = useState<AlternateCalendar | null>(alternateCalendar);
  return (
    <div className="settings-row">
      <span className="settings-label">{t("settings.alternateCalendar")}</span>
      <Picker
        label={t("settings.alternateCalendar")}
        value={kind ?? "off"}
        onChange={(v) => {
          const next = ALTERNATE_CALENDARS.find((c) => c === v) ?? null;
          setKind(next);
          setAlternateCalendar(next);
        }}
        options={[
          { value: "off", label: t("settings.alternateOff") },
          { value: "chinese", label: t("settings.alternateChinese") },
          { value: "hebrew", label: t("settings.alternateHebrew") },
          { value: "islamic", label: t("settings.alternateIslamic") },
        ]}
      />
    </div>
  );
}

type Reach = { accounts: string[]; apple: string[]; subscribed: string[]; updates: string[] };

/** What Skykeep can reach, as its network locks hold it (`network_reach`). */
function useReach(): Reach | null {
  const [reach, setReach] = useState<Reach | null>(null);
  useEffect(() => {
    api.networkReach().then(setReach, () => {});
  }, []);
  return reach;
}

/** A list of hosts, each as code. */
function Hosts({ hosts }: { hosts: string[] }) {
  return (
    <>
      {hosts.map((h, i) => (
        <span key={h}>
          {i > 0 && ", "}
          <code>{h}</code>
        </span>
      ))}
    </>
  );
}

/**
 * What Skykeep talks to, read from the network locks themselves: Apple's domains
 * (`quince_auth::APPLE_DOMAINS`), each subscribed calendar's host, and GitHub's release servers
 * (`quince_auth::releases::RELEASE_HOSTS`) for a copy that updates itself. Each is reached by a
 * client of its own that can reach nothing else.
 */
function ReachGroup({ onConnections, onError }: { onConnections: () => void; onError: (message: string) => void }) {
  const { t, plural } = useI18n();
  const reach = useReach();
  const [password, setPassword] = useState<{ rememberPassword: boolean; passwordKept: boolean } | null>(null);
  const readPassword = () => api.status().then(setPassword, () => {});
  useEffect(() => void readPassword(), []);
  // Shown as the engine then has it: a keyring that won't erase it leaves the switch on, and says so.
  const remember = (on: boolean) => void api.rememberPassword(on).catch((e: unknown) => onError(messageOf(e))).then(readPassword);
  if (!reach) return null;
  const apple = reach.apple.filter((d) => !d.endsWith(".cn"));
  // A count of the servers a list of hosts names, or None: the hosts themselves behind the row.
  const servers = (hosts: string[]) => (hosts.length === 0 ? t("common.none") : t(`settings.serverCount${plural(hosts.length)}`, { count: hosts.length }));
  return (
    <>
      <h2 className="settings-heading">{t("settings.whatSkykeepTalksTo")}</h2>
      <section className="settings-group settings-reach settings-facts" aria-label={t("settings.whatSkykeepTalksTo")}>
        <Fact label={t("settings.apple")} value={t("settings.reachIcloud")}>
          <Hosts hosts={apple} /> {t("settings.appleReachDesc")}
        </Fact>
        <Fact label={t("settings.calendarAccounts")} value={servers(reach.accounts)}>
          {reach.accounts.length > 0 && <Hosts hosts={reach.accounts} />}
        </Fact>
        <Fact label={t("settings.calendarSubscriptions")} value={servers(reach.subscribed)}>
          {reach.subscribed.length > 0 && <Hosts hosts={reach.subscribed} />}
        </Fact>
        <Fact label={t("settings.updates")} value={reach.updates.length === 0 ? t("common.none") : t("settings.reachGithub")}>
          {reach.updates.length > 0 && (
            <>
              <Hosts hosts={reach.updates} />, {t("settings.githubUpdatesReachDesc")}
            </>
          )}
        </Fact>
        <AppsReachRow onOpen={onConnections} />
      </section>
      <h2 className="settings-heading">{t("settings.yourData")}</h2>
      <section className="settings-group settings-facts" aria-label={t("settings.yourData")}>
        <Fact label={t("settings.yourCopy")} value={t("settings.onThisComputer")} />
        <Fact label={t("settings.applePassword")} value={t("settings.neverSent")}>
          {t(password && !password.passwordKept ? "settings.passwordDetailNotKept" : "settings.passwordDetail")}
        </Fact>
        {password && (
          <div className="settings-row">
            <span className="settings-label">{t("settings.rememberPassword")}</span>
            <button className="switch" role="switch" aria-checked={password.rememberPassword} aria-label={t("settings.rememberPassword")} onClick={() => remember(!password.rememberPassword)}>
              <span className="switch-knob" />
            </button>
          </div>
        )}
        <Fact label={t("settings.analytics")} value={t("common.none")} />
        <Fact label={t("settings.skykeepServers")} value={t("common.none")} />
      </section>
    </>
  );
}

/**
 * One fact on the Privacy pane, as Apple's privacy screens say one: a label and the fact in a
 * word or two. Where there is more to it (the hosts, what is sent), that is behind the row,
 * closed, as a disclosure: the pane reads at a glance and every word of it is still there.
 */
function Fact({ label, value, action, children }: { label: string; value: string; action?: React.ReactNode; children?: React.ReactNode }) {
  const row = (
    <>
      <span className="settings-label">{label}</span>
      <span className="settings-value">{value}</span>
      {action}
    </>
  );
  if (!children) return <div className="settings-row">{row}</div>;
  return (
    <details className="settings-fact">
      <summary className="settings-row">{row}</summary>
      <p className="settings-fact-body">{children}</p>
    </details>
  );
}

/**
 * The apps on this computer that use iCloud through Skykeep (Settings › Connections), in the
 * list of everything Skykeep reaches: what each may use is theirs to set there, and nothing
 * reaches them but over Skykeep's private channel on this computer (quince-connect channel.rs).
 */
function AppsReachRow({ onOpen }: { onOpen: () => void }) {
  const { t, lang } = useI18n();
  const [list, setList] = useState<Connection[] | null>(null);
  useEffect(() => {
    // Not read, nothing is claimed: "none" said of a list that couldn't be read would be untrue.
    const read = () => void connectionsApi.list().then(setList, () => {});
    read();
    const off = listen(CONNECTIONS_CHANGED, coalesced(read));
    return () => {
      void off.then((f) => f()).catch(() => {});
    };
  }, []);
  const live = (list ?? []).filter((c) => c.removedAt === null).map((c) => c.name);
  const open = (
    <button
      className="quiet"
      onClick={(e) => {
        // Open goes to Connections; it doesn't open the row it sits in.
        e.preventDefault();
        e.stopPropagation();
        onOpen();
      }}
    >
      {t("common.open")}
    </button>
  );
  const value = list === null ? "" : live.length === 0 ? t("common.none") : new Intl.ListFormat(lang, { type: "conjunction" }).format(live);
  return (
    <Fact label={t("connections.privacy.label")} value={value} action={open}>
      {live.length > 0 && t("connections.privacy.detail")}
    </Fact>
  );
}

/**
 * Software Update: Check for Updates Automatically, and Check for Updates — or, for a copy a
 * package manager installed, who updates it instead. What is found is offered by the update
 * notice; here it can be installed too.
 */
function UpdatesGroup() {
  const words = useI18n();
  const { t } = words;
  // "Checked 4 min ago" moves on by itself.
  const now = useTick(60_000);
  const [status, setStatus] = useUpdateStatus();
  const [checking, setChecking] = useState(false);
  if (!status) return null;
  // A .deb or .rpm copy checks as one that updates itself does; what it finds it downloads by hand.
  const here = status.install === "here" || status.install === "download";
  const elsewhere: Record<string, string> = {
    packageManager: t("settings.packageManagerUpdate"),
    flatpak: t("settings.flatpakUpdate"),
    store: t("settings.storeUpdate"),
    development: t("settings.devBuildNoUpdate"),
    manual: t("settings.manualUpdate"),
  };
  const busy = checking || status.phase === "checking";
  const offered = (status.phase === "available" || status.phase === "ready") && status.version;
  let line: string;
  let trouble = false;
  switch (status.phase) {
    case "checking":
      line = t("settings.checkingForUpdates");
      break;
    case "available":
    case "ready":
      line = t("settings.updateAvailable", { version: status.version ?? "" });
      break;
    case "downloading":
      line = t("settings.downloadingUpdate", { version: status.version ?? "" });
      break;
    case "waiting":
      line =
        status.waitingFor === "typing"
          ? t("settings.installWhenFinishTyping", { version: status.version ?? "" })
          : t("settings.installWhenSynced", { version: status.version ?? "" });
      break;
    case "installing":
      line = t("settings.installingUpdate", { version: status.version ?? "" });
      break;
    case "failed":
      line = status.problem ?? t("settings.updateFailed");
      trouble = true;
      break;
    case "current":
      line = t("settings.upToDate", { version: status.current, checked: checkedFreshness(words, status.checkedAt, now) });
      break;
    default:
      line = t("settings.versionChecked", { version: status.current, checked: checkedFreshness(words, status.checkedAt, now) });
  }
  return (
    <>
      <section className="settings-group" aria-label={t("settings.softwareUpdate")}>
        {!here ? (
          <div className="settings-row">
            <span className="settings-label settings-hint">{elsewhere[status.install]}</span>
          </div>
        ) : (
          <>
            <div className="settings-row">
              <span className="settings-label settings-stack">
                {t("settings.checkUpdatesAuto")}
              </span>
              <button
                className="switch"
                role="switch"
                aria-checked={status.auto}
                aria-label={t("settings.checkUpdatesAuto")}
                onClick={() => {
                  const was = status;
                  setStatus({ ...status, auto: !status.auto });
                  api.updateAutoSet(!was.auto).catch(() => setStatus(was));
                }}
              >
                <span className="switch-knob" />
              </button>
            </div>
            <div className="settings-row">
              <span className={`settings-label settings-hint settings-hint-wrap${trouble ? " is-trouble" : ""}`} aria-live="polite">
                {line}
              </span>
              {offered && status.install === "download" ? (
                <button className="quiet" onClick={() => void api.updateOpenRelease().catch(() => {})}>
                  {t("ui.download")}
                </button>
              ) : offered ? (
                <button className="quiet" onClick={() => void api.updateApply().catch(() => {})}>
                  {t("settings.updateAndRestart")}
                </button>
              ) : (
                <button
                  className="quiet"
                  disabled={busy || ["downloading", "waiting", "installing"].includes(status.phase)}
                  onClick={() => {
                    setChecking(true);
                    setStatus({ ...status, phase: "checking" });
                    api
                      .updateCheck()
                      .then(setStatus, (e) => setStatus({ ...status, phase: "failed", problem: messageOf(e) }))
                      .finally(() => setChecking(false));
                  }}
                >
                  {t("settings.checkForUpdates")}
                </button>
              )}
            </div>
          </>
        )}
      </section>
    </>
  );
}

/** Contacts' Sort By, first or last name: on this computer, as each Mac keeps its own. */
function ContactsSortRow() {
  const { t } = useI18n();
  const [by, setBy] = useState<SortBy>(sortBy);
  const choose = (next: SortBy) => {
    setBy(next);
    setSortBy(next);
  };
  return (
    <div className="settings-row">
      <span className="settings-label">{t("settings.contactsSortBy")}</span>
      <div className="segmented" role="group" aria-label={t("settings.contactsSortBy")}>
        <button className="segment" aria-pressed={by === "first"} onClick={() => choose("first")}>
          {t("settings.firstName")}
        </button>
        <button className="segment" aria-pressed={by === "last"} onClick={() => choose("last")}>
          {t("settings.lastName")}
        </button>
      </div>
    </div>
  );
}

function movesChecked(): boolean {
  try {
    return localStorage.getItem(MOVE_CHECKED_KEY) === "1";
  } catch {
    return false;
  }
}

function keepMovesChecked(on: boolean) {
  try {
    localStorage.setItem(MOVE_CHECKED_KEY, on ? "1" : "0");
  } catch {
    /* kept for this session only */
  }
}

/** Notes' Sort Checked Items, Automatically: on this computer, as each iPhone keeps its own. */
function MoveCheckedRow() {
  const { t } = useI18n();
  const [on, setOn] = useState(movesChecked);
  const choose = (next: boolean) => {
    setOn(next);
    keepMovesChecked(next);
  };
  // Apple's own choice, worded as Apple words it: Sort Checked Items, Manually or Automatically.
  return (
    <div className="settings-row">
      <span className="settings-label">{t("settings.sortChecked")}</span>
      <div className="segmented" role="group" aria-label={t("settings.sortChecked")}>
        <button className="segment" aria-pressed={!on} onClick={() => choose(false)}>
          {t("settings.manually")}
        </button>
        <button className="segment" aria-pressed={on} onClick={() => choose(true)}>
          {t("settings.automatically")}
        </button>
      </div>
    </div>
  );
}
