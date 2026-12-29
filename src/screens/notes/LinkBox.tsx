import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Link, Type, Unlink } from "lucide-react";
import { icon } from "../../components/icon";
import { Portal } from "../../components/Portal";
import { useI18n } from "../../lib/i18n";
import { api } from "../../lib/ipc";
import { linkAddress } from "./linking";
import { foldText } from "./found";

/** A title or heading of the note, as a link can go to it: where its line starts, how deep it
 *  is, its words, and its id when it has one of its own. */
export type LinkSection = { at: number; rank: number; title: string; id: string | null };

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
  /** The note's own sections, and the one the link there goes to now. */
  sections: LinkSection[];
  section: string | null;
};

/**
 * Add Link (Command-K on a Mac), drawn as Notes' own link popover and as this app's other
 * glass surfaces are: one field for the address, a second for the words to show only when
 * nothing is selected, and Link to Section — the note's headings, which typing narrows — no
 * buttons. Return adds it, Escape or a click away leaves the note as it
 * was; on a link already there, the unlink symbol in the field takes it off.
 */
export function LinkBox({
  ask,
  onDone,
  onSection,
  onRemove,
  onCancel,
}: {
  ask: LinkAsk;
  onDone: (href: string, text: string) => void;
  onSection: (to: LinkSection, text: string) => void;
  onRemove: () => void;
  /** Closed with nothing changed: `back` into the note (Escape, Cancel), or clicked away. */
  onCancel: (back: boolean) => void;
}) {
  const { t } = useI18n();
  const box = useRef<HTMLFormElement | null>(null);
  const [address, setAddress] = useState(ask.section ? "" : (ask.href ?? ""));
  const [text, setText] = useState("");
  const [wrong, setWrong] = useState(false);
  // What was typed narrows the sections; an address put in for them does not.
  const [typed, setTyped] = useState("");
  const [active, setActive] = useState(-1);
  const list = useRef<HTMLDivElement | null>(null);
  const looking = foldText(typed.trim());
  const sections = linkAddress(typed) ? [] : ask.sections.filter((s) => foldText(s.title).includes(looking));
  const top = Math.min(...ask.sections.map((s) => s.rank));
  useEffect(() => {
    list.current?.querySelector(".is-active")?.scrollIntoView({ block: "nearest" });
  }, [active]);
  const field = useRef<HTMLInputElement | null>(null);
  const [pos, setPos] = useState({ left: ask.at.x, top: ask.at.bottom + 6, width: 280 });
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    // Inside the note: as wide as there is room for, up to 280, never over the list beside it.
    const area = ask.within;
    const room = Math.max(200, area.right - area.left - 16);
    const width = Math.min(280, room);
    const height = el.offsetHeight;
    const lo = Math.max(8, area.left + 8);
    const hi = Math.min(window.innerWidth, area.right) - width - 8;
    const left = Math.max(lo, Math.min(ask.at.x - 12, hi));
    const floor = Math.min(window.innerHeight, area.bottom) - 8;
    const below = ask.at.bottom + 6;
    const top = below + height <= floor ? below : Math.max(Math.max(8, area.top + 4), ask.at.top - height - 6);
    setPos({ left, top, width });
  }, [ask, wrong, sections.length]);
  // A link just copied is what is wanted nine times in ten: offered in the field, selected, so
  // Return takes it and typing replaces it — as Mac apps offer the clipboard's address.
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
  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) onCancel(false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onCancel(true);
      }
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
  }, [onCancel]);

  const title = ask.href ? t("notes.editLink") : t("notes.addLink");
  return (
    <Portal>
      <form
        ref={box}
        className="link-box popover"
        role="dialog"
        aria-label={title}
        style={{ left: pos.left, top: pos.top, width: pos.width }}
        onSubmit={(e) => {
          e.preventDefault();
          if (sections[active]) {
            onSection(sections[active], text.trim());
            return;
          }
          // Nothing changed on the link there.
          if (ask.href && address === (ask.section ? "" : ask.href)) {
            onCancel(true);
            return;
          }
          const href = linkAddress(address);
          if (!href) {
            setWrong(true);
            return;
          }
          onDone(href, text);
        }}
      >
        <div className="search-field link-box-field">
          <Link {...icon("sm")} aria-hidden="true" />
          <input
            ref={field}
            autoFocus
            aria-label={t("notes.linkTo")}
            value={address}
            inputMode="url"
            spellCheck={false}
            autoCapitalize="off"
            autoComplete="off"
            placeholder={t("notes.linkPlaceholder")}
            aria-invalid={wrong}
            aria-describedby={wrong ? "link-box-wrong" : undefined}
            onChange={(e) => {
              setAddress(e.target.value);
              setTyped(e.target.value);
              // Words that find a section are for it: Return takes the first.
              const words = foldText(e.target.value.trim());
              setActive(words && ask.sections.some((s) => foldText(s.title).includes(words)) ? 0 : -1);
              setWrong(false);
            }}
            onKeyDown={(e) => {
              if ((e.key !== "ArrowDown" && e.key !== "ArrowUp") || !sections.length || e.nativeEvent.isComposing) return;
              e.preventDefault();
              setActive((at) => Math.max(-1, Math.min(sections.length - 1, at + (e.key === "ArrowDown" ? 1 : -1))));
            }}
            role={ask.sections.length ? "combobox" : undefined}
            aria-expanded={ask.sections.length ? sections.length > 0 : undefined}
            aria-controls={sections.length ? "link-box-sections" : undefined}
            aria-activedescendant={sections[active] ? `link-section-${sections[active].at}` : undefined}
          />
          {ask.href && (
            <button type="button" className="icon-button small" aria-label={t("notes.removeLink")} title={t("notes.removeLink")} onClick={onRemove}>
              <Unlink {...icon("sm")} aria-hidden="true" />
            </button>
          )}
        </div>
        {ask.needsText && (
          <div className="search-field link-box-field">
            <Type {...icon("sm")} aria-hidden="true" />
            <input aria-label={t("notes.linkText")} value={text} placeholder={t("notes.linkTextPlaceholder")} onChange={(e) => setText(e.target.value)} />
          </div>
        )}
        {wrong && (
          <p id="link-box-wrong" className="link-box-wrong" role="alert">
            {t("notes.linkWrong")}
          </p>
        )}
        {sections.length > 0 && (
          <div className="link-box-sections">
            <span className="link-box-caption" id="link-box-caption">{t("notes.linkToSection")}</span>
            <div ref={list} id="link-box-sections" className="link-box-list" role="listbox" aria-labelledby="link-box-caption">
              {sections.map((s, i) => (
                <div
                  key={s.at}
                  id={`link-section-${s.at}`}
                  role="option"
                  aria-selected={s.id !== null && s.id === ask.section}
                  className={`row-menu-item${i === active ? " is-active" : ""}`}
                  style={{ "--depth": s.rank - top } as React.CSSProperties}
                  onPointerMove={() => setActive(i)}
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => onSection(s, text.trim())}
                >
                  <span className="row-menu-check" aria-hidden="true">{s.id !== null && s.id === ask.section ? "✓" : ""}</span>
                  <span className="row-menu-label">{s.title}</span>
                </div>
              ))}
            </div>
          </div>
        )}
        {/* Return in either field adds it, as in Notes; Escape leaves. */}
        <button type="submit" hidden aria-hidden="true" tabIndex={-1} />
      </form>
    </Portal>
  );
}
