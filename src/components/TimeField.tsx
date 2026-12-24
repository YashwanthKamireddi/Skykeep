import { useState } from "react";
import { twelveHourClock } from "../lib/when";
import { useI18n } from "../lib/i18n";
import { useSegments } from "./segments";

const PARTS = ["hour", "minute", "second", "dayPeriod"] as const;

/**
 * A time of day, as a Mac's time field takes one: the hour, the minutes and AM/PM are each a
 * segment, lit by a click and stepped with the arrows (components/segments.ts), and digits
 * typed fill them. Written as a person says it instead — "9", "930", "9.30pm", "noon" — it is
 * read when the field is left. Shown in this machine's own clock, 12- or 24-hour.
 *
 * Linux's built-in time input is a row of tiny segments that each want their own keys and draw
 * as the toolkit likes: it was where people gave up changing an event's time.
 */
export function TimeField({
  hours,
  minutes,
  seconds,
  onChange,
  label,
  disabled = false,
  className = "",
}: {
  hours: number;
  minutes: number;
  /** Given, the field has seconds too (Adjust Date and Time, to the second). */
  seconds?: number;
  onChange: (hours: number, minutes: number, seconds: number) => void;
  label: string;
  disabled?: boolean;
  className?: string;
}) {
  // Drawn again when the clock changes (Settings › Time Format, or the desktop's).
  const { dateParts } = useI18n();
  /** Digits typed and not yet kept: the time as it reads while they are. */
  const [draft, setDraft] = useState<[number, number, number] | null>(null);
  const was = seconds ?? 0;
  const [h, m, sec] = draft ?? [hours, minutes, was];
  const parts = dateParts(
    new Date(2000, 0, 1, h, m, sec),
    seconds === undefined ? { hour: "numeric", minute: "2-digit" } : { hour: "numeric", minute: "2-digit", second: "2-digit" },
  );
  const twelve = parts.some((p) => p.type === "dayPeriod");
  const keep = (nh: number, nm: number, ns = sec) => {
    setDraft(null);
    if (nh !== hours || nm !== minutes || ns !== was) onChange(nh, nm, ns);
  };

  const field = useSegments(
    {
      parts,
      editable: PARTS,
      step: (type, by) => {
        if (type === "hour") keep((h + by + 24) % 24, m);
        else if (type === "minute") keep(h, (m + by + 60) % 60);
        else if (type === "second") keep(h, m, (sec + by + 60) % 60);
        else keep((h + 12) % 24, m);
      },
      digit: (type, digits) => {
        let n = Number(digits);
        /** The time with this digit in: kept once the segment is full, else held. */
        const put = (next: [number, number, number], full: boolean) => {
          if (full) keep(...next);
          else setDraft(next);
          return full ? "done" : "more";
        };
        if (type === "minute" || type === "second") {
          if (n > 59) n = Number(digits.slice(-1));
          return put(type === "minute" ? [h, n, sec] : [h, m, n], digits.length >= 2 || n > 5);
        }
        if (type !== "hour") return "done";
        const max = twelve ? 12 : 23;
        if (n > max) n = Number(digits.slice(-1));
        // A "0" is the start of nothing on a 12-hour clock: wait for the next digit.
        if (twelve && n === 0) return "more";
        const hour = twelve ? (n % 12) + (h >= 12 ? 12 : 0) : n;
        return put([hour, m, sec], digits.length >= 2 || n * 10 > max);
      },
      letter: (type, typed) => {
        if (type !== "dayPeriod") return false;
        // "p", "pm" or the clock's own word for it, as far as it is typed.
        const want = typed.toLowerCase();
        const am = dayPeriodWord(dateParts, 9).toLowerCase();
        const pm = dayPeriodWord(dateParts, 21).toLowerCase();
        const toPm = "pm".startsWith(want) || pm.startsWith(want);
        const toAm = "am".startsWith(want) || am.startsWith(want);
        if (toPm === toAm) return false;
        keep(toPm ? (h % 12) + 12 : h % 12, m);
        return true;
      },
      settle: () => draft && keep(draft[0], draft[1], draft[2]),
      drop: () => setDraft(null),
      read: (text) => {
        const parsed = parseTime(text);
        if (parsed) keep(parsed[0], parsed[1]);
        return parsed !== null;
      },
    },
    { disabled },
  );

  return (
    <input
      type="text"
      inputMode="text"
      className={`time-field ${className}`.trim()}
      aria-label={label}
      size={Math.max(4, field.value.length)}
      {...field.props}
    />
  );
}

/** How this clock writes the morning or evening ("AM", "PM", "午後"). */
function dayPeriodWord(dateParts: (d: Date, o: Intl.DateTimeFormatOptions) => Intl.DateTimeFormatPart[], hour: number): string {
  return dateParts(new Date(2000, 0, 1, hour), { hour: "numeric" }).find((p) => p.type === "dayPeriod")?.value ?? "";
}

/** `[hours, minutes]`, or null when the text is not a time. */
function parseTime(raw: string): [number, number] | null {
  const t = raw.trim().toLowerCase().replace(/\s+/g, " ");
  if (!t) return null;
  if (t === "noon") return [12, 0];
  if (t === "midnight") return [0, 0];
  const m = t.match(/^(\d{1,2})(?:[:.h ]?(\d{2}))?\s*(a|am|a\.m\.|p|pm|p\.m\.)?$/);
  const compact = t.match(/^(\d{3,4})\s*(a|am|p|pm)?$/);
  let h: number;
  let min: number;
  let mer: string | undefined;
  if (compact && !m?.[2]) {
    const digits = compact[1];
    h = Number(digits.slice(0, digits.length - 2));
    min = Number(digits.slice(-2));
    mer = compact[2];
  } else if (m) {
    h = Number(m[1]);
    min = m[2] ? Number(m[2]) : 0;
    mer = m[3];
  } else {
    return null;
  }
  if (min > 59) return null;
  if (mer) {
    if (h < 1 || h > 12) return null;
    const pm = mer.startsWith("p");
    h = (h % 12) + (pm ? 12 : 0);
  } else if (h > 23) {
    return null;
  } else if (twelveHourClock() && h >= 1 && h <= 7) {
    // "3" in a 12-hour clock means the afternoon, as macOS reads it for an event.
    h += 12;
  }
  return [h, min];
}
