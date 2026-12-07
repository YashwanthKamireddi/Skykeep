import { noteAction, noteChord } from "./notes/noteShortcuts";
import { Fragment, memo, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { AppFoot } from "../components/AppFoot";
import { usePending } from "../lib/pending";
import { useErrorToast } from "../components/Toast";
import { useConfirm } from "../components/Confirm";
import { EmptyState } from "../components/EmptyState";
import { SearchField } from "../components/SearchField";
import { PaneTitle } from "../components/PaneTitle";
import { Unsent, Waiting } from "../components/Unsent";
import { useOutbox } from "../lib/outbox";
import { ArrowDownUp, ChevronLeft, ChevronRight, Folder, FolderOpen, FolderPlus, ListChecks, LockKeyhole, LockKeyholeOpen, Paperclip, PictureInPicture2, Pin, PinOff, Share, SquarePen, Trash2, Users } from "lucide-react";
import { pickOpen, pickSave } from "../lib/pick";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { DEFAULT_ORDER, editorDate, groupNotes, listDate, mergeEdits, splitTitle, type NoteOrder, type Section } from "./notes/model";
import { api, messageOf, nestFolders, noteMediaSrc, notesLockApi, type Note, type NoteFolder, type UnlockedNote } from "../lib/ipc";
import { LockScreen } from "./notes/LockedNote";
import { FolderPassword, type FolderPasswordRequest } from "./notes/FolderPassword";
import {
  addSharedProtection, folderLockIndex, isProtectionLocked, noteProtectionId,
  protectionScope, SHARED_LOCK_ID, useNoteFolderLocks,
} from "../lib/noteFolderLocks";
import { fileName, useAttachEnabled } from "./notes/attach";
import { toast } from "../components/Toast";
import { overlayOpen } from "../lib/screen";
import { RowMenu } from "../components/RowMenu";
import { Spinner } from "../components/Spinner";
import { FormattedBody, type Run } from "./notes/Formatted";
import { carryRuns, runsFit, sameFormatting } from "./notes/rich";
import { NoteEditor, PICTURE_KEPT_EVENT, refreshTables, type EditorHandle, type EditorStatus } from "./notes/NoteEditor";
import { FormatRibbon } from "./notes/FormatRibbon";
import { FormatPanel } from "./notes/FormatPanel";
import { NotePicture } from "./notes/NotePicture";
import { OPEN_NOTE_EVENT } from "./notes/links";
import { OPEN_SECTION_EVENT } from "../lib/links";
import { useReveal } from "../lib/reveal";
import { Arriving } from "../components/EmptyState";
import { useArriving, useRevision } from "../lib/sync";
import { Picker } from "../components/Picker";
import { holdTyping } from "../lib/updates";
import { dayOf, useClock } from "../lib/when";
import { onFlush } from "../lib/flush";
import { composing as imeComposing } from "../lib/keys";
import { keepSame, same } from "../lib/same";
import { useChosen, useIsChosen, type Chosen } from "../lib/chosen";
import { useWindowed } from "../lib/windowed";
import { useArrivals } from "../lib/arrival";
import { foundRanges, matchesNoteTitle, queryWords } from "./notes/found";
import { useI18n } from "../lib/i18n";
import { isText, keepPlace, keptPlace } from "../lib/place";

const ALL = "__all__";
/** Where the folders left open in the sidebar are kept, on this computer. */
const OPEN_FOLDERS_KEY = "skykeep.notes.openFolders";
/** Where whether the sidebar's Tags are unfolded is kept, on this computer. */
const TAGS_OPEN_KEY = "skykeep.notes.tagsOpen";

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
  sections,
  open,
  rowsRef,
  chosen,
  onPick,
  onGrab,
  found,
  pictures,
  lockedNote,
  onMenu,
  pinnedFolded,
  onFoldPinned,
}: {
  sections: Section[];
  /** The open note: its row is drawn wherever the list is scrolled, for the arrows. */
  open: string | null;
  /** A press on a row that may become a drag onto a folder. */
  onGrab: (note: Note, e: React.PointerEvent) => void;
  /** The pinned notes folded away under their heading, as Notes folds "Pinned". */
  pinnedFolded: boolean;
  onFoldPinned: () => void;
  rowsRef: React.RefObject<HTMLDivElement | null>;
  /** The open note, as each row asks it. */
  chosen: Chosen;
  onPick: (note: Note, e: React.MouseEvent) => void;
  /** A row's own menu asked for — a right-click, the menu key or Shift-F10 — and where it opens. */
  onMenu: (note: Note, at: { x: number; y: number }) => void;
  /** The words being searched for, marked where they fall in each row. */
  found: string[];
  /** Each note's first picture kept on this computer, by note (`api.notePictures`). */
  pictures: Record<string, string>;
  lockedNote: (note: Note) => string | null;
}) {
  const { t } = useI18n();
  // Only the rows in view are drawn (lib/windowed): 10,000 notes were 10,000 rows in the page,
  // made, styled and watched on every open. A line is a row, or the first row of a section with
  // its heading above it (the first section's heading has no margin over it: a kind of its own).
  const lines = useMemo(() => {
    const count = sections.reduce((n, s) => n + (s.key === "pinned" && pinnedFolded ? 1 : s.notes.length), 0);
    const kinds = new Uint8Array(count);
    const at = new Map<string, number>();
    const starts: number[] = [];
    let line = 0;
    sections.forEach((section, k) => {
      starts.push(line);
      if (section.notes.length) kinds[line] = k === 0 ? 2 : 1;
      if (section.key === "pinned" && pinnedFolded) { line++; return; }
      for (const note of section.notes) at.set(note.guid, line++);
    });
    return { kinds, at, starts, count };
  }, [sections, pinnedFolded]);
  const openLine = open ? lines.at.get(open) ?? -1 : -1;
  const keep = useMemo(() => [openLine], [openLine]);
  const { parts, span } = useWindowed(rowsRef, { count: lines.count, kinds: lines.kinds, estimate: [52, 82, 80], keep });
  const drawn = useMemo(() => {
    const on = new Uint8Array(lines.count);
    for (const p of parts) if (!("skip" in p)) on.fill(1, p.from, p.to);
    return on;
  }, [parts, lines.count]);
  const out: React.ReactNode[] = [];
  let pending = 0;
  const flush = (key: string) => {
    if (pending > 0) out.push(<div key={key} className="list-skip" aria-hidden="true" style={{ height: pending }} />);
    pending = 0;
  };
  sections.forEach((section, k) => {
    const first = lines.starts[k];
    const folded = section.key === "pinned" && pinnedFolded;
    const count = folded ? 1 : section.notes.length;
    let any = false;
    for (let i = first; i < first + count; i++) if (drawn[i]) { any = true; break; }
    if (!any) {
      pending += span(first, first + count);
      return;
    }
    flush(`skip-before-${section.key}`);
    const rows: React.ReactNode[] = [];
    let gap = 0;
    if (!folded) section.notes.forEach((note, i) => {
      const n = first + i;
      if (!drawn[n]) {
        gap += span(n, n + 1);
        return;
      }
      if (gap > 0) rows.push(<div key={`skip-${note.guid}`} className="list-skip" aria-hidden="true" style={{ height: gap }} />);
      gap = 0;
      rows.push(
        <NoteRow
          key={note.guid}
          note={note}
          line={i === 0 ? undefined : n}
          place={n + 1}
          of={lines.count}
          chosen={chosen}
          picture={pictures[note.guid] ?? null}
          locallyLocked={lockedNote(note) !== null}
          onGrab={onGrab}
          onPick={onPick}
          onMenu={onMenu}
          found={found}
        />,
      );
    });
    if (gap > 0) rows.push(<div key={`skip-end-${section.key}`} className="list-skip" aria-hidden="true" style={{ height: gap }} />);
    out.push(
      <Fragment key={section.key}>
        {drawn[first] ? section.key === "pinned" ? <button data-line={first}
              className={`notes-section notes-section-fold${pinnedFolded ? "" : " is-open"}`}
              aria-expanded={!pinnedFolded}
              onClick={onFoldPinned}
            >
              <Pin className="notes-section-pin" size={13} strokeWidth={2.4} aria-hidden="true" />
              <span className="notes-section-name">{section.heading}</span>
              <ChevronRight className="notes-section-chevron" size={14} strokeWidth={2.4} aria-hidden="true" />
            </button> : <div className="notes-section" aria-hidden="true" data-line={first}>{section.heading}</div> : null}
        <div role="group" aria-label={section.heading}>{rows}</div>
      </Fragment>,
    );
  });
  flush("skip-foot");
  return (
    <div className="note-rows"  role="listbox" aria-label={t("sidebar.notes")} data-rows="">
      {out}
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
  onGrab,
  found,
  locallyLocked,
}: {
  note: Note;
  locallyLocked: boolean;
  /** Its line's index, when no heading begins its line (lib/windowed measures from it). */
  line?: number;
  /** Where it is in the list, and of how many: the rows not drawn still count (ARIA). */
  place: number;
  of: number;
  chosen: Chosen;
  picture: string | null;
  onPick: (note: Note, e: React.MouseEvent) => void;
  onMenu: (note: Note, at: { x: number; y: number }) => void;
  onGrab: (note: Note, e: React.PointerEvent) => void;
  found: string[];
}) {
  const selected = useIsChosen(chosen, note.guid);
  const { t } = useI18n();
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
      onPointerDown={(e) => { if (!locallyLocked) onGrab(note, e); }}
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
        {(note.locked || locallyLocked) && (
          <LockKeyhole className="note-row-lock" size={12} strokeWidth={2.4} aria-label={t("notes.locked")} />
        )}
        <span className="note-row-name"><Found text={wordsOnly(note.title) || t("notes.newNote")} words={found} /></span>
      </span>
      <span className="note-row-meta">
        <span className="note-row-when">{listDate(note.modifiedAt)}</span>
        <span className="note-row-snippet">
          {note.locked || locallyLocked ? t("notes.locked") : <Found text={wordsOnly(note.snippet ?? "").slice(0, 120) || t("notes.noAdditionalText")} words={found} />}
        </span>
      </span>
      {/* The note's first picture, small, at the row's end, as Notes on the Mac shows it —
          only one already kept on this computer, so a row never waits on Apple for it. */}
      {picture && !locallyLocked && <NoteThumb key={picture} id={picture} />}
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

/** A floated note's window (apps::note_float): the note alone, nothing around it. */
const FLOAT = new URLSearchParams(window.location.search).get("float");
const initialDraft = FLOAT === "new" ? { folderGuid: null, body: "" } : null;

export function NotesView() {
  const { t, lang } = useI18n();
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
  const [folderMenu, setFolderMenu] = useState<{ folder: NoteFolder; x: number; y: number; alignRight: boolean } | null>(null);
  // How the list is ordered (View menu), kept on this computer: a convenience, so a storage
  // that is missing or full only means the default order.
  const [listOrder, setListOrder] = useState<NoteOrder>(() => {
    try {
      const kept = JSON.parse(localStorage.getItem("notes.order") ?? "null");
      if (kept && ["edited", "created", "title"].includes(kept.by) && typeof kept.groupByDate === "boolean") return kept;
    } catch {
      /* the default */
    }
    return DEFAULT_ORDER;
  });
  const orderBy = (next: NoteOrder) => {
    setListOrder(next);
    try {
      localStorage.setItem("notes.order", JSON.stringify(next));
    } catch {
      /* kept for this session only */
    }
  };
  const [viewMenu, setViewMenu] = useState<{ x: number; y: number; alignRight: boolean } | null>(null);
  /** A note's own menu, from its row in the list: Pin, Move to Folder and Delete, as the bar has them. */
  const [noteMenu, setNoteMenu] = useState<{ guid: string; x: number; y: number; alignRight: boolean } | null>(null);
  const [renamingFolder, setRenamingFolder] = useState<string | null>(null);
  /** Where Notes was left (lib/place): that folder, and that note open in it, once both are
   *  known to still be there. Read once; null once settled, either way. */
  const left = useRef(keptPlace("notes", isText));
  const [folder, setFolder] = useState<string>(() => left.current?.container ?? ALL);
  /** The folder shown is someone else's, shared with this account: nothing is made in it here. */
  const sharedFolder = folders.some((f) => f.guid === folder && f.sharedBy != null);
  const subfolderListId = useId();
  const [subfoldersFolded, setSubfoldersFolded] = useState(false);
  const childFolders = useMemo(
    () => folders.filter((child) => child.parentGuid === folder && child.guid !== folder && child.guid !== TRASH_FOLDER),
    [folders, folder],
  );
  const folderLocks = useNoteFolderLocks();
  const [openFolderLocks, setOpenFolderLocks] = useState(() => new Map<string, string>());
  const [folderPassword, setFolderPassword] = useState<FolderPasswordRequest | null>(null);
  const lockedFolder = useMemo(() => folderLockIndex(folders, folderLocks, openFolderLocks), [folders, folderLocks, openFolderLocks]);
  const protectedFolder = useMemo(() => folderLockIndex(folders, folderLocks), [folders, folderLocks]);
  const selectedLock = lockedFolder(folder);
  const lockedNote = useCallback((note: Pick<Note, "guid" | "folderGuid">) => {
    const ancestor = lockedFolder(note.folderGuid);
    if (ancestor) return ancestor;
    const id = noteProtectionId(note.guid);
    return isProtectionLocked(folderLocks, openFolderLocks, id) ? id : null;
  }, [lockedFolder, folderLocks, openFolderLocks]);
  /** What is typed in the search field. While it holds anything, the list is the results. */
  const [query, setQuery] = useState("");
  const searching = query.trim().length > 0;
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

  const [rawNotes, setNotes] = useState<Note[]>([]);
  const notes = useMemo(
    () => seeking ? rawNotes.filter((note) => !lockedNote(note) || matchesNoteTitle(note.title, sought)) : rawNotes,
    [rawNotes, lockedNote, seeking, sought],
  );
  const requestProtection = (request: FolderPasswordRequest) => {
    const shared = folderLocks.get(SHARED_LOCK_ID);
    if (request.mode === "set" && shared) {
      void addSharedProtection([request.guid], shared, shared).then((changed) => {
        if (!changed) setError(t("notes.folderPasswordError"));
      }).catch(() => setError(t("notes.folderPasswordError")));
      return;
    }
    setFolderPassword(request);
  };
  const askFolderPassword = (guid: string, mode: FolderPasswordRequest["mode"]) => {
    const target = folders.find((entry) => entry.guid === guid);
    if (target) requestProtection({ guid, title: target.title, mode });
  };
  const askNotePassword = (note: Note, mode: FolderPasswordRequest["mode"]) => {
    const ancestor = lockedFolder(note.folderGuid);
    if (ancestor) askFolderPassword(ancestor, "unlock");
    else requestProtection({ guid: noteProtectionId(note.guid), title: wordsOnly(note.title) || t("notes.newNote"), kind: "note", mode });
  };
  // The list as shown, worked out again when the notes, the order or the day change ("Today" and
  // "Yesterday" move at midnight, desktop audit M4). The order the rows are in is read off the
  // list once and kept: Up and Down, and the note opened after a delete, walk it rather than
  // a sort with a collator over every note on each press (desktop audit H7).
  const today = dayOf(useClock());
  const sections = useMemo(() => groupNotes(notes, new Date(), listOrder), [notes, listOrder, today, lang]);
  // "Fijadas" folded away, kept on this computer for each folder on its own (MODDED): folded in
  // All Notes, it can stay open in a folder. The folders it is folded in, by their id.
  const [pinnedFoldedIn, setPinnedFoldedIn] = useState<string[]>(() => {
    try {
      const kept = JSON.parse(localStorage.getItem("skykeep.notes.pinnedFoldedIn") ?? "null");
      if (Array.isArray(kept)) return kept.filter((id) => typeof id === "string");
      // The one fold there was before, for every folder: All Notes keeps it.
      return localStorage.getItem("skykeep.notes.pinnedFolded") === "1" ? [ALL] : [];
    } catch {
      return [];
    }
  });
  const pinnedFolded = pinnedFoldedIn.includes(folder);
  const foldPinned = useCallback(() => {
    setPinnedFoldedIn((was) => {
      const next = was.includes(folder) ? was.filter((id) => id !== folder) : [...was, folder];
      try {
        localStorage.setItem("skykeep.notes.pinnedFoldedIn", JSON.stringify(next));
      } catch {
        /* only a fold not kept */
      }
      return next;
    });
  }, [folder]);
  const shownOrder = useMemo(
    () => sections.filter((g) => !(g.key === "pinned" && pinnedFolded)).flatMap((g) => g.notes.map((n) => n.guid)),
    [sections, pinnedFolded],
  );
  const [openGuid, setOpenGuid] = useState<string | null>(initialDraft ? null : FLOAT);
  /** `openGuid` as last drawn, for work that finishes later — a save landing — to tell whether
   *  the note it was for is still the one on screen. */
  const openGuidRef = useRef(openGuid);
  openGuidRef.current = openGuid;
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
  draftRef.current = draft;
  /** Counts every change made in the editor, formatting as much as text. */
  const [edits, setEdits] = useState(0);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);

  /** Notes outside Recently Deleted, and how many each folder holds. */
  const [counts, setCounts] = useState<{ all: number; per: Map<string, number> }>({
    all: 0,
    per: new Map(),
  });

  /** Every #tag in the notes with the notes under it, and the one the list is narrowed to. */
  const [rawTags, setTags] = useState<[string, string[]][]>([]);
  const [tagNotes, setTagNotes] = useState<Note[]>([]);
  const tags = useMemo(() => {
    if (!folderLocks.size) return rawTags;
    const visible = new Set(tagNotes.filter((note) => !lockedNote(note)).map((note) => note.guid));
    return rawTags.flatMap(([name, ids]): [string, string[]][] => {
      const shown = ids.filter((id) => visible.has(id));
      return shown.length ? [[name, shown]] : [];
    });
  }, [rawTags, tagNotes, folderLocks, lockedNote]);
  const [tag, setTag] = useState<string | null>(null);
  /** The folders shown open in the sidebar, as Notes folds them; kept on this computer. */
  const [openFolders, setOpenFolders] = useState<Set<string>>(() => {
    try {
      return new Set(JSON.parse(localStorage.getItem(OPEN_FOLDERS_KEY) ?? "[]") as string[]);
    } catch {
      return new Set();
    }
  });
  const foldFolder = (guid: string, open: boolean) =>
    setOpenFolders((was) => {
      if (was.has(guid) === open) return was;
      const next = new Set(was);
      if (open) next.add(guid);
      else next.delete(guid);
      try {
        localStorage.setItem(OPEN_FOLDERS_KEY, JSON.stringify([...next]));
      } catch {
        // Not kept this time: the folders still fold.
      }
      return next;
    });
  /** Whether the sidebar's Tags are unfolded; kept on this computer. */
  const [tagsOpen, setTagsOpen] = useState(() => {
    try {
      return localStorage.getItem(TAGS_OPEN_KEY) !== "0";
    } catch {
      return true;
    }
  });
  const foldTags = (open: boolean) => {
    setTagsOpen(open);
    try {
      localStorage.setItem(TAGS_OPEN_KEY, open ? "1" : "0");
    } catch {
      // Not kept this time: the tags still fold.
    }
  };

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
    const allNotes = tag || folder === ALL;
    const rows = FLOAT && !initialDraft
      ? api.noteRow(FLOAT).then((note) => note ? [note] : [])
      : seeking
        ? api.notesSearch(sought).then((found) =>
            scoped && !tag && Array.isArray(found) ? found.filter((n) => n.folderGuid === folder) : found)
        : api.notesIn(allNotes ? null : folder);
    const [found, all, tagged, taggedRows] = await Promise.all([
      api.noteFolders(),
      rows,
      api.noteTags().catch(() => [] as [string, string[]][]),
      folderLocks.size && !(allNotes && !seeking && !FLOAT) ? api.notesIn(null).catch(() => []) : null,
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
    setTags(Array.isArray(tagged) ? tagged : []);
    setTagNotes(taggedRows ?? (allNotes && !seeking && !FLOAT && Array.isArray(all) ? all : []));
    // Narrowed to a tag: the notes that carry it, wherever they are filed.
    const under = tag ? new Set((Array.isArray(tagged) ? tagged : []).find(([name]) => name === tag)?.[1] ?? []) : null;
    const list = Array.isArray(all) ? (under ? all.filter((n) => under.has(n.guid)) : all) : [];
    // Each note unchanged keeps its row as it was (lib/same).
    setNotes((was) => keepSame(was, over(list), (n) => n.guid));
    setLoaded(true);
  }, [folder, tag, sought, seeking, scoped, over, folderLocks.size]);

  // Reads the library and nothing else. `revision` ticks when a refresh finishes, whether
  // someone pressed for it or the timer came round, and that is the screen's whole
  // relationship with the network.
  useEffect(() => {
    let cancelled = false;
    read().catch((e) => {
      if (!cancelled) {
        setError(messageOf(e));
        setLoaded(true);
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
  picturesRef.current = pictures;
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
  readNow.current = read;
  const write = useCallback(
    async (run: () => Promise<void>, predict?: (rows: Note[]) => Note[]) => {
      setBusy(true);
      setError(null);
      if (predict) setNotes((rows) => predict(rows));
      // Kept over any refresh until Apple has it; let go before the read that confirms it.
      const release = predict ? hold(predict) : () => {};
      try {
        await run();
        release();
        await readNow.current();
        return true;
      } catch (e) {
        release();
        setError(messageOf(e));
        readNow.current().catch(() => {});
        return false;
      } finally {
        setBusy(false);
      }
    },
    [hold]
  );

  /** Mirrors `composing` for effects that must not re-run when it changes. */
  const composingRef = useRef<{ folderGuid: string | null; body: string } | null>(initialDraft);

  // Keep a note open across refreshes where possible; fall back to the first — but never
  // while a new note is being written, which has nothing open behind it on purpose.
  useEffect(() => {
    // A floated note's window keeps its one note, whatever the list holds meanwhile.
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
    if (!loaded || left.current) return;
    keepPlace("notes", { container: folder, item: openGuid });
  }, [loaded, folder, openGuid]);

  // A link to another note, followed: that note opened — from All iCloud when the folder in
  // front does not hold it — or, when it is not in this account's notes, said so.
  const following = useRef<string | null>(null);
  /**
   * Where a followed link was clicked from — the note and how far down it was — so Back goes
   * there again, as Notes' back button does after a link. Forgotten when a note is picked from
   * the list.
   */
  const [rawTrail, setTrail] = useState<{ guid: string; title: string; scroll: number; folderGuid: string | null }[]>([]);
  const trail = rawTrail.filter((entry) => !lockedNote(entry));
  const openNow = useRef<{ guid: string; title: string; folderGuid: string | null } | null>(null);
  const editorScroll = () => document.querySelector<HTMLElement>(".notes .note-editor");
  const goBack = () => {
    const last = trail[trail.length - 1];
    if (!last) return;
    setTrail((entries) => entries.slice(0, entries.lastIndexOf(last)));
    follow(last.guid);
    // Down to where it was, once the note is drawn again.
    let tries = 0;
    const restore = () => {
      const pane = editorScroll();
      if (pane && openNow.current?.guid === last.guid && pane.scrollHeight > last.scroll) {
        pane.scrollTop = last.scroll;
      } else if (++tries < 25) {
        window.setTimeout(restore, 80);
      }
    };
    window.setTimeout(restore, 80);
  };
  /**
   * A note followed by a link opens where it lives: its folder chosen, the folders above it
   * unfolded in the tree, the note marked and its row brought to the top of the list.
   */
  const followAt = useRef(0);
  const follow = async (guid: string) => {
    const turn = ++followAt.current;
    let targetNote = notes.find((n) => n.guid === guid);
    if (!targetNote) {
      const all = await api.notesIn(null).catch(() => [] as Note[]);
      if (turn !== followAt.current) return;
      targetNote = Array.isArray(all) ? all.find((n) => n.guid === guid) : undefined;
      if (!targetNote) {
        setError(t("notes.notFound"));
        return;
      }
    }
    const where = targetNote.folderGuid;
    const locked = lockedNote(targetNote);
    if (locked) {
      setTag(null);
      setQuery("");
      setFolder(where ?? ALL);
      following.current = guid;
      if (notes.some((note) => note.guid === guid)) {
        following.current = null;
        setOpenGuid(guid);
        setDetail(true);
      }
      askNotePassword(targetNote, "unlock");
      return;
    }
    const target = where ?? ALL;
    for (let up = folders.find((f) => f.guid === where)?.parentGuid; up; up = folders.find((f) => f.guid === up)?.parentGuid) {
      foldFolder(up, true);
    }
    setTag(null);
    toTop.current = guid;
    if (folder === target && notes.some((n) => n.guid === guid)) {
      setOpenGuid(guid);
      setDetail(true);
      return;
    }
    following.current = guid;
    window.setTimeout(() => {
      if (following.current === guid && turn === followAt.current) {
        following.current = null;
        setError(t("notes.notFound"));
      }
    }, 8000);
    if (folder !== target) setFolder(target);
    else void read();
  };
  /** The followed note's row, to bring to the top of the list once it is drawn. */
  const toTop = useRef<string | null>(null);
  const followRef = useRef(follow);
  followRef.current = follow;
  useEffect(() => {
    const on = (e: Event) => {
      const from = openNow.current;
      if (from) {
        const scroll = editorScroll()?.scrollTop ?? 0;
        setTrail((t) => [...t, { ...from, scroll }].slice(-30));
      }
      followRef.current((e as CustomEvent<string>).detail);
    };
    window.addEventListener(OPEN_NOTE_EVENT, on);
    return () => window.removeEventListener(OPEN_NOTE_EVENT, on);
  }, []);
  // A link to a section, followed: the note is open (or opening); its heading is asked of
  // Apple by the paragraph the link names, found in the note as drawn, and brought into view
  // with a moment's mark on it, as Notes does.
  useEffect(() => {
    const on = (e: Event) => {
      const { note, paragraph } = (e as CustomEvent<{ note: string; paragraph: string }>).detail;
      void api
        .noteSection(note, paragraph)
        .then((line) => {
          const words = line?.[1]?.trim();
          if (!words) return;
          let tries = 0;
          const seek = () => {
            const lines = document.querySelectorAll<HTMLElement>(
              ".notes :is(.note-rich, .note-formatted) :is(p, h2, h3, h4, pre)",
            );
            const at = [...lines].find((el) => el.textContent?.trim() === words);
            if (at) {
              at.scrollIntoView({ block: "start", behavior: "smooth" });
              at.classList.add("nf-sought");
              window.setTimeout(() => at.classList.remove("nf-sought"), 1600);
            } else if (++tries < 20) {
              window.setTimeout(seek, 150);
            }
          };
          seek();
        })
        .catch(() => {
          // The note is open; its section could not be asked for.
        });
    };
    window.addEventListener(OPEN_SECTION_EVENT, on);
    return () => window.removeEventListener(OPEN_SECTION_EVENT, on);
  }, []);
  // A note found by the search across everything: opened as a link to it opens it.
  useReveal("notes", (r) => followRef.current(r.id));
  useEffect(() => {
    const guid = following.current;
    // The folder's notes once they have come: until then the list is still the last folder's.
    if (!guid || !notes.some((n) => n.guid === guid)) return;
    following.current = null;
    setOpenGuid(guid);
    setDetail(true);
  }, [notes, folder]);
  // The followed note's row at the top of the list, marked.
  useEffect(() => {
    const guid = toTop.current;
    if (!guid || openGuid !== guid) return;
    let tries = 0;
    const lift = () => {
      const rows = rowsRef.current;
      const row = rows?.querySelector<HTMLElement>(`[data-guid="${CSS.escape(guid)}"]`);
      if (rows && row) {
        toTop.current = null;
        rows.scrollTop += row.getBoundingClientRect().top - rows.getBoundingClientRect().top;
      } else if (++tries < 20) {
        window.setTimeout(lift, 60);
      }
    };
    requestAnimationFrame(lift);
  }, [openGuid, notes]);

  const selectedNote = notes.find((note) => note.guid === openGuid);
  const noteLock = selectedNote ? lockedNote(selectedNote) : null;
  const folderPaneLock = seeking || FLOAT ? null : selectedLock;
  const open = noteLock || folderPaneLock ? null : selectedNote ?? null;
  const accessibleGuid = open?.guid;
  // The note open now, as a followed link leaves it (Back, above).
  openNow.current = open ? { guid: open.guid, title: open.title, folderGuid: open.folderGuid } : null;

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
  loadedRunsRef.current = loadedRuns;
  /** The line the cursor is in and its marks, for the toolbar to show as on. */
  const [status, setStatus] = useState<EditorStatus | null>(null);
  // The Aa panel, for a note too narrow for the tools in its bar (`wideNote`).
  const [formatAt, setFormatAt] = useState<{ x: number; y: number } | null>(null);
  const noteBodyRef = useRef<HTMLElement | null>(null);
  const [wideNote, setWideNote] = useState(true);
  useEffect(() => {
    const el = noteBodyRef.current;
    if (!el || typeof ResizeObserver === "undefined") return undefined;
    const watch = new ResizeObserver(([entry]) => setWideNote(entry.contentRect.width >= 720));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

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

    const openGuid = accessibleGuid;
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
      .then(([text, runs]) => {
        if (cancelled) return;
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
  }, [accessibleGuid, revision, outbox.tick]);


  /** What the open note says, or null while that is still unknown. Read ahead, it is known at
   *  once (`ahead`) — until its own read lands. */
  const bodyIn = open !== null && loadedBody?.guid === open.guid;
  // Never for a note with an edit still waiting to go: only its own read says what it holds.
  const early = open && !bodyIn && pending.current?.guid !== open.guid ? ahead.current.get(open.guid) : undefined;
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
  const adoptedKey = useRef<string | null>(null);
  /** Which New Note this is: each gets an editor of its own, so a second New Note can never
   *  start out holding the first one's text (and save it again as a copy). */
  const composeSeq = useRef(0);
  /** The formatting on screen now, beside `draft` — the text on screen now. */
  const draftRuns = useRef<Run[] | null>(null);

  const dirty = draft !== null && body !== null && draft !== body;

  /**
   * The text Apple last confirmed for the open note: what an edit began from. Sent with each
   * save, so the save can tell an edit made on another device since and keep both.
   */
  const base = useRef<{ guid: string; text: string; runs?: Run[] | null } | null>(null);
  /** One save at a time: a second, started while the first was out, could land last with
   *  older text. Saves chain behind this. */
  const inFlight = useRef<Promise<void>>(Promise.resolve());

  const flush = useCallback(() => {
    const run = inFlight.current.then(async () => {
      const next = pending.current;
      if (!next) return;
      pending.current = null;
      const from = base.current?.guid === next.guid ? base.current.text : null;
      const fromRuns = base.current?.guid === next.guid ? (base.current.runs ?? null) : null;
      // Straight to the library, which keeps it and sends it behind (the outbox): no controls
      // made busy and no list read again for it — every pause in typing did both, and the next
      // save waited behind that read. The outbox's own word, when it has sent it, reads again.
      let saved: string | null = null;
      setError(null);
      // A read ahead begun before this save lands is not what the note will say: let go.
      aheadAt.current += 1;
      try {
        saved = await api.noteSave(next.guid, next.body, from, next.runs, next.runs ? fromRuns : null);
      } catch (e) {
        setError(messageOf(e));
      }
      if (saved === null) {
        // Not sent: the edit goes back in line (unless newer typing already replaced it), to
        // go with the next pause, the next sync or leaving the note — never dropped.
        if (!pending.current) pending.current = next;
        return;
      }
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

  // An edit that could not be sent goes again when a sync has just succeeded — Apple is
  // reachable — rather than waiting for more typing.
  useEffect(() => {
    if (pending.current) void flush();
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
  const [composing, setComposingState] = useState<{
    folderGuid: string | null;
    body: string;
  } | null>(initialDraft);
  // A note written on the phone, landing in the list on screen, fades in (lib/arrival) — not
  // one written here, which is being composed until it lands.
  const noteIds = useMemo(() => notes.map((n) => n.guid), [notes]);
  useArrivals(rowsRef, noteIds, `${folder}\u0000${seeking ? sought : ""}\u0000${scoped}\u0000${listOrder.by}`, outbox.waiting.size > 0 || composing !== null);
  const setComposing = useCallback(
    (
      next:
        | { folderGuid: string | null; body: string }
        | null
        | ((
            c: { folderGuid: string | null; body: string } | null
          ) => { folderGuid: string | null; body: string } | null)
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
  const unsaved = dirty || Boolean(composing?.body.trim());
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
      // A blank standalone draft remains editable across focus changes.
      if (!initialDraft) setComposing(null);
      return;
    }
    creating.current = true;
    let done = () => {};
    createRun.current = new Promise<void>((r) => (done = r));
    setBusy(true);
    setError(null);
    try {
      const guid = await api.noteCreate(draft.folderGuid, draft.body);
      const latest = composingRef.current?.body ?? draft.body;
      adopting.current = guid;
      // The same editor goes on as this note: nothing remounts under the cursor.
      adoptedKey.current = guid;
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
      await readNow.current();
    } catch (e) {
      // The write failed, not the typing — it stays on screen to try again.
      setError(messageOf(e));
    } finally {
      creating.current = false;
      setBusy(false);
      done();
    }
  }, [setComposing]);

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
  saveNowRef.current = saveNow;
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
    if (folder === TRASH_FOLDER || sharedFolder || selectedLock) return;
    // What was typed a moment ago is handed over first, to the note it was typed in.
    editorRef.current?.flushChange();
    if (composingRef.current) await commitComposing();
    await flush();
    composeSeq.current += 1;
    adoptedKey.current = null;
    setComposing({ folderGuid: folder === ALL ? null : folder, body: "" });
    setOpenGuid(null);
    setDetail(true);
    // Straight into the new note, as Apple's New Note does.
    window.requestAnimationFrame(() => editorRef.current?.focus());
  }, [commitComposing, flush, folder, setComposing, sharedFolder, selectedLock]);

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
  const newFolder = async (parent: string | null) => {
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
  const moveFolderRef = useRef<(guid: string, to: string | null) => void>(() => {});
  /** A folder moved by dragging: never into itself or a folder inside it. */
  const moveFolder = async (guid: string, to: string | null) => {
    const old = folders.find((f) => f.guid === guid);
    if (!old || (old.parentGuid ?? null) === to) return;
    for (let up: string | null | undefined = to; up; up = folders.find((f) => f.guid === up)?.parentGuid) {
      if (up === guid) return;
    }
    setFolders((fs) => fs.map((x) => (x.guid === guid ? { ...x, parentGuid: to } : x)));
    if (to) foldFolder(to, true);
    try {
      await api.noteFolderMove(guid, to);
      await readNow.current();
    } catch (e) {
      setError(messageOf(e));
      readNow.current().catch(() => {});
    }
  };
  moveFolderRef.current = (guid, to) => void moveFolder(guid, to);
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
    setOpenGuid(next);
    await write(() => api.noteDelete(gone), (rows) => rows.filter((n) => n.guid !== gone));
  }, [open, write, shownOrder, confirm]);

  /** Out of Recently Deleted and back into Notes — Apple's "Notes" folder where there is one. */
  const recover = useCallback(async () => {
    if (!open) return;
    const back = folders.some((f) => f.guid === DEFAULT_FOLDER) ? DEFAULT_FOLDER : null;
    const guid = open.guid;
    await write(() => api.noteMove(guid, back), (rows) => rows.filter((n) => n.guid !== guid));
  }, [open, write, folders]);


  /** A note moved to another folder by dragging it there. */
  const moveNoteRef = useRef<(guid: string, to: string | null) => void>(() => {});
  const moveNote = async (guid: string, to: string | null) => {
    await write(
      () => api.noteMove(guid, to),
      (rows) => folder === ALL
        ? rows.map((n) => (n.guid === guid ? { ...n, folderGuid: to } : n))
        : rows.filter((n) => n.guid !== guid),
    );
  };
  moveNoteRef.current = (guid, to) => void moveNote(guid, to);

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
  }, []);
  /** How the last note was picked: a click goes on into its password field, an arrow key stays in the list. */
  const pickedBy = useRef<"pointer" | "keys">("keys");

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
      let text = shown?.text ?? body;
      let at = editorRef.current?.caret() ?? text?.length ?? 0;
      setAttaching(true);
      setAdding(paths.map((p) => ({ name: fileName(p), src: null })));
      // Each file's picture, made on this computer while it uploads (a moment for a photo).
      const previews: string[] = [];
      paths.forEach((p, i) =>
        void notesLockApi
          .noteAttachPreview(p)
          .then((buf) => {
            if (!buf || buf.byteLength === 0) return;
            const src = URL.createObjectURL(new Blob([buf]));
            previews.push(src);
            setAdding((list) => list.map((x, j) => (j === i ? { ...x, src } : x)));
          })
          .catch(() => {}),
      );
      try {
        // Each file on its own: one refused (a folder, a system file, too large) leaves the
        // rest to go in, and is named once at the end.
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
      } catch (e) {
        setError(messageOf(e));
      } finally {
        setAttaching(false);
        setAdding([]);
        previews.forEach((u) => URL.revokeObjectURL(u));
      }
    },
    [open, flush, body, read]
  );
  /** `---` typed on a line of its own: a real divider there, as Notes makes one. */
  const addDivider = async () => {
    if (!open || open.locked || !open.editable) return;
    const guid = open.guid;
    editorRef.current?.flushChange();
    await flush();
    const shown = editorRef.current?.current();
    const text = shown?.text ?? body;
    const at = editorRef.current?.caret() ?? text?.length ?? 0;
    setAttaching(true);
    try {
      await notesLockApi.noteAddDivider(guid, at, text);
      const [nextBody, nextRuns] = await Promise.all([api.noteBody(guid), api.noteRuns(guid)]);
      if (nextBody !== null) setLoadedBody({ guid, text: nextBody });
      setLoadedRuns({ guid, runs: Array.isArray(nextRuns) ? nextRuns : [] });
      await readNow.current();
    } catch (e) {
      setError(messageOf(e));
    } finally {
      setAttaching(false);
    }
  };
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
  attachRef.current = attach;
  useEffect(() => {
    if (!attachOn) return undefined;
    let stop: (() => void) | undefined;
    let cancelled = false;
    // Over the note itself: a file dropped anywhere else is not for it.
    const overNote = (x: number, y: number) => {
      const ratio = window.devicePixelRatio || 1;
      return Boolean((document.elementFromPoint(x / ratio, y / ratio) as HTMLElement | null)?.closest?.(".note-body"));
    };
    try {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          const p = event.payload;
          if (!canAttachRef.current) return setDropping(false);
          if (p.type === "over" || p.type === "enter") setDropping(overNote(p.position.x, p.position.y));
          else if (p.type === "leave") setDropping(false);
          else if (p.type === "drop") {
            setDropping(false);
            if (overNote(p.position.x, p.position.y)) void attachRef.current(p.paths);
          }
        })
        .then((unlisten) => {
          if (cancelled) unlisten();
          else stop = unlisten;
        })
        .catch(() => {});
    } catch {
      // Outside the app shell there is no webview to listen to; the paperclip still works.
    }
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
  canAttachRef.current = canAttach;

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
  }, [open, remove, confirm]);

  /** The row of a note, to put focus on it. */
  const focusRow = (guid: string | null) =>
    window.requestAnimationFrame(() => {
      const row = guid ? rowsRef.current?.querySelector<HTMLElement>(`[data-guid="${CSS.escape(guid)}"]`) : null;
      (row ?? rowsRef.current?.querySelector<HTMLElement>(".note-row"))?.focus();
    });

  /** Up and Down through the list as it is shown, pinned notes first. */
  const step = useCallback(
    (by: 1 | -1) => {
      const order = shownOrder;
      if (order.length === 0) return;
      const at = openGuid ? order.indexOf(openGuid) : -1;
      const next = at < 0 ? order[0] : order[Math.max(0, Math.min(order.length - 1, at + by))];
      pickedBy.current = "keys";
      if (next !== openGuid) void selectNote(next);
      focusRow(next);
    },
    [shownOrder, openGuid, selectNote]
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
  }, [openGuid]);

  // The keys, as Notes on a Mac has them (Ctrl here). Never over a sheet or a menu, which answer
  // their own keys.
  const keys = useRef({ create, find, removeAsked, step, leaveSearch, searching, newFolder });
  keys.current = { create, find, removeAsked, step, leaveSearch, searching, newFolder };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return;
      if (overlayOpen()) return;
      const target = e.target as HTMLElement | null;
      const typing = Boolean(target?.closest?.("input, textarea, select, [contenteditable='true']"));
      const action = noteAction(noteChord(e));
      const k_ = keys.current;
      if (action === "newNote") {
        e.preventDefault();
        if (!e.repeat) void k_.create();
      } else if (action === "newFolder") {
        // New Folder, as Shift-Command-N makes one on a Mac: ready to be named.
        e.preventDefault();
        if (!e.repeat) void k_.newFolder(null);
      } else if (action === "searchAll" || action === "searchFolder") {
        e.preventDefault();
        k_.find(action === "searchAll" ? "all" : "folder");
      } else if (typing) {
        return;
      } else if (e.key === "Escape" && k_.searching) {
        e.preventDefault();
        k_.leaveSearch();
      } else if (action === "deleteNote") {
        e.preventDefault();
        if (!e.repeat) void k_.removeAsked();
      } else if (action === "next" || action === "previous") {
        // Not from a control with arrows of its own — a picker, the format panel.
        if (target && target !== document.body && !target.closest(".note-rows, .note-body, .notes-list-head")) return;
        if (target?.closest(".note-body") && target.closest("button, a, [role='checkbox']")) return;
        e.preventDefault();
        k_.step(action === "next" ? 1 : -1);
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
      // Known at once, not when React gets to it: New Note pressed in the same moment hands
      // this text over first (`create`), and must not find the note still empty.
      composingRef.current = { ...c, body: next };
      setComposing((was) => (was ? { ...was, body: next } : was));
    } else type(next, nextRuns);
  };

  // What Apple holds, taken into the editor when nothing is being typed — a change made on
  // the phone arrives in the open note without it being reopened.
  // Keyed to Apple's copy alone: a save, a keystroke or a re-render is never a reason to
  // put the editor back to an older text.
  const adopted = useRef<string | null>(null);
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
  /** The folders a note can move to, for the bar's folder menu and the row's Move to Folder. */
  const moveOptions = useMemo(
    () => [
      // "No folder" only for an account without Apple's default "Notes" folder;
      // with one, it was a second "Notes" that meant something else.
      ...(folders.some((f) => f.guid === DEFAULT_FOLDER) ? [] : [{ value: ALL, label: t("sidebar.notes") }]),
      ...folders.filter((f) => f.guid !== TRASH_FOLDER && f.sharedBy == null && !lockedFolder(f.guid)).map((f) => ({ value: f.guid, label: f.title })),
    ],
    [folders, lang, lockedFolder],
  );
  /** The folders the sidebar shows: those inside a folded one left out, each with whether it
   * holds folders and whether it is open. */
  const shownFolders = useMemo(() => {
    const rows = nested.filter(({ folder: f }) => f.guid !== TRASH_FOLDER);
    const out: { folder: NoteFolder; depth: number; parent: boolean; open: boolean }[] = [];
    let hiddenBelow: number | null = null;
    rows.forEach(({ folder: f, depth }, i) => {
      if (hiddenBelow !== null && depth > hiddenBelow) return;
      hiddenBelow = null;
      const parent = (rows[i + 1]?.depth ?? 0) > depth;
      const open = parent && openFolders.has(f.guid);
      if (parent && !open) hiddenBelow = depth;
      out.push({ folder: f, depth, parent, open });
    });
    return out;
  }, [nested, openFolders]);

  /** A row clicked: the one function for every row, so the list is not drawn again for it. */
  const pick = (note: Note, e: React.MouseEvent) => {
    if (dragged.current) return;
    pickedBy.current = e.detail > 0 ? "pointer" : "keys";
    setTrail([]);
    if (lockedNote(note)) {
      askNotePassword(note, "unlock");
      void selectNote(note.guid);
      return;
    }
    // A locked note clicked again, already open: on into its password field.
    if (e.detail > 0 && note.locked && note.guid === openGuid)
      document.querySelector<HTMLInputElement>(".notes .note-lock-field")?.focus();
    void selectNote(note.guid);
  };
  const pickRef = useRef(pick);
  pickRef.current = pick;
  const pickRow = useCallback((note: Note, e: React.MouseEvent) => pickRef.current(note, e), []);
  /**
   * A row right-clicked, or its menu key pressed: the note opens, as a click opens it, and its
   * menu shows. A locked note has only its password to offer, so it opens with no menu.
   */
  const menuFor = (note: Note, at: { x: number; y: number }) => {
    if (note.guid !== openGuid) void selectNote(note.guid);
    if (!note.locked && !lockedFolder(note.folderGuid)) setNoteMenu({ guid: note.guid, ...at, alignRight: false });
  };
  const menuRef = useRef(menuFor);
  menuRef.current = menuFor;
  const menuRow = useCallback((note: Note, at: { x: number; y: number }) => menuRef.current(note, at), []);
  /**
   * A note dragged onto a folder in the sidebar is moved there, as in Notes. Done with the
   * pointer rather than the page's own drag and drop, which the window keeps for files dropped
   * from outside. A press that moves a few pixels becomes a drag; the click after it is no pick.
   */
  const [dragging, setDragging] = useState<{ guid: string; title: string; x: number; y: number; over: string | null; folder?: boolean } | null>(null);
  /** A folder dragged onto another goes inside it; onto All iCloud, to the top level. */
  const grabFolder = (f: NoteFolder, e: React.PointerEvent) => {
    if (e.button !== 0 || f.guid === DEFAULT_FOLDER || f.guid === TRASH_FOLDER) return;
    const start = { x: e.clientX, y: e.clientY };
    let going = false;
    dragged.current = false;
    const targetAt = (x: number, y: number) =>
      (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>("[data-folder-guid]")?.dataset.folderGuid ?? null;
    const move = (m: PointerEvent) => {
      if (!going && Math.hypot(m.clientX - start.x, m.clientY - start.y) < 6) return;
      going = true;
      dragged.current = true;
      setDragging({ guid: f.guid, title: f.title, x: m.clientX, y: m.clientY, over: targetAt(m.clientX, m.clientY), folder: true });
    };
    const up = (u: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      if (!going) return;
      setDragging(null);
      const to = targetAt(u.clientX, u.clientY);
      if (to) moveFolderRef.current(f.guid, to === ALL ? null : to);
      window.setTimeout(() => {
        dragged.current = false;
      }, 0);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const dragged = useRef(false);
  const grabRow = useCallback((note: Note, e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const start = { x: e.clientX, y: e.clientY };
    let going = false;
    dragged.current = false;
    const folderAt = (x: number, y: number) =>
      (document.elementFromPoint(x, y) as HTMLElement | null)?.closest<HTMLElement>("[data-folder-guid]")?.dataset.folderGuid ?? null;
    const move = (m: PointerEvent) => {
      if (!going && Math.hypot(m.clientX - start.x, m.clientY - start.y) < 6) return;
      going = true;
      dragged.current = true;
      setDragging({ guid: note.guid, title: wordsOnly(note.title), x: m.clientX, y: m.clientY, over: folderAt(m.clientX, m.clientY) });
    };
    const up = (u: PointerEvent) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      if (!going) return;
      setDragging(null);
      const to = folderAt(u.clientX, u.clientY);
      if (to && to !== ALL && to !== note.folderGuid) moveNoteRef.current(note.guid, to);
      // The click that ends a drag is not a pick.
      window.setTimeout(() => {
        dragged.current = false;
      }, 0);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }, []);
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
        Boolean(n && !n.locked && !lockedNote(n) && n.editable && !ahead.current.has(n.guid) && pending.current?.guid !== n.guid),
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
  }, [openGuid, bodyShown, sections, lockedNote]);

  // "Opening…" only for a note slow to arrive: one read in a moment draws straight away, and
  // the spinner it used to show first was a flash on every note opened.
  const waiting = Boolean(open && !open.locked && (body === null || (open.editable && runs === null)));
  const [slow, setSlow] = useState(false);
  /** The note whose read just came back with no text in the library. */
  const [noText, setNoText] = useState<string | null>(null);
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
  const showSubfolders = !searching && !tag && childFolders.length > 0;
  const visibleLock = noteLock || folderPaneLock || (composing && lockedFolder(composing.folderGuid));
  const individualLock = selectedNote && visibleLock === noteProtectionId(selectedNote.guid) ? selectedNote : null;
  const folderGate = visibleLock && (
    <EmptyState className="notes-empty" icon={<LockKeyhole size={28} strokeWidth={1.5} />}
      action={individualLock
        ? { label: t("notes.unlockLocalNote"), run: () => askNotePassword(individualLock, "unlock") }
        : { label: t("notes.unlockFolder"), run: () => askFolderPassword(visibleLock, "unlock") }}>
      {t(individualLock ? "notes.localNotePasswordLocked" : "notes.folderPasswordLocked")}
    </EmptyState>
  );
  const shownCount = (id: string) => (id === ALL ? counts.all : counts.per.get(id)) || "";
  const chooseFolder = (guid: string) => {
    setTag(null);
    const lock = lockedFolder(guid);
    if (lock) {
      setQuery("");
      askFolderPassword(lock, "unlock");
    }
    setFolder(guid);
  };
  const lockAgain = (id: string) => {
    leave();
    setOpenFolderLocks((opened) => {
      const next = new Map(opened);
      next.delete(protectionScope(folderLocks, id));
      return next;
    });
  };
  const noteProtectionActions = selectedNote && !lockedFolder(selectedNote.folderGuid) ? (
    folderLocks.has(noteProtectionId(selectedNote.guid))
      ? [
          individualLock
            ? { label: t("notes.unlockLocalNote"), run: () => askNotePassword(selectedNote, "unlock") }
            : {
                label: t("notes.lockNow"),
                icon: <LockKeyhole size={15} strokeWidth={2} />,
                run: () => lockAgain(noteProtectionId(selectedNote.guid)),
              },
          { label: t("notes.removeLocalNoteProtection"), run: () => askNotePassword(selectedNote, "remove") },
        ]
      : [{ label: t("notes.protectNote"), icon: <LockKeyhole size={15} />, run: () => {
          leave();
          askNotePassword(selectedNote, "set");
        } }]
  ) : [];

  return (
    <div
      className={`notes${detail ? " is-detail" : ""}${FLOAT ? " is-float" : ""}`}
      ref={notesRef}
      style={{
        ...(foldersWidth ? { "--folders-w": `${foldersWidth}px` } : {}),
        ...(listWidth ? { "--list-w": `${listWidth}px` } : {}),
      } as React.CSSProperties}
    >
      <NotePicture key={JSON.stringify([...folderLocks, ...openFolderLocks])} />
      {dragging && (
        <div className="note-drag-ghost" style={{ left: dragging.x + 12, top: dragging.y + 10 }} aria-hidden="true">
          {dragging.title || t("notes.newNote")}
        </div>
      )}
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
        aria-orientation="vertical"
        onPointerDown={(e) => {
          // The list of notes' edge, dragged as the folders' is: up to the same width.
          const box = notesRef.current?.getBoundingClientRect();
          const side = foldersRef.current?.getBoundingClientRect().width ?? 0;
          if (!box) return;
          e.preventDefault();
          e.currentTarget.setPointerCapture(e.pointerId);
          const move = (m: PointerEvent) => setListWidth(clampList(m.clientX - box.left - side));
          const up = () => {
            window.removeEventListener("pointermove", move);
            window.removeEventListener("pointerup", up);
            setListWidth((w) => {
              if (w) keepListWidth(w);
              return w;
            });
          };
          window.addEventListener("pointermove", move);
          window.addEventListener("pointerup", up);
        }}
      />
      <aside className="notes-folders" aria-label={t("notes.foldersAria")} ref={foldersRef}>
        {/* The folders and tags scroll; New Folder and the account below them stay in view. */}
        <div className="notes-folders-scroll">
        <button
          className={`source-row notes-folder${dragging?.folder && dragging.over === ALL ? " is-drop-root" : ""}`}
          data-folder-guid={ALL}
          aria-current={!tag && folder === ALL}
          onClick={() => { setTag(null); setFolder(ALL); }}
        >
          <FolderOpen className="notes-folder-glyph" size={16} strokeWidth={2} aria-hidden="true" />
          <span className="source-name notes-folder-name">{t("notes.allICloud")}</span>
          <span className="count notes-folder-count">{shownCount(ALL)}</span>
        </button>
        {shownFolders
          .map(({ folder: f, depth, parent, open }) => {
            const lockedHere = lockedFolder(f.guid) !== null;
            const canProtect = f.sharedBy == null;
            const sharedAs = f.sharedBy == null ? null : f.sharedBy ? t("notes.sharedBy", { name: f.sharedBy }) : t("notes.sharedWithYou");
            if (renamingFolder === f.guid) {
              return (
                <input
                  key={f.guid}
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
                  style={depth > 0 ? { paddingLeft: `${8 + depth * 16}px` } : undefined}
                />
              );
            }
            const openMenu = (x: number, y: number, alignRight: boolean) =>
              setFolderMenu({ folder: f, x, y, alignRight });
            return (
              <div
                key={f.guid}
                className={`notes-folder-row${folderMenu?.folder.guid === f.guid ? " is-menu" : ""}${dragging?.over === f.guid ? " is-drop" : ""}`}
                data-folder-guid={lockedHere || f.guid === TRASH_FOLDER ? undefined : f.guid}
                onPointerDown={(e) => { if (!lockedHere) grabFolder(f, e); }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  if (canProtect) openMenu(e.clientX, e.clientY, false);
                }}
              >
                {parent && (
                  <button
                    className={`notes-folder-fold${open ? " is-open" : ""}`}
                    aria-label={f.title}
                    aria-expanded={open}
                    tabIndex={-1}
                    style={{ left: `${2 + depth * 16}px` }}
                    onClick={() => foldFolder(f.guid, !open)}
                  >
                    <ChevronRight size={12} strokeWidth={2.5} aria-hidden="true" />
                  </button>
                )}
                <button
                  className="source-row notes-folder"
                  aria-current={!tag && folder === f.guid}
                  aria-expanded={parent ? open : undefined}
                  onClick={() => {
                    if (dragged.current) return;
                    chooseFolder(f.guid);
                  }}
                  onDoubleClick={() => {
                    if (parent && !dragged.current) foldFolder(f.guid, !open);
                  }}
                  style={{ paddingLeft: `${22 + depth * 16}px` }}
                >
                  {lockedHere ? (
                    <LockKeyhole className="notes-folder-glyph" size={16} aria-label={t("notes.locked")} />
                  ) : sharedAs ? (
                    <Users className="notes-folder-glyph" size={16} strokeWidth={2} aria-label={sharedAs} />
                  ) : (
                    <Folder className="notes-folder-glyph" size={16} strokeWidth={2} aria-hidden="true" />
                  )}
                  <span className="source-name notes-folder-name" title={sharedAs ? `${f.title} (${sharedAs})` : f.title}>{f.title}</span>
                  <span className="count notes-folder-count">{shownCount(f.guid)}</span>
                </button>
                {canProtect && (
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
            aria-current={!tag && folder === TRASH_FOLDER}
            onClick={() => { setTag(null); setFolder(TRASH_FOLDER); }}
          >
            <Trash2 className="notes-folder-glyph" size={16} strokeWidth={2} aria-hidden="true" />
            <span className="source-name notes-folder-name">{t("notes.recentlyDeleted")}</span>
            <span className="count notes-folder-count">{counts.per.get(TRASH_FOLDER) || ""}</span>
          </button>
        )}
        {tags.length > 0 && (
          <div className="notes-tags" role="group" aria-label={t("notes.tags")}>
            {/* Folded and unfolded by its heading, as Notes folds its Tags; kept as left. */}
            <button
              className={`notes-tags-title${tagsOpen ? " is-open" : ""}`}
              aria-expanded={tagsOpen}
              onClick={() => foldTags(!tagsOpen)}
            >
              {t("notes.tags")}
              <ChevronRight size={12} strokeWidth={2.5} aria-hidden="true" />
            </button>
            {tagsOpen && <div className="notes-tags-list">
              {tags.map(([name, under]) => (
                <button
                  key={name}
                  className="notes-tag"
                  aria-pressed={tag === name}
                  title={String(under.length)}
                  onClick={() => { setFolder(ALL); setTag(tag === name ? null : name); }}
                >
                  #{name}
                </button>
              ))}
            </div>}
          </div>
        )}
        </div>
        <button className="side-add" onClick={() => void newFolder(null)}>
          <FolderPlus size={15} strokeWidth={2} aria-hidden="true" />
          {t("notes.newFolder")}
        </button>
        {folderMenu && (
          <RowMenu
            at={folderMenu}
            onClose={() => setFolderMenu(null)}
            entries={[
              ...(folderLocks.has(folderMenu.folder.guid) ? [
                lockedFolder(folderMenu.folder.guid)
                  ? { label: t("notes.unlockFolder"), run: () => chooseFolder(folderMenu.folder.guid) }
                  : { label: t("notes.lockNow"), run: () => lockAgain(folderMenu.folder.guid) },
                { label: t("notes.removeFolderPassword"), run: () => askFolderPassword(folderMenu.folder.guid, "remove") },
              ] : [
                { label: t("notes.protectFolder"), run: () => { leave(); askFolderPassword(folderMenu.folder.guid, "set"); } },
              ]),
              ...(!lockedFolder(folderMenu.folder.guid) && folderMenu.folder.guid !== DEFAULT_FOLDER ? [
                null,
                { label: t("notes.renameFolder"), run: () => setRenamingFolder(folderMenu.folder.guid) },
                { label: t("notes.newFolder"), run: () => void newFolder(folderMenu.folder.guid) },
                { label: t("notes.deleteFolder"), danger: true, run: () => void deleteFolder(folderMenu.folder) },
              ] : []),
            ]}
          />
        )}
        <AppFoot />
      </aside>

      <section className="notes-list" aria-label={t("sidebar.notes")}>
        <header className="pane-head notes-list-head">
          <PaneTitle count={notes.length === 1 ? t("notes.countOne") : t("notes.countMany", { count: notes.length })}>{heading}</PaneTitle>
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
            <ArrowDownUp size={17} strokeWidth={2} aria-hidden="true" />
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
            disabled={busy || folder === TRASH_FOLDER || sharedFolder || !!selectedLock}
          >
            <SquarePen size={18} strokeWidth={2} aria-hidden="true" />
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
        <div className="notes-list-scroll" ref={rowsRef} hidden={sections.length === 0 && !showSubfolders}>
          {showSubfolders && (
            <section className="notes-subfolders" aria-label={t("notes.subfolders")}>
              <button
                type="button"
                className={`notes-section notes-section-fold${subfoldersFolded ? "" : " is-open"}`}
                aria-expanded={!subfoldersFolded}
                aria-controls={subfolderListId}
                onClick={() => setSubfoldersFolded((folded) => !folded)}
              >
                <span className="notes-section-name">{t("notes.subfolders")}</span>
                <ChevronRight className="notes-section-chevron" size={14} strokeWidth={2.4} aria-hidden="true" />
              </button>
              <ul id={subfolderListId} className="notes-subfolder-list" hidden={subfoldersFolded}>
                {childFolders.map((child) => (
                  <li key={child.guid}>
                    <button
                      type="button"
                      className="source-row notes-subfolder"
                      onClick={() => {
                        chooseFolder(child.guid);
                        if (rowsRef.current) rowsRef.current.scrollTop = 0;
                      }}
                    >
                      {lockedFolder(child.guid) ? (
                        <LockKeyhole className="notes-folder-glyph" size={13} aria-label={t("notes.locked")} />
                      ) : (
                        <Folder className="notes-folder-glyph" size={16} strokeWidth={2} aria-hidden="true" />
                      )}
                      <span className="source-name notes-folder-name" title={child.title}>{child.title}</span>
                      <span className="count notes-folder-count">{shownCount(child.guid)}</span>
                      <ChevronRight className="notes-section-chevron" size={13} aria-hidden="true" />
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}
          <NoteRows open={openGuid} rowsRef={rowsRef} sections={sections} chosen={chosenNote} onPick={pickRow} onGrab={grabRow} onMenu={menuRow} pinnedFolded={pinnedFolded} onFoldPinned={foldPinned} found={foundWords} pictures={pictures} lockedNote={lockedNote} />
        </div>
        {noteMenu && selectedNote?.guid === noteMenu.guid && !selectedNote.locked && selectedNote.sharedBy == null && !folderPaneLock && !lockedFolder(selectedNote.folderGuid) && (
          <RowMenu
            at={noteMenu}
            onClose={() => setNoteMenu(null)}
            entries={
              !open ? noteProtectionActions : open.folderGuid === TRASH_FOLDER
                ? [
                    { label: t("notes.recover"), run: () => void recover() },
                    null,
                    { label: t("notes.deleteNow"), danger: true, run: () => void remove() },
                  ]
                : [
                    {
                      label: open.pinned ? t("notes.unpin") : t("notes.pin"),
                      icon: open.pinned ? <PinOff size={15} strokeWidth={2} /> : <Pin size={15} strokeWidth={2} />,
                      run: () => void pin(),
                    },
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
                    ...noteProtectionActions,
                    null,
                    { label: t("common.delete"), icon: <Trash2 size={15} strokeWidth={2} />, danger: true, run: () => void remove() },
                  ]
            }
          />
        )}

        {loaded && notes.length === 0 && !showSubfolders && !error && !(arriving && !searching) && (
          searching ? (
            <EmptyState className="notes-empty">
              {scoped ? t("notes.nothingMatchesInFolder", { query: query.trim() }) : t("notes.nothingMatches", { query: query.trim() })}
            </EmptyState>
          ) : folder === TRASH_FOLDER ? (
            <EmptyState className="notes-empty" icon={<Trash2 size={28} strokeWidth={1.5} />}>
              {t("notes.trashEmpty")}
            </EmptyState>
          ) : (
            <EmptyState className="notes-empty" icon={<SquarePen size={28} strokeWidth={1.5} />}>
              {t("notes.emptyHint")}
            </EmptyState>
          )
        )}
        {notes.length === 0 && !searching && (
          <Arriving service="notes" text={t("notes.arriving")} className="notes-empty" />
        )}
      </section>

      <article ref={noteBodyRef} className={`note-body${dropping ? " is-dropping" : ""}`} aria-label={t("notes.note")}>
        {visibleLock ? (
          <>
            {!FLOAT && detail && (
              <button className="compact-back" onClick={() => setDetail(false)}>
                <ChevronLeft size={18} aria-hidden="true" />
                <span>{heading}</span>
              </button>
            )}
            {folderGate}
          </>
        ) : <>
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
              <ChevronLeft size={18} strokeWidth={2.25} aria-hidden="true" />
              <span>{heading}</span>
            </button>
            {/* Back to where a link was followed from, as Notes shows it after a link. */}
            {!composing && trail.length > 0 && (
              <button
                className="note-link-back"
                title={trail[trail.length - 1].title}
                onClick={goBack}
              >
                <ChevronLeft size={17} strokeWidth={2.4} aria-hidden="true" />
                <span>{trail[trail.length - 1].guid === open?.guid ? t("notes.linkBack") : wordsOnly(trail[trail.length - 1].title) || t("notes.linkBack")}</span>
              </button>
            )}
            {/* A new note: its editing tools in the same rounded bar. */}
            {composing && canEdit && (
              <div className="toolbar-group note-bar-actions">
                <FormatRibbon
                  status={status}
                  onStyle={(style) => editorRef.current?.setStyle(style)}
                  onMark={(mark) => editorRef.current?.toggleMark(mark)}
                  onQuote={() => editorRef.current?.toggleQuote()}
                  onColour={(c) => editorRef.current?.setColour(c)}
                  onIndent={(by) => editorRef.current?.indent(by)}
                  onMove={(by) => editorRef.current?.moveLines(by)}
                  onLink={() => editorRef.current?.openLink()}
                  onChecklist={() => editorRef.current?.toggleChecklist()}
                />
              </div>
            )}
            {!composing && open && !open.locked && (
              <div className="toolbar-group note-bar-actions">
                {/* The editing tools in the rounded bar while the note is wide enough; the Aa button and
                    its panel when it is not. */}
                {canEdit && !inTrash && open.editable && (wideNote ? (
                  <>
                    <FormatRibbon
                      status={status}
                      onStyle={(style) => editorRef.current?.setStyle(style)}
                      onMark={(mark) => editorRef.current?.toggleMark(mark)}
                      onQuote={() => editorRef.current?.toggleQuote()}
                      onColour={(c) => editorRef.current?.setColour(c)}
                      onIndent={(by) => editorRef.current?.indent(by)}
                      onMove={(by) => editorRef.current?.moveLines(by)}
                      onLink={() => editorRef.current?.openLink()}
                      onChecklist={() => editorRef.current?.toggleChecklist()}
                      onAttach={canAttach ? () => void pickAttachment() : undefined}
                      attaching={attaching || busy}
                    />
                    <span className="fr-sep" aria-hidden="true" />
                  </>
                ) : (
                  <>
                    <button
                      className={`tool notes-aa${formatAt ? " is-on" : ""}`}
                      aria-label={t("notes.format")}
                      aria-haspopup="dialog"
                      aria-expanded={Boolean(formatAt)}
                      title={t("notes.formatHint")}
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
                        <Paperclip size={17} strokeWidth={2} aria-hidden="true" />
                      </button>
                    )}
                    <button
                      className="tool"
                      aria-label={t("notes.makeChecklist")}
                      aria-pressed={Boolean(status?.checklist)}
                      title={t("notes.makeChecklist")}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => editorRef.current?.toggleChecklist()}
                    >
                      <ListChecks size={18} strokeWidth={2} aria-hidden="true" />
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
                ))}
                {!inTrash && !open.locked && (
                  <button
                    className="tool"
                    aria-label={t("notes.exportMarkdown")}
                    title={t("notes.exportMarkdown")}
                    onClick={() => void exportNote()}
                    disabled={body === null}
                  >
                    <Share size={17} strokeWidth={2} aria-hidden="true" />
                  </button>
                )}
                {!FLOAT && !protectedFolder(open.folderGuid) && !folderLocks.has(noteProtectionId(open.guid)) && (
                  <button
                    className="tool"
                    aria-label={t("notes.floatNote")}
                    title={t("notes.floatNote")}
                    onClick={() => {
                      void flush();
                      api.noteFloat(open.guid, wordsOnly(open.title)).catch((e) => setError(messageOf(e)));
                    }}
                  >
                    <PictureInPicture2 size={17} strokeWidth={2} aria-hidden="true" />
                  </button>
                )}
                {!inTrash && !shared && (
                  <button
                    className="tool"
                    aria-label={noteProtectionActions[0]?.label}
                    title={noteProtectionActions[0]?.label}
                    onClick={() => noteProtectionActions[0]?.run()}
                  >
                    <LockKeyhole size={17} aria-hidden="true" />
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
                      <PinOff size={17} strokeWidth={2} aria-hidden="true" />
                    ) : (
                      <Pin size={17} strokeWidth={2} aria-hidden="true" />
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
                    <Trash2 size={17} strokeWidth={2} aria-hidden="true" />
                  </button>
                )}
              </div>
            )}
            {!composing && open?.locked && opened && (
              <div className="toolbar-group note-bar-actions">
                <button className="tool has-label note-lock-now" onClick={lockNow} title={t("notes.lockNowHint")}>
                  <LockKeyholeOpen size={16} strokeWidth={2} aria-hidden="true" />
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
              if (noteAction(noteChord(e.nativeEvent)) === "finish") {
                e.preventDefault();
                leave();
              }
            }}
          >
            <NoteEditor
              // One editor per note, so nothing typed in one can be shown in another.
              key={composing || (open && adoptedKey.current === open.guid) ? `composing-${composeSeq.current}` : open?.guid}
              ref={editorRef}
              text={composing ? composing.body : (draft ?? body ?? "")}
              runs={composing ? draftRuns.current : formatSafe ? runs : null}
              editable={!attaching}
              autoFocus={Boolean(composing)}
              label={composing ? t("notes.newNoteLabel") : `${open?.title ?? t("notes.note")}`}
              placeholder={composing ? t("notes.newNote") : undefined}
              onChange={apply}
              onStatus={setStatus}
              onBlur={leave}
              noteGuid={composing ? null : open?.guid ?? null}
              onAttach={canAttach && !composing && !busy ? () => void pickAttachment() : undefined}
              onDivider={composing ? undefined : () => void addDivider()}
              found={composing ? undefined : foundWords}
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
                        <Paperclip size={18} strokeWidth={2} />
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
            autoFocus={pickedBy.current === "pointer"}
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
          loaded && <EmptyState className="note-pick">{t("notes.selectNote")}</EmptyState>
        )}
        {/* The date the note was last changed, at the foot of the note, to the right. */}
        {(composing || open) && (
        <p
          className={`note-when note-when-foot${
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
              : editorDate(composing ? Math.floor(Date.now() / 1000) : (open?.modifiedAt ?? null))}
        </p>
        )}
        </>}
      </article>
      {folderPassword && (
        <FolderPassword
          key={folderPassword.guid + folderPassword.mode + protectionScope(folderLocks, folderPassword.guid)}
          request={folderPassword}
          locks={folderLocks}
          sharedOpen={folderLocks.has(SHARED_LOCK_ID) && !isProtectionLocked(folderLocks, openFolderLocks, SHARED_LOCK_ID)}
          onClose={() => setFolderPassword(null)}
          onUnlock={(scope, verifier) => setOpenFolderLocks((opened) => new Map(opened).set(scope, verifier))}
          onCommonRequired={() => setFolderPassword({ ...folderPassword })}
        />
      )}
      {confirmSheet}
    </div>
  );
}
