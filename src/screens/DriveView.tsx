import { memo, useCallback, useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState } from "react";
import { t, activeLanguage, useI18n, type Key, type Words, plural } from "../lib/i18n";
import { AppFoot } from "../components/AppFoot";
import { overlayOpen } from "../lib/screen";
import { ReturnFocus, useModalFocus } from "../lib/focus";
import { useUndoDelete } from "../lib/undo";
import { useRevision } from "../lib/sync";
import { toastSaved, useErrorToast } from "../components/Toast";
import { ConfirmSheet, useConfirm } from "../components/Confirm";
import { EmptyState } from "../components/EmptyState";
import { Spinner } from "../components/Spinner";
import { PaneTitle } from "../components/PaneTitle";
import { Portal } from "../components/Portal";
import { pickOpen } from "../lib/pick";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  takesDriveCopies,
  api,
  driveName,
  isContainer,
  messageOf,
  nextSearchSeq,
  DRIVE_ROOT,
  SHARED_CANT_OPEN,
  UPLOAD,
  type DriveItem,
  type FolderNow,
  type RecentItem,
  type SearchHit,
  type TrashItem,
  type UploadEvent,
} from "../lib/ipc";
import { ActionGlyph, FileGlyph } from "../components/FileGlyph";
import { UploadTray, Uploads } from "../components/UploadTray";
import { DownloadTray } from "../components/DownloadTray";
import { startDownload } from "../lib/downloads";
import { listen } from "@tauri-apps/api/event";
import { RowMenu } from "../components/RowMenu";
import { ArrowDownWideNarrow, ChevronLeft, Clock, Cloud, LayoutGrid, List, Trash2 } from "lucide-react";
import { icon } from "../components/icon";
import { reveal, useReveal } from "../lib/reveal";
import { SearchField } from "../components/SearchField";
import { keepSame } from "../lib/same";
import { composing } from "../lib/keys";
import { carryLabel } from "../lib/dragPicture";
import { copyName, copyText, keepBothName } from "../lib/clipboard";
import { useChosen, useIsChosen, type Chosen } from "../lib/chosen";
import { useWindowed, type Part } from "../lib/windowed";
import { icloudSize } from "../lib/icloudSize";
import { clickIntent, doubleClickOpens } from "../lib/clicks";

/** iCloud Drive's own four orders, as its "by Name" menu offers them. */
const SORTS = [
  { key: "name", label: "drive.sort.name" as Key },
  { key: "date", label: "drive.sort.date" as Key },
  { key: "kind", label: "drive.sort.kind" as Key },
  { key: "size", label: "drive.sort.size" as Key },
] as const;
type SortKey = (typeof SORTS)[number]["key"];
const SORT_KEY = "quince.drive.sort";
const SORT_REVERSED = "quince.drive.sortReversed";

/**
 * Names compare as Finder compares them — "File 2" before "File 10", case ignored; dates and
 * sizes newest and largest first. Folders keep together at the top under every order but
 * Kind, which is itself the grouping.
 */
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
function sortItems(rows: DriveItem[], by: SortKey, reversed = false): DriveItem[] {
  const name = (a: DriveItem, b: DriveItem) => collator.compare(a.name, b.name);
  const folderFirst = (a: DriveItem, b: DriveItem) => Number(isContainer(b)) - Number(isContainer(a));
  const kindOf = (i: DriveItem) => (i.extension ?? "").toLowerCase();
  const order: Record<SortKey, (a: DriveItem, b: DriveItem) => number> = {
    name: (a, b) => folderFirst(a, b) || name(a, b),
    date: (a, b) => folderFirst(a, b) || (b.modifiedAt ?? b.createdAt ?? 0) - (a.modifiedAt ?? a.createdAt ?? 0) || name(a, b),
    // Folders are a kind of their own, first: told apart by a space for an extension, they
    // sorted after a file with none at all ("Makefile", "README").
    kind: (a, b) => folderFirst(a, b) || collator.compare(kindOf(a), kindOf(b)) || name(a, b),
    size: (a, b) => folderFirst(a, b) || (b.size ?? 0) - (a.size ?? 0) || name(a, b),
  };
  // A second click on a heading turns the order round, as in Finder; folders stay on top.
  const turn = reversed ? -1 : 1;
  const sorter = by === "kind"
    ? (a: DriveItem, b: DriveItem) => turn * order.kind(a, b)
    : (a: DriveItem, b: DriveItem) => folderFirst(a, b) || turn * order[by](a, b);
  return [...rows].sort(sorter);
}

const KB = 1024;

function fileSize(bytes: number | null): string {
  if (bytes === null) return "";
  if (bytes < KB) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / KB;
  let unit = 0;
  while (value >= KB && unit < units.length - 1) {
    value /= KB;
    unit += 1;
  }
  const places = value < 10 ? 1 : 0;
  return `${value.toLocaleString(undefined, { minimumFractionDigits: places, maximumFractionDigits: places })} ${units[unit]}`;
}

/** As Finder writes Date Modified: "Today, 10:12", "Yesterday, 18:40", then the date. */
const modified = ({ t, timeText, dateText }: Words, seconds: number | null, now = new Date()) => {
  if (seconds === null) return "";
  const d = new Date(seconds * 1000);
  const days = Math.round(
    (new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() -
      new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime()) / 864e5,
  );
  if (days === 0 || days === 1) {
    return t(days === 0 ? "drive.todayAt" : "drive.yesterdayAt", { time: timeText(d, { hour: "numeric", minute: "2-digit" }) });
  }
  return dateText(d, { day: "numeric", month: "short", year: "numeric" });
};

/** The view, order and direction remembered from last time (each saved as it is chosen). */
function storedGrid(): boolean {
  try {
    return window.localStorage.getItem("quince.drive.view") === "grid";
  } catch {
    return false;
  }
}
function storedSort(): SortKey {
  try {
    const saved = window.localStorage.getItem(SORT_KEY);
    return SORTS.some((o) => o.key === saved) ? (saved as SortKey) : "name";
  } catch {
    return "name";
  }
}
function storedReversed(): boolean {
  try {
    return window.localStorage.getItem(SORT_REVERSED) === "1";
  } catch {
    return false;
  }
}
function saveGrid(asGrid: boolean) {
  try {
    window.localStorage.setItem("quince.drive.view", asGrid ? "grid" : "list");
  } catch {
    // Shown so for now; forgotten on restart.
  }
}
function saveSort(key: SortKey, reversed: boolean) {
  try {
    window.localStorage.setItem(SORT_KEY, key);
    window.localStorage.setItem(SORT_REVERSED, reversed ? "1" : "0");
  } catch {
    // Sorted for now; forgotten on restart.
  }
}

/** Apple busy, or the network away for a moment: a failure that passes on its own. */
/** A delete Undo can take back: the folder it was made in, what went (once Apple has said),
 *  and when every item has been asked for. */
type DriveDeleted = { from: string; went: DriveItem[]; done: Promise<void> };

function passing(message: string): boolean {
  return /busy|try (this one )?again in a minute|offline|can.t reach|network|timed out/i.test(message);
}

/**
 * Recently Deleted, as icloud.com shows it: what was deleted, when, and two ways out —
 * Recover, back to where it was, and Delete Now, for good. Each leaves the list the moment it
 * is asked for; a refusal puts the row back and says why. Delete Now asks first, as Apple's
 * does, because nothing brings it back.
 */
function DriveTrash({ onClose, onRecovered }: { onClose: () => void; onRecovered: (ids: string[]) => void }) {
  const words = useI18n();
  const { t } = words;
  const [rows, setRows] = useState<TrashItem[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const read = useCallback(async () => {
    try {
      setRows(await api.driveTrash());
    } catch (e) {
      setError(messageOf(e));
      setRows((r) => r ?? []);
    }
  }, []);
  useEffect(() => {
    void read();
  }, [read]);

  // Every item asked for goes in one request, as icloud.com's Recover All and Delete All
  // send them; one request each, all at once, Apple turned most away as busy. They leave the
  // list at once; whatever Apple did not do comes back, with the reason.
  const out = async (gone: TrashItem[], recover: boolean) => {
    const ids = new Set(gone.map((i) => i.drivewsid));
    setRows((r) => (r ?? []).filter((i) => !ids.has(i.drivewsid)));
    setError(null);
    const refused = await api.driveTrashOut(gone, recover).catch((e: unknown) => {
      setError(messageOf(e));
      return null;
    });
    if (refused === null) {
      await read();
      return;
    }
    if (recover) {
      const back = new Set(refused.map((r) => r.drivewsid));
      onRecovered(gone.map((i) => i.drivewsid).filter((id) => !back.has(id)));
    }
    if (refused.length > 0) {
      setError(
        refused.length === 1
          ? refused[0].reason
          : t(recover ? "drive.someNotRecovered" : "drive.someNotDeleted", { count: refused.length, total: gone.length, reason: refused[0].reason }),
      );
      await read();
    }
  };
  const recover = (items: TrashItem[]) => out(items, true);
  const [confirm, confirmSheet] = useConfirm();
  const destroy = (items: TrashItem[]) => {
    const title = items.length === 1 ? t("drive.deleteNamed", { name: driveName(items[0]) }) : t("drive.deleteMany", { count: items.length });
    void confirm({ title, body: t("drive.cantUndo"), action: t("drive.delete"), danger: true, symbol: "trash" }).then(
      (sure) => sure && void out(items, false),
    );
  };

  return (
    <div className="drive drive-trash">
      <header className="pane-head drive-bar">
        <PaneTitle>{t("drive.recentlyDeleted")}</PaneTitle>
        <div className="drive-tools">
          {/* Back to iCloud Drive, where the folder view has its enclosing folder. */}
          <span className="toolbar-group">
            <button className="tool cx-icon" aria-label={t("ui.back")} title={t("drive.icloudDrive")} onClick={onClose}>
              <ChevronLeft {...icon("md")} aria-hidden="true" />
            </button>
          </span>
          {rows && rows.length > 0 && (
            <div className="toolbar-group">
              <button className="tool has-label is-accent" onClick={() => void recover(rows)}>{t("ui.recoverAll")}</button>
              <button className="tool has-label danger" onClick={() => destroy(rows)}>{t("ui.deleteAll")}</button>
            </div>
          )}
        </div>
      </header>
      {rows === null && <EmptyState busy>{t("drive.loading")}</EmptyState>}
      {rows && rows.length === 0 && !error && <EmptyState title={t("empty.noItems")} />}
      {confirmSheet}
      {rows && rows.length > 0 && (
        <ul className="drive-rows">
          {rows.map((item) => (
            <li key={item.drivewsid}>
              <div className="drive-row">
                <span className="drive-row-hit">
                  <span className="drive-badge" aria-hidden="true">
                    <FileGlyph kind={item.kind} extension={item.extension} />
                  </span>
                  <span className="drive-name" title={item.restorePath ? t("drive.fromPath", { path: item.restorePath }) : undefined}>
                    {driveName(item)}
                  </span>
                  <span className="drive-meta drive-kind">
                    {item.restorePath ? t("drive.fromFolder", { folder: item.restorePath.split("/").slice(0, -1).join("/") || t("drive.title") }) : kindName(words, item)}
                  </span>
                  <span className="drive-meta">{isContainer(item) ? "" : fileSize(item.size)}</span>
                  <span className={`drive-meta${daysLeft(item.expiresAt) !== null && (daysLeft(item.expiresAt) ?? 99) <= 3 ? " is-soon" : ""}`}>
                    {timeLeft(words, item.expiresAt)}
                  </span>
                </span>
                <span className="drive-row-actions is-shown">
                  <button className="link" onClick={() => void recover([item])}>{t("drive.recover")}</button>
                  <button className="link danger" onClick={() => destroy([item])}>{t("ui.deleteNow")}</button>
                </span>
              </div>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** A name with the searched-for words marked, as Notes and Calendar mark theirs. */
function Marked({ text, marks }: { text: string; marks: [number, number][] }) {
  if (!marks.length) return <>{text}</>;
  const out: React.ReactNode[] = [];
  let from = 0;
  marks.forEach(([a, b], i) => {
    if (a > from) out.push(text.slice(from, a));
    out.push(<mark key={i} className="drive-found">{text.slice(a, b)}</mark>);
    from = b;
  });
  if (from < text.length) out.push(text.slice(from));
  return <>{out}</>;
}

type Found = { hit: SearchHit; item: DriveItem | null; where: string };

/**
 * Search, as icloud.com's iCloud Drive and Finder have it: every file and folder whose name
 * holds the words, from every folder this computer has listed, newest first — read from the
 * library, so it answers offline and at once. Each says the folder it is in. A double-click
 * opens a folder and saves a copy of a file, as Recents does; its menu shows it in its folder.
 */
function DriveSearch({ query, onShow, onCount }: {
  query: string;
  /** Show it where it lives: a file selected in its folder, a folder opened. */
  onShow: (id: string, within: string | null) => void;
  /** How many were found, for the bar's count; null while it looks. */
  onCount: (count: number | null) => void;
}) {
  const words = useI18n();
  const { t } = words;
  const [found, setFound] = useState<Found[] | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const [menu, setMenu] = useState<{ found: Found; x: number; y: number; alignRight: boolean } | null>(null);
  const asked = useRef(0);
  // The count goes to whatever the bar passes now; a new callback alone asks nothing again.
  const counted = useEffectEvent((count: number) => onCount(count));
  useEffect(() => {
    const ask = ++asked.current;
    // A moment after the last key, so a word typed fast asks once.
    const timer = window.setTimeout(() => {
      void api.searchEverything(query, { seq: nextSearchSeq(), only: "drivews", each: 200 }).then(
        async (answer) => {
          // Null: a newer search was asked meanwhile, and its answer is the one shown.
          if (ask !== asked.current || !answer) return;
          const group = answer.groups.find((g) => g.app === "drivews");
          const hits = group?.hits ?? [];
          // Each hit's own row and its folder's name, from the library on this computer.
          const folders = new Map<string, Promise<string>>();
          const folderName = (id: string | null) => {
            if (!id || id === DRIVE_ROOT) return Promise.resolve(t("drive.icloudDrive"));
            let name = folders.get(id);
            if (!name) {
              name = api.driveItem(id).then((f) => (f ? driveName(f) : t("drive.icloudDrive")), () => t("drive.icloudDrive"));
              folders.set(id, name);
            }
            return name;
          };
          const rows = await Promise.all(
            hits.map(async (hit) => ({
              hit,
              item: await api.driveItem(hit.id).catch(() => null),
              where: await folderName(hit.within),
            })),
          );
          if (ask === asked.current) {
            setFound(rows);
            counted(group?.count ?? 0);
          }
        },
        (e) => {
          if (ask !== asked.current) return;
          setError(messageOf(e));
          setFound([]);
          counted(0);
        },
      );
    }, 120);
    return () => window.clearTimeout(timer);
  }, [query, t]);
  const folder = (f: Found) => (f.item ? isContainer(f.item) : false);
  const open = async (f: Found) => {
    if (folder(f)) return onShow(f.hit.id, f.hit.id);
    if (!f.item) return onShow(f.hit.id, f.hit.within);
    setBusy(f.hit.id);
    await api.driveDownload(f.hit.id).then(toastSaved).catch((e: unknown) => setError(messageOf(e)));
    setBusy(null);
  };
  return (
    <div className="drive-results">
      {found === null && <EmptyState busy>{t("drive.loading")}</EmptyState>}
      {found && found.length === 0 && !error && <EmptyState title={t("empty.noResults")}>{t("drive.noResults", { query: query.trim() })}</EmptyState>}
      {found && found.length > 0 && (
        <ul className="drive-rows" aria-label={t("drive.resultsFor", { query: query.trim() })}>
          {found.map((f) => (
            <li key={f.hit.id} data-id={f.hit.id}>
              <div
                className={`drive-row${selected === f.hit.id ? " is-selected" : ""}${busy === f.hit.id ? " is-busy" : ""}`}
                onContextMenu={(e) => {
                  e.preventDefault();
                  setSelected(f.hit.id);
                  setMenu({ found: f, x: e.clientX, y: e.clientY, alignRight: false });
                }}
              >
                <button
                  className="drive-row-hit"
                  aria-pressed={selected === f.hit.id}
                  onClick={(e) => {
                    const intent = clickIntent(e);
                    if (intent === "none") return;
                    setSelected(f.hit.id);
                    if (intent === "open") void open(f);
                  }}
                  onDoubleClick={() => doubleClickOpens() && void open(f)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void open(f);
                    }
                  }}
                >
                  <span className="drive-badge" aria-hidden="true">
                    {busy === f.hit.id ? <Spinner small /> : <FileGlyph kind={f.item?.kind ?? "FILE"} extension={f.item?.extension ?? null} />}
                  </span>
                  <span className="drive-name"><Marked text={f.hit.title} marks={f.hit.titleMarks} /></span>
                  <span className="drive-meta drive-kind">{f.where}</span>
                  <span className="drive-meta">{f.item && !isContainer(f.item) ? fileSize(f.item.size) : ""}</span>
                  <span className="drive-meta">{openedText(words, f.hit.when)}</span>
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      {menu && (
        <RowMenu
          at={menu}
          onClose={() => setMenu(null)}
          entries={[
            { label: folder(menu.found) ? t("drive.open") : t("drive.downloadCopy"), run: () => void open(menu.found) },
            { label: t("drive.showInFolder"), run: () => onShow(menu.found.hit.id, menu.found.hit.within) },
          ]}
        />
      )}
    </div>
  );
}

/**
 * Recents, as icloud.com and Finder have it: the files opened most recently, under Today,
 * Yesterday, Previous 7 Days, Previous 30 Days and then each month. Read from Apple each
 * time it is opened, since what was opened on the phone a minute ago belongs here too.
 */
function DriveRecents({ onClose }: { onClose: () => void }) {
  const words = useI18n();
  const { t } = words;
  const [rows, setRows] = useState<RecentItem[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const [busy, setBusy] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ item: RecentItem; x: number; y: number; alignRight: boolean } | null>(null);
  useEffect(() => {
    api.driveRecents().then(
      (found) => setRows(Array.isArray(found) ? found : []),
      (e) => {
        setError(messageOf(e));
        setRows([]);
      },
    );
  }, []);
  const download = async (item: RecentItem) => {
    setBusy(item.drivewsid);
    setError(null);
    await api.driveDownload(item.drivewsid, item).then(toastSaved).catch((e: unknown) => setError(messageOf(e)));
    setBusy(null);
  };
  const groups = groupRecents(words, rows ?? []);
  return (
    <div className="drive drive-recents">
      <header className="pane-head drive-bar">
        <PaneTitle>{t("drive.recents")}</PaneTitle>
        <div className="drive-tools">
          <span className="toolbar-group">
            <button className="tool cx-icon" aria-label={t("ui.back")} title={t("drive.icloudDrive")} onClick={onClose}>
              <ChevronLeft {...icon("md")} aria-hidden="true" />
            </button>
          </span>
        </div>
      </header>
      {rows === null && <EmptyState busy>{t("drive.loading")}</EmptyState>}
      {rows && rows.length === 0 && !error && <EmptyState title={t("empty.noRecents")}>{t("drive.recentsEmpty")}</EmptyState>}
      {groups.map((g) => (
        <section key={g.heading} aria-label={g.heading}>
          <h2 className="drive-group">{g.heading}</h2>
          <ul className="drive-rows">
            {g.items.map((item) => (
              <li key={item.drivewsid}>
                <div
                  className={`drive-row${selected === item.drivewsid ? " is-selected" : ""}${busy === item.drivewsid ? " is-busy" : ""}`}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    setSelected(item.drivewsid);
                    setMenu({ item, x: e.clientX, y: e.clientY, alignRight: false });
                  }}
                >
                  <button
                    className="drive-row-hit"
                    aria-pressed={selected === item.drivewsid}
                    onClick={(e) => {
                      const intent = clickIntent(e);
                      if (intent === "none") return;
                      setSelected(item.drivewsid);
                      if (intent === "open") void download(item);
                    }}
                    onDoubleClick={() => doubleClickOpens() && void download(item)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        e.preventDefault();
                        void download(item);
                      }
                    }}
                  >
                    <span className="drive-badge" aria-hidden="true">
                      {busy === item.drivewsid ? <Spinner small /> : <FileGlyph kind={item.kind} extension={item.extension} />}
                    </span>
                    <span className="drive-name">{driveName(item)}</span>
                    <span className="drive-meta drive-kind">{kindName(words, item)}</span>
                    <span className="drive-meta">{fileSize(item.size)}</span>
                    <span className="drive-meta">{openedText(words, item.openedAt)}</span>
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </section>
      ))}
      {menu && (
        <RowMenu
          at={menu}
          onClose={() => setMenu(null)}
          entries={[{ label: t("drive.downloadCopy"), run: () => void download(menu.item) }]}
        />
      )}
    </div>
  );
}

/** Recents' headings, newest first: Today, Yesterday, Previous 7 and 30 Days, then months. */
function groupRecents({ t, dateText }: Words, rows: RecentItem[], now = new Date()): { heading: string; items: RecentItem[] }[] {
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const today = midnight(now);
  const out: { heading: string; items: RecentItem[] }[] = [];
  for (const item of rows) {
    const when = new Date((item.openedAt ?? 0) * 1000);
    const ago = Math.round((today - midnight(when)) / 864e5);
    const heading =
      ago <= 0 ? t("drive.today")
      : ago === 1 ? t("drive.yesterday")
      : ago <= 7 ? t("drive.previous7")
      : ago <= 30 ? t("drive.previous30")
      : dateText(when, when.getFullYear() === now.getFullYear() ? { month: "long" } : { month: "long", year: "numeric" });
    const last = out[out.length - 1];
    if (last?.heading === heading) last.items.push(item);
    else out.push({ heading, items: [item] });
  }
  return out;
}

const openedText = ({ timeText, dateText }: Words, s: number | null) => {
  if (s === null) return "";
  const d = new Date(s * 1000);
  const today = new Date();
  return d.toDateString() === today.toDateString()
    ? timeText(d, { hour: "numeric", minute: "2-digit" })
    : dateText(d, { day: "numeric", month: "short", year: "numeric" });
};

/** What a file's kind is called, as icloud.com's File Info names it. */
const KIND_EXTS = new Set(["pdf", "png", "jpg", "jpeg", "heic", "gif", "webp", "mp4", "mov", "mp3", "m4a", "wav", "txt", "md",
  "csv", "json", "zip", "html", "docx", "doc", "xlsx", "pptx", "pages", "numbers", "key"]);
function kindName({ t }: Words, item: DriveItem) {
  if (item.kind === "FOLDER") return t("drive.folder");
  if (item.kind === "APP_LIBRARY") return t("drive.appLibrary");
  const ext = (item.extension ?? "").toLowerCase();
  if (KIND_EXTS.has(ext)) return t(`drive.kinds.${ext === "jpeg" ? "jpg" : ext}` as Key);
  return ext ? t("drive.extFile", { ext: ext.toUpperCase() }) : t("drive.document");
}

/** File Info, as icloud.com shows it: the mark, the name, then what it is and where. */
function InfoSheet({ item, where, thumb, onClose }: { item: DriveItem; where: string; thumb?: string; onClose: () => void }) {
  const words = useI18n();
  const { dateLocale, plural, t, withHourCycle } = words;
  const done = useRef<HTMLButtonElement | null>(null);
  const sheet = useRef<HTMLDivElement | null>(null);
  useModalFocus(sheet);
  useEffect(() => {
    const id = window.setTimeout(() => done.current?.focus(), 0);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => { window.clearTimeout(id); window.removeEventListener("keydown", onKey); };
  }, [onClose]);
  const when = (s: number | null) => (s === null ? "—" : new Date(s * 1000).toLocaleString(dateLocale(), withHourCycle({ dateStyle: "medium", timeStyle: "short" })));
  const rows: [string, string][] = [
    [t("drive.info.kind"), kindName(words, item)],
    ...(isContainer(item)
      ? item.childCount === null ? [] : [[t("drive.info.contents"), t(`drive.item${plural(item.childCount)}`, { count: item.childCount })] as [string, string]]
      : [[t("drive.info.size"), fileSize(item.size)] as [string, string]]),
    [t("drive.info.where"), where],
    [t("drive.info.created"), when(item.createdAt)],
    [t("drive.info.modified"), when(item.modifiedAt ?? item.createdAt)],
  ];
  return (
    <Portal>
    <div className="modal-veil" onClick={onClose}>
      <div ref={sheet} className="modal-sheet info-sheet" role="dialog" aria-modal="true" aria-label={isContainer(item) ? t("drive.info.folderInfo") : t("drive.info.fileInfo")} onClick={(e) => e.stopPropagation()}>
        <header className="info-head">
          <h2>{isContainer(item) ? t("drive.info.folderInfo") : t("drive.info.fileInfo")}</h2>
          <button ref={done} className="link info-done" onClick={onClose}>{t("drive.info.done")}</button>
        </header>
        <div className={`info-mark${thumb ? " has-thumb" : ""}`} aria-hidden="true">
          {thumb ? <img src={thumb} alt="" draggable={false} /> : <FileGlyph kind={item.kind} extension={item.extension} />}
        </div>
        <p className="info-name">{driveName(item)}</p>
        <dl className="info-rows">
          {rows.map(([k, v]) => (
            <div key={k}><dt>{k}</dt><dd>{v}</dd></div>
          ))}
        </dl>
      </div>
    </div>
    </Portal>
  );
}

/** Days until Apple deletes it for good, rounded up; `null` when Apple did not say. */
function daysLeft(expiresAt: number | null): number | null {
  if (expiresAt === null) return null;
  return Math.max(0, Math.ceil((expiresAt * 1000 - Date.now()) / 86_400_000));
}
/**
 * Why a name can't be used, in icloud.com's own words (iclouddrive bundle, createFolder chunk),
 * or null: not empty, not hidden (a leading dot), no ":" or line break, and not already taken
 * in this folder, whatever the case.
 */
function nameProblem(full: string, isFile: boolean, siblings: DriveItem[], self?: DriveItem): string | null {
  if (!full.trim()) return t("drive.nameInvalid", { name: full });
  if (full.startsWith(".")) return t(isFile ? "drive.nameDotFile" : "drive.nameDotFolder");
  if (/[:\n\r]/.test(full)) return t("drive.nameCantUse", { name: full });
  const lower = full.toLocaleLowerCase();
  const taken = siblings.some((i) => i !== self && i.drivewsid !== self?.drivewsid && driveName(i).toLocaleLowerCase() === lower);
  return taken ? t("drive.nameTaken", { name: full }) : null;
}

/** "21 days", "1 day", "Today" — icloud.com's Time Left. */
function timeLeft({ t, plural }: Words, expiresAt: number | null): string {
  const d = daysLeft(expiresAt);
  if (d === null) return "";
  return d === 0 ? t("drive.today") : t(`drive.daysLeft${plural(d)}`, { count: d });
}

type Crumb = { id: string; name: string };

/** Whether a folder read back is the same as what is on screen: the same items, each at the
 * same version and name. */
function sameItems(a: DriveItem[], b: DriveItem[]): boolean {
  if (a.length !== b.length) return false;
  const key = (i: DriveItem) => `${i.drivewsid}\u0000${i.etag ?? ""}\u0000${i.name}\u0000${i.extension ?? ""}\u0000${i.size ?? ""}`;
  const seen = new Set(a.map(key));
  return b.every((i) => seen.has(key(i)));
}

/**
 * Files and folders of iCloud Drive's own: what is in an app's library (Keynote, Shortcuts) is in
 * that library's zone (see takesDriveCopies), so it is not copied out of it.
 */
const copyable = (item: DriveItem) => (item.kind === "FILE" || item.kind === "FOLDER") && takesDriveCopies(item.drivewsid);

/** What a paste onto a name already there does: both kept ("Report 2.pdf"), or the one there replaced. */
type Clash = "keep" | "replace" | null;

/** A delete the person chose not to go on with: the item stays, and nothing is said. */
const KEPT = "kept";

/** A folder changed since it was shown, said as it now stands: what is in it, and what is new. */
function folderNowWords(now: FolderNow): string {
  const items = (k: number) => t(`drive.item${plural(k)}`, { count: k });
  const since = [
    now.added ? t("drive.nowAdded", { items: items(now.added) }) : "",
    now.changed ? t("drive.nowChanged", { items: items(now.changed) }) : "",
    now.gone ? t("drive.nowRemoved", { items: items(now.gone) }) : "",
  ].filter(Boolean);
  const said = new Intl.ListFormat(activeLanguage(), { type: "conjunction" }).format(since);
  const holds = t("drive.nowHolds", { items: items(now.items) });
  return since.length ? t("drive.nowChangedSince", { holds, said }) : t("drive.nowChangedPlain", { holds });
}

export function DriveView() {
  // Through the hook, so the screen draws again in a language chosen while it is open.
  const { plural, t } = useI18n();
  const [trail, setTrail] = useState<Crumb[]>([{ id: DRIVE_ROOT, name: t("drive.title") }]);
  // Asked before a folder that changed since it was shown is deleted.
  const [confirm, confirmSheet] = useConfirm();
  /**
   * Back and Forward, as Finder's: the folders opened before this one, and those gone back
   * from, by whole path. Every way of reaching a folder — a double-click, the path, a search,
   * a folder taken away elsewhere — is a step; a new one after going back drops what was ahead.
   */
  const history = useRef<{ back: Crumb[][]; ahead: Crumb[][]; last: Crumb[]; stepping: boolean }>({ back: [], ahead: [], last: trail, stepping: false });
  useEffect(() => {
    const h = history.current;
    if (h.last === trail) return;
    const same = h.last.length === trail.length && h.last.every((c, i) => c.id === trail[i].id);
    if (!same && !h.stepping) {
      h.back.push(h.last);
      h.ahead = [];
    }
    h.stepping = false;
    h.last = trail;
  }, [trail]);
  const travel = (by: -1 | 1) => {
    const h = history.current;
    const to = (by < 0 ? h.back : h.ahead).pop();
    if (!to) return;
    (by < 0 ? h.ahead : h.back).push(h.last);
    h.stepping = true;
    setTrail(to);
  };
  const [items, setItems] = useState<DriveItem[]>([]);
  const [inTrash, setInTrash] = useState(false);
  const [inRecents, setInRecents] = useState(false);
  /** Search, by name, across every folder this computer has listed. */
  const [query, setQuery] = useState("");
  const searching = query.trim() !== "";
  const [foundCount, setFoundCount] = useState<number | null>(null);
  const searchRef = useRef<HTMLInputElement | null>(null);
  /** Apple's own pictures of this folder's files, where it has them; the rest keep icons. */
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  /** The folder whose pictures have been asked for and answered since it was opened. */
  const thumbsOf = useRef<string | null>(null);
  /** What is free, as icloud.com says it under a folder's name: "5.18 GB available". */
  const [available, setAvailable] = useState<string | null>(null);
  useEffect(() => {
    // Shown only when Apple says: an empty or odd answer leaves the count on its own.
    api.storageInfo().then(
      (s) => setAvailable(
        s && Number.isFinite(s.totalBytes) && Number.isFinite(s.usedBytes)
          ? icloudSize(Math.max(0, s.totalBytes - s.usedBytes))
          : null),
      () => setAvailable(null),
    );
  }, []);
  /** icloud.com's "View as": Grid or List, remembered. */
  const [grid, setGrid] = useState(storedGrid);
  const chooseView = (asGrid: boolean) => {
    setGrid(asGrid);
    saveGrid(asGrid);
  };
  const [sortBy, setSortBy] = useState<SortKey>(storedSort);
  const [reversed, setReversed] = useState(storedReversed);
  /** An order, and which way round: a heading clicked again turns it, as in Finder. */
  const chooseSort = (key: SortKey, turn = false) => {
    const nextReversed = turn && key === sortBy ? !reversed : false;
    setSortBy(key);
    setReversed(nextReversed);
    saveSort(key, nextReversed);
  };
  const [loading, setLoading] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  // Every item with something under way — two downloads at once each keep their spinner: one
  // value, the second took the first's, and the first one ending cleared the second's.
  const [busyIds, setBusyIds] = useState<ReadonlySet<string>>(new Set());
  const markBusy = useCallback((id: string, on: boolean) => {
    setBusyIds((was) => {
      if (was.has(id) === on) return was;
      const next = new Set(was);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  }, []);
  /** A file just saved to Downloads, and where — shown for a moment, then cleared. */
  const [renaming, setRenaming] = useState<string | null>(null);
  const [creatingFolder, setCreatingFolder] = useState(false);
  const [newFolderName, setNewFolderName] = useState("");
  /** The item a Move dialog is open for, if any. */
  const [moving, setMoving] = useState<DriveItem[] | null>(null);
  const [info, setInfo] = useState<DriveItem | null>(null);
  /**
   * What is selected, as Finder selects: a click one, Command/Ctrl-click one more or one
   * fewer, Shift-click the run. The last one picked is the one Return, F2 and Space act on.
   */
  const [picked, setPicked] = useState<string[]>([]);
  const selected = picked.length ? picked[picked.length - 1] : null;
  /** What is selected, told to the rows one by one (lib/chosen). */
  const chosen = useChosen(picked);
  const setSelected = (id: string | null) => setPicked(id ? [id] : []);
  /** Where a Shift-click or Shift-arrow run starts. */
  const anchor = useRef<string | null>(null);
  /** Quick Look: the selected file, large, while Space is held to it. */
  const [peeking, setPeeking] = useState(false);
  // A file or folder found by the search across everything: its folder opened, with the whole
  // path above it in the trail, and it selected and brought into view — as Finder's "Show in
  // Enclosing Folder". The path is walked up from the library, which knows every folder seen.
  const revealing = useRef<string | null>(null);
  useReveal("drivews", (r) => {
    void (async () => {
      const crumbs: Crumb[] = [];
      let at = r.within ?? null;
      for (let hops = 0; at && at !== DRIVE_ROOT && hops < 64; hops++) {
        const folder: DriveItem | null = await api.driveItem(at).catch(() => null);
        if (!folder) break;
        crumbs.unshift({ id: folder.drivewsid, name: driveName(folder) });
        at = folder.parentId ?? null;
      }
      setInTrash(false);
      setInRecents(false);
      setTrail([{ id: DRIVE_ROOT, name: t("drive.title") }, ...crumbs]);
      revealing.current = r.id;
      setSelected(r.id);
    })();
  });
  useEffect(() => {
    const id = revealing.current;
    if (!id || !items.some((i) => i.drivewsid === id)) return;
    revealing.current = null;
    requestAnimationFrame(() =>
      document.querySelector(`.drive [data-id="${CSS.escape(id)}"]`)?.scrollIntoView({ block: "center" }),
    );
  }, [items]);
  /** The ⋯ menu, or the same menu opened by a right-click, for one item. */
  const [menu, setMenu] = useState<{ item: DriveItem; x: number; y: number; alignRight: boolean } | null>(null);
  /** The folder's own menu, from a right-click on nothing; with what the clipboard held then. */
  const [spaceMenu, setSpaceMenu] = useState<{ x: number; y: number; alignRight: boolean; files: number; other: string | null } | null>(null);
  /** Items of Drive's own being dragged onto a folder — one, or all selected — and the folder it is over. */
  const dragItem = useRef<DriveItem[] | null>(null);
  const [dropOn, setDropOn] = useState<string | null>(null);
  /** True while files are held over the window, so the drop target can say so. */
  const [dropping, setDropping] = useState(false);

  const here = trail[trail.length - 1];
  // The folder on screen now, for work that finishes later. A refresh bound to the folder
  // open when an upload or a new folder began re-read that folder when it ended — after the
  // person had gone elsewhere — and its rows replaced the folder they were in: Drive "went
  // back to the previous location".
  const hereRef = useRef(here.id);
  const trailRef = useRef(trail);
  /** Every file sent from this window, until the tray is closed; only the tray draws it. */
  const [uploads] = useState(() => new Uploads());
  /** The folder each upload batch was sent into, so deleting a folder stops only its own. */
  const batchInto = useRef(new Map<string, string>());
  /**
   * What has been asked for here and is not back from Apple yet, drawn at once as rows of
   * its own: a folder being created, files going up. Nothing showed until Apple answered —
   * seconds later — so a press seemed to do nothing, and then a folder appeared from nowhere.
   */
  const [pending, setPending] = useState<{ key: string; folder: string; name: string; doing: string }[]>([]);
  const settle = (key: string) => setPending((p) => p.filter((x) => !x.key.startsWith(key)));
  const pendingRef = useRef(pending);
  const itemsRef = useRef(items);
  /** Something of this screen's own still on its way: a quiet re-read waits for it. */
  const writingRef = useRef(false);
  // Each as last drawn, for the handlers and listeners that read them after an await. Set
  // after the commit, before any event can reach them.
  useLayoutEffect(() => {
    hereRef.current = here.id;
    trailRef.current = trail;
    pendingRef.current = pending;
    itemsRef.current = items;
    writingRef.current = busyIds.size > 0 || renaming !== null || pending.length > 0;
  });
  /** Items deleted or moved out of a folder that Apple's listing of it may still carry for a
   *  moment after — each kept as "folder:item", so it is hidden only in the folder it left.
   *  By item alone, an item moved into another folder, or recovered from Recently Deleted,
   *  stayed hidden everywhere until the app restarted. */
  const [gone, setGone] = useState<Set<string>>(new Set());
  const goneKey = (folder: string, item: string) => `${folder}:${item}`;

  // A folder load is asynchronous and the id it was for is not always the one still on
  // screen by the time it resolves — a fast double click used to let a second, third,
  // fourth open() stack navigation onto a folder that had not loaded yet, each one seeing
  // the same stale row and appending an identical crumb for it. This is what a real trail
  // fifteen "Downloads" deep, all pointing at the one actual folder, turned out to be.
  const openToken = useRef(0);

  // Why the last folder was left, kept on screen in the one stepped back to.
  const leftBecause = useRef<string | null>(null);

  const open = useCallback(async (folderId: string) => {
    const token = ++openToken.current;
    setLoading(true);
    setError(leftBecause.current);
    leftBecause.current = null;
    // Promise steps, not try/catch/finally: the React Compiler can't lower those in a component.
    await (async () => {
      // Show what is stored first, then fetch — a folder visited before opens instantly.
      const cached = await api.driveChildren(folderId);
      if (token !== openToken.current) return;
      // Always this folder's own rows, even none: keeping the last folder's rows on screen
      // while a slow fetch ran meant a click landed on a row from the level just left, and
      // Drive seemed to jump into folders nobody opened.
      setItems(Array.isArray(cached) ? cached : []);
      // Another folder's pictures go; this folder's own, opened again, stay until the new set
      // lands, rather than every thumbnail blinking out and back.
      if (thumbsOf.current !== folderId) {
        setThumbs({});
        thumbsOf.current = null;
      }
      await api.driveSyncFolder(folderId).catch((e: unknown) => {
        // Apple busy or out of reach while the folder kept here is already on screen: nothing
        // the person asked for failed, so nothing is said. Asked again a little later, quietly;
        // the next sync brings it anyway. Anything else (the folder gone) is said as before.
        if (!(Array.isArray(cached) && cached.length > 0 && passing(messageOf(e)))) throw e;
        const again = (wait: number, left: number) =>
          window.setTimeout(() => {
            if (token !== openToken.current) return;
            void api
              .driveSyncFolder(folderId)
              .then(() => api.driveChildren(folderId))
              .then(
                (fresh) => {
                  if (token === openToken.current) setItems(Array.isArray(fresh) ? fresh : []);
                },
                (e2: unknown) => {
                  if (left > 0 && passing(messageOf(e2))) again(wait * 3, left - 1);
                },
              );
          }, wait);
        again(5_000, 2);
      });
      if (token !== openToken.current) return;
      const fresh = await api.driveChildren(folderId);
      if (token !== openToken.current) return;
      const listed = Array.isArray(fresh) ? fresh : [];
      // Only once listed: a folder that could not be read is not said to hold nothing.
      setLoaded(true);
      // The second set is mostly the rows the first drew: those keep their objects (lib/same),
      // so opening a folder doesn't draw every row twice.
      setItems((was) => keepSame(was, listed, (i) => i.drivewsid));
      // Hidden items this listing no longer carries need hiding no more. Without this an item
      // deleted here and recovered on another device, or moved back from elsewhere, stayed
      // hidden in this folder until the app restarted. Done only when the folder is opened, a
      // listing Apple has just been asked for: a quiet refresh straight after a delete could
      // still be followed by one of Apple's that carries the item a moment longer.
      const carried = new Set(listed.map((i) => goneKey(folderId, i.drivewsid)));
      setGone((g) => {
        const stale = [...g].filter((k) => k.startsWith(`${folderId}:`) && !carried.has(k));
        if (stale.length === 0) return g;
        const next = new Set(g);
        for (const k of stale) next.delete(k);
        return next;
      });
      // Pictures last, and never in the way: a folder is usable before they arrive.
      api.driveThumbnails(folderId).then(
        (t) => {
          if (token === openToken.current && t) {
            thumbsOf.current = folderId;
            setThumbs(t);
          }
        },
        () => {},
      );
    })()
      .catch(async (e: unknown) => {
        if (token !== openToken.current) return;
        setError(messageOf(e));
        // Deleted or moved on another device: the backend has forgotten it, so step back out
        // to the nearest folder still here rather than sit in one that is not. A folder shared
        // with this account that can't be opened yet is kept, and stepped back out of the same.
        if (
          folderId !== DRIVE_ROOT &&
          (e === SHARED_CANT_OPEN || (await api.driveItem(folderId).catch(() => undefined)) === null)
        ) {
          if (token !== openToken.current) return;
          leftBecause.current = messageOf(e);
          setTrail((t) => {
            const at = t.findIndex((c) => c.id === folderId);
            return at > 0 ? t.slice(0, at) : t;
          });
        }
      })
      .finally(() => {
        if (token === openToken.current) {
          setLoading(false);
        }
      });
  }, []);

  useEffect(() => {
    void open(here.id);
  }, [open, here.id]);

  function enter(item: DriveItem) {
    if (!isContainer(item)) return;
    // Never append a crumb for the folder already open — the second half of the fix, so
    // even a click that does land twice cannot duplicate the trail.
    if (item.drivewsid === here.id) return;
    setCreatingFolder(false);
    setTrail((t) => [...t, { id: item.drivewsid, name: driveName(item) }]);
  }

  /**
   * The open folder again, quietly: after files land, and whenever a sync finishes, so what
   * changed in it on another device shows without the folder being opened again. No
   * "loading", and the pictures stay: re-opening the folder wiped the thumbnails and drew
   * them back, a blink across the grid every time a file arrived.
   */
  const refresh = useCallback(async (ask = true) => {
    const folderId = hereRef.current;
    const token = openToken.current;
    await (async () => {
      // Not asked again when the backend has just listed it (`quince://drive-changed`).
      if (ask) await api.driveSyncFolder(folderId);
      if (token !== openToken.current) return;
      const fresh = await api.driveChildren(folderId);
      if (token !== openToken.current) return;
      // Redrawn only when something in it changed: a check that found nothing new leaves the
      // rows, their selection and their pictures exactly as they were.
      const next = Array.isArray(fresh) ? fresh : [];
      const same = sameItems(itemsRef.current, next);
      // And then only the rows that changed: the others keep their objects (lib/same).
      setLoaded(true);
      setItems((was) => (sameItems(was, next) ? was : keepSame(was, next, (i) => i.drivewsid)));
      // Pictures only when something in the folder changed (or they never came): a check that
      // found nothing new already has every picture it had, and asking again every ten seconds
      // redrew every row with them.
      if (same && thumbsOf.current === folderId) return;
      api.driveThumbnails(folderId).then(
        (t) => {
          if (token !== openToken.current || !t) return;
          thumbsOf.current = folderId;
          setThumbs((was) => (Object.entries(t).every(([id, src]) => was[id] === src) ? was : { ...was, ...t }));
        },
        () => {},
      );
    })().catch(() => {
      // A quiet refresh that fails changes nothing; opening the folder says what is wrong.
    });
  }, []);
  // Apple sends no push for iCloud Drive, but Drive's change feed names each item changed
  // anywhere in it within a second (src-tauri drive_watch.rs). The backend lists again the
  // folders it touched and says which: the one in front is redrawn from the library, with no
  // request of its own. Coming back to the window still looks at once, for the app libraries
  // (Pages, Numbers…) the feed does not cover.
  useEffect(() => {
    // Never over a change of this computer's own still on its way: a check read before a
    // rename reached Apple would put the old name back for a moment.
    const look = () => {
      if (document.visibilityState === "visible" && !writingRef.current) void refresh();
    };
    document.addEventListener("visibilitychange", look);
    window.addEventListener("focus", look);
    return () => {
      document.removeEventListener("visibilitychange", look);
      window.removeEventListener("focus", look);
    };
  }, [refresh]);
  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    listen<string[]>("quince://drive-changed", (e) => {
      if (!writingRef.current && e.payload.includes(hereRef.current)) void refresh(false);
    })
      .then((unlisten) => {
        // Stopping may throw where there is no event system behind the page (see the
        // uploads' listener below), and a screen closing must not throw for that.
        const quietly = () => {
          try {
            void Promise.resolve(unlisten() as unknown).catch(() => {});
          } catch {
            // Nothing was listening.
          }
        };
        if (cancelled) quietly();
        else stop = quietly;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      stop?.();
    };
  }, [refresh]);
  const revision = useRevision("drive");
  const firstRevision = useRef(revision);
  useEffect(() => {
    if (revision === firstRevision.current) return;
    void refresh();
  }, [revision, refresh]);

  const download = useCallback(async (item: DriveItem) => {
    markBusy(item.drivewsid, true);
    setError(null);
    await api.driveDownload(item.drivewsid).then(toastSaved).catch((e: unknown) => setError(messageOf(e)));
    markBusy(item.drivewsid, false);
  }, [markBusy]);

  /**
   * A copy in Downloads of what is chosen: one file as before, saved with a notice; a folder,
   * or several things, as the same tree — shown in the corner as it arrives, one line for all
   * of it, with Show in Folder once it is there.
   */
  const downloadItems = useCallback((chosen: DriveItem[]) => {
    if (chosen.length === 0) return;
    if (chosen.length === 1 && !isContainer(chosen[0])) {
      void download(chosen[0]);
      return;
    }
    setError(null);
    void startDownload(chosen, chosen.length === 1 ? driveName(chosen[0]) : t("drive.itemMany", { count: chosen.length }));
  }, [download, t]);


  const rename = useCallback(
    async (item: DriveItem, name: string) => {
      setRenaming(null);
      const trimmed = name.trim();
      if (trimmed === driveName(item)) return;
      const problem = nameProblem(trimmed, item.kind === "FILE", items, item);
      if (problem) {
        setError(problem);
        return;
      }
      markBusy(item.drivewsid, true);
      setError(null);
      // The new name shows the moment Return is pressed; Apple's answer confirms or undoes it.
      const ext = item.extension ? `.${item.extension}` : "";
      const shown = ext && trimmed.endsWith(ext)
        ? { name: trimmed.slice(0, -ext.length), extension: item.extension }
        : { name: trimmed, extension: null };
      setItems((rows) => rows.map((r) => (r.drivewsid === item.drivewsid ? { ...r, ...shown } : r)));
      await api
        .driveRename(item.drivewsid, trimmed)
        .then(() => refresh())
        .catch((e: unknown) => {
          setItems((rows) => rows.map((r) => (r.drivewsid === item.drivewsid ? item : r)));
          setError(messageOf(e));
        });
      markBusy(item.drivewsid, false);
    },
    [refresh, items, markBusy]
  );

  /**
   * Undo of a delete, as Finder's Edit ▸ Undo Move to Trash: what went comes back into the
   * folder it left at once, and is put back from Recently Deleted behind. Apple puts an item
   * back only as Recently Deleted holds it now (its etag there, not the one it had in the
   * folder), so Recently Deleted is read first and each item sent as it is found there. What
   * Apple will not put back leaves the folder again, and the person is told it is still in
   * Recently Deleted, where Recover can try again.
   */
  const putBack = async (step: DriveDeleted) => {
    // A delete still on its way to Apple is let finish: put back before it reached Recently
    // Deleted, there would be nothing there yet to put back.
    await step.done;
    const back = step.went;
    if (back.length === 0) return;
    setError(null);
    // Shown again at once: no longer hidden in the folder it left, and its row back there if
    // that folder is the one open (its listing no longer carries it).
    setGone((g) => new Set([...g].filter((k) => !back.some((i) => k === goneKey(step.from, i.drivewsid)))));
    if (hereRef.current === step.from) {
      setItems((rows) => [...rows, ...back.filter((i) => !rows.some((r) => r.drivewsid === i.drivewsid))]);
    }
    const refused = await api
      .driveTrash()
      // An item no longer there is sent as it was, and Apple's own refusal says why.
      .then((trash) => api.driveTrashOut(back.map((i) => trash.find((x) => x.drivewsid === i.drivewsid) ?? i), true))
      .catch((e: unknown) => back.map((i) => ({ drivewsid: i.drivewsid, reason: messageOf(e) })));
    const kept = back.filter((i) => refused.some((r) => r.drivewsid === i.drivewsid));
    if (kept.length) {
      setGone((g) => new Set([...g, ...kept.map((i) => goneKey(step.from, i.drivewsid))]));
      const reason = refused[0].reason;
      setError(
        back.length === 1
          ? t("drive.notPutBack", { name: driveName(back[0]), reason })
          : t("drive.someNotPutBack", { count: kept.length, total: back.length, reason }),
      );
    }
    if (kept.length < back.length) await refresh();
  };
  const undo = useUndoDelete(putBack);

  /**
   * Delete, as Finder does it: no question, since it goes to Recently Deleted and comes back
   * from there. The row leaves at once and stays gone — Apple's listing can carry it for a
   * moment, and it used to flicker back — unless Apple refuses, when it returns and says why.
   * Undo (the toast's, or Ctrl+Z) offers it back from the moment it leaves.
   */
  const removeAll = useCallback(
    async (list: DriveItem[]) => {
      if (list.length === 0) return;
      setError(null);
      const from = hereRef.current;
      const ids = list.map((i) => goneKey(from, i.drivewsid));
      setGone((g) => new Set([...g, ...ids]));
      let finished = () => {};
      const step: DriveDeleted = { from, went: list, done: new Promise((done) => (finished = done)) };
      undo.offer(
        step,
        list.length === 1
          ? t("drive.movedNamed", { name: driveName(list[0]) })
          : t(`drive.moved${plural(list.length)}`, { count: list.length }),
      );
      const refused: string[] = [];
      let reason = "";
      // One after another: Apple turns a burst of deletes away as busy.
      for (const item of list) {
        // A folder still being uploaded into stops taking files first: deleting it while files
        // went on landing was what Apple would not do.
        if (isContainer(item)) {
          // Files dropped onto it, or a folder of that name being made in the folder it is in —
          // not one of the same name being made somewhere else.
          const into = [...uploads.values()].filter((u) => {
            if (["done", "failed", "cancelled"].includes(u.state)) return false;
            const dest = batchInto.current.get(u.batch);
            if (dest === item.drivewsid) return true;
            return dest === from && ((u.folder && !u.within && u.name === item.name) || u.within.split("/")[0] === item.name);
          });
          for (const batch of new Set(into.map((u) => u.batch))) await api.driveUploadCancel([], batch).catch(() => {});
        }
        await (async () => {
          // Only as shown: a folder changed since (a file added on another device) is asked
          // about with what it holds now, and goes only as that.
          let removed = await api.driveDelete(item.drivewsid);
          while (removed.kind === "changed") {
            const sure = await confirm({
              title: t("drive.deleteNamed", { name: driveName(item) }),
              body: folderNowWords(removed),
              action: t("drive.deleteAnyway"),
              danger: true,
              symbol: "trash",
            });
            if (!sure) throw new Error(KEPT);
            removed = await api.driveDelete(item.drivewsid, removed.etag);
          }
        })().catch((e: unknown) => {
          refused.push(item.drivewsid);
          if (messageOf(e) !== KEPT) reason = messageOf(e);
        });
      }
      // Undo puts back only what went; with nothing gone, there is nothing to offer.
      step.went = list.filter((i) => !refused.includes(i.drivewsid));
      if (step.went.length === 0) undo.forget(step);
      finished();
      if (refused.length) {
        setGone((g) => {
          const next = new Set(g);
          for (const id of refused) next.delete(goneKey(from, id));
          return next;
        });
        if (reason) setError(list.length === 1 ? reason : t("drive.someNotDeleted", { count: refused.length, total: list.length, reason }));
      }
      if (refused.length < list.length) await refresh();
    },
    [refresh, confirm, uploads, undo, plural, t]
  );
  const remove = useCallback((item: DriveItem) => removeAll([item]), [removeAll]);

  /**
   * Duplicate, as Finder: the copy lands beside the original as "Name copy", named as Copy and
   * Paste names one in its own folder (the same backend copy), and shows as being made at once.
   */
  const duplicate = useCallback(
    async (item: DriveItem) => {
      setError(null);
      // By the item as well as the moment: several duplicated at once share a millisecond.
      const key = `copy-${item.drivewsid}-${Date.now()}`;
      const taken = [
        ...itemsRef.current.map(driveName),
        ...pendingRef.current.filter((p) => p.folder === here.id).map((p) => p.name),
      ];
      setPending((p) => [...p, { key, folder: here.id, name: copyName(item.name, item.extension, taken), doing: "Duplicating…" }]);
      await api
        .driveCopy(item.drivewsid, here.id)
        .then(() => refresh())
        .catch((e: unknown) => setError(messageOf(e)));
      setPending((p) => p.filter((x) => x.key !== key));
    },
    [refresh, here.id]
  );

  /**
   * Move, from the folder open (a drag, Move to Folder) or from the folder they were copied in
   * (Ctrl-Alt-V, as Finder's Option-Command-V). Gone from where they were at once, and shown
   * where they go when that is the folder open; back, with the reason, if Apple refuses.
   */
  const moveAll = useCallback(
    async (list: DriveItem[], destinationId: string, given?: string) => {
      const from = given ?? hereRef.current;
      setMoving(null);
      setError(null);
      const going = list.filter((i) => i.drivewsid !== destinationId);
      if (going.length === 0) return;
      // Hidden where they left, and no longer hidden where they go: moved from X to Y and back,
      // an item kept the "X:item" key from the first move and stayed missing from X until the
      // app restarted.
      setGone((g) => {
        const next = new Set(g);
        for (const i of going) {
          next.add(goneKey(from, i.drivewsid));
          next.delete(goneKey(destinationId, i.drivewsid));
        }
        return next;
      });
      const batch = `move-${Date.now()}`;
      if (destinationId === hereRef.current) {
        setPending((p) => [
          ...p,
          ...going.map((i) => ({ key: `${batch}:${i.drivewsid}`, folder: destinationId, name: driveName(i), doing: "Moving…" })),
        ]);
      }
      const refused: string[] = [];
      let reason = "";
      for (const item of going) {
        await api.driveMove(item.drivewsid, destinationId).catch((e: unknown) => {
          refused.push(item.drivewsid);
          reason = messageOf(e);
          settle(`${batch}:${item.drivewsid}`);
        });
      }
      if (refused.length) {
        setGone((g) => {
          const next = new Set(g);
          for (const id of refused) next.delete(goneKey(from, id));
          return next;
        });
        setError(going.length === 1 ? reason : t("drive.someNotMoved", { count: refused.length, total: going.length, reason }));
      }
      if (refused.length < going.length) await refresh();
      settle(batch);
    },
    [refresh, t]
  );

  /**
   * Copy and Paste, as Finder: Ctrl-C keeps what is chosen (and puts its names on the
   * desktop's clipboard as text, as Finder does, so the clipboard says what was copied last);
   * Ctrl-V in any folder puts copies there. Kept across folders, and for more than one paste.
   */
  const [clip, setClip] = useState<{ items: DriveItem[]; from: string; text: string | null } | null>(null);
  /** What has the name of each of `list` in the folder open, by the item pasted. */
  const clashesHere = (list: DriveItem[]) => {
    const here = new Map(itemsRef.current.map((i) => [driveName(i).toLocaleLowerCase(), i]));
    const out = new Map<string, DriveItem>();
    for (const i of list) {
      const there = here.get(driveName(i).toLocaleLowerCase());
      if (there && there.drivewsid !== i.drivewsid) out.set(i.drivewsid, there);
    }
    return out;
  };
  /** Finder's question when a pasted name is taken: Keep Both, Replace, or Cancel (null). */
  const [asking, setAsking] = useState<{ items: DriveItem[]; answer: (how: Clash) => void } | null>(null);
  const askClash = (items: DriveItem[]) =>
    new Promise<Clash>((answer) => setAsking({ items, answer: (how) => { setAsking(null); answer(how); } }));
  const clipRef = useRef(clip);
  useLayoutEffect(() => {
    clipRef.current = clip;
  });
  const copyItems = useCallback(async (list: DriveItem[]) => {
    const copying = list.filter(copyable);
    if (copying.length === 0) return;
    const text = copying.map(driveName).join("\n");
    const from = hereRef.current;
    setClip({ items: copying, from, text: null });
    if (await copyText(text)) setClip((c) => (c && c.items === copying ? { ...c, text } : c));
  }, []);

  /**
   * Copies of `list` in the folder open, each shown at once under the name Finder would give
   * it there and made one after another (Apple turns a burst of writes away as busy). One that
   * fails leaves, with the reason; the rest still land.
   */
  const copyHere = useCallback(
    async (list: DriveItem[], clash: Clash = null) => {
      setError(null);
      const into = hereRef.current;
      const inside = trailRef.current.map((c) => c.id);
      // Never into itself, or into a folder within it, as Finder will not.
      const insideItself = list.find((i) => inside.includes(i.drivewsid));
      const copying = list.filter((i) => !inside.includes(i.drivewsid));
      if (insideItself) setError(t("drive.cantCopyIntoItself", { name: driveName(insideItself) }));
      if (copying.length === 0) return;
      // Replace: what has the name goes to Recently Deleted first, so the copy takes its name.
      const replacing = clash === "replace" ? clashesHere(copying) : new Map<string, DriveItem>();
      if (replacing.size) setGone((g) => new Set([...g, ...[...replacing.values()].map((o) => goneKey(into, o.drivewsid))]));
      const taken = new Set([
        ...itemsRef.current.filter((i) => ![...replacing.values()].includes(i)).map(driveName),
        ...pendingRef.current.filter((p) => p.folder === into).map((p) => p.name),
      ]);
      const batch = `paste-${Date.now()}`;
      const kept = clash === "keep" ? clashesHere(copying) : new Map<string, DriveItem>();
      const shown = copying.map((item, i) => {
        const ext = isContainer(item) ? null : item.extension;
        const name = kept.has(item.drivewsid) ? keepBothName(item.name, ext, taken) : copyName(item.name, ext, taken);
        taken.add(name);
        return { key: `${batch}:${i}`, folder: into, name, doing: "Copying…" };
      });
      setPending((p) => [...p, ...shown]);
      const refused: string[] = [];
      let reason = "";
      for (const [i, item] of copying.entries()) {
        await (async () => {
          const old = replacing.get(item.drivewsid);
          if (old) {
            await api.driveDelete(old.drivewsid).then((removed) => {
              if (removed.kind === "changed") throw new Error(t("drive.changedElsewhere", { name: driveName(old) }));
            }).catch((e) => {
              // Still there: shown again, and this one not copied over it.
              setGone((g) => { const next = new Set(g); next.delete(goneKey(into, old.drivewsid)); return next; });
              throw e;
            });
          }
          // Kept both: the backend names the copy as Finder names a copy ("Report copy.pdf"),
          // and it is then named as Keep Both names it ("Report 2.pdf").
          const listed = async () => { const l = await api.driveChildren(into); return Array.isArray(l) ? l : []; };
          const before = kept.has(item.drivewsid) ? await listed() : null;
          await api.driveCopy(item.drivewsid, into);
          if (before) {
            const named = copyName(item.name, isContainer(item) ? null : item.extension, before.map(driveName)).toLocaleLowerCase();
            const made = (await listed()).find((x) => !before.some((b) => b.drivewsid === x.drivewsid) && driveName(x).toLocaleLowerCase() === named);
            if (made && driveName(made) !== shown[i].name) await api.driveRename(made.drivewsid, shown[i].name);
          }
          // The backend has read the folder again: the library has the copy, so no new look.
          if (into === hereRef.current) await refresh(false);
        })().catch((e: unknown) => {
          refused.push(item.drivewsid);
          reason = messageOf(e);
        });
        settle(shown[i].key);
      }
      if (refused.length) {
        setError(copying.length === 1 ? reason : t("drive.someNotCopied", { count: refused.length, total: copying.length, reason }));
      }
    },
    [refresh, t]
  );


  /**
   * Send files from this machine to the folder currently open.
   *
   * Only the paths cross into the backend; the bytes are read and streamed there, which is
   * what lets a large file go up without the interface holding it in memory.
   *
   * One file Apple refuses must not look like all of them failing, so each is reported by
   * name and the rest still land.
   */
  const [uploadMenu, setUploadMenu] = useState(false);
  /** The folder's path, opened from its name; and Sort By, from the toolbar. */
  const [pathMenu, setPathMenu] = useState<{ x: number; y: number; alignRight: boolean } | null>(null);
  const [sortMenu, setSortMenu] = useState<{ x: number; y: number; alignRight: boolean } | null>(null);
  // What is kept on this computer — null while the iCloud Drive folder is off.
  const [kept, setKept] = useState<Set<string> | null>(null);
  useEffect(() => {
    api.driveKept().then((k) => setKept(k ? new Set(k) : null), () => setKept(null));
  }, [here.id]);
  /** Kept or let go of at once on screen; put back with the reason if it cannot be. */
  const keep = async (item: DriveItem, on: boolean) => {
    const was = kept;
    setKept((k) => {
      const next = new Set(k ?? []);
      if (on) next.add(item.drivewsid);
      else next.delete(item.drivewsid);
      return next;
    });
    try {
      setKept(new Set(await api.driveKeep(item.drivewsid, on)));
    } catch (e) {
      setKept(was);
      setError(messageOf(e));
    }
  };
  /**
   * The folder whose row is under a point the window system gave (physical pixels): files
   * dropped there from this machine go into it, in an app's library as anywhere else.
   */
  const folderAt = (x: number, y: number): string | null => {
    const ratio = window.devicePixelRatio || 1;
    const under = document.elementFromPoint(x / ratio, y / ratio) as HTMLElement | null;
    const id = under?.closest?.<HTMLElement>(".drive-rows [data-id]")?.dataset.id;
    const item = id ? itemsRef.current.find((i) => i.drivewsid === id) : undefined;
    return item && item.kind === "FOLDER" ? item.drivewsid : null;
  };

  // At most one re-read of the open folder every couple of seconds while files land.
  const landedTimer = useRef<number | null>(null);
  const refreshRef = useRef(refresh);
  useLayoutEffect(() => {
    refreshRef.current = refresh;
  });
  const landed = () => {
    if (landedTimer.current !== null) return;
    landedTimer.current = window.setTimeout(() => {
      landedTimer.current = null;
      void refreshRef.current();
    }, 2000);
  };
  useEffect(() => () => {
    if (landedTimer.current !== null) window.clearTimeout(landedTimer.current);
  }, []);

  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    listen<UploadEvent>(UPLOAD, (event) => {
      const u = event.payload;
      uploads.hear(u);
      // Each file that lands shows as it lands, not all at once when the batch ends.
      if (u.state === "done" && !u.folder) landed();
    })
      .then((unlisten) => {
        // Stopping may throw where there is no event system behind the page — a plain
        // browser running the interface — and a screen closing must not throw for that.
        const quietly = () => {
          try {
            // It answers with a promise, whose failure would otherwise escape this try.
            void Promise.resolve(unlisten() as unknown).catch(() => {});
          } catch {
            // Nothing was listening.
          }
        };
        if (cancelled) quietly();
        else stop = quietly;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      stop?.();
    };
  }, [uploads]);

  const dismissUploads = useCallback(() => uploads.clear(), [uploads]);

  const upload = useCallback(
    async (paths: string[], target?: string) => {
      if (paths.length === 0) return;
      setError(null);
      // Never blocks the window: browse, open another folder, start another upload.
      const batch = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
      // The open folder, or a folder in it the files were dropped on.
      const into = target ?? here.id;
      batchInto.current.set(batch, into);
      setPending((p) => [
        ...p,
        ...paths.map((path, i) => ({
          key: `${batch}:${i}`,
          folder: into,
          name: path.split(/[\\/]/).filter(Boolean).pop() ?? path,
          doing: "Uploading…",
        })),
      ]);
      await api
        .driveUpload(batch, into, paths)
        // What failed is named in the tray, file by file; the folder is re-read either way —
        // a folder in it that took the files shows its new count.
        .then(() => (into === hereRef.current || target ? refresh() : undefined))
        .catch((e: unknown) => setError(messageOf(e)));
      settle(batch);
      // The batch is over: the backend has said all it will. A row of it still open — a
      // report that never came, an upload stopped part-way — is closed now, so nothing can
      // sit at "0 of 80" for ever.
      uploads.edit((u) =>
        u.batch !== batch || ["done", "failed", "cancelled", "planned"].includes(u.state)
          ? null
          : { ...u, state: u.folder ? "failed" : "cancelled", error: t("drive.stopped") },
      );
    },
    [here.id, refresh, t, uploads]
  );

  /**
   * Paste into the folder open. Whatever was copied last decides: files copied in the
   * desktop's file manager go up into it, as a drop would send them; else what Drive copied
   * is copied here — or, with Alt (Option on a Mac), moved here, as Finder's Option-Command-V.
   */
  // Each render's own, as the keys are: it uploads into the folder open now.
  const paste = async (move: boolean) => {
    const board = await api.clipboardPaste().catch(() => null);
    if (board?.files.length) {
      await upload(board.files);
      return;
    }
    const c = clipRef.current;
    if (!c) return;
    // Drive copies its items only beside the original: not into an app's library, a zone of
    // its own. Files from this machine go up into one (above).
    if (!takesDriveCopies(hereRef.current)) {
      setError(t("drive.pasteNotHere"));
      return;
    }
    // Something else copied since (text in another app): that is what is on the clipboard.
    if (c.text !== null && board?.text != null && board.text !== c.text) return;
    const into = hereRef.current;
    if (move && c.from === into) return;
    const inside = trailRef.current.map((t) => t.id);
    const insideItself = c.items.find((i) => inside.includes(i.drivewsid));
    if (move && insideItself) {
      setError(t("drive.cantMoveIntoItself", { name: driveName(insideItself) }));
      return;
    }
    // Pasted where it was copied, a copy is a duplicate ("Report copy.pdf"), as in Finder.
    // Anywhere else a name already there is a question first: Keep Both or Replace.
    const clashing = c.from === into ? [] : [...clashesHere(c.items.filter((i) => !inside.includes(i.drivewsid))).keys()];
    let how: Clash = null;
    if (clashing.length) {
      how = await askClash(c.items.filter((i) => clashing.includes(i.drivewsid)));
      if (!how) return;
    }
    if (!move) {
      await copyHere(c.items, how);
      return;
    }
    const clashes = clashesHere(c.items);
    if (how === "replace" && clashes.size) {
      const old = [...clashes.values()];
      setGone((g) => new Set([...g, ...old.map((o) => goneKey(into, o.drivewsid))]));
      for (const o of old) {
        const kept = await api.driveDelete(o.drivewsid).then(
          (removed) => (removed.kind === "changed" ? `${t("drive.changedElsewhere", { name: driveName(o) })} ${folderNowWords(removed)}` : null),
          (e: unknown) => messageOf(e),
        );
        if (kept !== null) {
          // Still there: shown again, and nothing moved over it.
          setGone((g) => { const next = new Set(g); for (const x of old) next.delete(goneKey(into, x.drivewsid)); return next; });
          setError(kept);
          return;
        }
      }
    }
    let going = c.items;
    if (how === "keep" && clashes.size) {
      // Named as Keep Both names it before it goes, so the folder never holds two of one name.
      const taken = new Set(itemsRef.current.map(driveName));
      const renamed = new Map<string, DriveItem>();
      for (const item of c.items.filter((i) => clashes.has(i.drivewsid))) {
        const ext = isContainer(item) ? null : item.extension;
        const name = keepBothName(item.name, ext, taken);
        taken.add(name);
        const refused = await api.driveRename(item.drivewsid, name).then(
          () => false,
          (e: unknown) => {
            setError(messageOf(e));
            return true;
          },
        );
        if (refused) return;
        renamed.set(item.drivewsid, { ...item, name: ext ? name.slice(0, -(ext.length + 1)) : name });
      }
      going = c.items.map((i) => renamed.get(i.drivewsid) ?? i);
    }
    // Moved, it is no longer where it was copied: nothing is left to paste.
    setClip(null);
    await moveAll(going, into, c.from);
  };

  const chooseAndUpload = useCallback(
    async (folders: boolean) => {
      setUploadMenu(false);
      await pickOpen({
        multiple: true,
        directory: folders,
        title: folders ? t("drive.uploadFolders") : t("drive.uploadFiles"),
      })
        .then((chosen) => (chosen ? upload(chosen) : undefined))
        .catch((e: unknown) => setError(messageOf(e)));
    },
    [upload, t]
  );

  // Dropping files on the window uploads them to the folder that is open. Tauri hands over
  // paths rather than contents, so a drop costs nothing until the file is actually read.
  useEffect(() => {
    let stop: (() => void) | undefined;
    let cancelled = false;
    // Outside the app shell — a browser running the interface on its own, as the checks do —
    // there is no webview to ask, and asking throws where it stands. Uploading by button
    // still works, so this is a capability that may be missing, not a failure.
    try {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          // A row of Drive's own being moved is not a file arriving from this machine.
          if (dragItem.current) return;
          const p = event.payload;
          // Over a folder's row, the files go into that folder, as Finder drops them; anywhere
          // else, into the folder that is open.
          const folder = p.type === "over" || p.type === "drop" ? folderAt(p.position.x, p.position.y) : null;
          if (p.type === "over" || p.type === "enter") {
            setDropping(!folder);
            setDropOn((d) => (d === folder ? d : folder));
          } else if (p.type === "leave") {
            setDropping(false);
            setDropOn(null);
          } else if (p.type === "drop") {
            setDropping(false);
            setDropOn(null);
            void upload(p.paths, folder ?? undefined);
          }
        })
        .then((unlisten) => {
          if (cancelled) unlisten();
          else stop = unlisten;
        })
        .catch(() => {});
    } catch {
      // No drag and drop here.
    }
    return () => {
      cancelled = true;
      stop?.();
    };
  }, [upload, here.id]);

  /**
   * One folder per name typed. Enter submits, which closes the field, and closing it blurs
   * the field, which submitted again with the same name still in hand — Apple made the folder
   * the first time and declined the second, and the refusal was what showed.
   */
  const folderPending = useRef(false);
  const createFolder = useCallback(async () => {
    if (folderPending.current) return;
    const name = newFolderName.trim();
    setCreatingFolder(false);
    setNewFolderName("");
    if (!name) return;
    // Finder will not put two things of one name in a folder, nor a hidden or unusable one; neither will iCloud.
    const problem = nameProblem(name, false, items);
    if (problem) {
      setError(problem);
      return;
    }
    folderPending.current = true;
    setError(null);
    const key = `folder-${Date.now()}`;
    setPending((p) => [...p, { key, folder: here.id, name, doing: "Creating…" }]);
    await api
      .driveCreateFolder(here.id, name)
      .then(() => refresh())
      .catch((e: unknown) => setError(messageOf(e)));
    folderPending.current = false;
    settle(key);
  }, [newFolderName, here.id, refresh, items]);

  /** The rows as shown, sorted once per change to what is here or to the order. */
  const rows = useMemo(
    () => sortItems(items.filter((item) => !gone.has(goneKey(here.id, item.drivewsid))), sortBy, reversed),
    [items, gone, sortBy, reversed, here.id],
  );
  // The selection as a set for lookups: as an array, `includes` per row made Ctrl-A in a folder
  // of 10,000 items a hundred million comparisons, and again on every change to the rows.
  const pickedSet = useMemo(() => new Set(picked), [picked]);
  const pickedItems = useMemo(() => rows.filter((r) => pickedSet.has(r.drivewsid)), [rows, pickedSet]);
  // What is being made here, shown until a row of its name is there — not one leaving (a
  // Replace's): that one goes at once, and the copy taking its place shows as being made. The
  // names shown are a set made once per change: searched row by row for each pending upload,
  // a thousand files going into a folder of thousands was millions of names per draw.
  const pendingHere = useMemo(() => {
    const ours = pending.filter((p) => p.folder === here.id);
    if (ours.length === 0) return ours;
    const shownNames = new Set(rows.map(driveName));
    return ours.filter((p) => !shownNames.has(p.name));
  }, [pending, rows, here.id]);
  const primary = useMemo(() => (selected ? rows.find((r) => r.drivewsid === selected) ?? null : null), [rows, selected]);
  const listRef = useRef<HTMLUListElement | null>(null);
  const [listFocused, setListFocused] = useState(false);
  /** The row being dragged, drawn wherever the list scrolls so its drag ends where it began. */
  const [dragFrom, setDragFrom] = useState<string | null>(null);
  /** How many tiles a line of the grid holds, as the CSS lays them out at this width. */
  const [across, setAcross] = useState(1);
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!grid || !list) return setAcross(1);
    const read = () => setAcross(Math.max(1, getComputedStyle(list).gridTemplateColumns.split(" ").filter(Boolean).length));
    read();
    const watch = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(read);
    watch?.observe(list);
    return () => watch?.disconnect();
  }, [grid]);
  const rowIndex = useMemo(() => new Map(rows.map((r, i) => [r.drivewsid, i])), [rows]);
  // Only the rows in view are drawn (lib/windowed); the selected one, the one being renamed and
  // the one being dragged are drawn wherever the list is, for the keys, the field and the drag.
  const keepKey = [selected, renaming, dragFrom].map((id) => (id ? rowIndex.get(id) ?? -1 : -1)).join();
  const keepLines = useMemo(() => keepKey.split(",").map(Number).filter((i) => i >= 0).map((i) => Math.floor(i / across)), [keepKey, across]);
  const { parts } = useWindowed(listRef, {
    count: Math.ceil(rows.length / across),
    estimate: [grid ? 109 : 39],
    keep: keepLines,
  });
  /** A row brought into view and given the focus, as the arrows leave it. */
  const showRow = (id: string) =>
    requestAnimationFrame(() => {
      const hit = listRef.current?.querySelector<HTMLButtonElement>(`[data-id="${CSS.escape(id)}"] .drive-row-hit`);
      hit?.scrollIntoView({ block: "nearest" });
      hit?.focus({ preventScroll: true });
    });
  /** Everything from the anchor to `to`, in the order shown, with `to` last — the one acted on. */
  const run = (to: string) => {
    const order = rows.map((r) => r.drivewsid);
    const from = anchor.current && order.includes(anchor.current) ? anchor.current : to;
    const [a, z] = [order.indexOf(from), order.indexOf(to)].sort((x, y) => x - y);
    return [...order.slice(a, z + 1).filter((id) => id !== to), to];
  };
  const openItem = (item: DriveItem) => (isContainer(item) ? enter(item) : void download(item));

  /**
   * What a row does, as one object that never changes, so a row is drawn again only when what
   * it shows changes: in a folder of thousands, a click redrew every row in it. The handlers
   * read the folder's state as it is when they run.
   */
  const latest = useRef({ rows, picked, pickedSet, run, openItem, rename, moveAll });
  useLayoutEffect(() => {
    latest.current = { rows, picked, pickedSet, run, openItem, rename, moveAll };
  });
  const rowActions = useMemo<DriveRowActions>(
    () => ({
      click: (item, e) => {
        const { picked, pickedSet, run, openItem } = latest.current;
        const id = item.drivewsid;
        // Settings › Open Items (lib/clicks): in Single-Click a plain click opens what it is on.
        const intent = clickIntent(e);
        if (intent === "none") return;
        if (intent === "open") {
          anchor.current = id;
          setPicked([id]);
          openItem(item);
        } else if (e.metaKey || e.ctrlKey) {
          // Command/Ctrl-click: one more, or one fewer, keeping the rest.
          anchor.current = id;
          setPicked(pickedSet.has(id) ? picked.filter((p) => p !== id) : [...picked, id]);
        } else if (e.shiftKey && anchor.current) {
          setPicked(run(id));
        } else {
          anchor.current = id;
          setPicked([id]);
        }
      },
      open: (item) => latest.current.openItem(item),
      menu: (item, at) => {
        const { pickedSet } = latest.current;
        // A right-click on something not selected selects it, as in Finder; on the selection,
        // it is for all of it.
        if (!pickedSet.has(item.drivewsid)) {
          anchor.current = item.drivewsid;
          setPicked([item.drivewsid]);
        }
        setMenu({ item, ...at });
      },
      dragStart: (item, e) => {
        const { rows, pickedSet } = latest.current;
        // Dragging a selected row takes the whole selection with it.
        dragItem.current = pickedSet.has(item.drivewsid) ? rows.filter((r) => pickedSet.has(r.drivewsid)) : [item];
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("application/x-quince-drive", item.drivewsid);
        carryLabel(e, driveName(item), dragItem.current.length);
        setDragFrom(item.drivewsid);
      },
      dragEnd: () => {
        dragItem.current = null;
        setDragFrom(null);
        setDropOn(null);
      },
      dragOver: (item, e) => {
        const moving = dragItem.current;
        if (!moving || item.kind !== "FOLDER" || moving.some((m) => m.drivewsid === item.drivewsid)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        setDropOn((d) => (d === item.drivewsid ? d : item.drivewsid));
      },
      dragLeave: (item) => setDropOn((d) => (d === item.drivewsid ? null : d)),
      drop: (item, e) => {
        e.preventDefault();
        const moving = dragItem.current;
        dragItem.current = null;
        setDropOn(null);
        if (moving && item.kind === "FOLDER" && !moving.some((m) => m.drivewsid === item.drivewsid)) {
          void latest.current.moveAll(moving, item.drivewsid);
        }
      },
      rename: (item, name) => void latest.current.rename(item, name),
      cancelRename: () => setRenaming(null),
    }),
    [],
  );

  // Finder's keys (Ctrl in place of Command): the arrows walk the selection — across and down
  // in Grid — and Shift with them widens it; Return or Ctrl-Down opens, Ctrl-Up goes up a
  // folder, Ctrl-[ and Ctrl-] go back and forward, F2 renames, Ctrl-D duplicates, Ctrl-C and
  // Ctrl-V copy and paste (Ctrl-Alt-V moves), Delete moves to Recently Deleted, Ctrl-A selects
  // all, and Space shows the selected file large, as Quick Look does.
  const keys = useEffectEvent((e: KeyboardEvent) => {
    if (e.defaultPrevented || inTrash || inRecents) return;
    if (renaming || creatingFolder || moving || info) return;
    // Ctrl-F, as Finder's Command-F: to the search field, from anywhere in the folder.
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "f" && !overlayOpen()) {
      e.preventDefault();
      searchRef.current?.focus();
      searchRef.current?.select();
      return;
    }
    // The results are their own rows; the folder's keys would act on rows not shown.
    if (searching) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest?.("input, textarea, select, [contenteditable], .drive-bar, .upload-menu")) return;
    if (!peeking && overlayOpen()) return;
    // Return and Space press a focused button of their own; on a row or nowhere, they are Drive's.
    // A row's ⋯ is a button of its own inside the rows: Return there opens its menu, not the file.
    const ownButton = !!target?.closest?.("button, a[href]") && !target?.closest?.(".drive-row-hit");
    const onRows = !target || target === document.body || (!ownButton && !!target.closest?.(".drive-rows, .drive-peek"));
    const mod = (e.ctrlKey || e.metaKey) && !e.altKey;
    const k = e.key;
    if (peeking && (k === "Escape" || k === " ")) {
      e.preventDefault();
      setPeeking(false);
      return;
    }
    const step = (by: number, to?: number) => {
      if (rows.length === 0) return;
      const at = selected ? rows.findIndex((r) => r.drivewsid === selected) : -1;
      // Home and End go to an end whatever is selected; an arrow with nothing selected starts
      // at the end it points from. (Home with nothing selected used to land on the last row.)
      const index = to ?? (at < 0 ? (by > 0 ? 0 : rows.length - 1) : Math.min(rows.length - 1, Math.max(0, at + by)));
      const next = rows[index].drivewsid;
      if (e.shiftKey && selected) setPicked(run(next));
      else {
        anchor.current = next;
        setPicked([next]);
      }
      showRow(next);
    };
    // Back and Forward: Ctrl-[ and Ctrl-] as Finder's, Alt and the arrows as the desktop's
    // file managers take them. By the key's place as well, for layouts with no bare bracket.
    const back = (mod && (k === "[" || e.code === "BracketLeft")) || (e.altKey && !e.ctrlKey && !e.metaKey && k === "ArrowLeft");
    const ahead = (mod && (k === "]" || e.code === "BracketRight")) || (e.altKey && !e.ctrlKey && !e.metaKey && k === "ArrowRight");
    if (back || ahead) {
      e.preventDefault();
      travel(back ? -1 : 1);
    } else if (mod && (k === "ArrowDown" || k === "o")) {
      if (!primary) return;
      e.preventDefault();
      openItem(primary);
    } else if (mod && k.toLowerCase() === "d" && !e.shiftKey) {
      // Duplicate, as Finder's Command-D: each file chosen, beside itself (folders are not).
      e.preventDefault();
      for (const item of pickedItems) if (!isContainer(item) && !busyIds.has(item.drivewsid)) void duplicate(item);
    } else if (mod && k.toLowerCase() === "c" && !e.shiftKey && pickedItems.length && !window.getSelection()?.toString()) {
      // Copy, as Finder's Command-C: what is chosen, to paste into any folder.
      e.preventDefault();
      void copyItems(pickedItems);
    } else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && (k.toLowerCase() === "v" || (e.altKey && e.code === "KeyV"))) {
      // Paste, as Finder's Command-V; with Alt (Option), moved here instead, as Option-Command-V.
      // By the key's place too with Alt: Option-V on a Mac types "√".
      e.preventDefault();
      setPeeking(false);
      void paste(e.altKey);
    } else if (mod && k === "ArrowUp") {
      e.preventDefault();
      if (trail.length > 1) setTrail((t) => t.slice(0, -1));
    } else if (mod && k.toLowerCase() === "a") {
      e.preventDefault();
      setPicked(rows.map((r) => r.drivewsid));
    } else if (!mod && (k === "ArrowDown" || k === "ArrowUp")) {
      e.preventDefault();
      step((k === "ArrowDown" ? 1 : -1) * across);
    } else if (!mod && grid && (k === "ArrowRight" || k === "ArrowLeft")) {
      e.preventDefault();
      step(k === "ArrowRight" ? 1 : -1);
    } else if (!mod && (k === "Home" || k === "End") && rows.length) {
      e.preventDefault();
      step(0, k === "Home" ? 0 : rows.length - 1);
    } else if (k === "Enter" && !mod && onRows && primary) {
      e.preventDefault();
      setPeeking(false);
      openItem(primary);
    } else if (k === "F2" && primary && pickedItems.length === 1 && !busyIds.has(primary.drivewsid)) {
      e.preventDefault();
      setPeeking(false);
      setRenaming(primary.drivewsid);
    } else if ((k === "Delete" || (mod && k === "Backspace")) && pickedItems.length) {
      e.preventDefault();
      setPeeking(false);
      void removeAll(pickedItems);
    } else if ((k === "ContextMenu" || (k === "F10" && e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey)) && primary) {
      // The menu key, or Shift-F10, as every desktop has them: the selection's own menu, under
      // its row — everything the right-click menu offers (Download among it), by the keys alone.
      e.preventDefault();
      setPeeking(false);
      const hit = listRef.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(primary.drivewsid)}"] .drive-row-hit`);
      const r = hit?.getBoundingClientRect();
      setMenu({ item: primary, x: r ? r.left + 24 : 24, y: r ? r.bottom : 24, alignRight: false });
    } else if (k === " " && !mod && onRows && primary) {
      e.preventDefault();
      setPeeking(true);
    }
  });
  // The mouse's own Back and Forward buttons, as every file manager takes them.
  const sideButton = useEffectEvent((e: MouseEvent) => {
    if (inTrash || inRecents || (e.button !== 3 && e.button !== 4)) return;
    e.preventDefault();
    travel(e.button === 3 ? -1 : 1);
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => keys(e);
    const onMouse = (e: MouseEvent) => sideButton(e);
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
    };
  }, []);
  // Nothing selected, nothing to look at.
  useEffect(() => {
    if (!primary) setPeeking(false);
  }, [primary]);
  // A folder opened starts with nothing selected — except what a search came to show.
  useEffect(() => {
    if (!revealing.current) setPicked([]);
    anchor.current = null;
    setPeeking(false);
  }, [here.id]);

  /**
   * Drive's own sidebar, as Finder's: iCloud Drive, Recents and Recently Deleted, the account
   * and how fresh Drive is at its foot — as every app's window has (ARCHITECTURE.md, Desktop
   * shell).
   */
  const frame = (pane: React.ReactNode) => (
    <div className="dx">
      <aside className="dx-side" aria-label={t("drive.title")}>
        <button className="source-row" aria-current={!inTrash && !inRecents} onClick={() => { setInTrash(false); setInRecents(false); }}>
          <Cloud {...icon("md")} className="dx-glyph" aria-hidden="true" />
          <span className="source-name">{t("drive.icloudDrive")}</span>
        </button>
        <button className="source-row" aria-current={inRecents} onClick={() => { setInTrash(false); setInRecents(true); }}>
          <Clock {...icon("md")} className="dx-glyph" aria-hidden="true" />
          <span className="source-name">{t("drive.recents")}</span>
        </button>
        <button className="source-row" aria-current={inTrash} onClick={() => { setInRecents(false); setInTrash(true); }}>
          <Trash2 {...icon("md")} className="dx-glyph" aria-hidden="true" />
          <span className="source-name">{t("drive.recentlyDeleted")}</span>
        </button>
        <AppFoot />
      </aside>
      <div className="dx-main">{pane}</div>
    </div>
  );
  // What was recovered shows again in the folder it went back to: it was hidden there when it
  // was deleted, and that key alone kept it hidden after it came back.
  const recovered = (ids: string[]) => {
    if (ids.length === 0) return;
    const back = new Set(ids);
    setGone((g) => new Set([...g].filter((k) => ![...back].some((id) => k.endsWith(`:${id}`)))));
    // And the folder behind is read again, quietly, so it is there on leaving Recently Deleted.
    void refresh();
  };
  if (inTrash) return frame(<DriveTrash onClose={() => setInTrash(false)} onRecovered={recovered} />);
  if (inRecents) return frame(<DriveRecents onClose={() => setInRecents(false)} />);

  /** Back up to the enclosing folder (⌘↑), the toolbar's first button, as Finder's back button
   *  sits first; it takes a dragged item into that folder, as the path bar's folders did. */
  const up = trail.length > 1 ? trail[trail.length - 2] : null;
  const upButton = (
    <button
      className={`tool cx-icon${up && dropOn === up.id ? " is-drop" : ""}`}
      aria-label={t("ui.back")}
      title={up ? up.name : t("ui.back")}
      disabled={!up || searching}
      onClick={() => setTrail((x) => x.slice(0, -1))}
      onDragOver={(e) => {
        if (!dragItem.current || !up) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        if (dropOn !== up.id) setDropOn(up.id);
      }}
      onDragLeave={() => setDropOn((d) => (up && d === up.id ? null : d))}
      onDrop={(e) => {
        e.preventDefault();
        const moving = dragItem.current;
        dragItem.current = null;
        setDropOn(null);
        if (moving && up) void moveAll(moving, up.id);
      }}
    >
      <ChevronLeft {...icon("md")} aria-hidden="true" />
    </button>
  );

  return frame(
    <div
      className={`drive${dropping ? " is-dropping" : ""}${searching ? " is-searching" : ""}`}
      // A click on nothing — between or below the rows — selects nothing, as in Finder.
      onClick={(e) => {
        const t = e.target as HTMLElement;
        if (!t.closest("[data-id], button, input, form, a, [role='menu'], .modal-veil, .drive-peek-veil")) setPicked([]);
      }}
      // A right-click on nothing is for the folder itself, as Finder's: a new folder, and Paste
      // when the clipboard holds something to paste — files copied in the file manager, or what
      // was copied here.
      onContextMenu={(e) => {
        const t = e.target as HTMLElement;
        if (t.closest("[data-id], button, input, textarea, form, a, [role='menu'], .drive-bar, .modal-veil, .drive-peek-veil, .upload-tray")) return;
        e.preventDefault();
        setPicked([]);
        const at = { x: e.clientX, y: e.clientY, alignRight: false };
        void api.clipboardRead().then(
          (board) => setSpaceMenu({ ...at, files: board.files.length, other: board.text }),
          () => setSpaceMenu({ ...at, files: 0, other: null }),
        );
      }}
    >
      <header className="pane-head drive-bar">
        {/* The folder's name with what is in it under it, as icloud.com writes them: one block
            whose size never depends on when the count arrives, so the bar is laid out once. Its
            path is not a row above it, which pushed the title and the list down inside a
            folder: the name opens the path as a menu, as a Finder window's title does. */}
        <PaneTitle
          className="drive-title"
          count={
            // How much is in it; its line is kept while it loads, so nothing moves when it comes.
            (() => {
              const said = searching
                ? foundCount === null
                  ? "\u00a0"
                  : t(`drive.item${plural(foundCount)}`, { count: foundCount })
                : loaded
                  ? (() => {
                      const n = rows.length;
                      const items = t(`drive.item${plural(n)}`, { count: n });
                      return available ? t("drive.itemsAvailable", { items, available }) : items;
                    })()
                  : "\u00a0";
              return (
                <span className="drive-count" aria-live="polite" title={said.trim() ? said : undefined}>
                  {said}
                </span>
              );
            })()
          }
        >
          {searching ? (
            t("drive.resultsFor", { query: query.trim() })
          ) : trail.length > 1 ? (
            <button
              className="drive-path"
              aria-haspopup="menu"
              aria-label={t("drive.folderPath")}
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                setPathMenu({ x: r.left, y: r.bottom + 4, alignRight: false });
              }}
            >
              {here.name}
            </button>
          ) : (
            here.name
          )}
        </PaneTitle>
        {pathMenu && (
          <RowMenu
            at={pathMenu}
            onClose={() => setPathMenu(null)}
            entries={trail.slice(0, -1).reverse().map((crumb, back) => ({
              label: crumb.name,
              run: () => setTrail((x) => x.slice(0, x.length - 1 - back)),
            }))}
          />
        )}
        {/* Finder's toolbar: glyphs alone, each named in its tooltip; nothing filled. */}
        <div className="drive-tools">
          <span className="toolbar-group">{upButton}</span>
          <span className="segmented toolbar-group" role="group" aria-label={t("drive.viewAs")}>
            <button className="segment cx-icon" aria-pressed={grid} aria-label={t("drive.grid")} title={t("drive.grid")} onClick={() => chooseView(true)}>
              <LayoutGrid {...icon("md")} aria-hidden="true" />
            </button>
            <button className="segment cx-icon" aria-pressed={!grid} aria-label={t("drive.list")} title={t("drive.list")} onClick={() => chooseView(false)}>
              <List {...icon("md")} aria-hidden="true" />
            </button>
          </span>
          <span className="toolbar-group">
            <button
              className="tool cx-icon"
              aria-label={t("drive.sortBy")}
              title={t("drive.sortBy")}
              aria-haspopup="menu"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                setSortMenu({ x: r.left, y: r.bottom + 4, alignRight: false });
              }}
            >
              <ArrowDownWideNarrow {...icon("md")} aria-hidden="true" />
            </button>
            <button
              className="tool cx-icon"
              aria-label={t("drive.newFolder")}
              title={t("drive.newFolder")}
              onClick={() => setCreatingFolder(true)}
              // While results show, the folder it would go in is out of sight.
              disabled={creatingFolder || searching}
            >
              <ActionGlyph name="newFolder" />
            </button>
            {/* What is selected, saved to Downloads — a file, a folder as its whole tree, or
                several — as icloud.com's toolbar offers it; nothing selected, nothing to save. */}
            <button
              className="tool cx-icon"
              aria-label={t("drive.download")}
              title={pickedItems.length ? t("drive.downloadSelected") : t("drive.selectToDownload")}
              onClick={() => downloadItems(pickedItems)}
              disabled={pickedItems.length === 0 || searching}
            >
              <ActionGlyph name="download" />
            </button>
            <span className="upload-menu-wrap">
              <button
                className="tool cx-icon"
                aria-label={t("drive.upload")}
                title={t("drive.upload")}
                aria-haspopup="menu"
                aria-expanded={uploadMenu}
                onClick={() => setUploadMenu((open) => !open)}
              >
                <ActionGlyph name="upload" />
              </button>
              {uploadMenu && (
                <span
                  className="popover upload-menu"
                  role="menu"
                  onKeyDown={(e) => e.key === "Escape" && setUploadMenu(false)}
                >
                  <button role="menuitem" autoFocus onClick={() => void chooseAndUpload(false)}>
                    {t("drive.files")}
                  </button>
                  <button role="menuitem" onClick={() => void chooseAndUpload(true)}>
                    {t("drive.folderOption")}
                  </button>
                </span>
              )}
            </span>
          </span>
          {sortMenu && (
            <RowMenu
              at={sortMenu}
              onClose={() => setSortMenu(null)}
              entries={SORTS.map((o) => ({ label: t(o.label), checked: sortBy === o.key, run: () => chooseSort(o.key as SortKey) }))}
            />
          )}
          <SearchField
            ref={searchRef}
            inToolbar
            className="drive-search"
            placeholder={t("common.search")}
            aria-label={t("drive.searchAria")}
            value={query}
            onChange={(v) => {
              setQuery(v);
              if (!v.trim()) setFoundCount(null);
            }}
            onClear={() => {
              setQuery("");
              setFoundCount(null);
            }}
            onKeyDown={(e) => {
              if (composing(e)) return;
              if (e.key === "Escape") setQuery("");
            }}
          />
        </div>
      </header>
      {searching && (
        <DriveSearch
          query={query}
          onCount={setFoundCount}
          onShow={(id, within) => {
            setQuery("");
            setFoundCount(null);
            reveal({ screen: "drivews", id, within });
          }}
        />
      )}


      {!grid && (
        // Finder's and icloud.com's column headings: what each column is, and a click to
        // sort by it — the menu above and these are the same choice.
        <div className="drive-row drive-head" role="presentation">
          <span className="drive-row-hit">
            <span />
            {(["name", "kind", "size", "date"] as const).map((key) => (
              <button
                key={key}
                className={`drive-col${sortBy === key ? " is-on" : ""}${key === "name" ? " is-name" : ""}`}
                aria-pressed={sortBy === key}
                title={sortBy === key ? t("drive.reverseOrder") : t("drive.sortByName", { name: t(SORTS.find((o) => o.key === key)?.label ?? "drive.sort.name") })}
                onClick={() => chooseSort(key, true)}
              >
                {t(SORTS.find((o) => o.key === key)?.label ?? "drive.sort.name")}
                {sortBy === key && <span className="drive-col-turn" aria-hidden="true">{reversed ? " ⌃" : " ⌄"}</span>}
              </button>
            ))}
          </span>
          <span className="drive-row-actions" aria-hidden="true" />
        </div>
      )}
      <ul
        ref={listRef}
        className={`drive-rows${grid ? " is-grid" : ""}${listFocused ? " is-focused" : ""}`}
        // Whether the focus is in the list, for the selection's colour (see the CSS on why
        // this is a class and not :focus-within).
        onFocus={() => setListFocused(true)}
        onBlur={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setListFocused(false);
        }}
        aria-label={here.name}
      >
        {pendingHere.map((p) => (
            <li key={p.key} className="drive-row is-busy" aria-busy="true">
              <span className="drive-row-hit">
                <span className="drive-badge" aria-hidden="true">
                  <Spinner small />
                </span>
                <span className="drive-name">{p.name}</span>
                <span className="drive-meta drive-kind" />
                <span className="drive-meta">{p.doing}</span>
                <span className="drive-meta" />
              </span>
            </li>
          ))}
        {creatingFolder && (
          <li>
            <ReturnFocus />
            <form
              className="drive-row drive-row-new"
              onSubmit={(e) => {
                e.preventDefault();
                void createFolder();
              }}
            >
              <span className="drive-badge" aria-hidden="true">
                <FileGlyph kind="FOLDER" extension={null} />
              </span>
              <input
                autoFocus
                value={newFolderName}
                onChange={(e) => setNewFolderName(e.target.value)}
                onBlur={() => void createFolder()}
                onKeyDown={(e) => {
                  // Escape mid-composition only cancels the composition (lib/keys).
                  if (composing(e)) return;
                  if (e.key === "Escape") {
                    e.currentTarget.value = "";
                    setNewFolderName("");
                    setCreatingFolder(false);
                  }
                }}
                placeholder={t("drive.untitledFolder")}
                aria-label={t("drive.newFolderName")}
              />
            </form>
          </li>
        )}

        <DriveRows
          rows={rows}
          parts={parts}
          across={across}
          chosen={chosen}
          busyIds={busyIds}
          menuOn={menu?.item.drivewsid ?? null}
          dropOn={dropOn}
          thumbs={thumbs}
          renaming={renaming}
          actions={rowActions}
        />
      </ul>

      {items.length === 0 && !creatingFolder && !error && (loading || !loaded) && (
        <EmptyState busy>{t("drive.openingFolder", { name: here.name })}</EmptyState>
      )}
      {loaded && !loading && items.length === 0 && !creatingFolder && !error && (
        <EmptyState title={t("empty.noItems")} />
      )}

      {moving && (
        <MoveDialog
          items={moving}
          startingIn={here.id}
          onCancel={() => setMoving(null)}
          onMove={(destinationId) => void moveAll(moving, destinationId)}
        />
      )}

      {confirmSheet}
      {asking && (
        <ConfirmSheet<"keep" | "replace">
          title={asking.items.length === 1
            ? t("drive.alreadyHereOne", { name: driveName(asking.items[0]) })
            : t("drive.alreadyHereMany", { count: asking.items.length })}
          choices={[
            { label: t("drive.keepBoth"), value: "keep", primary: true, focus: true },
            { label: t("drive.replace"), value: "replace", danger: true },
          ]}
          onAnswer={(how) => asking.answer(how)}
          onCancel={() => asking.answer(null)}
        />
      )}

      {menu && (() => {
        // A right-click on the selection is for all of it, as Finder's menu is.
        const many = pickedItems.length > 1 && pickedSet.has(menu.item.drivewsid) ? pickedItems : null;
        return (
          <RowMenu
            at={menu}
            onClose={() => setMenu(null)}
            entries={many ? [
              // Files and folders alike, as one download into Downloads.
              { label: t("drive.downloadCopies", { count: many.length }), run: () => downloadItems(many) },
              ...(many.some(copyable) ? [{ label: t("drive.copy"), run: () => void copyItems(many) }] : []),
              { label: t("drive.moveToFolder"), run: () => setMoving(many) },
              null,
              { label: t("drive.deleteItems", { count: many.length }), danger: true, run: () => void removeAll(many) },
            ] : [
              // Keep on This Computer, as Finder's Keep Downloaded: only where the iCloud Drive
              // folder is up, which is where a kept file lives.
              // With all of it kept, there is no file to keep or let go of on its own.
              ...(kept && !kept.has(DRIVE_ROOT)
                ? [
                    {
                      label: t("drive.keepOnComputer"),
                      checked: kept.has(menu.item.drivewsid),
                      run: () => void keep(menu.item, !kept.has(menu.item.drivewsid)),
                    },
                    null,
                  ]
                : []),
              { label: isContainer(menu.item) ? t("drive.open") : t("drive.downloadCopy"), run: () => openItem(menu.item) },
              // A folder, whole, into Downloads.
              ...(isContainer(menu.item) ? [{ label: t("drive.downloadCopy"), run: () => downloadItems([menu.item]) }] : []),
              { label: t("drive.getInfo"), run: () => setInfo(menu.item) },
              null,
              ...(isContainer(menu.item) ? [] : [{ label: t("drive.duplicate"), run: () => void duplicate(menu.item) }]),
              ...(copyable(menu.item) ? [{ label: t("drive.copy"), run: () => void copyItems([menu.item]) }] : []),
              { label: t("drive.rename"), run: () => setRenaming(menu.item.drivewsid) },
              { label: t("drive.moveToFolder"), run: () => setMoving([menu.item]) },
              null,
              { label: t("drive.delete"), danger: true, run: () => void remove(menu.item) },
            ]}
          />
        );
      })()}

      {spaceMenu && (() => {
        // What Paste would put here: the file manager's files, or what was copied in Drive while
        // nothing else has been copied since (see paste).
        const theirs = spaceMenu.files > 0;
        const ours = !!clip && (clip.text === null || spaceMenu.other === null || spaceMenu.other === clip.text);
        return (
          <RowMenu
            at={spaceMenu}
            onClose={() => setSpaceMenu(null)}
            entries={[
              { label: t("drive.newFolder"), run: () => setCreatingFolder(true) },
              ...(theirs || ours ? [null, { label: t("drive.paste"), run: () => void paste(false) }] : []),
            ]}
          />
        );
      })()}

      {peeking && primary && (
        <QuickLook
          item={primary}
          thumb={thumbs[primary.drivewsid]}
          busy={busyIds.has(primary.drivewsid)}
          onOpen={() => { setPeeking(false); openItem(primary); }}
          onClose={() => setPeeking(false)}
        />
      )}

      {info && (
        <InfoSheet item={info} where={trail.map((c) => c.name).join(" › ")} thumb={thumbs[info.drivewsid]} onClose={() => setInfo(null)} />
      )}

      <div className="trays">
        <DownloadTray />
        <UploadTray store={uploads} onDismiss={dismissUploads} />
      </div>
    </div>
  );
}

type MenuAt = { x: number; y: number; alignRight: boolean };
type DriveRowActions = {
  click: (item: DriveItem, e: React.MouseEvent) => void;
  open: (item: DriveItem) => void;
  menu: (item: DriveItem, at: MenuAt) => void;
  dragStart: (item: DriveItem, e: React.DragEvent) => void;
  dragEnd: () => void;
  dragOver: (item: DriveItem, e: React.DragEvent) => void;
  dragLeave: (item: DriveItem) => void;
  drop: (item: DriveItem, e: React.DragEvent) => void;
  rename: (item: DriveItem, name: string) => void;
  cancelRename: () => void;
};

/** What a folder holds, or a file weighs, in the Size column. */
const sizeText = ({ t, plural }: Words, item: DriveItem) =>
  isContainer(item)
    ? item.childCount === null ? "" : t(`drive.item${plural(item.childCount)}`, { count: item.childCount })
    : fileSize(item.size);

/**
 * The folder's rows. Drawn again only when what they show changes — not when the selection
 * moves: that reaches each row through `chosen` (lib/chosen), so an arrow press in a folder of
 * thousands draws the two rows it moved between, without making every row anew to find them.
 */
const DriveRows = memo(function DriveRows({
  rows, parts, across, chosen, busyIds, menuOn, dropOn, thumbs, renaming, actions,
}: {
  rows: DriveItem[];
  /** The lines drawn and the space held for those not (lib/windowed). */
  parts: Part[];
  /** Rows to a line: the grid's tiles across, or one. */
  across: number;
  chosen: Chosen;
  busyIds: ReadonlySet<string>;
  /** The row whose menu is open. */
  menuOn: string | null;
  dropOn: string | null;
  thumbs: Record<string, string>;
  renaming: string | null;
  actions: DriveRowActions;
}) {
  const drawn: React.ReactNode[] = [];
  for (const part of parts) {
    if ("skip" in part) {
      drawn.push(<li key={part.key} className="list-skip" aria-hidden="true" style={{ height: part.skip }} />);
      continue;
    }
    for (let i = part.from * across; i < Math.min(rows.length, part.to * across); i++) {
      const item = rows[i];
      drawn.push(
        <DriveRow
          key={item.drivewsid}
          item={item}
          line={i % across === 0 ? i / across : undefined}
          place={i + 1}
          of={rows.length}
          busy={busyIds.has(item.drivewsid)}
          chosen={chosen}
          menuOpen={menuOn === item.drivewsid}
          dropTarget={dropOn === item.drivewsid}
          thumb={thumbs[item.drivewsid]}
          renaming={renaming === item.drivewsid}
          actions={actions}
        />,
      );
    }
  }
  return <>{drawn}</>;
});

/**
 * One file or folder. Memoised on what it shows, so in a folder of thousands a click, a key or
 * a menu opening redraws the rows it changes and no others.
 */
const DriveRow = memo(function DriveRow({
  item, line, place, of, busy, chosen, menuOpen, dropTarget, thumb, renaming, actions,
}: {
  item: DriveItem;
  /** Its line's index, on the first row of a line (lib/windowed measures from it). */
  line?: number;
  /** Where it is in the folder, and of how many: the rows not drawn still count (ARIA). */
  place: number;
  of: number;
  busy: boolean;
  chosen: Chosen;
  menuOpen: boolean;
  dropTarget: boolean;
  thumb?: string;
  renaming: boolean;
  actions: DriveRowActions;
}) {
  // Its times in the clock chosen, or this computer's, redrawn when that changes (hourCycle.ts).
  const words = useI18n();
  const { t } = words;
  const selected = useIsChosen(chosen, item.drivewsid);
  const container = isContainer(item);
  if (renaming) {
    return (
      <li data-id={item.drivewsid} data-line={line} aria-posinset={place} aria-setsize={of}>
        <div className="drive-row">
          <ReturnFocus to={() => document.querySelector<HTMLElement>(`.drive-rows [data-id="${CSS.escape(item.drivewsid)}"] .drive-row-hit`)} />
          <span className="drive-badge" aria-hidden="true">
            <FileGlyph kind={item.kind} extension={item.extension} />
          </span>
          <input
            className="drive-rename-input"
            autoFocus
            defaultValue={driveName(item)}
            aria-label={t("drive.renameItem", { name: driveName(item) })}
            // The name without its extension is what is selected, as Finder selects it, so
            // typing keeps ".pdf".
            onFocus={(e) => {
              const field = e.currentTarget;
              const end = item.extension && field.value.endsWith(`.${item.extension}`)
                ? field.value.length - item.extension.length - 1
                : field.value.length;
              field.setSelectionRange(0, end);
            }}
            onBlur={(e) => actions.rename(item, e.target.value)}
            onKeyDown={(e) => {
              // Enter that confirms a candidate isn't the end of the name (lib/keys).
              if (composing(e)) return;
              if (e.key === "Enter") e.currentTarget.blur();
              if (e.key === "Escape") {
                e.currentTarget.value = driveName(item);
                actions.cancelRename();
              }
            }}
          />
        </div>
      </li>
    );
  }
  return (
    <li data-id={item.drivewsid} data-line={line} aria-posinset={place} aria-setsize={of}>
      <div
        className={`drive-row${container ? " is-folder" : ""}${busy ? " is-busy" : ""}${menuOpen ? " is-menu" : ""}${selected ? " is-selected" : ""}${dropTarget ? " is-drop" : ""}`}
        // Dragged onto a folder, an item moves into it — as in Finder and icloud.com.
        draggable={!busy && item.kind !== "APP_LIBRARY"}
        onDragStart={(e) => actions.dragStart(item, e)}
        onDragEnd={actions.dragEnd}
        onDragOver={(e) => actions.dragOver(item, e)}
        onDragLeave={() => actions.dragLeave(item)}
        onDrop={(e) => actions.drop(item, e)}
        onContextMenu={(e) => {
          e.preventDefault();
          if (!busy) actions.menu(item, { x: e.clientX, y: e.clientY, alignRight: false });
        }}
      >
        <button
          className="drive-row-hit"
          // As Finder and icloud.com: a click selects, a double-click opens — a folder goes
          // in, a file is saved to Downloads and shown there. Return opens the selected item
          // too. One click opens only when Settings › Open Items asks for it (lib/clicks), as
          // File Explorer's and Plasma's own setting does.
          aria-pressed={selected}
          onClick={(e) => actions.click(item, e)}
          onDoubleClick={() => doubleClickOpens() && actions.open(item)}
          disabled={busy}
        >
          <span className="drive-badge" aria-hidden="true">
            {busy ? (
              <Spinner small />
            ) : thumb ? (
              // Fetched and decoded only near the view, off the main thread: a folder of
              // 10,000 photos asked for every thumbnail and decoded each as it opened.
              <img className="drive-thumb" src={thumb} alt="" draggable={false} loading="lazy" decoding="async" />
            ) : (
              <FileGlyph kind={item.kind} extension={item.extension} />
            )}
          </span>
          <span className="drive-name">{driveName(item)}</span>
          <span className="drive-meta drive-kind">{kindName(words, item)}</span>
          <span className="drive-meta">{sizeText(words, item)}</span>
          <span className="drive-meta">{modified(words, item.modifiedAt ?? item.createdAt)}</span>
        </button>
        <span className="drive-row-actions">
          <button
            className="icon-button small drive-action"
            aria-label={t("drive.actionsFor", { name: driveName(item) })}
            aria-haspopup="menu"
            title={t("drive.more")}
            disabled={busy}
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              actions.menu(item, { x: r.right, y: r.bottom + 4, alignRight: true });
            }}
          >
            <span aria-hidden="true" className="drive-more">•••</span>
          </button>
        </span>
      </div>
    </li>
  );
});

/**
 * Quick Look, as near as iCloud lets it be without fetching the file: Apple's own picture of
 * it, large, with its name, kind, size and date. Space or Escape closes it; the arrows go on
 * walking the folder behind it and the look follows. Opening it fully is one press away.
 */
function QuickLook({ item, thumb, busy, onOpen, onClose }: {
  item: DriveItem;
  thumb?: string;
  busy: boolean;
  onOpen: () => void;
  onClose: () => void;
}) {
  const words = useI18n();
  const { t } = words;
  const container = isContainer(item);
  const sheet = useRef<HTMLDivElement | null>(null);
  useModalFocus(sheet);
  const facts = [kindName(words, item), sizeText(words, item)].filter(Boolean).join(", ");
  const when = modified(words, item.modifiedAt ?? item.createdAt);
  return (
    <Portal>
      <div className="modal-veil drive-peek-veil" onClick={onClose}>
        <div ref={sheet} className="modal-sheet drive-peek" role="dialog" aria-modal="true" aria-label={t("drive.quickLook", { name: driveName(item) })} onClick={(e) => e.stopPropagation()}>
          <div className={`drive-peek-face${thumb ? " has-thumb" : ""}`} aria-hidden="true">
            {thumb ? <img src={thumb} alt="" draggable={false} /> : <FileGlyph kind={item.kind} extension={item.extension} />}
          </div>
          <p className="drive-peek-name">{driveName(item)}</p>
          <p className="drive-peek-facts">{facts}</p>
          {when && <p className="drive-peek-facts">{t("drive.modifiedOn", { when })}</p>}
          <div className="drive-peek-actions">
            <button className="primary" disabled={busy} onClick={onOpen}>
              {container ? t("drive.open") : busy ? t("drive.downloading") : t("drive.downloadCopy")}
            </button>
            <button className="quiet" onClick={onClose}>{t("drive.close")}</button>
          </div>
        </div>
      </div>
    </Portal>
  );
}

/**
 * Where to move something — a small folder browser of its own, in the same shape Files'
 * own Move sheet takes: breadcrumbs, folders only, a Move button that names where it will
 * land. You cannot navigate into the item being moved, which is what stops the one obvious
 * way to move something inside itself.
 */
function MoveDialog({
  items,
  startingIn,
  onCancel,
  onMove,
}: {
  items: DriveItem[];
  startingIn: string;
  onCancel: () => void;
  onMove: (destinationId: string) => void;
}) {
  const { t } = useI18n();
  const [trail, setTrail] = useState<Crumb[]>([{ id: DRIVE_ROOT, name: t("drive.title") }]);
  const [folders, setFolders] = useState<DriveItem[]>([]);
  const [loading, setLoading] = useState(false);

  const here = trail[trail.length - 1];
  /** What is being moved: none of it can be gone into, which is what stops a folder going inside itself. */
  const moving = useMemo(() => new Set(items.map((i) => i.drivewsid)), [items]);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    api
      .driveSyncFolder(here.id)
      .then(() => api.driveChildren(here.id))
      .then(
        (fresh) => {
          if (!cancelled) {
            setFolders(
              (Array.isArray(fresh) ? fresh : []).filter(
                (i) => isContainer(i) && !moving.has(i.drivewsid)
              )
            );
          }
        },
        () => {
          if (!cancelled) setFolders([]);
        },
      )
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [here.id, moving]);

  const alreadyHere = here.id === startingIn;

  // A sheet is modal: Escape leaves it exactly as Cancel would, and it must not be possible
  // to tab out into the page still open underneath.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onCancel();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onCancel]);

  // JSX autoFocus loses a real race: the click that opened this dialog also gives the
  // trigger button native focus, and that lands after React's own autoFocus handling —
  // so a keyboard user who opened this with Enter stayed on the row behind it, in a dialog
  // that was visually in front but not where their next Tab or Escape would act. Moving
  // focus explicitly, one tick later, wins the race properly.
  const cancelRef = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    const id = window.setTimeout(() => cancelRef.current?.focus(), 0);
    return () => window.clearTimeout(id);
  }, []);
  const sheet = useRef<HTMLDivElement | null>(null);
  useModalFocus(sheet);

  return (
    <Portal>
    <div className="modal-veil" onClick={onCancel}>
      <div
        ref={sheet}
        className="modal-sheet move-sheet"
        role="dialog"
        aria-modal="true"
        aria-label={items.length === 1 ? t("drive.moveOne", { name: driveName(items[0]) }) : t("drive.moveMany", { count: items.length })}
        onClick={(e) => e.stopPropagation()}
      >
        <h2>{items.length === 1 ? t("drive.moveOne", { name: driveName(items[0]) }) : t("drive.moveMany", { count: items.length })}</h2>

        <nav className="crumbs" aria-label={t("drive.destinationFolder")}>
          {trail.map((crumb, i) => (
            <span key={crumb.id}>
              {i > 0 && (
                <span className="crumb-sep" aria-hidden="true">
                  ›
                </span>
              )}
              <button
                className="crumb"
                aria-current={i === trail.length - 1}
                onClick={() => setTrail((t) => t.slice(0, i + 1))}
              >
                {crumb.name}
              </button>
            </span>
          ))}
        </nav>

        <ul className="move-sheet-list">
          {loading && <li className="move-sheet-none">{t("ui.loading")}</li>}
          {!loading && folders.length === 0 && (
            <li className="move-sheet-none">{t("ui.noFoldersHere")}</li>
          )}
          {!loading &&
            folders.map((folder) => (
              <li key={folder.drivewsid}>
                <button
                  className="drive-row-hit move-sheet-row"
                  onClick={() =>
                    setTrail((t) => [...t, { id: folder.drivewsid, name: driveName(folder) }])
                  }
                >
                  <span className="drive-badge" aria-hidden="true">
                    <FileGlyph kind="FOLDER" extension={null} />
                  </span>
                  <span className="drive-name">{driveName(folder)}</span>
                </button>
              </li>
            ))}
        </ul>

        <div className="cal-form-actions">
          <button
            className="primary"
            disabled={alreadyHere}
            onClick={() => onMove(here.id)}
          >
            {t("drive.moveHere")}
          </button>
          <button className="quiet" ref={cancelRef} onClick={onCancel}>
            {t("drive.cancel")}
          </button>
        </div>
      </div>
    </div>
    </Portal>
  );
}
