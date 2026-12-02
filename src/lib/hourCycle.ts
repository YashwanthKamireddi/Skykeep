/**
 * The clock every time is written in: 12-hour ("1:30 PM") or 24-hour ("13:30"), #405.
 *
 * Settings › General › Time Format chooses it. Automatic, the default, follows this computer
 * as a Mac's apps follow its 24-hour switch: GNOME's clock format, Plasma's Region "Time"
 * format, LC_TIME, or Windows' Short time (src-tauri/src/hour_cycle.rs). The engine alone knew
 * only the display language's clock, so an English desktop set to 24 hours read "1 PM".
 *
 * Every time on screen goes through `when.ts`, which adds the cycle here to its formats; a
 * change redraws every component that uses `useI18n` (i18n.ts), in every window.
 */
import { useSyncExternalStore } from "react";

export type TimeFormat = "auto" | "12" | "24";
export type HourCycle = "h12" | "h23";

const KEY = "skykeep.timeFormat";
const CHANGED = "quince://hour-cycle";

const asCycle = (v: unknown): HourCycle | null => (v === "h12" || v === "h23" ? v : null);

function readChoice(): TimeFormat {
  try {
    const v = window.localStorage.getItem(KEY);
    return v === "12" || v === "24" ? v : "auto";
  } catch {
    return "auto";
  }
}

/** The choice, read once and kept: times are written hundreds of times a redraw. */
let choice: TimeFormat = typeof window === "undefined" ? "auto" : readChoice();
/** This computer's clock, as the backend last said it; put in the window before its first line
 * runs (main.rs, "time-locale"), so the first frame already has it. Null: it says nothing. */
let system: HourCycle | null =
  typeof window === "undefined" ? null : asCycle((window as { __hourCycle?: unknown }).__hourCycle);

const heard = new Set<() => void>();
const tell = () => heard.forEach((fn) => fn());

export const storedTimeFormat = (): TimeFormat => choice;

/**
 * The clock to write times in, as chosen or as this computer has it; null leaves the locale's
 * own (no desktop setting and no choice, as on macOS, where the engine already follows it).
 */
export function hourCycle(): HourCycle | null {
  if (choice === "12") return "h12";
  if (choice === "24") return "h23";
  return system;
}

const localeTwelve = new Map<string, boolean>();
/** Whether times are on a 12-hour clock, for the words only such a clock has ("Noon", "3" read
 * as 3 PM), and Calendar's ":00" left off. */
export function twelveHour(locale?: string): boolean {
  const cycle = hourCycle();
  if (cycle) return cycle === "h12";
  const key = locale ?? "";
  let twelve = localeTwelve.get(key);
  if (twelve === undefined) {
    const o = new Intl.DateTimeFormat(locale, { hour: "numeric" }).resolvedOptions() as { hourCycle?: string; hour12?: boolean };
    twelve = o.hourCycle ? o.hourCycle === "h12" || o.hourCycle === "h11" : (o.hour12 ?? true);
    localeTwelve.set(key, twelve);
  }
  return twelve;
}

/** `options` with the clock in it, when they write an hour and don't name a clock themselves. */
export function withHourCycle(options: Intl.DateTimeFormatOptions): Intl.DateTimeFormatOptions {
  const cycle = hourCycle();
  if (!cycle || options.hourCycle || options.hour12 !== undefined) return options;
  if (options.hour === undefined && options.timeStyle === undefined) return options;
  return { ...options, hourCycle: cycle };
}

/** Told whenever the clock changes; answers a function to stop. */
export function onHourCycle(fn: () => void): () => void {
  heard.add(fn);
  return () => heard.delete(fn);
}

/** The choice and the desktop's clock in one value, so a change of either redraws (Settings'
 * own buttons too, when choosing 12-hour on a 12-hour desktop leaves the clock as it was). */
const said = () => `${choice}:${system ?? ""}`;

/** The clock in effect, redrawing the component when it, or the choice, changes. */
export function useHourCycle(): HourCycle | null {
  useSyncExternalStore(onHourCycle, said, said);
  return hourCycle();
}

function saidToBackend(next: TimeFormat) {
  void import("@tauri-apps/api/core")
    .then(({ invoke }) => invoke("time_format_set", { choice: next }))
    .catch(() => {});
}

export function setTimeFormat(next: TimeFormat) {
  try {
    if (next === "auto") window.localStorage.removeItem(KEY);
    else window.localStorage.setItem(KEY, next);
  } catch {
    // Applies in this window for now.
  }
  if (next !== choice) {
    choice = next;
    tell();
  }
  // The alerts the backend writes (a calendar alert's "4:30 PM") follow the same choice.
  saidToBackend(next);
}

function heardSystem(value: unknown) {
  const next = asCycle(value);
  if (next === system) return;
  system = next;
  tell();
}

/**
 * Every window follows: a choice made in Settings (another window's storage), GNOME's clock as
 * it changes (the backend says it), and Plasma's or Windows', asked again whenever a window is
 * focused, as neither says when it changes.
 */
export function followHourCycle() {
  window.addEventListener("storage", (e) => {
    if (e.key !== null && e.key !== KEY) return;
    const next = readChoice();
    if (next === choice) return;
    choice = next;
    tell();
  });
  void import("@tauri-apps/api/core")
    .then(({ invoke }) => {
      const ask = () => invoke<string | null>("system_hour_cycle").then(heardSystem, () => {});
      ask();
      window.addEventListener("focus", ask);
      // Kept in step with this window's choice, for the alerts: a choice made before the
      // backend kept one is not lost.
      saidToBackend(choice);
    })
    .catch(() => {});
  void import("@tauri-apps/api/event")
    .then(({ listen }) => listen(CHANGED, (e) => heardSystem(e.payload)))
    .catch(() => {});
}
