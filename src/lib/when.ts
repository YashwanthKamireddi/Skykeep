/**
 * Dates and times written out in this machine's language, with each kind of format built
 * once and kept.
 *
 * `Date.toLocaleDateString(undefined, options)` builds a new formatter on every call, and a
 * formatter is not cheap — the locale's data is looked up and compiled each time. A calendar
 * week writes out hundreds of dates and times on every redraw, and those builds were most of
 * what made opening a new event stutter. A formatter made once per set of options and kept
 * gives the same text for a fraction of the cost.
 */
import { useEffect, useState } from "react";
import { activeLanguage, storedLanguage } from "./i18n.ts";
import { twelveHour, withHourCycle } from "./hourCycle.ts";

const made = new Map<string, Intl.DateTimeFormat>();

/** The locale dates are written in: the system's own (its region's order and clock) while the
 * language follows the system; the language chosen in Settings when one is chosen, so a person
 * who picks 简体中文 reads 11月15日, not Nov 15. */
export function dateLocale(): string | undefined {
  return storedLanguage() === "auto" ? undefined : activeLanguage();
}

/** A kept formatter; one that writes an hour writes it in the clock chosen or this computer's
 * (hourCycle.ts), not only the language's. */
function formatter(given: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  const options = withHourCycle(given);
  const lang = dateLocale();
  const key = `${lang ?? ""}|${JSON.stringify(options)}`;
  let f = made.get(key);
  if (!f) {
    f = new Intl.DateTimeFormat(lang, options);
    made.set(key, f);
  }
  return f;
}

/** As `date.toLocaleDateString(undefined, options)`, without building a formatter. */
export function dateText(date: Date, options: Intl.DateTimeFormatOptions): string {
  return formatter(options).format(date);
}

/** The pieces `dateText` writes, each named ("day", "month", "hour", "literal"…), for a field
 * that steps one piece of a date or time at a time. */
export function dateParts(date: Date, options: Intl.DateTimeFormatOptions): Intl.DateTimeFormatPart[] {
  return formatter(options).formatToParts(date);
}

/** As `date.toLocaleTimeString(undefined, options)`, without building a formatter. */
export function timeText(date: Date, options: Intl.DateTimeFormatOptions): string {
  return formatter(options).format(date);
}

/** From `start` to `end`, written as the language writes a span ("Dec 15 – 17, 2026",
 * "Dec 15, 2026, 9:00 – 10:00 AM"), one date when both fall on it. */
export function rangeText(start: Date, end: Date, options: Intl.DateTimeFormatOptions): string {
  return formatter(options).formatRange(start, end);
}

/** A number as two digits, as a date field writes its month, day, hour and minute ("07"). */
export const pad2 = (n: number) => String(n).padStart(2, "0");

/** The local midnight that began the day `d` is in. */
export const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate());

/** The local midnight after `t`. */
function nextMidnight(t: number): number {
  const d = new Date(t);
  d.setHours(24, 0, 0, 0);
  return d.getTime();
}

/** The local midnight that began the day `t` is in: the same number all day, for memo keys. */
export function dayOf(t: number): number {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/**
 * The time, moved on only when what a screen says about it can change: at midnight, when
 * "Tomorrow" becomes "Today" and today's notes become yesterday's, as the next of `moments`
 * passes (a reminder on screen falls due and turns red), and when the window comes back after
 * the machine slept past either. Labels worked out from `new Date()` inside memoised rows
 * otherwise stayed as they were drawn: "Tomorrow" after midnight, an overdue reminder never
 * red (desktop audit M4). One timer, not a tick a minute that would redraw a whole list.
 */
export function useClock(moments?: readonly number[]): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    let at = nextMidnight(now);
    for (const m of moments ?? []) if (m > now && m < at) at = m;
    const wait = Math.min(Math.max(0, at - Date.now()) + 50, 2 ** 31 - 1);
    const timer = window.setTimeout(() => setNow(Date.now()), wait);
    const back = () => {
      if (document.visibilityState === "visible" && Date.now() >= at) setNow(Date.now());
    };
    document.addEventListener("visibilitychange", back);
    window.addEventListener("focus", back);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", back);
      window.removeEventListener("focus", back);
    };
  }, [now, moments]);
  return now;
}

/** Whether times are written on a 12-hour clock here: as chosen in Settings, else this
 * computer's, else the date locale's own (hourCycle.ts). */
export function twelveHourClock(): boolean {
  return twelveHour(dateLocale());
}
