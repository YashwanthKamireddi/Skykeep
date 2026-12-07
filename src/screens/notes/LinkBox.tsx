import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Check, ChevronLeft, ChevronRight, CirclePlus, CircleX, Folder, LockKeyhole, NotebookText, Search, X } from "lucide-react";
import { Portal } from "../../components/Portal";
import { useI18n, type Key } from "../../lib/i18n";
import { api, nestFolders, type NoteFolder } from "../../lib/ipc";
import { linkedNote } from "../../lib/links";
import { linkAddress } from "./linking";
import { matchesNoteTitle } from "./found";
import { usePublicNoteIds } from "../../lib/noteFolderLocks";

/** What the box was opened on: where, the link already there, and whether text is asked for. */
export type LinkAsk = {
  /** Where the selection starts across, and its top and foot on screen: the box opens below
   * it, left-aligned with it, or above when there is no room below. */
  at: { x: number; top: number; bottom: number };
  /** The note's own area: the box stays inside it, never over the list or the sidebar. */
  within: { left: number; right: number; top: number; bottom: number };
  /** The address of the link the cursor stands in, to change or take off. */
  href: string | null;
  /** Nothing selected and no link there: the words to show are asked for too. */
  needsText: boolean;
  /** The note being edited: with nothing in Link To, a section of it is what is linked. */
  self?: string | null;
  /** The words selected, or the link's own: the name the link starts with. */
  selected?: string;
};

/** A note a link can point at. */
type Target = { guid: string; title: string };
/** A note in the + list, with where it is filed and when it last changed. */
type Listed = Target & { folder: string | null; at: number };
/** A line a link can go to: its paragraph id, its words and its kind. */
type Section = [string, string, string];

const KIND: Record<string, Key> = {
  title: "notes.styleTitle",
  heading: "notes.styleHeading",
  subheading: "notes.styleSubheading",
  quote: "notes.styleQuote" as Key,
};

/** The address Notes writes for a link to a note, or to a section of it. */
const noteHref = (guid: string, paragraph: string | null) =>
  `applenotes://showNote?identifier=${guid}${paragraph ? `&paragraphID=${paragraph}` : ""}`;

/**
 * Add a Link, laid out as the phone's sheet: ✕ and ✓ at the top; Link To — an address, or a
 * whole note, found by its title or picked with ⊕ from every folder by searching; or else
 * Link to Section, a title, heading, subheading or quote of this same note; and the Name, with
 * a button to clear it. A note and a section exclude each other: choosing one clears the other. Return or ✓ adds it, Escape or ✕
 * leaves the note as it was; on a link already there, Remove Link takes it off.
 */
export function LinkBox({
  ask,
  onDone,
  onRemove,
  onCancel,
}: {
  ask: LinkAsk;
  onDone: (href: string, text: string) => void;
  onRemove: () => void;
  /** Closed with nothing changed: `back` into the note (Escape, Cancel), or clicked away. */
  onCancel: (back: boolean) => void;
}) {
  const { t } = useI18n();
  const box = useRef<HTMLFormElement | null>(null);
  const linked = ask.href ? linkedNote(ask.href) : null;
  const [address, setAddress] = useState(linked ? "" : ask.href ?? "");
  const sectionLinked = Boolean(ask.href && /[?&]paragraphID=/i.test(ask.href) && linked === ask.self);
  const [note, setNote] = useState<Target | null>(linked && !sectionLinked ? { guid: linked, title: "" } : null);
  const [rawFound, setFound] = useState<Target[]>([]);
  const [sections, setSections] = useState<Section[]>([]);
  const [section, setSection] = useState<string | null>(
    ask.href && linked === ask.self ? /[?&]paragraphID=([0-9a-f-]{36})/i.exec(ask.href)?.[1]?.toUpperCase() ?? null : null,
  );
  const [name, setName] = useState(ask.selected ?? "");
  // The name follows the note or section chosen until it is typed in.
  const [named, setNamed] = useState(Boolean(ask.selected?.trim()));
  const [wrong, setWrong] = useState(false);
  // Which view the sheet shows: the fields, the notes to pick from, or the sections.
  const publicNotes = usePublicNoteIds();
  const found = rawFound.filter((target) => !publicNotes || publicNotes.has(target.guid) || matchesNoteTitle(target.title, address)).slice(0, 6);
  const [view, setView] = useState<"main" | "notes" | "sections">("main");
  const [folders, setFolders] = useState<{ folder: NoteFolder; depth: number }[]>([]);
  const [listed, setListed] = useState<Listed[]>([]);
  const [filter, setFilter] = useState("");
  useEffect(() => {
    if (view !== "notes") return undefined;
    let live = true;
    api.noteFolders().then(
      (all) => {
        if (live && Array.isArray(all)) setFolders(nestFolders(all.filter((f) => f.guid !== "TrashFolder-CloudKit")));
      },
      () => {},
    );
    api.notesIn(null).then(
      (notes) => {
        if (live && Array.isArray(notes))
          setListed(
            notes
              .filter((n) => n.folderGuid !== "TrashFolder-CloudKit")
              .map((n) => ({ guid: n.guid, title: n.title, folder: n.folderGuid, at: n.modifiedAt ?? 0 })),
          );
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [view]);
  const groups = (() => {
    const words = filter.trim().toLocaleLowerCase();
    const shown = listed.filter((n) => !words || n.title.toLocaleLowerCase().includes(words));
    const by = new Map<string | null, Listed[]>();
    for (const n of shown) by.set(n.folder, [...(by.get(n.folder) ?? []), n]);
    const out: { key: string; name: string; depth: number; notes: Listed[] }[] = [];
    for (const { folder: f, depth } of folders) {
      const notes = by.get(f.guid);
      if (notes?.length) out.push({ key: f.guid, name: f.title, depth, notes: notes.sort((a, b) => b.at - a.at) });
      by.delete(f.guid);
    }
    const rest = [...by.values()].flat();
    if (rest.length) out.push({ key: "", name: t("sidebar.notes"), depth: 0, notes: rest.sort((a, b) => b.at - a.at) });
    return out;
  })();
  const field = useRef<HTMLTextAreaElement | null>(null);
  const [pos, setPos] = useState({ left: ask.at.x, top: ask.at.bottom + 6, width: 400 });
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const area = ask.within;
    const room = Math.max(240, area.right - area.left - 16);
    const width = Math.min(420, room);
    const height = el.offsetHeight;
    const lo = Math.max(8, area.left + 8);
    const hi = Math.min(window.innerWidth, area.right) - width - 8;
    const left = Math.max(lo, Math.min(ask.at.x - 12, hi));
    const floor = Math.min(window.innerHeight, area.bottom) - 8;
    const below = ask.at.bottom + 6;
    const top = below + height <= floor ? below : Math.max(Math.max(8, area.top + 4), ask.at.top - height - 6);
    setPos({ left, top, width });
  }, [ask, wrong, note, found.length, sections.length, view, listed.length]);
  // A link just copied is what is wanted nine times in ten: offered in the field, selected.
  useEffect(() => {
    if (ask.href) return;
    let live = true;
    api.clipboardRead().then(
      ({ text }) => {
        const offered = text?.trim() ?? "";
        if (!live || !offered || offered.length > 2000 || !linkAddress(offered)) return;
        setAddress((now) => {
          if (now) return now;
          requestAnimationFrame(() => field.current?.select());
          return offered;
        });
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [ask.href]);
  // The note a link already points at, by its title.
  useEffect(() => {
    if (!linked || sectionLinked) return;
    let live = true;
    api.notesIn(null).then(
      (all) => {
        const at = Array.isArray(all) ? all.find((n) => n.guid === linked) : undefined;
        if (live && at) setNote({ guid: linked, title: at.title });
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [linked, sectionLinked]);
  // What is typed is a note's title unless it is an address: the notes that hold it, offered.
  useEffect(() => {
    const typed = address.trim();
    if (note || typed.length < 2 || linkAddress(typed)) {
      setFound([]);
      return undefined;
    }
    let live = true;
    const timer = window.setTimeout(() => {
      api.notesSearch(typed).then(
        (notes) => {
          if (live && Array.isArray(notes)) setFound(notes.map((n) => ({ guid: n.guid, title: n.title })));
        },
        () => {},
      );
    }, 150);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [address, note]);
  // The sections a link can go to are this note's own, asked of Apple.
  const sectionsOf = ask.self ?? null;
  useEffect(() => {
    setSections([]);
    if (!sectionsOf) return undefined;
    let live = true;
    api.noteSections(sectionsOf).then(
      (list) => {
        if (live && Array.isArray(list)) setSections(list);
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [sectionsOf]);
  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) onCancel(false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      if (view !== "main") setView("main");
      else onCancel(true);
    };
    const resize = () => onCancel(true);
    document.addEventListener("mousedown", down);
    window.addEventListener("keydown", key);
    window.addEventListener("resize", resize);
    return () => {
      document.removeEventListener("mousedown", down);
      window.removeEventListener("keydown", key);
      window.removeEventListener("resize", resize);
    };
  }, [onCancel, view]);

  const sectionWords = sections.find(([id]) => id === section)?.[1] ?? null;
  // The name shown: what was typed, or else the section's or the note's own words.
  const shownName = named ? name : note?.title ?? sectionWords ?? name;
  const ready = Boolean(note || linkAddress(address.trim()) || (section && sectionsOf));
  const submit = () => {
    if (note) {
      onDone(noteHref(note.guid, null), shownName);
      return;
    }
    if (section && sectionsOf) {
      onDone(noteHref(sectionsOf, section), shownName);
      return;
    }
    const href = linkAddress(address);
    if (!href) {
      setWrong(true);
      return;
    }
    onDone(href, shownName);
  };
  const title = ask.href ? t("notes.editLink") : t("notes.addLinkSheet" as Key);
  return (
    <Portal>
      <form
        ref={box}
        className="link-box popover link-sheet"
        role="dialog"
        aria-label={title}
        style={{ left: pos.left, top: pos.top, width: pos.width }}
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <header className="link-sheet-head">
          {view === "main" ? (
            <button type="button" className="link-sheet-round" aria-label={t("common.cancel")} onClick={() => onCancel(true)}>
              <X size={16} strokeWidth={2.2} aria-hidden="true" />
            </button>
          ) : (
            <button type="button" className="link-sheet-round" aria-label={t("notes.linkBack" as Key)} onClick={() => setView("main")}>
              <ChevronLeft size={17} strokeWidth={2.2} aria-hidden="true" />
            </button>
          )}
          <span className="link-sheet-title">
            {view === "notes" ? t("notes.linkPick") : view === "sections" ? t("notes.linkSection") : title}
          </span>
          {view === "main" ? (
            <button type="submit" className="link-sheet-round is-done" aria-label={t("common.done" as Key)} disabled={!ready}>
              <Check size={16} strokeWidth={2.4} aria-hidden="true" />
            </button>
          ) : (
            <span className="link-sheet-round is-blank" aria-hidden="true" />
          )}
        </header>

        {view === "main" && (
          <>
            <span className="link-box-label">{t("notes.linkTarget")}</span>
            {note ? (
              <div className="link-sheet-field link-box-note">
                <NotebookText size={15} strokeWidth={2} aria-hidden="true" />
                <span className="link-box-note-name">{note.title || "…"}</span>
                <button
                  type="button"
                  className="link-sheet-clear"
                  aria-label={t("notes.removeLink")}
                  onClick={() => {
                    setNote(null);
                    setSection(null);
                    requestAnimationFrame(() => field.current?.focus());
                  }}
                >
                  <CircleX size={17} strokeWidth={2} aria-hidden="true" />
                </button>
              </div>
            ) : (
              <div className="link-sheet-field is-tall">
                <textarea
                  ref={field}
                  autoFocus
                  rows={2}
                  aria-label={t("notes.linkTo")}
                  value={address}
                  spellCheck={false}
                  autoCapitalize="off"
                  autoComplete="off"
                  placeholder={t("notes.linkPlaceholder")}
                  aria-invalid={wrong}
                  onChange={(e) => {
                    setAddress(e.target.value);
                    setWrong(false);
                    setSection(null);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && !e.shiftKey) {
                      e.preventDefault();
                      submit();
                    }
                  }}
                />
                {/* Every note, folder by folder, to choose one — the phone's ⊕. */}
                <button
                  type="button"
                  className="link-sheet-plus"
                  aria-label={t("notes.linkPick")}
                  title={t("notes.linkPick")}
                  onClick={() => setView("notes")}
                >
                  <CirclePlus size={20} strokeWidth={1.8} aria-hidden="true" />
                </button>
              </div>
            )}
            {!note && found.length > 0 && (
              <div className="link-box-found" role="listbox">
                {found.map((n) => (
                  <button key={n.guid} type="button" role="option" aria-selected="false" onClick={() => { setNote(n); setFound([]); setSection(null); }}>
                    {publicNotes && !publicNotes.has(n.guid)
                      ? <LockKeyhole size={13} aria-label={t("notes.locked")} />
                      : <NotebookText size={13} strokeWidth={2} aria-hidden="true" />}
                    <span>{n.title}</span>
                  </button>
                ))}
              </div>
            )}
            <button
              type="button"
              className="link-sheet-field link-sheet-row"
              disabled={!sectionsOf || sections.length === 0}
              onClick={() => setView("sections")}
            >
              <span>{t("notes.linkSection")}</span>
              <span className="link-sheet-value">{sectionWords ?? t("notes.linkNoSection")}</span>
              <ChevronRight size={16} strokeWidth={2} aria-hidden="true" />
            </button>

            <span className="link-box-label">{t("notes.linkName")}</span>
            <div className="link-sheet-field">
              <input
                aria-label={t("notes.linkName")}
                value={shownName}
                placeholder={t("notes.linkTextPlaceholder")}
                onChange={(e) => {
                  setName(e.target.value);
                  setNamed(true);
                }}
              />
              {shownName && (
                <button
                  type="button"
                  className="link-sheet-clear"
                  aria-label={t("notes.linkClearName" as Key)}
                  onClick={() => {
                    setName("");
                    setNamed(true);
                  }}
                >
                  <CircleX size={17} strokeWidth={2} aria-hidden="true" />
                </button>
              )}
            </div>
            {wrong && (
              <p className="link-box-wrong" role="alert">
                {t("notes.linkWrong")}
              </p>
            )}
            {ask.href && (
              <button type="button" className="link-box-remove" onClick={onRemove}>
                {t("notes.removeLink")}
              </button>
            )}
          </>
        )}

        {view === "notes" && (
          <div className="link-box-pick">
            <div className="link-sheet-field link-box-filter">
              <Search size={14} strokeWidth={2} aria-hidden="true" />
              <input
                autoFocus
                aria-label={t("notes.linkSearchNotes" as Key)}
                placeholder={t("notes.linkSearchNotes" as Key)}
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
              />
            </div>
            <div className="link-box-pick-list" role="listbox" aria-label={t("notes.linkPick")}>
              {groups.map((g) => (
                <div key={g.key} role="group" aria-label={g.name}>
                  <div className="link-box-folder" style={{ paddingLeft: `${6 + g.depth * 12}px` }}>
                    <Folder size={13} strokeWidth={2} aria-hidden="true" />
                    <span>{g.name}</span>
                  </div>
                  {g.notes.map((n) => (
                    <button
                      key={n.guid}
                      type="button"
                      role="option"
                      aria-selected="false"
                      className="link-box-pick-note"
                      style={{ paddingLeft: `${18 + g.depth * 12}px` }}
                      onClick={() => {
                        setNote({ guid: n.guid, title: n.title });
                        setSection(null);
                        setView("main");
                      }}
                    >
                      {publicNotes && !publicNotes.has(n.guid)
                      ? <LockKeyhole size={13} aria-label={t("notes.locked")} />
                      : <NotebookText size={13} strokeWidth={2} aria-hidden="true" />}
                      <span>{n.title}</span>
                    </button>
                  ))}
                </div>
              ))}
              {groups.length === 0 && <p className="link-box-empty">{t("notes.linkNoNotes" as Key)}</p>}
            </div>
          </div>
        )}

        {view === "sections" && (
          <div className="link-box-sections" role="radiogroup" aria-label={t("notes.linkSection")}>
            {[[null, t("notes.linkNoSection"), ""] as [string | null, string, string], ...sections].map(([id, words, kind]) => (
              <button
                key={id ?? "none"}
                type="button"
                role="radio"
                aria-checked={section === id}
                className={`link-box-section is-${kind || "none"}`}
                onClick={() => {
                  setSection(id);
                  if (id) {
                    setNote(null);
                    setAddress("");
                    setFound([]);
                  }
                  setView("main");
                }}
              >
                <span className="link-box-section-check" aria-hidden="true">
                  {section === id && <Check size={14} strokeWidth={2.4} />}
                </span>
                <span className="link-box-section-words">{words}</span>
                {kind && <span className="link-box-section-kind">{t(KIND[kind] ?? "notes.styleHeading")}</span>}
              </button>
            ))}
          </div>
        )}
      </form>
    </Portal>
  );
}
