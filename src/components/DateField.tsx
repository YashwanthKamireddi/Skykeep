import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { icon } from "./icon";
import { useI18n } from "../lib/i18n";
import { pad2, useClock } from "../lib/when";
import { firstDayNow, onWeekStart } from "../lib/week";
import { Portal } from "./Portal";
import { useSegments } from "./segments";

type Ymd = { y: number; m: number; d: number };

const PARTS = ["day", "month", "year"] as const;
const FORMAT: Intl.DateTimeFormatOptions = { day: "numeric", month: "short", year: "numeric" };

function parseIso(value: string): Ymd | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  return m ? { y: Number(m[1]), m: Number(m[2]), d: Number(m[3]) } : null;
}
const iso = ({ y, m, d }: Ymd) => `${String(y).padStart(4, "0")}-${pad2(m)}-${pad2(d)}`;
const daysIn = (y: number, m: number) => new Date(Date.UTC(y, m, 0)).getUTCDate();
/** A local date for any year: `new Date(y, …)` reads 0–99 as 1900–1999. */
function local({ y, m, d }: Ymd): Date {
  const at = new Date(2000, m - 1, d);
  at.setFullYear(y);
  return at;
}
const ymdOf = (at: Date): Ymd => ({ y: at.getFullYear(), m: at.getMonth() + 1, d: at.getDate() });
/** The day kept inside its month: 31 January a month on is 28 February, as a Mac steps it. */
const fit = (y: number, m: number, d: number): Ymd => ({ y, m, d: Math.min(d, daysIn(y, m)) });

/**
 * A day, as a Mac's date field takes one: the day, month and year each a segment the arrows
 * step and digits fill (components/segments.ts), and a click opens a month to pick from, its
 * week starting where this computer's does (Settings › Calendar, or the region's). Return keeps
 * it, Escape closes the month or puts back what was being typed.
 *
 * The browser's date input drew a different field in every engine — Chromium's "12/23/2026"
 * with its own calendar glyph, WebKitGTK's toolkit box — and none of them looked like the
 * app around it.
 */
export function DateField({
  value,
  onChange,
  label,
  min,
  max,
  disabled = false,
  autoFocus = false,
  className = "",
  onEnter,
}: {
  /** `YYYY-MM-DD`, or "" for no day yet. */
  value: string;
  onChange: (day: string) => void;
  label: string;
  min?: string;
  max?: string;
  disabled?: boolean;
  autoFocus?: boolean;
  className?: string;
  /** Return pressed, with the day as it now stands (Go to Date goes there). */
  onEnter?: (day: string) => void;
}) {
  const words = useI18n();
  const { dateParts, dateText, t } = words;
  const firstDay = useSyncExternalStore(onWeekStart, firstDayNow, firstDayNow);
  const [draft, setDraft] = useState<Ymd | null>(null);
  const kept = parseIso(value);
  const shown = draft ?? kept;
  const [open, setOpen] = useState(false);
  /** The month the calendar shows: the day's own until its arrows move it. */
  const [month, setMonth] = useState<{ y: number; m: number } | null>(null);
  const pop = useRef<HTMLDivElement | null>(null);

  const clamp = (at: Ymd): Ymd => {
    const s = iso(at);
    if (min && s < min) return parseIso(min) ?? at;
    if (max && s > max) return parseIso(max) ?? at;
    return at;
  };
  /** The day last kept, ahead of the render that brings it back as `value`. */
  const sent = useRef<string | null>(null);
  const keep = (at: Ymd) => {
    setDraft(null);
    const next = iso(clamp(fit(at.y, at.m, at.d)));
    sent.current = next;
    if (next !== value) onChange(next);
    setMonth(null);
  };
  // Today, moved on at midnight: where an empty field starts, and the day the month marks.
  const now = useClock();
  const base = shown ?? ymdOf(new Date(now));

  const field = useSegments(
    {
      parts: shown ? dateParts(local(shown), FORMAT) : [],
      editable: PARTS,
      step: (type, by) => {
        if (type === "day") keep(ymdOf(new Date(local(base).setDate(base.d + by))));
        else if (type === "month") {
          const at = new Date(base.y, base.m - 1 + by, 1);
          keep(fit(at.getFullYear(), at.getMonth() + 1, base.d));
        } else keep(fit(base.y + by, base.m, base.d));
      },
      digit: (type, digits) => {
        const n = Number(digits);
        /** The day with this digit in: kept once the segment is full, else held. */
        const put = (next: Ymd, full: boolean) => {
          if (full) keep(next);
          else setDraft(next);
          return full ? "done" : "more";
        };
        if (type === "year") return put({ ...base, y: n }, digits.length >= 4);
        const most = type === "day" ? daysIn(base.y, base.m) : 12;
        const v = n > most ? Number(digits.slice(-1)) : n;
        if (v === 0) return "more";
        return put(type === "day" ? { ...base, d: v } : fit(base.y, v, base.d), digits.length >= 2 || v * 10 > most);
      },
      letter: (type, typed) => {
        if (type !== "month") return false;
        const want = typed.toLowerCase();
        for (let m = 1; m <= 12; m++) {
          const name = dateText(new Date(2000, m - 1, 1), { month: "long" }).toLowerCase();
          if (name.startsWith(want)) {
            setDraft(fit(base.y, m, base.d));
            return true;
          }
        }
        return false;
      },
      // Two digits of a year left there are this century's, as a Mac reads "26".
      settle: () => draft && keep(draft.y < 100 ? { ...draft, y: draft.y + 2000 } : draft),
      drop: () => setDraft(null),
      read: (text) => {
        const at = readDate(words, text, base);
        if (at) keep(at);
        return at !== null;
      },
    },
    {
      disabled,
      onEscape: () => {
        if (!open) return false;
        setOpen(false);
        return true;
      },
      onEnter: () => {
        setOpen(false);
        const day = sent.current ?? value;
        sent.current = null;
        onEnter?.(day);
      },
      onPointerUp: () => setOpen((o) => !o),
    },
  );

  // Alt-Down opens the month from the keyboard, as a pop-up opens.
  const onKeyDownCapture = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.altKey && e.key === "ArrowDown" && !disabled) {
      e.preventDefault();
      e.stopPropagation();
      setOpen(true);
    }
  };

  // A press anywhere but the field and its month closes the month.
  useEffect(() => {
    if (!open) return undefined;
    const down = (e: PointerEvent) => {
      const target = e.target as Node;
      if (pop.current?.contains(target) || field.ref.current?.contains(target)) return;
      setOpen(false);
    };
    const away = () => setOpen(false);
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("resize", away);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("resize", away);
    };
  }, [open, field.ref]);

  const [place, setPlace] = useState<{ left: number; top: number } | null>(null);
  useLayoutEffect(() => {
    if (!open) {
      setPlace(null);
      return;
    }
    const at = field.ref.current?.getBoundingClientRect();
    const box = pop.current;
    if (!at || !box) return;
    const pad = 8;
    const below = at.bottom + 4;
    const top = below + box.offsetHeight > window.innerHeight - pad ? Math.max(pad, at.top - 4 - box.offsetHeight) : below;
    const left = Math.max(pad, Math.min(at.left, window.innerWidth - pad - box.offsetWidth));
    setPlace({ left, top });
  }, [open, field.ref]);

  const showing = month ?? { y: base.y, m: base.m };
  const first = new Date(showing.y, showing.m - 1, 1);
  first.setFullYear(showing.y);
  const start = new Date(first);
  start.setDate(1 - ((first.getDay() - firstDay + 7) % 7));
  const days = Array.from({ length: 42 }, (_, i) => new Date(start.getFullYear(), start.getMonth(), start.getDate() + i));
  const { y: thisYear, m: thisMonth, d: thisDay } = ymdOf(new Date(now));
  const today = iso({ y: thisYear, m: thisMonth, d: thisDay });
  const page = (by: number) => {
    const at = new Date(showing.y, showing.m - 1 + by, 1);
    setMonth({ y: at.getFullYear(), m: at.getMonth() + 1 });
  };

  return (
    <>
      <input
        type="text"
        className={`day-field ${className}`.trim()}
        aria-label={label}
        aria-haspopup="dialog"
        aria-expanded={open}
        autoFocus={autoFocus}
        size={Math.max(6, field.value.length)}
        onKeyDownCapture={onKeyDownCapture}
        {...field.props}
        onBlur={(e) => {
          field.props.onBlur();
          if (!pop.current?.contains(e.relatedTarget as Node | null)) setOpen(false);
        }}
      />
      {open && (
        <Portal>
          <div
            ref={pop}
            className="popover day-pop"
            role="dialog"
            aria-label={label}
            style={place ? { left: place.left, top: place.top } : { left: 0, top: 0, visibility: "hidden" }}
            // The field keeps the focus, and the keys, while the month is open.
            onMouseDown={(e) => e.preventDefault()}
          >
            <div className="day-pop-head">
              <span className="day-pop-title">{dateText(first, { month: "long", year: "numeric" })}</span>
              <button type="button" tabIndex={-1} className="icon-button small" aria-label={t("calendar.previousMonth")} onClick={() => page(-1)}>
                <ChevronLeft {...icon("sm")} aria-hidden="true" />
              </button>
              <button
                type="button"
                tabIndex={-1}
                className="icon-button small day-pop-today"
                aria-label={t("calendar.today")}
                title={t("calendar.today")}
                onClick={() => setMonth({ y: thisYear, m: thisMonth })}
              />
              <button type="button" tabIndex={-1} className="icon-button small" aria-label={t("calendar.nextMonth")} onClick={() => page(1)}>
                <ChevronRight {...icon("sm")} aria-hidden="true" />
              </button>
            </div>
            <div className="day-pop-grid" role="grid">
              {days.slice(0, 7).map((d) => (
                <span key={`w${d.getDay()}`} className="day-pop-wd" aria-hidden="true">
                  {dateText(d, { weekday: "narrow" })}
                </span>
              ))}
              {days.map((d) => {
                const day = iso(ymdOf(d));
                const out = (min !== undefined && day < min) || (max !== undefined && day > max);
                return (
                  <button
                    key={day}
                    type="button"
                    tabIndex={-1}
                    className={`day-pop-day${d.getMonth() !== first.getMonth() ? " is-out" : ""}${day === today ? " is-today" : ""}${shown && day === iso(shown) ? " is-chosen" : ""}`}
                    aria-label={dateText(d, { dateStyle: "full" })}
                    aria-pressed={Boolean(shown && day === iso(shown))}
                    disabled={out}
                    onClick={() => {
                      keep(ymdOf(d));
                      setOpen(false);
                    }}
                  >
                    {d.getDate()}
                  </button>
                );
              })}
            </div>
          </div>
        </Portal>
      )}
    </>
  );
}

/**
 * A date typed as a person writes one, in this machine's order: "24/12/2026" or "12/24/2026",
 * "24 Dec", "Dec 24 2026", "2026-12-24". A part left out is the field's own (the year, most
 * often). Null when it cannot be read.
 */
function readDate({ dateParts, dateText }: { dateParts: (d: Date, o: Intl.DateTimeFormatOptions) => Intl.DateTimeFormatPart[]; dateText: (d: Date, o: Intl.DateTimeFormatOptions) => string }, raw: string, base: Ymd): Ymd | null {
  const text = raw.trim().toLowerCase();
  if (!text) return null;
  const isoAt = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(text);
  if (isoAt) return valid(Number(isoAt[1]), Number(isoAt[2]), Number(isoAt[3]));
  const tokens = text.match(/\p{L}+|\d+/gu) ?? [];
  let month: number | null = null;
  const numbers: number[] = [];
  for (const tok of tokens) {
    if (/^\d+$/.test(tok)) numbers.push(Number(tok));
    else if (month === null) {
      for (let m = 1; m <= 12 && month === null; m++) {
        const long = dateText(new Date(2000, m - 1, 1), { month: "long" }).toLowerCase();
        if (tok.length >= 3 ? long.startsWith(tok) : long === tok) month = m;
      }
    }
  }
  // The order this machine writes a numeric date in: day first, month first, or year first.
  const order = dateParts(new Date(2000, 10, 22), { day: "numeric", month: "numeric", year: "numeric" })
    .map((p) => p.type)
    .filter((type) => type === "day" || type === "month" || type === "year");
  let y = base.y;
  let m = month ?? base.m;
  let d: number | null = null;
  if (month !== null) {
    if (numbers[0] !== undefined) d = numbers[0];
    if (numbers[1] !== undefined) y = numbers[1];
    if (d !== null && d > 31 && numbers[1] !== undefined) [d, y] = [numbers[1], numbers[0]];
  } else {
    const want = order.filter((type) => numbers.length >= 3 || type !== "year");
    want.forEach((type, i) => {
      const n = numbers[i];
      if (n === undefined) return;
      if (type === "day") d = n;
      else if (type === "month") m = n;
      else y = n;
    });
  }
  if (d === null) return null;
  if (y < 100) y += 2000;
  return valid(y, m, d);
}

function valid(y: number, m: number, d: number): Ymd | null {
  if (m < 1 || m > 12 || d < 1 || d > daysIn(y, m)) return null;
  return { y, m, d };
}
