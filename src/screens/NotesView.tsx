import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import { AppFoot } from "../components/AppFoot";
import { usePending } from "../lib/pending";
import { useErrorToast } from "../components/Toast";
import { useConfirm } from "../components/Confirm";
import { EmptyState } from "../components/EmptyState";
import { SearchField } from "../components/SearchField";
import { PaneTitle } from "../components/PaneTitle";
import { Unsent, Waiting } from "../components/Unsent";
import { useOutbox } from "../lib/outbox";
import { AppWindow, ArrowDownUp, ChevronLeft, ChevronRight, Folder, FolderOpen, FolderPlus, ListChecks, LockKeyhole, LockKeyholeOpen, Paperclip, Pin, PinOff, Share, SquarePen, Trash2, Users } from "lucide-react";
import { icon } from "../components/icon";
import { pickOpen, pickSave } from "../lib/pick";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { invoke } from "@tauri-apps/api/core";
import { DEFAULT_ORDER, editorDate, groupNotes, listDate, mergeEdits, shownFolders, splitTitle, type NoteOrder, type Section } from "./notes/model";
import { api, messageOf, nestFolders, noteMediaSrc, notesLockApi, type Note, type NoteFolder, type UnlockedNote } from "../lib/ipc";
import { LockScreen } from "./notes/LockedNote";
import { fileName, useAttachEnabled } from "./notes/attach";
import { toast } from "../components/Toast";
import { overlayOpen } from "../lib/screen";
import { RowMenu } from "../components/RowMenu";
import { Spinner } from "../components/Spinner";
import { FormattedBody, type Run } from "./notes/Formatted";
import { carryRuns, runsFit, sameFormatting } from "./notes/rich";
import { NoteEditor, PICTURE_KEPT_EVENT, refreshTables, type EditorHandle, type EditorStatus } from "./notes/NoteEditor";
import { FormatPanel } from "./notes/FormatPanel";
import { NotePicture } from "./notes/NotePicture";
import { OPEN_NOTE_EVENT, type NoteLink } from "./notes/links";
import { useReveal } from "../lib/reveal";
import { Arriving } from "../components/EmptyState";
import { useArriving, useRevision } from "../lib/sync";
import { Picker } from "../components/Picker";
import { holdTyping } from "../lib/updates";
import { useClock } from "../lib/when";
import { onFlush } from "../lib/flush";
import { ReturnFocus } from "../lib/focus";
import { composing as imeComposing } from "../lib/keys";
import { keepSame, same } from "../lib/same";
import { useChosen, useIsChosen, type Chosen } from "../lib/chosen";
import { useWindowed } from "../lib/windowed";
import { useArrivals } from "../lib/arrival";
import { foundRanges, queryWords } from "./notes/found";
import { useI18n } from "../lib/i18n";
import { isText, keepPlace, keptPlace } from "../lib/place";
import { useUndoDelete } from "../lib/undo";

const ALL = "__all__";

/**
 * The note this window is for, when it is a note's own window (`?float=<id>`, apps.rs
 * `note_window_open`): that note alone, with its bar — no folders, no list, nothing kept as
 * where Notes was left — and the window closed once the note is gone.
 */
const FLOAT = new URLSearchParams(window.location.search).get("float");

/** This window's label, as Tauri tells each page its own; undefined outside Tauri. */
const thisWindow = () =>
  (window as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__?.metadata?.currentWindow?.label;

/** This window closed, as its close button closes it: the page is asked to write down what is
 *  typed first (lib.rs, `CloseRequested`). Only a note's own window may ask (note-window.json). */
function closeThisWindow() {
  const label = thisWindow();
  if (label) void invoke("plugin:window|close", { label }).catch(() => {});
}

/** A new note's first line set as its title, as Notes sets it, unless it was given a style. */
function titled(text: string, runs: Run[]): Run[] {
  const end = text.indexOf("\n");
  const firstLine = end < 0 ? text.length : end + 1;
  const out: Run[] = [];
  let at = 0;
  for (const r of runs) {
    const from = at;
    at += r.length;
    if (from >= firstLine || r.style !== null) { out.push(r); continue; }
    const inside = Math.min(at, firstLine) - from;
    out.push({ ...r, length: inside, style: 0 });
    if (r.length > inside) out.push({ ...r, length: r.length - inside });
  }
  return out;
}

/** Apple's Recently Deleted, by the record name that is the same in every language. */
const TRASH_FOLDER = "TrashFolder-CloudKit";
/** Apple's own "Notes" folder: it can be neither renamed nor deleted. */
const DEFAULT_FOLDER = "DefaultFolder-CloudKit";

/** A note's title or snippet as words: without the marks where attachments sit (U+FFFC) or
 *  a line breaks (U+2028), which drew as boxes. The backend strips them too; this covers
 *  what was stored before it did. */
const wordsOnly = (text: string) => text.replace(/[\uFFFC\u2028]/g, " ").replace(/\s+/g, " ").trim();

/** The folders whose Pinned notes are folded away, as Notes on iPhone remembers it per folder. */
const PINNED_FOLDED_KEY = "notes.pinnedFolded";
function keptPinnedFolded(): readonly string[] {
  try {
    const kept: unknown = JSON.parse(window.localStorage.getItem(PINNED_FOLDED_KEY) ?? "[]");
    return Array.isArray(kept) ? kept.filter((f): f is string => typeof f === "string") : [];
  } catch {
    return [];
  }
}

const FOLDERS_KEY = "quince.notes.foldersWidth";
const clampFolders = (w: number) => Math.round(Math.max(160, Math.min(420, w)));
function keptFoldersWidth(): number | null {
  try {
    const n = Number(window.localStorage.getItem(FOLDERS_KEY));
    return n > 0 ? clampFolders(n) : null;
  } catch {
    return null;
  }
}
/** Folders closed at their disclosure triangle, kept on this computer as Notes keeps them: a
 *  convenience, so storage lost only opens them again. */
const CLOSED_FOLDERS_KEY = "skykeep.notes.closedFolders";
function keptClosedFolders(): Set<string> {
  try {
    const kept = JSON.parse(localStorage.getItem(CLOSED_FOLDERS_KEY) ?? "[]");
    return new Set(Array.isArray(kept) ? kept.filter((g): g is string => typeof g === "string") : []);
  } catch {
    return new Set();
  }
}
function keepClosedFolders(closed: Set<string>) {
  try {
    localStorage.setItem(CLOSED_FOLDERS_KEY, JSON.stringify([...closed]));
  } catch {
    /* kept for this session only */
  }
}
/** How the list is ordered (View menu), as kept on this computer, or the default. */
function keptOrder(): NoteOrder {
  try {
    const kept = JSON.parse(localStorage.getItem("notes.order") ?? "null");
    if (kept && ["edited", "created", "title"].includes(kept.by) && typeof kept.groupByDate === "boolean") return kept;
  } catch {
    /* the default */
  }
  return DEFAULT_ORDER;
}
function keepOrder(next: NoteOrder) {
  try {
    localStorage.setItem("notes.order", JSON.stringify(next));
  } catch {
    /* kept for this session only */
  }
}
/** The list of notes' width, dragged at its edge: no wider than the folders may be. */
const LIST_KEY = "skykeep.notes.listWidth";
const clampList = (w: number) => Math.round(Math.max(220, Math.min(420, w)));
function keptListWidth(): number | null {
  try {
    const n = Number(window.localStorage.getItem(LIST_KEY));
    return n > 0 ? clampList(n) : null;
  } catch {
    return null;
  }
}
function keepListWidth(w: number) {
  try {
    window.localStorage.setItem(LIST_KEY, String(w));
  } catch {
    /* a width not kept is only a width not kept */
  }
}
function keepFoldersWidth(w: number) {
  try {
    window.localStorage.setItem(FOLDERS_KEY, String(w));
  } catch {
    /* a width not kept is only a width not kept */
  }
}
/** The width that shows every folder's whole name: the widest name's own text, as it would run
 * untruncated, with the row's icon, count and padding around it. The text is measured, not the
 * name's box: the box fills the row, so measuring it answered the column's own width (plus
 * 2 px), which drifted with the moment it was read and grew by 2 px on every double-click. */
function fitFolders(aside: HTMLElement | null): number | null {
  if (!aside) return null;
  let widest = 0;
  const text = document.createRange();
  aside.querySelectorAll<HTMLElement>(".notes-folder").forEach((row) => {
    const name = row.querySelector<HTMLElement>(".notes-folder-name");
    if (!name) return;
    text.selectNodeContents(name);
    const others = row.getBoundingClientRect().width - name.getBoundingClientRect().width;
    widest = Math.max(widest, others + Math.ceil(text.getBoundingClientRect().width));
  });
  if (!widest) return null;
  const pad = parseFloat(getComputedStyle(aside).paddingLeft) + parseFloat(getComputedStyle(aside).paddingRight);
  return clampFolders(widest + pad + 2);
}

/**
 * The list of notes, drawn again only when the notes change. Inline in the screen, every key
 * typed in a note — and every move of the cursor — drew every row again, which in an account
 * of thousands was felt in the typing. The open note is not one of its props either: each row
 * asks `chosen` itself (lib/chosen), so the arrows draw the two rows they move between.
 */
const NoteRows = memo(function NoteRows({
  sections: all,
  pinnedFolded,
  onFoldPinned,
  open,
  chosen,
  rowsRef,
  onPick,
  onMenu,
  found,
  pictures,
}: {
  sections: Section[];
  /** Pinned's notes folded away under its heading. */
  pinnedFolded: boolean;
  /** Folds Pinned away or back; none while searching. */
  onFoldPinned?: () => void;
  /** The open note: its row is drawn wherever the list is scrolled, for the arrows. */
  open: string | null;
  /** The open note, as each row asks it. */
  chosen: Chosen;
  rowsRef: React.MutableRefObject<HTMLDivElement | null>;
  onPick: (note: Note, e: React.MouseEvent) => void;
  /** A row's own menu asked for — a right-click, the menu key or Shift-F10 — and where it opens. */
  onMenu: (note: Note, at: { x: number; y: number }) => void;
  /** The words being searched for, marked where they fall in each row. */
  found: string[];
  /** Each note's first picture kept on this computer, by note (`api.notePictures`). */
  pictures: Record<string, string>;
}) {
  const { t } = useI18n();
  // Pinned's heading folds its notes away, as Notes on iPhone does. It is a button, so it sits
  // over the list box rather than in it (a list box holds only options and their groups), and
  // its notes, folded, are not in the list at all.
  const pinned = onFoldPinned && all[0]?.key === "pinned" ? all[0] : null;
  const sections = useMemo(() => (pinned && pinnedFolded ? all.slice(1) : all), [all, pinned, pinnedFolded]);
  /** Pinned's rows, under the button: no heading among them. */
  const bare = (section: Section) => pinned !== null && section.key === "pinned";
  // Only the rows in view are drawn (lib/windowed): 10,000 notes were 10,000 rows in the page,
  // made, styled and watched on every open. A line is a row, or the first row of a section with
  // its heading above it (the first section's heading has no margin over it: a kind of its own,
  // unless the Pinned button is over it).
  const lines = useMemo(() => {
    const count = sections.reduce((n, s) => n + s.notes.length, 0);
    const kinds = new Uint8Array(count);
    const at = new Map<string, number>();
    const starts: number[] = [];
    let line = 0;
    for (const [k, section] of sections.entries()) {
      starts.push(line);
      const headed = !(pinned && section.key === "pinned");
      if (section.notes.length && headed) kinds[line] = k === 0 && !pinned ? 2 : 1;
      for (const note of section.notes) {
        at.set(note.guid, line);
        line += 1;
      }
    }
    return { kinds, at, starts, count };
  }, [sections, pinned]);
  const openLine = open ? lines.at.get(open) ?? -1 : -1;
  const keep = useMemo(() => [openLine], [openLine]);
  const { parts, span } = useWindowed(rowsRef, { count: lines.count, kinds: lines.kinds, estimate: [52, 82, 80], keep });
  const drawn = useMemo(() => {
    const on = new Uint8Array(lines.count);
    for (const p of parts) if (!("skip" in p)) on.fill(1, p.from, p.to);
    return on;
  }, [parts, lines.count]);
  const out: React.ReactNode[] = [];
  // The height of the sections passed over since the last one drawn, as one spacer.
  let pending = 0;
  for (const [k, section] of sections.entries()) {
    const first = lines.starts[k];
    const count = section.notes.length;
    let any = false;
    for (let i = first; i < first + count; i++) if (drawn[i]) { any = true; break; }
    if (!any) {
      pending += span(first, first + count);
      continue;
    }
    if (pending > 0) out.push(<div key={`skip-before-${section.key}`} className="list-skip" aria-hidden="true" style={{ height: pending }} />);
    pending = 0;
    const rows: React.ReactNode[] = [];
    let gap = 0;
    for (const [i, note] of section.notes.entries()) {
      const n = first + i;
      if (!drawn[n]) {
        gap += span(n, n + 1);
        continue;
      }
      if (gap > 0) rows.push(<div key={`skip-${note.guid}`} className="list-skip" aria-hidden="true" style={{ height: gap }} />);
      gap = 0;
      rows.push(
        <NoteRow
          key={note.guid}
          note={note}
          line={i === 0 && !bare(section) ? undefined : n}
          place={n + 1}
          of={lines.count}
          chosen={chosen}
          picture={pictures[note.guid] ?? null}
          onPick={onPick}
          onMenu={onMenu}
          found={found}
        />,
      );
    }
    if (gap > 0) rows.push(<div key={`skip-end-${section.key}`} className="list-skip" aria-hidden="true" style={{ height: gap }} />);
    out.push(
      <Fragment key={section.key}>
        {drawn[first] && !bare(section) ? (
          <div className="notes-section" aria-hidden="true" data-line={first}>{section.heading}</div>
        ) : null}
        <div role="group" aria-label={section.heading}>{rows}</div>
      </Fragment>,
    );
  }
  if (pending > 0) out.push(<div key="skip-foot" className="list-skip" aria-hidden="true" style={{ height: pending }} />);
  return (
    <div className="note-rows" ref={rowsRef}>
      {pinned && (
        <button
          type="button"
          className="notes-section notes-section-fold"
          aria-expanded={!pinnedFolded}
          onClick={(e) => {
            // Folded with the focus on one of its notes, the focus stays on the heading.
            const at = document.activeElement?.closest<HTMLElement>(".note-row")?.dataset.guid;
            if (!pinnedFolded && pinned.notes.some((n) => n.guid === at)) e.currentTarget.focus();
            onFoldPinned?.();
          }}
        >
          <span className="notes-section-name">{pinned.heading}</span>
          <ChevronRight className="notes-section-chevron" aria-hidden="true" />
        </button>
      )}
      {lines.count > 0 && (
        <div className="note-list" role="listbox" aria-label={t("sidebar.notes")} data-rows="">
          {out}
        </div>
      )}
    </div>
  );
});

/**
 * One note in the list, drawn again only when something it shows changes: its note, whether
 * it is the one open, its picture. Moving the selection with the arrow keys draws the two rows
 * it moved between, not every row in the folder.
 *
 * Each note is one element, the row itself: wrapped in a box of its own, every row was two
 * boxes deep, and the separator had to reach across from one to the next.
 */
const NoteRow = memo(function NoteRow({
  note,
  line,
  place,
  of,
  chosen,
  picture,
  onPick,
  onMenu,
  found,
}: {
  note: Note;
  /** Its line's index, when no heading begins its line (lib/windowed measures from it). */
  line?: number;
  /** Where it is in the list, and of how many: the rows not drawn still count (ARIA). */
  place: number;
  of: number;
  chosen: Chosen;
  picture: string | null;
  onPick: (note: Note, e: React.MouseEvent) => void;
  onMenu: (note: Note, at: { x: number; y: number }) => void;
  found: string[];
}) {
  const selected = useIsChosen(chosen, note.guid);
  const words = useI18n();
  const { t } = words;
  return (
    <button
      className="note-row"
      role="option"
      data-guid={note.guid}
      data-line={line}
      aria-posinset={place}
      aria-setsize={of}
      aria-selected={selected}
      onClick={(e) => onPick(note, e)}
      // Its menu where the pointer is; from the keys, which have no pointer, under the row, as
      // every other list's menu opens here.
      onContextMenu={(e) => {
        e.preventDefault();
        onMenu(note, e.clientX || e.clientY ? { x: e.clientX, y: e.clientY } : under(e.currentTarget));
      }}
      onKeyDown={(e) => {
        if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey)) {
          e.preventDefault();
          onMenu(note, under(e.currentTarget));
        }
      }}
    >
      <span className="note-row-title">
        {note.locked && (
          <LockKeyhole {...icon("sm")} className="note-row-lock" aria-label={t("notes.locked")} />
        )}
        <span className="note-row-name" dir="auto"><Found text={wordsOnly(note.title) || t("notes.newNote")} words={found} /></span>
      </span>
      <span className="note-row-meta">
        <span className="note-row-when">{listDate(words, note.modifiedAt)}</span>
        <span className="note-row-snippet" dir="auto">
          {note.locked ? t("notes.locked") : <Found text={wordsOnly(note.snippet ?? "").slice(0, 120) || t("notes.noAdditionalText")} words={found} />}
        </span>
      </span>
      {/* The note's first picture, small, at the row's end, as Notes on the Mac shows it —
          only one already kept on this computer, so a row never waits on Apple for it. */}
      {picture && <NoteThumb key={picture} id={picture} />}
    </button>
  );
});

/**
 * A note's small picture in the list. It takes the row's end only once it is decoded — never
 * a blank square first, and never a broken one: a picture this computer no longer holds is
 * not shown. It sits inside the row's own height, so a row that gains one never grows; the
 * title and snippet just end sooner, as in Notes.
 */
function NoteThumb({ id }: { id: string }) {
  const [state, setState] = useState<"loading" | "shown" | "gone">("loading");
  if (state === "gone") return null;
  return (
    <img
      className="note-row-thumb"
      src={noteMediaSrc(id, "thumb")}
      alt=""
      draggable={false}
      decoding="async"
      hidden={state !== "shown"}
      onLoad={() => setState("shown")}
      onError={() => setState("gone")}
    />
  );
}

/** Where a row's menu opens when the keys ask for it: just under the row's start. */
function under(el: Element) {
  const r = el.getBoundingClientRect();
  return { x: r.left + 24, y: r.bottom };
}

/** `text` with the searched-for words marked, as Notes marks them in its results. */
function Found({ text, words }: { text: string; words: string[] }) {
  const ranges = words.length ? foundRanges(text, words) : [];
  if (!ranges.length) return <>{text}</>;
  const out: React.ReactNode[] = [];
  let from = 0;
  ranges.forEach(([a, b], i) => {
    if (a > from) out.push(text.slice(from, a));
    out.push(<mark key={i} className="note-found">{text.slice(a, b)}</mark>);
    from = b;
  });
  if (from < text.length) out.push(text.slice(from));
  return <>{out}</>;
}

/** A new note being written, before it is one (see `composing`): where it goes, what is typed
 *  in it and how it is set, and when it was last typed in, for the date over it. */
/**
 * Files into a note at `at`, each on its own: one refused (a folder, a system file, too large)
 * leaves the rest to go in, and is named once at the end. Each goes in after the one before.
 */
async function addFiles(guid: string, paths: string[], at: number, text: string | null) {
  let added = 0;
  const refused: string[] = [];
  for (const path of paths) {
    try {
      const done = await notesLockApi.noteAttachFile(guid, path, at, text);
      text = done.body;
      at = done.offset + 1;
      added += 1;
    } catch (e) {
      refused.push(messageOf(e));
    }
  }
  return { added, refused };
}

/** `fn` run now, a throw in it becoming the promise's failure as one inside `try` would. */
function begin<T>(fn: () => Promise<T>): Promise<T> {
  return new Promise<T>((resolve) => resolve(fn()));
}

/** For a value read only as the screen draws: nothing to listen to. */
const unheard = () => () => {};

type Composing = { folderGuid: string | null; body: string; runs: Run[] | null; at: number };

export function NotesView() {
  const words = useI18n();
  const { t } = words;
  // The folders' column: as wide as it was left, or — the first time — as wide as the longest
  // folder name needs, within reason.
  const notesRef = useRef<HTMLDivElement | null>(null);
  const foldersRef = useRef<HTMLElement | null>(null);
  const [foldersWidth, setFoldersWidth] = useState<number | null>(keptFoldersWidth);
  const [listWidth, setListWidth] = useState<number | null>(keptListWidth);

  const [folders, setFolders] = useState<NoteFolder[]>([]);
  const kept = useRef(foldersWidth !== null);
  useLayoutEffect(() => {
    if (kept.current) return;
    const aside = foldersRef.current;
    const fit = fitFolders(aside);
    // The column as every app's sidebar is (--source-w), wider only for a name that needs it,
    // and never more than a third of a wide window.
    const base = aside ? parseFloat(getComputedStyle(aside).getPropertyValue("--source-w")) || 0 : 0;
    setFoldersWidth(fit && fit > base ? Math.min(fit, 320) : null);
  }, [folders]);
  /** Folders closed at their disclosure triangle (see `shownFolders`). */
  const [closedFolders, setClosedFolders] = useState<Set<string>>(keptClosedFolders);
  const [folderMenu, setFolderMenu] = useState<{ folder: NoteFolder; x: number; y: number; alignRight: boolean } | null>(null);
  // How the list is ordered (View menu), kept on this computer: a convenience, so a storage
  // that is missing or full only means the default order.
  const [listOrder, setListOrder] = useState<NoteOrder>(keptOrder);
  const orderBy = (next: NoteOrder) => {
    setListOrder(next);
    keepOrder(next);
  };
  const [viewMenu, setViewMenu] = useState<{ x: number; y: number; alignRight: boolean } | null>(null);
  /** A note's own menu, from its row in the list: Pin, Move to Folder and Delete, as the bar has them. */
  const [noteMenu, setNoteMenu] = useState<{ guid: string; x: number; y: number; alignRight: boolean } | null>(null);
  const [renamingFolder, setRenamingFolder] = useState<string | null>(null);
  /** Where Notes was left (lib/place): that folder, and that note open in it, once both are
   *  known to still be there. Read once; null once settled, either way. */
  const [leftAt] = useState(() => (FLOAT ? null : keptPlace("notes", isText)));
  const left = useRef(leftAt);
  const [folder, setFolder] = useState<string>(leftAt?.container ?? ALL);
  /** The folder shown is someone else's, shared with this account: nothing is made in it here. */
  const sharedFolder = folders.some((f) => f.guid === folder && f.sharedBy != null);
  const [notes, setNotes] = useState<Note[]>([]);
  // The list as shown, worked out again when the notes, the order or the day change ("Today" and
  // "Yesterday" move at midnight, desktop audit M4). The order the rows are in is read off the
  // list once and kept: Up and Down, and the note opened after a delete, walk it rather than
  // a sort with a collator over every note on each press (desktop audit H7).
  const now = useClock();
  const sections = useMemo(() => groupNotes(words, notes, new Date(now), listOrder), [words, notes, listOrder, now]);
  const [openGuid, setOpenGuid] = useState<string | null>(FLOAT);
  /** `openGuid` as last drawn, for work that finishes later — a save landing — to tell whether
   *  the note it was for is still the one on screen. */
  const openGuidRef = useRef(openGuid);
  useLayoutEffect(() => {
    openGuidRef.current = openGuid;
  });
  /**
   * In a narrow window only one column shows, as on iPhone: the list, or — once a note is
   * picked or begun — that note, with a way back. A wide window shows both and ignores this.
   */
  const [detail, setDetail] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useErrorToast(error, () => setError(null));
  const [confirm, confirmSheet] = useConfirm();
  /** Moves with every pass that changed notes: the screen reads again, and an edit waiting goes. */
  const revision = useRevision("notes");
  const arriving = useArriving("notes");
  // Tables on screen keep up with a phone's edits, as the note's text does.
  useEffect(() => {
    if (revision) refreshTables();
  }, [revision]);
  /**
   * The body being typed, held apart from the note until it is saved — with the note it was
   * typed in. Only that note's editor ever shows it: held bare, the text typed in one note was
   * still the draft for the first frame of the next, and a note read ahead opened in that very
   * frame — its editor made with the other note's words, which the next key then saved over it.
   */
  const [drafted, setDrafted] = useState<{ guid: string; text: string } | null>(null);
  const draft = drafted !== null && drafted.guid === openGuid ? drafted.text : null;
  /** `draft`, for effects that read it without re-running on every keystroke. */
  const draftRef = useRef<string | null>(null);
  useLayoutEffect(() => {
    draftRef.current = draft;
  });
  /** Counts every change made in the editor, formatting as much as text. */
  const [edits, setEdits] = useState(0);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);

  /** What is typed in the search field. While it holds anything, the list is the results. */
  const [query, setQuery] = useState("");
  const searching = query.trim().length > 0;
  // Pinned folded away under its heading in this folder (never while searching: a match there
  // would be hidden). Its notes leave the arrows' order too.
  const [pinnedFoldedIn, setPinnedFoldedIn] = useState<readonly string[]>(keptPinnedFolded);
  const pinnedFolded = !searching && pinnedFoldedIn.includes(folder);
  const foldPinned = useCallback(() => {
    setPinnedFoldedIn((was) => {
      const next = was.includes(folder) ? was.filter((f) => f !== folder) : [...was, folder];
      try {
        window.localStorage.setItem(PINNED_FOLDED_KEY, JSON.stringify(next));
      } catch {
        // Not kept past this window: it still folds now.
      }
      return next;
    });
  }, [folder]);
  const shownOrder = useMemo(
    () => sections.flatMap((g) => (pinnedFolded && g.key === "pinned" ? [] : g.notes.map((n) => n.guid))),
    [sections, pinnedFolded],
  );
  /**
   * Where a search looks: every folder, as Notes' search does (Ctrl+Shift+F), or only the
   * folder in front (Ctrl+F). Means nothing in All iCloud, which is every folder already.
   */
  const [scope, setScope] = useState<"all" | "folder">("all");
  const scoped = searching && scope === "folder" && folder !== ALL;
  /**
   * What the library is asked for: the search once typing pauses (120 ms, as Reminders and
   * Calendar wait), and never a word an input method is still composing. Each key, each IME
   * update among them, ran a full-text search with the folders and counts, and opened the first
   * result (desktop audit H8). Clearing the field is at once.
   */
  const [settled, setSettled] = useState("");
  const imeOn = useRef(false);
  const [imeDone, setImeDone] = useState(0);
  useEffect(() => {
    if (!query.trim()) return setSettled("");
    if (imeOn.current) return undefined;
    const timer = window.setTimeout(() => setSettled(query), 120);
    return () => window.clearTimeout(timer);
  }, [query, imeDone]);
  const sought = searching ? settled : "";
  const seeking = sought.trim().length > 0;
  const searchRef = useRef<HTMLInputElement | null>(null);
  const rowsRef = useRef<HTMLDivElement | null>(null);

  /** Notes outside Recently Deleted, and how many each folder holds. */
  const [counts, setCounts] = useState<{ all: number; per: Map<string, number> }>({
    all: 0,
    per: new Map(),
  });

  const { hold, over } = usePending<Note>();
  /** Edits kept here and not yet at Apple, and any Apple turned down. */
  const outbox = useOutbox("notes");
  /** Each read is numbered: one overtaken by a later one (a key typed since) never draws. */
  const reads = useRef(0);
  const read = useCallback(async () => {
    const mine = ++reads.current;
    api
      .noteCounts()
      .then(([all, per]) => setCounts({ all, per: new Map(per) }))
      .catch(() => {
        // Counts are a courtesy; the list is what matters.
      });
    const [found, list] = await Promise.all([
      api.noteFolders(),
      // Search reaches every folder, as Apple's does — a note is found wherever it is filed.
      FLOAT
        ? api.noteRow(FLOAT).then((note) => {
            // Gone from the library (deleted for good, here or on another device): a note's
            // own window has nothing left to show.
            if (note === null) closeThisWindow();
            return note ? [note] : [];
          })
        : seeking
        ? api.notesSearch(sought).then((found) =>
            scoped && Array.isArray(found) ? found.filter((n) => n.folderGuid === folder) : found)
        : api.notesIn(folder === ALL ? null : folder),
    ]);
    if (mine !== reads.current) return;
    // The folder Notes was left in, deleted since: All instead, read again by its own change
    // rather than drawn as an empty folder no row in the sidebar is marked for.
    const gone = (Array.isArray(found) ? found : []).every((f) => f.guid !== folder);
    if (left.current?.container === folder && folder !== ALL && folder !== TRASH_FOLDER && gone) {
      left.current = { container: ALL, item: left.current.item };
      setFolders(Array.isArray(found) ? found : []);
      setFolder(ALL);
      return;
    }
    setFolders(Array.isArray(found) ? found : []);
    // Each note unchanged keeps its row as it was (lib/same).
    setNotes((was) => keepSame(was, over(Array.isArray(list) ? list : []), (n) => n.guid));
    setLoaded(true);
  }, [folder, sought, seeking, scoped, over]);

  // Reads the library and nothing else. `revision` ticks when a refresh finishes, whether
  // someone pressed for it or the timer came round, and that is the screen's whole
  // relationship with the network.
  useEffect(() => {
    let cancelled = false;
    read().catch((e) => {
      if (!cancelled) {
        // Not `loaded`: what could not be read is not said to be empty.
        setError(messageOf(e));
      }
    });
    return () => {
      cancelled = true;
    };
    // `outbox.tick`: an edit sent, or turned down, changes what the library holds.
  }, [read, revision, outbox.tick]);

  /**
   * Each note's first picture this computer already holds, for the small picture at the end of
   * its row. Asked again when the library moves and when a note draws a picture (and so keeps
   * it) — a burst of pictures in one note is one ask — and kept as it was when nothing changed,
   * so no row is drawn again for it.
   */
  const [pictures, setPictures] = useState<Record<string, string>>({});
  const picturesRef = useRef(pictures);
  useLayoutEffect(() => {
    picturesRef.current = pictures;
  });
  useEffect(() => {
    let live = true;
    let timer: number | undefined;
    const ask = () => {
      api.notePictures().then(
        (found) => live && found && setPictures((was) => (same(was, found) ? was : found)),
        () => {
          // Only the small pictures are missing; the list itself is unaffected.
        },
      );
    };
    const kept = () => {
      // A picture drawn in a note whose row already shows one changes nothing in the list:
      // every load fired this, cached pictures included, and each asked the library to scan
      // every note's runs again (desktop audit H8). A picture added to a note is an edit,
      // which asks again by itself.
      const shown = openGuidRef.current;
      if (shown && picturesRef.current[shown]) return;
      window.clearTimeout(timer);
      timer = window.setTimeout(ask, 120);
    };
    ask();
    window.addEventListener(PICTURE_KEPT_EVENT, kept);
    return () => {
      live = false;
      window.clearTimeout(timer);
      window.removeEventListener(PICTURE_KEPT_EVENT, kept);
    };
  }, [revision, outbox.tick]);

  /**
   * Every write goes to Apple first and the library is re-read after, so nothing on screen
   * is a guess about what was stored.
   */
  /**
   * A pin, a move, a delete shows the moment it is asked for, as on the phone; then it goes
   * to Apple and the list is re-read. A refusal re-reads, which puts the note back, and says
   * why.
   */
  // The read for what is on screen now, not when the write began: `read` closes over the
  // folder and search, and a write's read after its await used the old ones. Moving to another
  // folder while a pin was on its way drew the old folder's notes over the new (audit H3).
  const readNow = useRef(read);
  useLayoutEffect(() => {
    readNow.current = read;
  });
  const write = useCallback(
    async (run: () => Promise<void>, predict?: (rows: Note[]) => Note[]) => {
      setBusy(true);
      setError(null);
      if (predict) setNotes((rows) => predict(rows));
      // Kept over any refresh until Apple has it; let go before the read that confirms it.
      const release = predict ? hold(predict) : () => {};
      const done = await begin(run)
        .then(() => {
          release();
          return readNow.current();
        })
        .then(
          () => true,
          (e) => {
            release();
            setError(messageOf(e));
            readNow.current().catch(() => {});
            return false;
          },
        );
      setBusy(false);
      return done;
    },
    [hold]
  );

  /** Mirrors `composing` for effects that must not re-run when it changes. */
  const composingRef = useRef<Composing | null>(null);

  // Keep a note open across refreshes where possible; fall back to the first — but never
  // while a new note is being written, which has nothing open behind it on purpose.
  useEffect(() => {
    if (FLOAT || composingRef.current) return;
    // The note Notes was left on, the first time the notes are in.
    const wanted = loaded && left.current ? left.current.item : null;
    if (loaded) left.current = null;
    if (notes.length === 0) return setOpenGuid(null);
    setOpenGuid((current) =>
      current && notes.some((n) => n.guid === current)
        ? current
        : wanted && notes.some((n) => n.guid === wanted) ? wanted : notes[0].guid
    );
  }, [notes, loaded]);

  // Where Notes is now, kept for the next time it opens — once where it was left is settled,
  // so the moments before the library answers never stand in for it.
  useEffect(() => {
    if (FLOAT || !loaded || left.current) return;
    keepPlace("notes", { container: folder, item: openGuid });
  }, [loaded, folder, openGuid]);

  // A link to another note, followed: that note opened — from All iCloud when the folder in
  // front does not hold it — or, when it is not in this account's notes, said so.
  const following = useRef<string | null>(null);
  // The section a link names, for the note it is in: a new one each time a link is followed.
  const [section, setSection] = useState<{ note: string; id: string } | null>(null);
  const follow = (guid: string, to: string | null = null) => {
    setSection(to ? { note: guid, id: to } : null);
    if (notes.some((n) => n.guid === guid)) {
      setOpenGuid(guid);
      setDetail(true);
      return;
    }
    following.current = guid;
    if (folder !== ALL) setFolder(ALL);
    else void read();
  };
  const followRef = useRef(follow);
  useLayoutEffect(() => {
    followRef.current = follow;
  });
  useEffect(() => {
    const on = (e: Event) => {
      const { note, section: to } = (e as CustomEvent<NoteLink>).detail;
      followRef.current(note, to);
    };
    window.addEventListener(OPEN_NOTE_EVENT, on);
    return () => window.removeEventListener(OPEN_NOTE_EVENT, on);
  }, []);
  // A note found by the search across everything: opened as a link to it opens it.
  useReveal("notes", (r) => followRef.current(r.id));
  useEffect(() => {
    const guid = following.current;
    if (!guid || folder !== ALL || notes.length === 0) return;
    following.current = null;
    if (notes.some((n) => n.guid === guid)) {
      setOpenGuid(guid);
      setDetail(true);
    } else {
      setError(t("notes.notFound"));
    }
  }, [notes, folder, t]);

  const open = useMemo(
    () => notes.find((n) => n.guid === openGuid) ?? null,
    [notes, openGuid]
  );

  // A different note means a different draft. Switching away from unsaved typing would
  // otherwise carry it into the next note and save it over that one.
  //
  // Except for the note just created from what is being typed: that is the same note, and
  // what was typed while it was being created is still to be saved onto it.
  const adopting = useRef<string | null>(null);
  useEffect(() => {
    if (adopting.current !== null && adopting.current === openGuid) {
      adopting.current = null;
      return;
    }
    setDrafted((d) => (d !== null && d.guid === openGuid ? d : null));
    setSaved(false);
  }, [openGuid]);

  /**
   * The open note's text, fetched on its own.
   *
   * A listed note carries no body, so this is the only thing that knows what the note says —
   * and until it arrives nothing may be edited or saved. An editor showing an empty box over
   * a note whose text had not loaded yet would write that emptiness back the moment anyone
   * touched it, which is the worst thing this app could do.
   *
   * Kept beside the guid it belongs to, so a slow fetch for one note can never be mistaken
   * for the body of the next one opened.
   */
  const [loadedBody, setLoadedBody] = useState<{ guid: string; text: string } | null>(null);

  /** How the open note is set, from Apple's attribute runs, read with its body. */
  const [loadedRuns, setLoadedRuns] = useState<{ guid: string; runs: Run[] } | null>(null);
  const loadedRunsRef = useRef(loadedRuns);
  useLayoutEffect(() => {
    loadedRunsRef.current = loadedRuns;
  });
  /** The line the cursor is in and its marks, for the toolbar to show as on. */
  const [status, setStatus] = useState<EditorStatus | null>(null);
  const [formatAt, setFormatAt] = useState<{ x: number; y: number } | null>(null)

  /**
   * Saving is not something anyone should have to remember.
   *
   * Apple's Notes has no save button because a note is not a document you commit — it is
   * just there, and what you typed is what it says. Typing schedules a save; leaving the
   * note or the field takes it immediately, so nothing is ever waiting on a timer when you
   * walk away.
   */
  const pending = useRef<{ guid: string; body: string; runs: Run[] | null } | null>(null);
  /**
   * Edits the library couldn't take (a full disk, a locked file), by their note, with what each
   * was typed over. Kept until it can: shown when its note is opened again, and tried again with
   * every sync and save. One slot held them all, and typing in another note dropped the first.
   */
  const refused = useRef(new Map<string, { body: string; runs: Run[] | null; from: string | null; fromRuns: Run[] | null }>());
  const flushAgain = useRef<() => unknown>(() => {});
  /** How many there are, for an update's restart to wait on (`holdTyping`). */
  const [heldBack, setHeldBack] = useState(0);
  /**
   * The text Apple last confirmed for the open note: what an edit began from. Sent with each
   * save, so the save can tell an edit made on another device since and keep both.
   */
  const base = useRef<{ guid: string; text: string; runs?: Run[] | null } | null>(null);
  /** Apple's copy of the open note last taken into the editor (the effect that takes it in,
   *  below): a save, a keystroke or a re-render is never a reason to put an older text back. */
  const adopted = useRef<string | null>(null);
  /** The note whose read just came back with no text in the library. */
  const [noText, setNoText] = useState<string | null>(null);

  /**
   * The notes beside the open one, read ahead — text and formatting — so stepping to one with
   * the arrow keys draws it in the same frame, rather than a frame of "Opening…" and then the
   * note. Only ever what the library holds after every save so far (read behind them), let go
   * of whenever the library changes, and a note typed into is never taken from here.
   */
  const ahead = useRef(new Map<string, { text: string; runs: Run[] }>());
  /** Moves each time the library changes, so a read ahead begun before it is not kept. */
  const aheadAt = useRef(0);
  useEffect(() => {
    ahead.current.clear();
    aheadAt.current += 1;
  }, [revision, outbox.tick]);

  // The words and their formatting are read together and arrive together: read one after the
  // other, the note was drawn plain and then again formatted — a flash on every note opened.
  useEffect(() => {
    setFormatAt(null);
    if (!openGuid) {
      setLoadedBody(null);
      setLoadedRuns(null);
      return undefined;
    }
    let cancelled = false;
    setLoadedBody((current) => (current?.guid === openGuid ? current : null));
    Promise.all([
      api.noteBody(openGuid),
      // Unreadable formatting still opens the note — as text only (formatSafe stays false),
      // which saves the words and leaves Apple's formatting as it is.
      api.noteRuns(openGuid).then((runs) => (Array.isArray(runs) ? runs : []), () => null),
    ])
      .then(([read, readRuns]) => {
        if (cancelled) return;
        // Typed here and not taken by the library yet: that, not what the library still holds.
        const mine = refused.current.get(openGuid);
        const text = mine ? mine.body : read;
        const runs = mine ? (mine.runs ?? readRuns) : readRuns;
        setLoadedRuns((cur) => (runs !== null ? { guid: openGuid, runs } : cur?.guid === openGuid ? cur : { guid: openGuid, runs: [] }));
        // The library holds no text for it: not yet arrived, or a note Skykeep can't read.
        // Said as such, never an "Opening…" that never ends; the next read after a sync
        // replaces it the moment the text is there.
        setNoText(text === null ? openGuid : null);
        if (text === null) return;
        // Never over what is being typed. A refresh follows every save, and adopting its
        // answer under someone's cursor is how a half-saved note replaced a whole one. Typing
        // already kept, with nothing new since, is not being typed: what Apple made of it —
        // merged with another device's edit, once sent — is taken in.
        setDrafted((d) => {
          const typing = d !== null && d.guid === openGuid ? d.text : null;
          const settled = typing !== null && !pending.current && base.current?.guid === openGuid && typing === base.current.text;
          if (typing === null || settled) setLoadedBody({ guid: openGuid, text });
          return d;
        });
      })
      .catch((e) => {
        if (!cancelled) setError(messageOf(e));
      });
    return () => {
      cancelled = true;
    };
  }, [openGuid, revision, outbox.tick]);


  /** What the open note says, or null while that is still unknown. Read ahead, it is known at
   *  once (`ahead`) — until its own read lands. */
  const bodyIn = open !== null && loadedBody?.guid === open.guid;
  // Never for a note with an edit still waiting to go: only its own read says what it holds.
  // The read-ahead and the edit waiting live outside React's state: read as they stand
  // whenever the screen draws, and a read ahead landing draws nothing by itself.
  const early = useSyncExternalStore(
    unheard,
    () => (open && !bodyIn && pending.current?.guid !== open.guid ? ahead.current.get(open.guid) : undefined),
  );
  const body = bodyIn ? loadedBody!.text : (early?.text ?? null);
  const runs = bodyIn ? (loadedRuns?.guid === open!.guid ? loadedRuns.runs : null) : (early?.runs ?? null);
  /**
   * Whether this note's formatting can be written from the editor: only when the runs read
   * describe the text exactly. Otherwise the editor shows it plain and saves the text alone,
   * which keeps Apple's formatting where it is — never a plain copy written over it.
   */
  const formatSafe = body !== null && runsFit(body, runs);
  /** The editor, to hand it what Apple holds and to run the toolbar's commands. */
  const editorRef = useRef<EditorHandle | null>(null);
  /** A new note's id once it is made, so the editor it was typed in stays the one shown. */
  const [adoptedKey, setAdoptedKey] = useState<string | null>(null);
  /** Which New Note this is: each gets an editor of its own, so a second New Note can never
   *  start out holding the first one's text (and save it again as a copy). */
  const [composeSeq, setComposeSeq] = useState(0);
  /** The formatting on screen now, beside `draft` — the text on screen now. */
  const draftRuns = useRef<Run[] | null>(null);

  const dirty = draft !== null && body !== null && draft !== body;

  /** One save at a time: a second, started while the first was out, could land last with
   *  older text. Saves chain behind this. */
  const inFlight = useRef<Promise<void>>(Promise.resolve());

  const flush = useCallback(() => {
    const run = inFlight.current.then(async () => {
      const waiting = refused.current.entries().next().value;
      const next = pending.current ?? (waiting ? { guid: waiting[0], body: waiting[1].body, runs: waiting[1].runs } : null);
      if (!next) return;
      pending.current = null;
      // Typed over what its first refused save was typed over, which the library still holds.
      const before = refused.current.get(next.guid);
      const from = before ? before.from : base.current?.guid === next.guid ? base.current.text : null;
      const fromRuns = before ? before.fromRuns : base.current?.guid === next.guid ? (base.current.runs ?? null) : null;
      // Straight to the library, which keeps it and sends it behind (the outbox): no controls
      // made busy and no list read again for it — every pause in typing did both, and the next
      // save waited behind that read. The outbox's own word, when it has sent it, reads again.
      setError(null);
      // A read ahead begun before this save lands is not what the note will say: let go.
      aheadAt.current += 1;
      const toRuns = next.runs ? fromRuns : null;
      const saved: string | null = await begin(() => api.noteSave(next.guid, next.body, from, next.runs, toRuns)).catch((e) => {
        setError(messageOf(e));
        return null;
      });
      if (saved === null) {
        // Not kept: held for its own note, to go with the next pause, the next sync or leaving
        // the note — never dropped, whatever is typed in another meanwhile.
        refused.current.set(next.guid, { body: next.body, runs: next.runs, from, fromRuns });
        setHeldBack(refused.current.size);
        ahead.current.delete(next.guid);
        return;
      }
      if (refused.current.delete(next.guid)) setHeldBack(refused.current.size);
      // It takes them again: the next one held goes now.
      if (refused.current.size) window.setTimeout(() => void flushAgain.current(), 0);
      const kept: string = saved;
      // Read ahead before this save, it is not what the note says now.
      ahead.current.delete(next.guid);
      aheadAt.current += 1;
      // Its row says what the library now says of it — title, preview, time edited — read
      // back rather than worked out here: the library keeps the title Apple holds while the
      // title line is untouched, and moves the time on only when something really changed. A
      // copy of those rules here had drifted from them, retitling notes and moving them.
      const row = await api.noteRow(next.guid).catch(() => null);
      if (row) {
        setNotes((rows) => {
          const at = rows.findIndex((n) => n.guid === row.guid);
          if (at < 0) return rows;
          const was = rows[at];
          if (was.title === row.title && was.snippet === row.snippet && was.modifiedAt === row.modifiedAt) return rows;
          const out = rows.slice();
          out[at] = { ...was, title: row.title, snippet: row.snippet, modifiedAt: row.modifiedAt };
          return out;
        });
      }
      const keptRuns = next.runs ? (kept === next.body ? next.runs : carryRuns(next.body, next.runs, kept)) : null;
      // Left since: the library has it, and the note now open is another's — nothing on screen
      // is this note's to update. Laid over the open note, its text became that note's.
      if (openGuidRef.current !== next.guid) {
        if (base.current?.guid === next.guid) base.current = null;
        return;
      }
      base.current = { guid: next.guid, text: kept, runs: keptRuns };
      setSaved(true);
      // What Apple now holds becomes what this note reads, text and formatting together, so
      // what is on screen and what was saved agree without a refresh.
      adopted.current = `${next.guid}\u0000${kept}\u0000${JSON.stringify(keptRuns ?? (loadedRunsRef.current?.guid === next.guid ? loadedRunsRef.current.runs : null))}`;
      setLoadedBody({ guid: next.guid, text: kept });
      if (keptRuns) setLoadedRuns({ guid: next.guid, runs: keptRuns });
      // Apple holds `kept` — ours, or ours with another device's edit combined. What is on
      // screen takes it in: unchanged if nothing was typed since, combined if something was.
      // The draft is never handed back to the library's copy, which can lag a save, and was
      // how a five-line note once became a single letter.
      if (kept !== next.body) {
        setDrafted((d) => {
          const now = d !== null && d.guid === next.guid ? d.text : next.body;
          const merged = now === next.body ? kept : (mergeEdits(next.body, now, kept) ?? now);
          if (merged !== now) {
            // Another device's words, taken into the editor with the formatting moved along.
            const laid = draftRuns.current ? carryRuns(now, draftRuns.current, merged) : null;
            draftRuns.current = laid;
            editorRef.current?.replace(merged, laid);
            if (merged !== kept) pending.current = { guid: next.guid, body: merged, runs: next.runs ? laid : null };
          }
          return { guid: next.guid, text: merged };
        });
      }
    });
    inFlight.current = run.catch(() => {});
    return run;
  }, []);

  useLayoutEffect(() => {
    flushAgain.current = flush;
  }, [flush]);

  // An edit that could not be sent goes again when a sync has just succeeded — Apple is
  // reachable — rather than waiting for more typing.
  useEffect(() => {
    if (pending.current || refused.current.size) void flush();
  }, [revision, flush]);

  const type = useCallback(
    (typed: string, typedRuns: Run[]) => {
      // Nothing may be typed into a note whose text has not arrived.
      if (!open || body === null) return;
      // The first keystroke in a note marks what it read as the base of the edit.
      if (base.current?.guid !== open.guid) base.current = { guid: open.guid, text: body, runs: formatSafe ? runs : null };
      draftRuns.current = typedRuns;
      ahead.current.delete(open.guid);
      setDrafted({ guid: open.guid, text: typed });
      setEdits((n) => n + 1);
      setSaved(false);
      // Compared only when the text is back to what Apple holds — never on an ordinary key,
      // which in a long note would be a second walk of the whole thing per keystroke. The
      // formatting is compared as formatting, not as runs: Apple's come in pieces where the
      // editor's are merged, and that difference alone queued a save of a note only opened.
      const unchanged = typed === body && (!formatSafe || sameFormatting(typed, typedRuns, runs));
      pending.current = unchanged ? null : { guid: open.guid, body: typed, runs: formatSafe ? typedRuns : null };
    },
    [open, body, runs, formatSafe]
  );

  // A pause in typing is the signal. Long enough not to write on every keystroke, short
  // enough that closing the window a second later has already saved.
  useEffect(() => {
    if (!pending.current) return undefined;
    const timer = window.setTimeout(() => void flush(), 900);
    return () => window.clearTimeout(timer);
    // `edits` as well as the text: a change of style alone leaves the text as it was.
  }, [draft, edits, flush]);

  // Leaving the note takes whatever is outstanding with it, before the draft is cleared; the
  // next note's edit begins from what that note reads, never from this one's.
  // Only the note being left loses its base. Compared with the note now open instead, this
  // closure's `openGuid` is the old one: a new note made from a draft (null → its guid) had
  // its base wiped the moment it became real, and the next save merged from a lagging copy —
  // which wrote the whole text again on every save.
  useEffect(() => {
    const leaving = openGuid;
    return () => {
      void flush().then(() => {
        if (leaving && base.current?.guid === leaving) base.current = null;
      });
    };
  }, [openGuid, flush]);
  useEffect(() => {
    if (base.current && base.current.guid !== openGuid) base.current = null;
  }, [openGuid]);

  /**
   * A note nobody has typed into is not a note. Apple discards an empty new one the moment
   * you look away rather than syncing a "New Note" placeholder to every device, and that
   * had been the actual bug: pressing New note wrote junk to iCloud immediately, even if
   * nothing was ever typed.
   *
   * So composing happens locally first. It becomes a real, synced note the moment there is
   * something worth keeping — a pause after typing, or leaving it — and simply evaporates
   * if you never type at all.
   */
  const [composing, setComposingState] = useState<Composing | null>(null);
  // A note written on the phone, landing in the list on screen, fades in (lib/arrival) — not
  // one written here, which is being composed until it lands.
  const noteIds = useMemo(() => notes.map((n) => n.guid), [notes]);
  useArrivals(rowsRef, noteIds, `${folder}\u0000${seeking ? sought : ""}\u0000${scoped}\u0000${listOrder.by}`, outbox.waiting.size > 0 || composing !== null);
  const setComposing = useCallback(
    (
      next: Composing | null | ((c: Composing | null) => Composing | null)
    ) => {
      setComposingState((current) => {
        const value = typeof next === "function" ? next(current) : next;
        composingRef.current = value;
        return value;
      });
    },
    []
  );
  // Words typed and not yet saved: a restart to install an update waits for them (lib/updates).
  const unsaved = dirty || heldBack > 0 || Boolean(composing?.body.trim());
  useEffect(() => {
    holdTyping("notes", unsaved);
    return () => holdTyping("notes", false);
  }, [unsaved]);

  /**
   * Turn what is being typed into a real note, once, without taking the page away.
   *
   * It used to swap the box being typed into for a different one: for as long as the create
   * took, nothing was open — "Select a note" — and focus fell out onto the window, so the
   * next keystroke went nowhere and Ctrl+A selected the whole app instead of the note. The
   * box that went away could also fire its blur and create the note a second time, which is
   * where three "Untitled" notes came from. Now the same box stays, a create in flight is not
   * started again, and the note it makes is adopted in place, with anything typed during the
   * create saved onto it afterwards.
   */
  const creating = useRef(false);
  /** The create in flight, so a save asked for meanwhile (quit, sign-out) can wait it out. */
  const createRun = useRef<Promise<void>>(Promise.resolve());
  const commitComposing = useCallback(async () => {
    const draft = composingRef.current;
    if (creating.current) return createRun.current;
    if (!draft) return;
    if (!draft.body.trim()) {
      // Nothing was ever typed. There is nothing to keep, so nothing is sent.
      setComposing(null);
      return;
    }
    creating.current = true;
    let done = () => {};
    createRun.current = new Promise<void>((r) => (done = r));
    setBusy(true);
    setError(null);
    await begin(() => api.noteCreate(draft.folderGuid, draft.body)).then((guid) => {
      const latest = composingRef.current?.body ?? draft.body;
      adopting.current = guid;
      // The same editor goes on as this note: nothing remounts under the cursor.
      setAdoptedKey(guid);
      setLoadedBody({ guid, text: draft.body });
      base.current = { guid, text: draft.body };
      // The note is made from its text; its formatting follows straight after — the first
      // line a title, as Notes makes it, and whatever was set while composing.
      const typedRuns = draftRuns.current && runsFit(latest, draftRuns.current) ? titled(latest, draftRuns.current) : null;
      setDrafted({ guid, text: latest });
      setEdits((n) => n + 1);
      pending.current = { guid, body: latest, runs: typedRuns };
      // Its formatting known from the start — what was set while composing, or the title line
      // Notes gives a new note — so the editor writes formatting from the first key. Without
      // it a key typed before the first save dropped the title, and every save after was
      // words only, so what was set here never reached Apple.
      const plain: Run = { length: latest.length, style: null, indent: 0, checked: null, bold: false, italic: false, underline: false, strike: false, link: null };
      setLoadedRuns({ guid, runs: typedRuns ?? titled(latest, latest.length ? [plain] : []) });
      // In the list at once, so the note is open — and its editor still there — before the
      // list is read again.
      const now = Math.floor(Date.now() / 1000);
      setNotes((ns) => ns.some((n) => n.guid === guid) ? ns : [{
        guid, folderGuid: draft.folderGuid, title: splitTitle(latest).title || t("notes.newNote"), snippet: null, body: null,
        locked: false, pinned: false, createdAt: now, modifiedAt: now, editable: true, etag: null,
      } as Note, ...ns]);
      setOpenGuid(guid);
      setComposing(null);
      return readNow.current();
    }).catch((e) => {
      // The write failed, not the typing — it stays on screen to try again.
      setError(messageOf(e));
    });
    creating.current = false;
    setBusy(false);
    done();
  }, [setComposing, t]);

  // The same pause-then-save rhythm as an existing note, up until there is a real note to
  // hand it to.
  useEffect(() => {
    if (!composing || !composing.body.trim()) return undefined;
    const timer = window.setTimeout(() => void commitComposing(), 900);
    return () => window.clearTimeout(timer);
  }, [composing, commitComposing]);

  /**
   * Everything typed, written down now rather than after the pause: the words still in the
   * editor's report delay, a note being composed made real, and the open note's edit saved.
   * Asked when the window loses the focus or is hidden, and by the backend before Skykeep quits,
   * signs out or closes a window for good (lib/flush). None of those ran React's cleanup, so
   * the last second of typing was lost (desktop audit C1). A new note with nothing typed in it
   * stays being composed: only leaving it on purpose lets it go.
   */
  const saveNow = useCallback(async () => {
    editorRef.current?.flushChange();
    if (composingRef.current?.body.trim() || creating.current) await commitComposing();
    await flush();
  }, [commitComposing, flush]);
  const saveNowRef = useRef(saveNow);
  useLayoutEffect(() => {
    saveNowRef.current = saveNow;
  });
  useEffect(() => {
    const now = () => void saveNowRef.current();
    const hidden = () => {
      if (document.visibilityState === "hidden") now();
    };
    window.addEventListener("blur", now);
    window.addEventListener("pagehide", now);
    document.addEventListener("visibilitychange", hidden);
    const stop = onFlush(() => saveNowRef.current());
    return () => {
      window.removeEventListener("blur", now);
      window.removeEventListener("pagehide", now);
      document.removeEventListener("visibilitychange", hidden);
      stop();
    };
  }, []);

  /** Finish composing before doing anything that would otherwise abandon it mid-thought. */
  const selectNote = useCallback(
    async (guid: string) => {
      if (composing) await commitComposing();
      setOpenGuid(guid);
      setDetail(true);
    },
    [composing, commitComposing]
  );

  const create = useCallback(async () => {
    // Nothing is written in Recently Deleted, as in Notes, where New Note is dimmed there: a
    // note begun here was made inside the deleted notes, and went with them. Nor in a folder
    // someone else shares, which is read-only here.
    if (folder === TRASH_FOLDER || sharedFolder) return;
    // What was typed a moment ago is handed over first, to the note it was typed in.
    editorRef.current?.flushChange();
    if (composingRef.current) await commitComposing();
    await flush();
    setComposeSeq((n) => n + 1);
    setAdoptedKey(null);
    setComposing({ folderGuid: folder === ALL ? null : folder, body: "", runs: null, at: Math.floor(Date.now() / 1000) });
    setOpenGuid(null);
    setDetail(true);
    // Straight into the new note, as Apple's New Note does.
    window.requestAnimationFrame(() => editorRef.current?.focus());
  }, [commitComposing, flush, folder, setComposing, sharedFolder]);

  /**
   * Delete goes to Recently Deleted, as on the phone; from there, Delete Now is final and is
   * asked about first, in Apple's words.
   */
  const inTrash = open?.folderGuid === TRASH_FOLDER;
  /** Someone else's, shared with this account: read, never changed here (see notes.rs). */
  const shared = open?.sharedBy != null;
  /**
   * Folders, as Notes manages them. Each shows its change at once — a new "New Folder" ready
   * to be named, a new name, a folder gone — and a refusal re-reads and says why.
   */
  /**
   * A folder opened or closed at its triangle (`close`: which way; left out, the other way),
   * remembered on this computer. Option-click (`deep`) does every folder inside it too, as on a
   * Mac. The folder shown, folded away inside the one closed, gives way to it, as a Mac's
   * sidebar moves its selection up rather than leave it hidden.
   */
  const toggleFolder = (guid: string, close?: boolean, deep = false) => {
    const shut = close ?? !closedFolders.has(guid);
    const parentOf = new Map(folders.map((f) => [f.guid, f.parentGuid ?? null]));
    // Up the folders above `g`; a bound, as a parent loop in the data must not hang the window.
    const inside = (g: string | null) => {
      let up = g ? parentOf.get(g) : null;
      let steps = 0;
      while (up && steps < 64) {
        if (up === guid) return true;
        up = parentOf.get(up);
        steps += 1;
      }
      return false;
    };
    const next = new Set(closedFolders);
    for (const g of [guid, ...(deep ? folders.filter((f) => inside(f.guid)).map((f) => f.guid) : [])]) {
      if (shut) next.add(g);
      else next.delete(g);
    }
    setClosedFolders(next);
    keepClosedFolders(next);
    if (shut && inside(folder)) setFolder(guid);
  };
  const newFolder = async (parent: string | null) => {
    // Made inside a closed folder: it opens, so the new one is there to be named.
    if (parent && closedFolders.has(parent)) toggleFolder(parent, false);
    const standIn = `pending-folder-${Date.now()}`;
    setFolders((fs) => [...fs, { guid: standIn, title: t("notes.newFolder"), sortOrder: 0, parentGuid: parent } as NoteFolder]);
    try {
      const guid = await api.noteFolderCreate(t("notes.newFolder"), parent);
      await readNow.current();
      setRenamingFolder(guid);
    } catch (e) {
      setFolders((fs) => fs.filter((f) => f.guid !== standIn));
      setError(messageOf(e));
    }
  };
  const renameFolder = async (f: NoteFolder, title: string) => {
    setRenamingFolder(null);
    const name = title.trim();
    if (!name || name === f.title) return;
    setFolders((fs) => fs.map((x) => (x.guid === f.guid ? { ...x, title: name } : x)));
    try {
      await api.noteFolderRename(f.guid, name);
      await readNow.current();
    } catch (e) {
      setError(messageOf(e));
      readNow.current().catch(() => {});
    }
  };
  const deleteFolder = async (f: NoteFolder) => {
    // Apple's own words for it.
    const sure = await confirm({
      title: t("notes.deleteNamed", { name: f.title }),
      body: t("notes.deleteFolderBody"),
      action: t("common.delete"),
      danger: true,
      symbol: "trash",
    });
    if (!sure) return;
    setFolders((fs) => fs.filter((x) => x.guid !== f.guid && x.parentGuid !== f.guid));
    if (folder === f.guid) setFolder(ALL);
    try {
      await api.noteFolderDelete(f.guid);
      await readNow.current();
    } catch (e) {
      setError(messageOf(e));
      readNow.current().catch(() => {});
    }
  };

  /**
   * A note deleted here can be taken back, as Edit ▸ Undo Delete takes one back in Notes on a
   * Mac: the toast that says it went carries Undo, and Ctrl+Z does the same from the list (the
   * editor keeps the key for its own typing). It goes back to the folder it was deleted from,
   * through the same move Recover makes, and opens again where the list shows it.
   */
  const putBack = async (gone: Note) => {
    const back = gone.folderGuid && gone.folderGuid !== TRASH_FOLDER ? gone.folderGuid : null;
    const shows = (f: string | null) => folder === ALL || folder === (f ?? DEFAULT_FOLDER);
    const done = await write(
      () => api.noteMove(gone.guid, back),
      (rows) => {
        const others = rows.filter((n) => n.guid !== gone.guid);
        return shows(back) ? [...others, { ...gone, folderGuid: back ?? gone.folderGuid }] : others;
      },
    );
    if (done && shows(back)) {
      setOpenGuid(gone.guid);
      window.requestAnimationFrame(() =>
        rowsRef.current?.querySelector<HTMLElement>(`[data-guid="${CSS.escape(gone.guid)}"]`)?.focus(),
      );
    }
  };
  const undo = useUndoDelete(putBack, { editing: () => Boolean(composingRef.current) });

  const remove = useCallback(async () => {
    if (!open) return;
    if (
      open.folderGuid === TRASH_FOLDER &&
      !(await confirm({
        title: t("notes.deleteNowTitle"),
        body: t("notes.deleteNowBody"),
        action: t("common.delete"),
        danger: true,
        symbol: "trash",
      }))
    ) {
      return;
    }
    const gone = open.guid;
    // The note below opens in its place, or the one above at the end, as in Notes: the order
    // is the list's as shown, pinned notes first.
    const order = shownOrder;
    const at = order.indexOf(gone);
    const next = order[at + 1] ?? order[at - 1] ?? null;
    if (!FLOAT) setOpenGuid(next);
    const note = open;
    const toTrash = note.folderGuid !== TRASH_FOLDER;
    // Offered as it goes, as the row leaves the list; taken back if Apple refused the delete.
    if (toTrash && !FLOAT) undo.offer(note, t("notes.movedNamed", { name: wordsOnly(note.title) || t("notes.newNote") }));
    // Where the note was shown, so a second press never becomes Delete Now.
    const done = await write(() => api.noteDelete(gone, note.folderGuid ?? null), (rows) => rows.filter((n) => n.guid !== gone));
    if (!done) undo.forget(note);
    // A note's own window goes with its note.
    if (FLOAT && done) closeThisWindow();
  }, [open, write, shownOrder, confirm, t, undo]);

  /** Out of Recently Deleted and back into Notes — Apple's "Notes" folder where there is one. */
  const recover = useCallback(async () => {
    if (!open) return;
    const back = folders.some((f) => f.guid === DEFAULT_FOLDER) ? DEFAULT_FOLDER : null;
    const guid = open.guid;
    await write(
      () => api.noteMove(guid, back),
      // Out of Recently Deleted on screen; a note's own window keeps showing it, back in Notes.
      (rows) => FLOAT ? rows.map((n) => (n.guid === guid ? { ...n, folderGuid: back } : n)) : rows.filter((n) => n.guid !== guid),
    );
  }, [open, write, folders]);

  const moveTo = useCallback(
    async (guid: string) => {
      if (!open) return;
      const to = guid === ALL ? null : guid;
      const moving = open.guid;
      await write(
        () => api.noteMove(moving, to),
        // Out of the folder on screen; in All it stays, filed somewhere else.
        (rows) => folder === ALL
          ? rows.map((n) => (n.guid === moving ? { ...n, folderGuid: to } : n))
          : rows.filter((n) => n.guid !== moving),
      );
    },
    [open, write, folder]
  );

  const pin = useCallback(async () => {
    if (!open) return;
    const guid = open.guid;
    const pinned = !open.pinned;
    await write(
      () => api.notePin(guid, pinned),
      (rows) => rows.map((n) => (n.guid === guid ? { ...n, pinned } : n)),
    );
  }, [open, write]);

  /**
   * Locked notes opened this session, by note: their text, in this window's memory only —
   * never the library, never disk. Lock Now lets every one go, and the passwords with them.
   */
  const [unlocked, setUnlocked] = useState<Record<string, UnlockedNote>>({});
  const opened = open?.locked ? (unlocked[open.guid] ?? null) : null;
  const lockNow = useCallback(() => {
    setUnlocked({});
    notesLockApi.noteLockForget().catch(() => {});
  }, [setUnlocked]);
  /** How the last note was picked: a click goes on into its password field, an arrow key stays in the list. */
  const [pickedBy, setPickedBy] = useState<"pointer" | "keys">("keys");

  /**
   * Adding a picture or file: the paperclip, or a file dropped on the note. Both exist only
   * while the backend allows it (see notes/attach.ts).
   */
  const attachOn = useAttachEnabled();
  const [attaching, setAttaching] = useState(false);
  /** Files on their way into the note, shown at once with a picture of each where there is
   *  one — beside the text, never in it, so nothing half-added is ever saved. */
  const [adding, setAdding] = useState<{ name: string; src: string | null }[]>([]);
  const [dropping, setDropping] = useState(false);
  const attach = useCallback(
    async (paths: string[]) => {
      if (!open || open.locked || !open.editable || paths.length === 0) return;
      const guid = open.guid;
      // What is typed goes first, so the file lands in the text Apple holds.
      editorRef.current?.flushChange();
      await flush();
      const shown = editorRef.current?.current();
      const text = shown?.text ?? body;
      const at = editorRef.current?.caret() ?? text?.length ?? 0;
      setAttaching(true);
      setAdding(paths.map((p) => ({ name: fileName(p), src: null })));
      // Each file's picture, made on this computer while it uploads (a moment for a photo).
      const previews: string[] = [];
      // A preview that arrives once the files are in (a quick upload, a slow preview) is made
      // for no one: never turned into a picture held until the window closes.
      let over = false;
      paths.forEach((p, i) =>
        void notesLockApi
          .noteAttachPreview(p)
          .then((buf) => {
            if (over || !buf || buf.byteLength === 0) return;
            const src = URL.createObjectURL(new Blob([buf]));
            previews.push(src);
            setAdding((list) => list.map((x, j) => (j === i ? { ...x, src } : x)));
          })
          .catch(() => {}),
      );
      await addFiles(guid, paths, at, text).then(async ({ added, refused }) => {
        if (added > 0) {
          toast({
            message:
              paths.length === 1
                ? t("notes.addedFile", { name: fileName(paths[0]) })
                : added === paths.length
                  ? t("notes.addedFiles", { count: added })
                  : t("notes.addedSomeFiles", { added, total: paths.length }),
            tone: "done",
          });
        }
        if (refused.length > 0) {
          setError(
            refused.length === 1
              ? refused[0]
              : refused.length === 2
                ? t("notes.moreNotAddedOne", { reason: refused[0] })
                : t("notes.moreNotAddedMany", { reason: refused[0], count: refused.length - 1 }),
          );
        }
        // The note as Apple now holds it, file in place — kept here as it answered (any typing
        // still on its way laid over it), so read from the library rather than asked again.
        const [nextBody, nextRuns] = await Promise.all([api.noteBody(guid), api.noteRuns(guid)]);
        if (nextBody !== null) setLoadedBody({ guid, text: nextBody });
        setLoadedRuns({ guid, runs: Array.isArray(nextRuns) ? nextRuns : [] });
        await readNow.current();
      }).catch((e) => {
        setError(messageOf(e));
      });
      over = true;
      setAttaching(false);
      setAdding([]);
      previews.forEach((u) => URL.revokeObjectURL(u));
    },
    [open, flush, body, t]
  );
  const pickAttachment = async () => {
    try {
      const chosen = await pickOpen({ multiple: true, title: t("notes.addToNote") });
      if (!chosen) return;
      await attach(chosen);
    } catch (e) {
      setError(messageOf(e));
    }
  };
  const canAttachRef = useRef(false);
  const attachRef = useRef(attach);
  useLayoutEffect(() => {
    attachRef.current = attach;
  });
  /** Pictures pasted into the note, each kept as a file by the backend and then added as a
   *  dropped file is: the same "Adding" while it goes up, and the same words after. */
  const pastePictures = useCallback(
    (pictures: File[]) => {
      if (!canAttachRef.current) return false;
      void (async () => {
        const paths: string[] = [];
        for (const picture of pictures) {
          paths.push(await notesLockApi.notePastePicture(new Uint8Array(await picture.arrayBuffer())));
        }
        await attachRef.current(paths);
      })().catch((e) => setError(messageOf(e)));
      return true;
    },
    [],
  );
  useEffect(() => {
    if (!attachOn) return undefined;
    let stop: (() => void) | undefined;
    let cancelled = false;
    // Over the note itself: a file dropped anywhere else is not for it.
    const overNote = (x: number, y: number) => {
      const ratio = window.devicePixelRatio || 1;
      return Boolean((document.elementFromPoint(x / ratio, y / ratio) as HTMLElement | null)?.closest?.(".note-body"));
    };
    // Outside the app shell there is no webview to listen to (`getCurrentWebview` throws, and
    // `begin` makes that a failure like the rest); the paperclip still works.
    void begin(() =>
      getCurrentWebview().onDragDropEvent((event) => {
          const p = event.payload;
          if (!canAttachRef.current) return setDropping(false);
          if (p.type === "over" || p.type === "enter") setDropping(overNote(p.position.x, p.position.y));
          else if (p.type === "leave") setDropping(false);
          else if (p.type === "drop") {
            setDropping(false);
            if (overNote(p.position.x, p.position.y)) void attachRef.current(p.paths);
          }
        }),
    )
      .then((unlisten) => {
        if (cancelled) unlisten();
        else stop = unlisten;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      stop?.();
    };
  }, [attachOn]);

  // A save confirmation is a moment, not a state.
  useEffect(() => {
    if (!saved) return undefined;
    const timer = window.setTimeout(() => setSaved(false), 2000);
    return () => window.clearTimeout(timer);
  }, [saved]);

  // Editable once the words AND their formatting are in. Opened on the words alone, the editor
  // came up plain; a key typed before the formatting arrived was then saved as the note's
  // formatting, and took its titles, checklists and bold off every device.
  // A note in Recently Deleted is read, not edited, as on the phone: recovering it is how to
  // edit it again. Editable here, what was typed into a deleted note was saved to it.
  const canEdit = Boolean(composing) || Boolean(open && !open.locked && open.editable && !inTrash && body !== null && runs !== null);
  const canAttach = attachOn && !composing && !inTrash && Boolean(open && !open.locked && open.editable && body !== null);
  useLayoutEffect(() => {
    canAttachRef.current = canAttach;
  });

  /** Delete from the keyboard, asked first: a key is easier to press by mistake than a button. */
  const removeAsked = useCallback(async () => {
    if (!open || open.locked || open.sharedBy != null) return;
    // Recently Deleted asks its own, final question.
    if (open.folderGuid === TRASH_FOLDER) return remove();
    const name = wordsOnly(open.title) || t("notes.newNote");
    const sure = await confirm({
      title: t("notes.deleteNamed", { name }),
      body: t("notes.deleteToTrashBody"),
      action: t("common.delete"),
      danger: true,
      symbol: "trash",
    });
    if (sure) await remove();
  }, [open, remove, confirm, t]);

  /** The row of a note, to put focus on it. */
  const focusRow = useCallback((guid: string | null) =>
    window.requestAnimationFrame(() => {
      const row = guid ? rowsRef.current?.querySelector<HTMLElement>(`[data-guid="${CSS.escape(guid)}"]`) : null;
      (row ?? rowsRef.current?.querySelector<HTMLElement>(".note-row"))?.focus();
    }), []);

  /** Up and Down through the list as it is shown, pinned notes first. */
  const step = useCallback(
    (by: 1 | -1) => {
      const order = shownOrder;
      if (order.length === 0) return;
      const at = openGuid ? order.indexOf(openGuid) : -1;
      const next = at < 0 ? order[0] : order[Math.max(0, Math.min(order.length - 1, at + by))];
      setPickedBy("keys");
      if (next !== openGuid) void selectNote(next);
      focusRow(next);
    },
    [shownOrder, openGuid, selectNote, focusRow]
  );

  /** Into the search field: this folder (Ctrl+F) or every folder (Ctrl+Shift+F). */
  const find = useCallback((where: "all" | "folder") => {
    setScope(where);
    const field = searchRef.current;
    field?.focus();
    field?.select();
  }, []);

  /** Out of search, back to the list where the open note is. */
  const leaveSearch = useCallback(() => {
    setQuery("");
    setScope("all");
    focusRow(openGuid);
  }, [openGuid, focusRow]);

  // The keys, as Notes on a Mac has them (Ctrl here). Never over a sheet or a menu, which answer
  // their own keys.
  const keys = useRef({ create, find, removeAsked, step, leaveSearch, searching, newFolder });
  useLayoutEffect(() => {
    keys.current = { create, find, removeAsked, step, leaveSearch, searching, newFolder };
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return;
      if (overlayOpen()) return;
      const target = e.target as HTMLElement | null;
      const typing = Boolean(target?.closest?.("input, textarea, select, [contenteditable='true']"));
      const mod = (e.ctrlKey || e.metaKey) && !e.altKey;
      const k = e.key.toLowerCase();
      const k_ = keys.current;
      // A note's own window has no list to step through or search, and makes no notes: only
      // its note's own Delete.
      if (FLOAT && !(mod && !e.shiftKey && !typing && (e.key === "Backspace" || e.key === "Delete"))) return;
      if (mod && !e.shiftKey && k === "n") {
        e.preventDefault();
        if (!e.repeat) void k_.create();
      } else if (mod && e.shiftKey && k === "n") {
        // New Folder, as Shift-Command-N makes one on a Mac: ready to be named.
        e.preventDefault();
        if (!e.repeat) void k_.newFolder(null);
      } else if (mod && k === "f") {
        e.preventDefault();
        k_.find(e.shiftKey ? "all" : "folder");
      } else if (typing) {
        return;
      } else if (e.key === "Escape" && k_.searching) {
        e.preventDefault();
        k_.leaveSearch();
      } else if (mod && !e.shiftKey && (e.key === "Backspace" || e.key === "Delete")) {
        e.preventDefault();
        if (!e.repeat) void k_.removeAsked();
      } else if (!mod && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
        // Not from a control with arrows of its own — a picker, the format panel.
        if (target && target !== document.body && !target.closest(".note-rows, .note-body, .notes-list-head")) return;
        if (target?.closest(".note-body") && target.closest("button, a, [role='checkbox']")) return;
        e.preventDefault();
        k_.step(e.key === "ArrowDown" ? 1 : -1);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  /** Every change in the editor: to the note being composed, or to the open one. */
  const apply = (next: string, nextRuns: Run[]) => {
    const c = composingRef.current;
    if (c) {
      draftRuns.current = nextRuns;
      const at = Math.floor(Date.now() / 1000);
      // Known at once, not when React gets to it: New Note pressed in the same moment hands
      // this text over first (`create`), and must not find the note still empty.
      composingRef.current = { ...c, body: next, runs: nextRuns, at };
      setComposing((was) => (was ? { ...was, body: next, runs: nextRuns, at } : was));
    } else type(next, nextRuns);
  };

  // What Apple holds, taken into the editor when nothing is being typed — a change made on
  // the phone arrives in the open note without it being reopened.
  // Keyed to Apple's copy alone: a save, a keystroke or a re-render is never a reason to
  // put the editor back to an older text.
  useEffect(() => {
    if (!open || body === null) return;
    const key = `${open.guid}\u0000${body}\u0000${JSON.stringify(runs)}`;
    if (adopted.current === key) return;
    adopted.current = key;
    // Only over nothing new in this note: no typing at all, or none since what Apple last
    // confirmed. Another note's edit still on its way is no reason to keep this one's editor
    // from what it holds.
    if (pending.current?.guid === open.guid || (draftRef.current !== null && draftRef.current !== base.current?.text)) return;
    editorRef.current?.replace(body, formatSafe ? runs : null);
    draftRuns.current = formatSafe ? runs : null;
    if (draftRef.current !== null && draftRef.current !== body) {
      setDrafted(null);
      base.current = null;
    }
  }, [open, body, runs, formatSafe]);

  /** The note as it is on screen, typing not yet sent included, saved as a Markdown file. */
  const exportNote = async () => {
    if (!open || body === null) return;
    // Read off the editor itself: the very text on screen, with its formatting.
    const shown = editorRef.current?.current();
    const text = shown?.text ?? draft ?? body;
    const set = shown?.runs ?? runs ?? [];
    const name = (text.split("\n")[0].trim() || t("notes.note")).replace(/[\\/:*?"<>|]/g, "-").slice(0, 80);
    let path: string | null;
    try {
      path = await pickSave({ defaultName: `${name}.md`, filters: [{ name: "Markdown", extensions: ["md"] }] });
    } catch (e) {
      setError(messageOf(e));
      return;
    }
    if (!path) return;
    try {
      await api.noteExportMarkdown(text, set, path);
    } catch (e) {
      setError(messageOf(e));
    }
  };

  const leave = () => {
    editorRef.current?.flushChange();
    void (composingRef.current ? commitComposing() : flush());
  };

  // Another folder is another list, and a narrow window shows that list, not a note from the last.
  useEffect(() => setDetail(false), [folder]);

  /** What a search is looking for, marked in the results and in the note opened from them. */
  const foundWords = useMemo(() => (seeking ? queryWords(sought) : []), [seeking, sought]);
  /** The folders as nested, worked out when they change rather than on every key typed. */
  const nested = useMemo(() => nestFolders(folders), [folders]);
  /** The rows the sidebar shows: what a closed folder holds is folded away under it. */
  const folderRows = useMemo(
    () => shownFolders(nested, closedFolders).filter(({ folder: f }) => f.guid !== TRASH_FOLDER),
    [nested, closedFolders],
  );
  /** Some folder holds another: every row keeps the triangle's room, so names line up. */
  const folderTree = nested.some(({ depth }) => depth > 0);
  /** The folders a note can move to, for the bar's folder menu and the row's Move to Folder. */
  const moveOptions = useMemo(
    () => [
      // "No folder" only for an account without Apple's default "Notes" folder;
      // with one, it was a second "Notes" that meant something else.
      ...(folders.some((f) => f.guid === DEFAULT_FOLDER) ? [] : [{ value: ALL, label: t("sidebar.notes") }]),
      ...folders.filter((f) => f.guid !== TRASH_FOLDER && f.sharedBy == null).map((f) => ({ value: f.guid, label: f.title })),
    ],
    [folders, t],
  );

  /**
   * The note in a window of its own (apps.rs `note_window_open`), as Notes on a Mac opens one —
   * Window > Open Note in New Window, or the note double-clicked in the list
   * (support.apple.com/guide/notes/apd8b73d28be/mac) — what was typed in it written down first,
   * so the window opens on the note as it is.
   */
  const openInWindow = (guid: string) => {
    void flush()
      .then(() => api.noteWindowOpen(guid))
      .catch((e) => setError(messageOf(e)));
  };

  /** A row clicked: the one function for every row, so the list is not drawn again for it. */
  const pick = (note: Note, e: React.MouseEvent) => {
    setPickedBy(e.detail > 0 ? "pointer" : "keys");
    // Double-clicked: in a window of its own, as on a Mac. Not a locked note, whose password is
    // asked where it is, nor one in Recently Deleted.
    if (e.detail === 2 && !note.locked && note.folderGuid !== TRASH_FOLDER) openInWindow(note.guid);
    // A locked note clicked again, already open: on into its password field.
    if (e.detail > 0 && note.locked && note.guid === openGuid)
      document.querySelector<HTMLInputElement>(".notes .note-lock-field")?.focus();
    void selectNote(note.guid);
  };
  const pickRef = useRef(pick);
  useLayoutEffect(() => {
    pickRef.current = pick;
  });
  const pickRow = useCallback((note: Note, e: React.MouseEvent) => pickRef.current(note, e), []);
  /**
   * A row right-clicked, or its menu key pressed: the note opens, as a click opens it, and its
   * menu shows. A locked note has only its password to offer, so it opens with no menu.
   */
  const menuFor = (note: Note, at: { x: number; y: number }) => {
    if (note.guid !== openGuid) void selectNote(note.guid);
    if (!note.locked) setNoteMenu({ guid: note.guid, ...at, alignRight: false });
  };
  const menuRef = useRef(menuFor);
  useLayoutEffect(() => {
    menuRef.current = menuFor;
  });
  const menuRow = useCallback((note: Note, at: { x: number; y: number }) => menuRef.current(note, at), []);
  /** The open note, told to the rows of the list one by one (lib/chosen). */
  const chosenNote = useChosen(openGuid ? [openGuid] : []);

  // The notes either side of the open one, read ahead once it has opened (see `ahead`): behind
  // every save already on its way, and dropped if the library changed meanwhile.
  const bodyShown = body !== null;
  useEffect(() => {
    if (!openGuid || !bodyShown) return undefined;
    const order = sections.flatMap((g) => g.notes);
    const at = order.findIndex((n) => n.guid === openGuid);
    if (at < 0) return undefined;
    const near = [order[at + 1], order[at - 1]].filter(
      (n): n is Note =>
        Boolean(n && !n.locked && n.editable && !ahead.current.has(n.guid) && pending.current?.guid !== n.guid && !refused.current.has(n.guid)),
    );
    if (!near.length) return undefined;
    const when = aheadAt.current;
    let live = true;
    void inFlight.current.then(() =>
      Promise.all(
        near.map(async (n) => {
          const [text, runs] = await Promise.all([api.noteBody(n.guid), api.noteRuns(n.guid)]);
          if (!live || when !== aheadAt.current || text === null || !Array.isArray(runs)) return;
          if (ahead.current.size > 16) ahead.current.clear();
          ahead.current.set(n.guid, { text, runs });
        }),
      ).catch(() => {}),
    );
    return () => {
      live = false;
    };
  }, [openGuid, bodyShown, sections]);

  // "Opening…" only for a note slow to arrive: one read in a moment draws straight away, and
  // the spinner it used to show first was a flash on every note opened.
  const waiting = Boolean(open && !open.locked && (body === null || (open.editable && runs === null)));
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    setSlow(false);
    if (!waiting) return undefined;
    const t = window.setTimeout(() => setSlow(true), 300);
    return () => window.clearTimeout(t);
  }, [waiting, openGuid]);
  const heading = searching
    ? t("notes.searchHeading")
    : folder === ALL
      ? t("notes.allICloud")
      : (folders.find((f) => f.guid === folder)?.title ?? t("sidebar.notes"));
  const saveFailed = error !== null;

  // A note's own window is named for its note, as a Mac names one (Library names an app's own
  // window for the app, and leaves this one to the note).
  const windowTitle = FLOAT && open ? wordsOnly(open.title) || t("notes.newNote") : null;
  useEffect(() => {
    if (!windowTitle) return;
    document.title = windowTitle;
    const label = thisWindow();
    if (label) void invoke("plugin:window|set_title", { label, value: windowTitle }).catch(() => {});
  }, [windowTitle]);

  return (
    <div
      className={`notes${detail ? " is-detail" : ""}${FLOAT ? " is-float" : ""}`}
      ref={notesRef}
      style={{
        ...(foldersWidth ? { "--folders-w": `${foldersWidth}px` } : {}),
        ...(listWidth ? { "--list-w": `${listWidth}px` } : {}),
      } as React.CSSProperties}
    >
      <NotePicture />
      <div
        className="notes-folders-edge"
        role="separator"
        aria-orientation="vertical"
        aria-label={t("notes.folderColumnWidth")}
        title={t("notes.folderColumnHint")}
        onPointerDown={(e) => {
          const box = notesRef.current?.getBoundingClientRect();
          if (!box) return;
          // A drag here resizes, and only that: left to the browser it also began a text
          // selection, swept over every label it crossed.
          e.preventDefault();
          e.currentTarget.setPointerCapture(e.pointerId);
          const move = (m: PointerEvent) => setFoldersWidth(clampFolders(m.clientX - box.left));
          const up = () => {
            window.removeEventListener("pointermove", move);
            window.removeEventListener("pointerup", up);
            kept.current = true;
            setFoldersWidth((w) => {
              if (w) keepFoldersWidth(w);
              return w;
            });
          };
          window.addEventListener("pointermove", move);
          window.addEventListener("pointerup", up);
        }}
        onDoubleClick={() => {
          const w = fitFolders(foldersRef.current);
          if (w) {
            kept.current = true;
            setFoldersWidth(w);
            keepFoldersWidth(w);
          }
        }}
      />
      <div
        className="notes-list-edge"
        role="separator"
        aria-label={t("notes.resizeList")}
        aria-orientation="vertical"
        aria-valuemin={220}
        aria-valuemax={420}
        aria-valuenow={listWidth ?? 320}
        tabIndex={0}
        onPointerDown={(event) => {
          if (event.button !== 0) return;
          event.preventDefault();
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          if (!event.currentTarget.hasPointerCapture(event.pointerId)) return;
          const folders = foldersRef.current;
          if (!folders) return;
          // The list starts past the folders' card and the gutter its margin keeps beside it.
          const start = folders.getBoundingClientRect().right + (parseFloat(getComputedStyle(folders).marginRight) || 0);
          setListWidth(clampList(event.clientX - start));
        }}
        onLostPointerCapture={() => {
          if (listWidth !== null) keepListWidth(listWidth);
        }}
        onKeyDown={(event) => {
          if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
          event.preventDefault();
          const next = event.key === "Home" ? 220 : event.key === "End" ? 420 :
            clampList((listWidth ?? 320) + (event.key === "ArrowLeft" ? -10 : 10));
          setListWidth(next);
          keepListWidth(next);
        }}
      />
      <aside className={`notes-folders${folderTree ? " is-tree" : ""}`} aria-label={t("notes.foldersAria")} ref={foldersRef}>
        <div className="notes-folders-scroll">
        <button className="source-row notes-folder" aria-current={folder === ALL} onClick={() => setFolder(ALL)}>
          <FolderOpen {...icon("md")} className="notes-folder-glyph" aria-hidden="true" />
          <span className="source-name notes-folder-name">{t("notes.allICloud")}</span>
          <span className="count notes-folder-count">{counts.all || ""}</span>
        </button>
        {folderRows.map(({ folder: f, depth, parent }) => {
            // Apple's own "Notes" folder cannot be renamed or deleted; a folder someone else
            // shares is read-only here.
            const own = f.guid !== DEFAULT_FOLDER && f.sharedBy == null;
            const sharedAs = f.sharedBy == null ? null : f.sharedBy ? t("notes.sharedBy", { name: f.sharedBy }) : t("notes.sharedWithYou");
            if (renamingFolder === f.guid) {
              return (
                <Fragment key={f.guid}>
                <ReturnFocus to={() => document.querySelector<HTMLElement>(`.notes-folder[data-folder="${CSS.escape(f.guid)}"]`)} />
                <input
                  className="field notes-folder-rename"
                  defaultValue={f.title}
                  aria-label={t("notes.renameNamed", { name: f.title })}
                  autoFocus
                  onFocus={(e) => e.currentTarget.select()}
                  onBlur={(e) => void renameFolder(f, e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (imeComposing(e)) return;
                    if (e.key === "Enter") e.currentTarget.blur();
                    if (e.key === "Escape") { e.currentTarget.value = f.title; e.currentTarget.blur(); }
                  }}
                  style={{ "--depth": depth } as React.CSSProperties}
                />
                </Fragment>
              );
            }
            const openMenu = (x: number, y: number, alignRight: boolean) =>
              setFolderMenu({ folder: f, x, y, alignRight });
            return (
              <div
                key={f.guid}
                className={`notes-folder-row${folderMenu?.folder.guid === f.guid ? " is-menu" : ""}`}
                style={{ "--depth": depth } as React.CSSProperties}
                onContextMenu={(e) => {
                  e.preventDefault();
                  if (own) openMenu(e.clientX, e.clientY, false);
                }}
              >
                {/* The disclosure triangle, its own small button beside the row, as Notes on a
                    Mac draws one by a folder that holds folders. */}
                {parent && (
                  <button
                    className="notes-twisty"
                    tabIndex={-1}
                    aria-label={closedFolders.has(f.guid) ? t("notes.showFoldersIn", { name: f.title }) : t("notes.hideFoldersIn", { name: f.title })}
                    aria-expanded={!closedFolders.has(f.guid)}
                    onClick={(e) => toggleFolder(f.guid, undefined, e.altKey)}
                  >
                    <ChevronRight {...icon("sm")} aria-hidden="true" />
                  </button>
                )}
                <button
                  className="source-row notes-folder"
                  data-folder={f.guid}
                  aria-current={folder === f.guid}
                  aria-expanded={parent ? !closedFolders.has(f.guid) : undefined}
                  onClick={() => setFolder(f.guid)}
                  onKeyDown={(e) => {
                    // Right opens a folder that holds folders and Left closes it, as in a
                    // Mac's sidebar; Option does every folder inside it too.
                    if (!parent || (e.key !== "ArrowRight" && e.key !== "ArrowLeft")) return;
                    e.preventDefault();
                    toggleFolder(f.guid, e.key === "ArrowLeft", e.altKey);
                  }}
                >
                  {sharedAs ? (
                    <Users {...icon("md")} className="notes-folder-glyph" aria-label={sharedAs} />
                  ) : (
                    <Folder {...icon("md")} className="notes-folder-glyph" aria-hidden="true" />
                  )}
                  <span className="source-name notes-folder-name" title={sharedAs ? `${f.title} (${sharedAs})` : f.title}>{f.title}</span>
                  <span className="count notes-folder-count">{counts.per.get(f.guid) || ""}</span>
                </button>
                {own && (
                  <button
                    className="icon-button small round row-more notes-folder-more"
                    aria-label={t("notes.actionsFor", { name: f.title })}
                    aria-haspopup="menu"
                    onClick={(e) => {
                      const r = e.currentTarget.getBoundingClientRect();
                      openMenu(r.right, r.bottom + 4, true);
                    }}
                  >
                    <span aria-hidden="true">•••</span>
                  </button>
                )}
              </div>
            );
          })}
        {folders.some((f) => f.guid === TRASH_FOLDER) && (
          <button
            className="source-row notes-folder"
            aria-current={folder === TRASH_FOLDER}
            onClick={() => setFolder(TRASH_FOLDER)}
          >
            <Trash2 {...icon("md")} className="notes-folder-glyph" aria-hidden="true" />
            <span className="source-name notes-folder-name">{t("notes.recentlyDeleted")}</span>
            <span className="count notes-folder-count">{counts.per.get(TRASH_FOLDER) || ""}</span>
          </button>
        )}
        </div>
        <button className="side-add" onClick={() => void newFolder(null)}>
          <FolderPlus {...icon("md")} aria-hidden="true" />
          {t("notes.newFolder")}
        </button>
        {folderMenu && (
          <RowMenu
            at={folderMenu}
            onClose={() => setFolderMenu(null)}
            entries={[
              { label: t("notes.renameFolder"), run: () => setRenamingFolder(folderMenu.folder.guid) },
              { label: t("notes.newFolder"), run: () => void newFolder(folderMenu.folder.guid) },
              null,
              { label: t("notes.deleteFolder"), danger: true, run: () => void deleteFolder(folderMenu.folder) },
            ]}
          />
        )}
        <AppFoot />
      </aside>

      <section className="notes-list" aria-label={t("sidebar.notes")}>
        <header className="pane-head notes-list-head">
          <PaneTitle count={!loaded ? "\u00a0" : notes.length === 1 ? t("notes.countOne") : t("notes.countMany", { count: notes.length })}>{heading}</PaneTitle>
          <button
            className="icon-button"
            aria-label={t("notes.viewOptions")}
            title={t("notes.viewOptions")}
            aria-haspopup="menu"
            aria-expanded={!!viewMenu}
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              setViewMenu({ x: r.right, y: r.bottom + 4, alignRight: true });
            }}
          >
            <ArrowDownUp {...icon("md")} aria-hidden="true" />
          </button>
          {viewMenu && (
            <RowMenu
              at={viewMenu}
              onClose={() => setViewMenu(null)}
              entries={[
                { label: t("notes.dateEdited"), checked: listOrder.by === "edited", run: () => orderBy({ ...listOrder, by: "edited" }) },
                { label: t("notes.dateCreated"), checked: listOrder.by === "created", run: () => orderBy({ ...listOrder, by: "created" }) },
                { label: t("notes.sortTitle"), checked: listOrder.by === "title", run: () => orderBy({ ...listOrder, by: "title" }) },
                ...(listOrder.by === "title"
                  ? []
                  : [null, { label: t("notes.groupByDate"), checked: listOrder.groupByDate, run: () => orderBy({ ...listOrder, groupByDate: !listOrder.groupByDate }) }]),
              ]}
            />
          )}
          <button
            className="icon-button"
            aria-label={t("notes.newNoteLabel")}
            title={t("notes.newNote")}
            onClick={() => void create()}
            disabled={busy || folder === TRASH_FOLDER || sharedFolder}
          >
            <SquarePen {...icon("lg")} aria-hidden="true" />
          </button>
        </header>
        <SearchField
          ref={searchRef}
          className="notes-search"
          placeholder={folder !== ALL && scope === "folder" ? t("notes.searchNamed", { name: folders.find((f) => f.guid === folder)?.title ?? t("notes.thisFolder") }) : t("common.search")}
          aria-label={t("notes.searchNotes")}
          aria-keyshortcuts="Control+F Control+Shift+F"
          value={query}
          onChange={setQuery}
          onCompositionStart={() => { imeOn.current = true; }}
          onCompositionEnd={() => { imeOn.current = false; setImeDone((n) => n + 1); }}
          onClear={() => {
            setQuery("");
            setScope("all");
            searchRef.current?.focus();
          }}
          onKeyDown={(e) => {
            if (imeComposing(e)) return;
            if (e.key === "Escape") {
              e.preventDefault();
              leaveSearch();
            } else if (e.key === "ArrowDown" && searching) {
              // On into what was found.
              e.preventDefault();
              focusRow(openGuid && notes.some((n) => n.guid === openGuid) ? openGuid : null);
            }
          }}
        />
        {searching && folder !== ALL && (
          <div className="segmented notes-scope" role="group" aria-label={t("notes.searchIn")}>
            <button type="button" className="segment" aria-pressed={scope === "all"} onClick={() => setScope("all")}>
              {t("notes.allICloud")}
            </button>
            <button type="button" className="segment" aria-pressed={scope === "folder"} onClick={() => setScope("folder")}>
              <span className="notes-scope-name">{folders.find((f) => f.guid === folder)?.title ?? t("notes.thisFolder")}</span>
            </button>
          </div>
        )}

        {/* Shown only when the folder column has folded away. */}
        <div className="notes-folder-picker">
          <Picker
            label={t("notes.folder")}
            value={folder}
            onChange={setFolder}
            options={[
              { value: ALL, label: t("notes.allICloud") },
              ...folders.map((f) => ({ value: f.guid, label: f.title })),
            ]}
          />
        </div>

        <Unsent refused={outbox.refused} what={t("outbox.notes.save")} onResend={(r) => void outbox.resend(r)} onDiscard={(r) => void outbox.discard(r)} />

        {/* One list box of notes, a group per heading: the open note is its selected option.
            The heading is drawn for the eye; the group's name says it to a screen reader. */}
        <NoteRows sections={sections} pinnedFolded={pinnedFolded} onFoldPinned={searching ? undefined : foldPinned} open={openGuid} chosen={chosenNote} rowsRef={rowsRef} onPick={pickRow} onMenu={menuRow} found={foundWords} pictures={pictures} />
        {noteMenu && open?.guid === noteMenu.guid && !open.locked && !shared && (
          <RowMenu
            at={noteMenu}
            onClose={() => setNoteMenu(null)}
            entries={
              open.folderGuid === TRASH_FOLDER
                ? [
                    { label: t("notes.recover"), run: () => void recover() },
                    null,
                    { label: t("notes.deleteNow"), danger: true, run: () => void remove() },
                  ]
                : [
                    { label: open.pinned ? t("notes.unpin") : t("notes.pin"), run: () => void pin() },
                    {
                      label: t("notes.moveToFolder"),
                      submenu: moveOptions.map((o) => ({
                        label: o.label,
                        checked: (open.folderGuid ?? ALL) === o.value,
                        run: () => {
                          if ((open.folderGuid ?? ALL) !== o.value) void moveTo(o.value);
                        },
                      })),
                    },
                    null,
                    { label: t("common.delete"), danger: true, run: () => void remove() },
                  ]
            }
          />
        )}

        {loaded && notes.length === 0 && !error && !(arriving && !searching) && (
          searching ? (
            <EmptyState className="notes-empty" title={t("empty.noResults")}>
              {scoped ? t("notes.nothingMatchesInFolder", { query: query.trim() }) : t("notes.nothingMatches", { query: query.trim() })}
            </EmptyState>
          ) : folder === TRASH_FOLDER ? (
            <EmptyState className="notes-empty" icon={<Trash2 {...icon("xl")} />} title={t("empty.noNotes")}>
              {t("notes.trashEmpty")}
            </EmptyState>
          ) : (
            <EmptyState className="notes-empty" icon={<SquarePen {...icon("xl")} />} title={t("empty.noNotes")}>
              {t("notes.emptyHint")}
            </EmptyState>
          )
        )}
        {notes.length === 0 && !searching && (
          <Arriving service="notes" text={t("notes.arriving")} className="notes-empty" />
        )}
      </section>

      <article className={`note-body${dropping ? " is-dropping" : ""}`} aria-label={t("notes.note")}>
        {(composing || open) && (
          <div className="note-bar">
            <button
              className="compact-back"
              onClick={() => {
                // Leaving the note takes what was typed with it, as leaving any note does.
                void (composingRef.current ? commitComposing() : flush());
                setDetail(false);
              }}
            >
              <ChevronLeft {...icon("lg")} aria-hidden="true" />
              <span>{heading}</span>
            </button>
            <p
              className={`note-when${
                busy || (!saveFailed && (dirty || composing?.body.trim())) || (open && outbox.waiting.has(open.guid)) || saved
                  ? ""
                  : " is-date"
              }`}
            >
              {busy || (!saveFailed && (dirty || composing?.body.trim()))
                ? t("notes.saving")
                : open && outbox.waiting.has(open.guid)
                  ? <Waiting shown />
                  : saved
                  ? t("notes.saved")
                  : editorDate(words, composing ? composing.at : (open?.modifiedAt ?? null))}
            </p>
            {!composing && open && !open.locked && (
              <div className="toolbar-group note-bar-actions">
                {!FLOAT && !inTrash && (
                  <button
                    className="tool note-open-window"
                    aria-label={t("notes.openInWindow")}
                    title={t("notes.openInWindow")}
                    onClick={() => openInWindow(open.guid)}
                  >
                    <AppWindow {...icon("md")} aria-hidden="true" />
                  </button>
                )}
                {!inTrash && open.editable && (
                  <>
                    <button
                      className={`tool notes-aa${formatAt ? " is-on" : ""}`}
                      aria-label={t("notes.format")}
                      aria-haspopup="dialog"
                      aria-expanded={Boolean(formatAt)}
                      title={t("notes.formatHint")}
                      disabled={!canEdit}
                      // Keeps the cursor where it is in the note while the panel is open.
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={(e) => {
                        const r = e.currentTarget.getBoundingClientRect();
                        setFormatAt((at) => (at ? null : { x: r.left + r.width / 2, y: r.bottom + 6 }));
                      }}
                    >
                      Aa
                    </button>
                    {canAttach && (
                      <button
                        className="tool"
                        aria-label={t("notes.addAttachment")}
                        title={t("notes.addAttachment")}
                        disabled={attaching || busy}
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={() => void pickAttachment()}
                      >
                        <Paperclip {...icon("md")} aria-hidden="true" />
                      </button>
                    )}
                    <button
                      className="tool"
                      aria-label={t("notes.makeChecklist")}
                      aria-pressed={Boolean(status?.checklist)}
                      title={t("notes.makeChecklist")}
                      disabled={!canEdit}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => editorRef.current?.toggleChecklist()}
                    >
                      <ListChecks {...icon("lg")} aria-hidden="true" />
                    </button>
                    {formatAt && (
                      <FormatPanel
                        at={formatAt}
                        status={status}
                        onClose={() => setFormatAt(null)}
                        onStyle={(style) => editorRef.current?.setStyle(style)}
                        onMark={(mark) => editorRef.current?.toggleMark(mark)}
                        onQuote={() => editorRef.current?.toggleQuote()}
                        onColour={(c) => editorRef.current?.setColour(c)}
                        onIndent={(by) => editorRef.current?.indent(by)}
                        onMove={(by) => editorRef.current?.moveLines(by)}
                        onLink={() => editorRef.current?.openLink()}
                      />
                    )}
                  </>
                )}
                {!inTrash && !shared && <Picker
                  pullDown
                  label={t("notes.folderFor", { name: open.title })}
                  value={open.folderGuid ?? ALL}
                  disabled={busy}
                  onChange={(guid) => void moveTo(guid)}
                  options={moveOptions}
                />}
                {!inTrash && !open.locked && (
                  <button
                    className="tool"
                    aria-label={t("notes.exportMarkdown")}
                    title={t("notes.exportMarkdown")}
                    onClick={() => void exportNote()}
                    disabled={body === null}
                  >
                    <Share {...icon("md")} aria-hidden="true" />
                  </button>
                )}
                {!inTrash && !shared && (
                  <button
                    className="tool"
                    aria-label={open.pinned ? t("notes.unpin") : t("notes.pin")}
                    aria-pressed={open.pinned}
                    title={open.pinned ? t("notes.unpin") : t("notes.pin")}
                    onClick={() => void pin()}
                    disabled={busy}
                  >
                    {open.pinned ? (
                      <PinOff {...icon("md")} aria-hidden="true" />
                    ) : (
                      <Pin {...icon("md")} aria-hidden="true" />
                    )}
                  </button>
                )}
                {inTrash && (
                  <button className="tool has-label is-accent" onClick={() => void recover()} disabled={busy}>
                    {t("notes.recover")}
                  </button>
                )}
                {inTrash ? (
                  <button className="tool has-label danger" onClick={() => void remove()}>
                    {t("notes.deleteNow")}
                  </button>
                ) : shared ? null : (
                  <button
                    className="tool"
                    aria-label={t("common.delete")}
                    title={t("common.delete")}
                    onClick={() => void remove()}
                  >
                    <Trash2 {...icon("md")} aria-hidden="true" />
                  </button>
                )}
              </div>
            )}
            {!composing && open?.locked && opened && (
              <div className="toolbar-group note-bar-actions">
                <button className="tool has-label note-lock-now" onClick={lockNow} title={t("notes.lockNowHint")}>
                  <LockKeyholeOpen {...icon("md")} aria-hidden="true" />
                  {t("notes.lockNow")}
                </button>
              </div>
            )}
          </div>
        )}

        {/*
          * One editor for a new note and a saved one, always in the same place, so the box
          * being typed into is never taken away when a new note becomes a real one. The
          * first line is a title field and the rest a body, but they are one text: Enter in
          * the title splits it, Backspace at the start of the body joins it, and what is
          * saved is always the two put back together.
          */}
        {canEdit ? (
          <>
          <div className="note-editor"
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === "s") {
                e.preventDefault();
                leave();
              }
            }}
          >
            <NoteEditor
              // One editor per note, so nothing typed in one can be shown in another.
              key={composing || (open && adoptedKey === open.guid) ? `composing-${composeSeq}` : open?.guid}
              ref={editorRef}
              text={composing ? composing.body : (draft ?? body ?? "")}
              runs={composing ? composing.runs : formatSafe ? runs : null}
              editable={!attaching}
              autoFocus={Boolean(composing)}
              label={composing ? t("notes.newNoteLabel") : `${open?.title ?? t("notes.note")}`}
              placeholder={composing ? t("notes.newNote") : undefined}
              onChange={apply}
              onStatus={setStatus}
              onBlur={leave}
              onPastePictures={pastePictures}
              found={composing ? undefined : foundWords}
              noteGuid={composing ? null : open?.guid}
              section={!composing && section?.note === open?.guid ? section : null}
              onSectionShown={() => setSection(null)}
            />
          </div>
          {attaching && (
            // The note waits while a file goes in, so nothing typed meanwhile is lost when
            // it comes back from Apple with the file in place.
            <div className="note-adding" role="status" aria-live="polite">
              <div className="note-adding-card">
                {adding.map((f, i) => (
                  <div className="note-adding-file" key={`${f.name}-${i}`}>
                    {f.src ? (
                      <img className="note-adding-thumb" src={f.src} alt="" draggable={false} />
                    ) : (
                      <span className="note-adding-thumb is-file" aria-hidden="true">
                        <Paperclip {...icon("lg")} />
                      </span>
                    )}
                    <span className="note-adding-name">{f.name}</span>
                  </div>
                ))}
                <span className="note-adding-state">
                  <Spinner small /> {t("notes.addingToNote")}
                </span>
              </div>
            </div>
          )}
          </>
        ) : open?.locked && opened ? (
          /* Opened with its password: read here, written on an Apple device. */
          <div className="note-editor is-readonly is-unlocked">
            <h1 className="note-title">{splitTitle(opened.body).title}</h1>
            {runsFit(opened.body, opened.runs) ? (
              <div className="note-text note-read">
                <FormattedBody text={opened.body} runs={opened.runs} skip={splitTitle(opened.body).title.length + 1} />
              </div>
            ) : (
              <pre className="note-text">{splitTitle(opened.body).rest}</pre>
            )}
            <p className="note-readonly">{t("notes.lockedReadOnly")}</p>
          </div>
        ) : open?.locked ? (
          <LockScreen
            guid={open.guid}
            title={wordsOnly(open.title)}
            autoFocus={pickedBy === "pointer"}
            onOpen={(note) => setUnlocked((all) => ({ ...all, [open.guid]: note }))}
          />
        ) : waiting ? (
          /* Nothing to type into until the note's own text has arrived: an empty box over a
             note whose body had not loaded would write that emptiness back. Said only once it
             is slow in coming. */
          open && noText === open.guid ? (
            <EmptyState className="note-loading">
              {t("notes.textNotHere")}
            </EmptyState>
          ) : (
            slow && <EmptyState busy className="note-loading">{t("notes.openingEllipsis")}</EmptyState>
          )
        ) : open ? (
          <div className="note-editor is-readonly">
            <h1 className="note-title">{splitTitle(body ?? "").title}</h1>
            {runs && body !== null && runsFit(body, runs) ? (
              <div className="note-text note-read">
                <FormattedBody text={body} runs={runs} skip={splitTitle(body).title.length + 1} />
              </div>
            ) : (
              <pre className="note-text">{splitTitle(body ?? "").rest}</pre>
            )}
            {inTrash ? (
              <p className="note-readonly">{t("notes.recoverToEdit")}</p>
            ) : shared ? (
              <p className="note-readonly">
                {open.sharedBy ? t("notes.sharedReadOnly", { name: open.sharedBy }) : t("notes.sharedReadOnlyAnyone")}
              </p>
            ) : (
              <p className="note-readonly">
                {t("notes.readOnly")}
              </p>
            )}
          </div>
        ) : (
          loaded && <EmptyState className="note-pick" title={t("empty.noNoteSelected")} />
        )}
      </article>
      {confirmSheet}
    </div>
  );
}
