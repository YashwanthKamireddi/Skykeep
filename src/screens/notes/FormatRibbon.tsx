import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, Link, ListChecks, Paperclip } from "lucide-react";
import type { EditorStatus } from "./NoteEditor";
import { STYLE } from "./rich";
import { useI18n, type Key } from "../../lib/i18n";
import { COLOURS, GLYPHS, MARKS, STYLES } from "./FormatPanel";

/** A list's look, drawn as the phone's menu draws it: its marks and three lines. */
const ListGlyph = ({ marks }: { marks: "dots" | "dashes" | "numbers" }) => (
  <svg width="22" height="18" viewBox="0 0 22 18" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round">
    <path d="M8 3h13M8 9h13M8 15h13" />
    {marks === "dots" && <path d="M2.2 3h.1M2.2 9h.1M2.2 15h.1" strokeWidth="3.2" />}
    {marks === "dashes" && <path d="M1 3h3M1 9h3M1 15h3" />}
    {marks === "numbers" && (
      <g stroke="none" fill="currentColor" fontSize="6" fontWeight="700" fontFamily="system-ui, sans-serif">
        <text x="1" y="5">1</text>
        <text x="1" y="11">2</text>
        <text x="1" y="17">3</text>
      </g>
    )}
  </svg>
);

/** The lists, as the phone's menu offers them. */
const LISTS: { style: number; label: Key; marks: "dots" | "dashes" | "numbers" }[] = [
  { style: STYLE.bulleted, label: "notes.listBulleted" as Key, marks: "dots" },
  { style: STYLE.dashed, label: "notes.listDashed" as Key, marks: "dashes" },
  { style: STYLE.numbered, label: "notes.listNumbered" as Key, marks: "numbers" },
];

/**
 * The Aa panel laid along the top of the note as a ribbon: the paragraph style and the text
 * colour as drop-downs, and bold, italic, underline, strikethrough, link, the line tools and
 * the list as buttons. Nothing in it takes the cursor out of the note (each press is held off
 * the focus), so a style is chosen and typing goes on.
 */
export function FormatRibbon({
  status,
  onStyle,
  onMark,
  onQuote,
  onColour,
  onIndent,
  onMove,
  onLink,
  onChecklist,
  onAttach,
  attaching,
}: {
  status: EditorStatus | null;
  onStyle: (style: number | null) => void;
  onMark: (mark: "bold" | "italic" | "underline" | "strike") => void;
  onQuote: () => void;
  onColour: (colour: number | null) => void;
  onIndent: (by: 1 | -1) => void;
  onMove: (by: 1 | -1) => void;
  onLink: () => void;
  onChecklist: () => void;
  /** Add a picture or file; absent where the backend cannot (notes/attach.ts). */
  onAttach?: () => void;
  attaching?: boolean;
}) {
  const { t } = useI18n();
  const [menu, setMenu] = useState<"style" | "colour" | "list" | null>(null);
  const box = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!menu) return undefined;
    const down = (e: MouseEvent) => {
      if (!box.current?.contains(e.target as Node)) setMenu(null);
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && setMenu(null);
    document.addEventListener("mousedown", down);
    window.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("mousedown", down);
      window.removeEventListener("keydown", key);
    };
  }, [menu]);

  const current = status?.style ?? null;
  const isCurrent = (style: number | null) =>
    style === null ? current === null || current === STYLE.body : current === style;
  const styleName = t((STYLES.find((s) => s.style !== null && s.style === current && !LISTS.some((l) => l.style === s.style))?.label ?? "notes.styleBody") as Key);
  const colour = status?.colour ?? null;

  return (
    <div
      ref={box}
      className="format-ribbon"
      role="toolbar"
      aria-label={t("notes.format")}
      // Presses here never take the cursor out of the note.
      onMouseDown={(e) => e.preventDefault()}
    >
      <div className="fr-drop">
        <button
          type="button"
          className="fr-button fr-style"
          aria-haspopup="menu"
          aria-expanded={menu === "style"}
          title={t("notes.paragraphStyle")}
          onClick={() => setMenu((m) => (m === "style" ? null : "style"))}
        >
          <span>{styleName}</span>
          <ChevronDown size={13} strokeWidth={2.2} aria-hidden="true" />
        </button>
        {menu === "style" && (
          <div className="fr-menu fp-styles" role="menu" aria-label={t("notes.paragraphStyle")}>
            {STYLES.filter((x) => !LISTS.some((l) => l.style === x.style)).map(({ style, label, className, mark }) => (
              <button
                key={label}
                type="button"
                role="menuitemradio"
                aria-checked={isCurrent(style)}
                className={`fp-style ${className}`}
                onClick={() => {
                  onStyle(style);
                  setMenu(null);
                }}
              >
                <span className="fp-check" aria-hidden="true">{isCurrent(style) && <Check size={15} strokeWidth={2} />}</span>
                {mark && <span className="fp-list-mark" aria-hidden="true">{mark}</span>}
                <span>{t(label)}</span>
              </button>
            ))}
          </div>
        )}
      </div>

      <span className="fr-sep" aria-hidden="true" />
      {MARKS.map(({ mark, label, glyph }) => (
        <button
          key={mark}
          type="button"
          className="fr-button fp-mark"
          aria-label={t(label)}
          aria-pressed={Boolean(status?.[mark])}
          title={t(label)}
          onClick={() => onMark(mark)}
        >
          {glyph}
        </button>
      ))}
      <button
        type="button"
        className="fr-button fp-mark"
        aria-label={status?.link ? t("notes.editLink") : t("notes.addLink")}
        aria-pressed={Boolean(status?.link)}
        title={status?.link ? t("notes.editLink") : t("notes.addLink")}
        onClick={onLink}
      >
        <Link size={15} strokeWidth={2} aria-hidden="true" />
      </button>

      <span className="fr-sep" aria-hidden="true" />
      {[
        { label: t("notes.decreaseIndent"), glyph: GLYPHS.outdent, run: () => onIndent(-1) },
        { label: t("notes.increaseIndent"), glyph: GLYPHS.indent, run: () => onIndent(1) },
        { label: t("notes.moveLineUp"), glyph: GLYPHS.up, run: () => onMove(-1) },
        { label: t("notes.moveLineDown"), glyph: GLYPHS.down, run: () => onMove(1) },
        { label: t("notes.blockQuote"), glyph: GLYPHS.quote, run: onQuote, on: Boolean(status?.quote) },
      ].map(({ label, glyph, run, on }) => (
        <button key={label} type="button" className="fr-button fp-mark" aria-label={label} title={label} aria-pressed={on} onClick={run}>
          {glyph}
        </button>
      ))}


      {/* The lists, as a drop-down: bulleted, dashed and numbered; the one on again turns it off. */}
      <div className="fr-drop">
        <button
          type="button"
          className="fr-button fp-mark"
          aria-haspopup="menu"
          aria-expanded={menu === "list"}
          aria-pressed={LISTS.some((l) => l.style === current)}
          title={t("notes.lists" as Key)}
          aria-label={t("notes.lists" as Key)}
          onClick={() => setMenu((m) => (m === "list" ? null : "list"))}
        >
          {GLYPHS.list}
          <ChevronDown size={12} strokeWidth={2.2} aria-hidden="true" />
        </button>
        {menu === "list" && (
          <div className="fr-menu fp-styles fr-lists" role="menu" aria-label={t("notes.lists" as Key)}>
            <button
              type="button"
              role="menuitemradio"
              aria-checked={!LISTS.some((l) => l.style === current)}
              className="fp-style fp-list"
              onClick={() => {
                if (LISTS.some((l) => l.style === current)) onStyle(null);
                setMenu(null);
              }}
            >
              <span className="fp-check" aria-hidden="true" />
              <span>{t("notes.linkNoSection")}</span>
            </button>
            <span className="fr-menu-sep" aria-hidden="true" />
            {LISTS.map(({ style, label, marks }) => (
              <button
                key={label}
                type="button"
                role="menuitemradio"
                aria-checked={current === style}
                className="fp-style fp-list"
                onClick={() => {
                  onStyle(current === style ? null : style);
                  setMenu(null);
                }}
              >
                <span className="fp-check" aria-hidden="true">{current === style && <Check size={15} strokeWidth={2} />}</span>
                <span className="fr-list-glyph"><ListGlyph marks={marks} /></span>
                <span>{t(label)}</span>
              </button>
            ))}
          </div>
        )}
      </div>
      <button
        type="button"
        className="fr-button fp-mark"
        aria-label={t("notes.makeChecklist")}
        aria-pressed={Boolean(status?.checklist)}
        title={t("notes.makeChecklist")}
        onClick={onChecklist}
      >
        <ListChecks size={17} strokeWidth={2} aria-hidden="true" />
      </button>
      <span className="fr-sep" aria-hidden="true" />
      <div className="fr-drop">
        <button
          type="button"
          className="fr-button fr-colour"
          aria-haspopup="menu"
          aria-expanded={menu === "colour"}
          title={t("notes.textColour")}
          onClick={() => setMenu((m) => (m === "colour" ? null : "colour"))}
        >
          <span
            className={`fr-swatch${colour ? "" : " is-none"}`}
            style={colour ? ({ "--swatch": `var(--note-c${colour})` } as React.CSSProperties) : undefined}
            aria-hidden="true"
          />
          <ChevronDown size={13} strokeWidth={2.2} aria-hidden="true" />
        </button>
        {menu === "colour" && (
          <div className="fr-menu fr-colours fp-colours" role="radiogroup" aria-label={t("notes.textColour")}>
            <button
              type="button"
              role="radio"
              aria-checked={!colour}
              aria-label={t("notes.noColour")}
              title={t("common.none")}
              className="fp-colour is-none"
              onClick={() => {
                onColour(null);
                setMenu(null);
              }}
            />
            {COLOURS.map(({ colour: c, label }) => (
              <button
                key={c}
                type="button"
                role="radio"
                aria-checked={colour === c}
                aria-label={t(label)}
                title={t(label)}
                className="fp-colour"
                style={{ "--swatch": `var(--note-c${c})` } as React.CSSProperties}
                onClick={() => {
                  onColour(c);
                  setMenu(null);
                }}
              />
            ))}
          </div>
        )}
      </div>
      {onAttach && (
        <>
          <span className="fr-sep" aria-hidden="true" />
          <button
            type="button"
            className="fr-button fp-mark"
            aria-label={t("notes.addAttachment")}
            title={t("notes.addAttachment")}
            disabled={attaching}
            onClick={onAttach}
          >
            <Paperclip size={16} strokeWidth={2} aria-hidden="true" />
          </button>
        </>
      )}
    </div>
  );
}
