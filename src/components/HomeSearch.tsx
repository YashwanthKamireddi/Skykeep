/**
 * One search across every app, at the top of Home, as Spotlight searches a Mac: notes,
 * reminders, events, contacts, files and photos, the best few of each under its app's name,
 * and a choice opens that very thing in its app's own window. Since each app became a window
 * of its own there was nowhere to look across all six, and on Windows there is no desktop
 * search for Skykeep to stand in.
 *
 * It asks what the desktop's search asks (`search_everything`, search.rs), so it answers from
 * the library on this computer, offline, and opens a result the way a desktop search result
 * opens (`app_reveal`, search_provider.rs `open_app`). Asked a moment after the last key, each
 * question numbered: the backend skips one overtaken while it waited, and an answer that lands
 * after a newer question was asked is dropped here. What was found stays until the next answer
 * replaces it, never flashing empty in between.
 *
 * Keyboard first: Ctrl+F or Ctrl+K (⌘F, ⌘K) comes to the field from anywhere in the window;
 * Up and Down move through the results while the field keeps the keys; Return opens one;
 * Escape clears the field, and a second Escape leaves it. While results show they take the
 * place of the account and the apps; cleared, Home is back as it was.
 */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { api, contactPhotoSrc, nextSearchSeq, pictureSrc, type SearchGroup, type SearchHit } from "../lib/ipc";
import { appName, t, useI18n } from "../lib/i18n";
import { composing } from "../lib/keys";
import { modalOpen } from "../lib/screen";
import { dateText } from "../lib/when";
import { SearchField } from "./SearchField";
import { Face } from "./Face";
import { APPS } from "./Launcher";
import { usePublicNoteIds } from "../lib/noteFolderLocks";
import { matchesNoteTitle } from "../screens/notes/found";

/** The best few of each app, as the desktop's search lists them (search_provider.rs EACH). */
const EACH = 5;
/** How long after the last key the library is asked: a word typed fast asks once. */
const SETTLE = 80;

const thisYear = () => new Date().getFullYear();
/** A result's date: the year only when it is not this one; the time for a timed event or due. */
function dated(secs: number, withTime: boolean): string {
  const d = new Date(secs * 1000);
  return dateText(d, {
    day: "numeric",
    month: "short",
    ...(d.getFullYear() === thisYear() ? {} : { year: "numeric" }),
    ...(withTime ? { hour: "numeric", minute: "2-digit" } : {}),
  });
}

/** `text` with where the typed words fall marked. */
function Marked({ text, marks }: { text: string; marks: [number, number][] }) {
  if (!marks.length) return <>{text}</>;
  const out: ReactNode[] = [];
  let from = 0;
  marks.forEach(([a, b], i) => {
    if (a < from) return;
    if (a > from) out.push(text.slice(from, a));
    out.push(<mark key={i}>{text.slice(a, b)}</mark>);
    from = b;
  });
  if (from < text.length) out.push(text.slice(from));
  return <>{out}</>;
}

function initials(name: string): string {
  const words = name.trim().split(/\s+/).filter((w) => /\p{L}/u.test(w[0] ?? ""));
  return ((words[0]?.[0] ?? "") + (words.length > 1 ? words[words.length - 1][0] : "")).toUpperCase();
}

type Item = { app: string; hit: SearchHit };

/** What a result says under its title, and the date it shows at its end. */
function lines(app: string, hit: SearchHit): { detail: string | null; marked: boolean; when: string | null } {
  const detail =
    app === "notes" ? (hit.locked ? t("notes.locked") : hit.detail ?? t("notes.noAdditionalText")) : hit.detail;
  const timed = (app === "reminders" || app === "calendar") && !hit.allDay;
  return {
    detail,
    marked: detail === hit.detail,
    when: hit.when == null || app === "contacts" ? null : dated(hit.when, timed),
  };
}

export function HomeSearch({ onSummon, children }: {
  /** Ctrl+F or Ctrl+K was pressed: whatever hides Home (another section shown) brings it back. */
  onSummon: () => void;
  /** Home itself, shown while nothing is searched. */
  children: ReactNode;
}) {
  const { t } = useI18n();
  const [query, setQuery] = useState("");
  /** The newest answer drawn, and the words it answered. */
  const [found, setFound] = useState<{ q: string; groups: SearchGroup[] } | null>(null);
  const [at, setAt] = useState(0);
  const field = useRef<HTMLInputElement | null>(null);
  const list = useRef<HTMLDivElement | null>(null);
  /** The newest question; an answer to any other is dropped. */
  const asked = useRef(0);

  useEffect(() => {
    const q = query.trim();
    const mine = ++asked.current;
    if (!q) {
      setFound(null);
      return undefined;
    }
    const timer = window.setTimeout(() => {
      api.searchEverything(q, { seq: nextSearchSeq(), each: EACH }).then(
        (answer) => {
          // Null: a newer question was asked meanwhile, and its answer is the one shown.
          if (!answer || mine !== asked.current) return;
          setFound({ q, groups: answer.groups.filter((g) => APPS.some((a) => a.key === g.app)) });
          setAt(0);
        },
        () => {
          // The library could not be read this time: what was found stays; the next key asks again.
        },
      );
    }, SETTLE);
    return () => window.clearTimeout(timer);
  }, [query]);

  const publicNotes = usePublicNoteIds();
  const shown = useMemo(() => {
    if (!query.trim() || !found) return null;
    if (!publicNotes) return found;
    const groups = found.groups.flatMap((group) => {
      if (group.app !== "notes") return [group];
      const hits = group.hits.flatMap((hit) => {
        if (publicNotes.has(hit.id)) return [hit];
        if (!matchesNoteTitle(hit.title, found.q)) return [];
        return [{ ...hit, detail: null, detailMarks: [], picture: false, locked: true }];
      });
      return hits.length ? [{ ...group, hits, count: hits.length }] : [];
    });
    return { ...found, groups };
  }, [found, query, publicNotes]);
  const items = useMemo<Item[]>(
    () => (shown ? shown.groups.flatMap((g) => g.hits.map((hit) => ({ app: g.app, hit }))) : []),
    [shown],
  );
  const showing = shown !== null;
  const cur = Math.min(at, Math.max(0, items.length - 1));

  // Ctrl+F or Ctrl+K (⌘ on a Mac) from anywhere in the window: Home, the field, what is in it
  // selected — unless a sheet is up, which keeps the keys.
  // Asked for: Home is shown in the same render, and the field takes the focus as soon as that
  // render is on screen (a field in a hidden section cannot take it).
  const [summoned, setSummoned] = useState(0);
  const summon = useRef(() => {});
  summon.current = () => {
    onSummon();
    setSummoned((n) => n + 1);
  };
  useLayoutEffect(() => {
    if (!summoned) return;
    field.current?.focus();
    field.current?.select();
  }, [summoned]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey) return;
      const k = e.key.toLowerCase();
      if (k !== "f" && k !== "k") return;
      if (modalOpen()) return;
      e.preventDefault();
      summon.current();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  const open = useCallback(
    (i: number) => {
      const item = items[i];
      if (!item) return;
      const { app, hit } = item;
      // The hand-off a desktop search result makes (search_provider.rs `Reveal`).
      const reveal = {
        screen: app,
        id: hit.id,
        within: hit.within,
        at: app === "calendar" ? hit.when : null,
        query: query.trim(),
      };
      void invoke("app_reveal", { key: app, reveal }).catch(() => {});
    },
    [items, query],
  );

  // The selected result kept in view as the keys move it.
  useLayoutEffect(() => {
    if (showing) list.current?.querySelector<HTMLElement>(`#home-hit-${cur}`)?.scrollIntoView({ block: "nearest" });
  }, [cur, showing]);

  const onKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (composing(e)) return;
    if (e.key === "Escape") {
      e.preventDefault();
      if (query) setQuery("");
      else field.current?.blur();
    } else if (e.key === "ArrowDown" && showing && items.length) {
      e.preventDefault();
      setAt(Math.min(items.length - 1, cur + 1));
    } else if (e.key === "ArrowUp" && showing && items.length) {
      e.preventDefault();
      setAt(Math.max(0, cur - 1));
    } else if (e.key === "Enter" && showing && items[cur]) {
      e.preventDefault();
      open(cur);
    }
  };

  const total = found ? found.groups.reduce((n, g) => n + g.count, 0) : 0;
  const empty = items.length === 0;
  let index = 0;

  return (
    <>
      <div className="home-search">
        <SearchField
          ref={field}
          placeholder={t("common.search")}
          aria-label={t("launcher.searchAria")}
          aria-keyshortcuts="Control+F Control+K Meta+F Meta+K"
          role="combobox"
          aria-expanded={showing && !empty}
          aria-controls="home-results"
          aria-autocomplete="list"
          aria-activedescendant={showing && items[cur] ? `home-hit-${cur}` : undefined}
          value={query}
          onChange={setQuery}
          onClear={() => {
            setQuery("");
            field.current?.focus();
          }}
          onKeyDown={onKey}
        />
      </div>
      {/* How many were found, said once each answer lands; drawn nowhere. */}
      <span className="visually-hidden" role="status">
        {shown
          ? empty
            ? t("launcher.searchNoResults", { query: shown.q })
            : total === 1
              ? t("launcher.searchResultsOne")
              : t("launcher.searchResults", { count: total.toLocaleString() })
          : ""}
      </span>
      {shown === null ? (
        children
      ) : empty ? (
        <p className="home-results-none">{t("launcher.searchNoResults", { query: shown.q })}</p>
      ) : (
        <div
          ref={list}
          className="home-results"
          id="home-results"
          role="listbox"
          aria-label={t("launcher.searchResultsAria")}
          // A click on a result leaves the keys in the field.
          onMouseDown={(e) => e.preventDefault()}
        >
          {shown.groups.map((g) => {
            const app = APPS.find((a) => a.key === g.app)!;
            const name = appName(app.service) ?? app.name;
            return (
              <section
                key={g.app}
                className="home-group"
                role="group"
                aria-label={g.count === 1 ? `${name}, ${t("launcher.searchResultsOne")}` : `${name}, ${t("launcher.searchResults", { count: g.count.toLocaleString() })}`}
                data-app={g.app}
              >
                <h3 className="home-group-head" role="presentation">
                  <img src={app.icon} alt="" draggable={false} />
                  <span>{name}</span>
                  {g.count > g.hits.length && <span className="home-group-count">{g.count.toLocaleString()}</span>}
                </h3>
                <div className="home-group-rows">
                  {g.hits.map((hit) => {
                    const i = index++;
                    const l = lines(g.app, hit);
                    return (
                      <div
                        key={hit.id}
                        id={`home-hit-${i}`}
                        role="option"
                        aria-selected={i === cur}
                        className={`home-hit${i === cur ? " is-at" : ""}`}
                        onMouseMove={i === cur ? undefined : () => setAt(i)}
                        onClick={() => open(i)}
                      >
                        {g.app === "contacts" && (
                          <span className="avatar home-hit-face" aria-hidden="true">
                            <Face src={hit.picture ? contactPhotoSrc(hit.id) : null} initials={initials(hit.title)} />
                          </span>
                        )}
                        {g.app === "photos" && (
                          <img className="home-hit-picture" src={pictureSrc(hit.id, "thumb")} alt="" loading="lazy" decoding="async" draggable={false} />
                        )}
                        <span className="home-hit-text">
                          <span className="home-hit-title">
                            <Marked text={hit.title} marks={hit.titleMarks} />
                          </span>
                          {l.detail && (
                            <span className="home-hit-detail">
                              <Marked text={l.detail} marks={l.marked ? hit.detailMarks : []} />
                            </span>
                          )}
                        </span>
                        {l.when && <span className="home-hit-when">{l.when}</span>}
                      </div>
                    );
                  })}
                </div>
              </section>
            );
          })}
        </div>
      )}
    </>
  );
}
