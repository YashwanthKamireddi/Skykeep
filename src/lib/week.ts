/**
 * The week as this computer keeps it: the day it starts on and its weekend, from the region's
 * own (CLDR), or the first day chosen in Settings › Calendar. Calendar lays its views out by it
 * (screens/calendar/model.ts), and every date field's month starts on the same day
 * (components/DateField).
 */

/** Which day a week starts on and which days are the weekend, 0 for Sunday as `getDay` counts. */
export type WeekInfo = { firstDay: number; weekend: number[] };

// For an engine without `Intl.Locale#getWeekInfo` (WebKitGTK's, for one), CLDR's own answer
// for the regions that differ from a Monday start and a Saturday–Sunday weekend.
const SUNDAY_FIRST = new Set(
  ("AG AS BD BR BS BT BW BZ CA CO DM DO ET GT GU HK HN ID IL IN JM JP KE KH KR LA MH MM MO MT MX " +
    "MZ NI NP PA PE PH PK PR PT PY SA SG SV TH TT TW UM US VE VI WS YE ZA ZW").split(" ")
);
const SATURDAY_FIRST = new Set("AE AF BH DJ DZ EG IQ IR JO KW LY OM QA SD SY".split(" "));
const FRIDAY_SATURDAY = new Set("BH DZ EG IQ IL JO KW LY OM QA SA SD SY YE".split(" "));

/** The week of `locale`'s region: Monday first in Britain, Sunday in the US, Saturday in Egypt. */
export function weekInfoOf(locale: string): WeekInfo {
  try {
    const l = new Intl.Locale(locale) as Intl.Locale & {
      getWeekInfo?: () => { firstDay: number; weekend: number[] };
      weekInfo?: { firstDay: number; weekend: number[] };
    };
    const info = l.getWeekInfo?.() ?? l.weekInfo;
    // Intl counts Monday 1 to Sunday 7; `getDay`, Sunday 0 to Saturday 6.
    if (info) return { firstDay: info.firstDay % 7, weekend: info.weekend.map((d) => d % 7) };
    const region = l.maximize().region ?? "US";
    return {
      firstDay: SUNDAY_FIRST.has(region) ? 0 : SATURDAY_FIRST.has(region) ? 6 : 1,
      weekend: region === "IN" ? [0] : region === "IR" ? [5] : region === "AF" ? [4, 5] : FRIDAY_SATURDAY.has(region) ? [5, 6] : [6, 0],
    };
  } catch {
    return { firstDay: 0, weekend: [6, 0] };
  }
}

/** The first day chosen in Settings: "auto" for the locale's, else a day (`getDay`'s number). */
export type WeekStartChoice = "auto" | "0" | "1" | "6";
export const WEEK_KEY = "quince.weekStart";
export function weekStartChoice(): WeekStartChoice {
  try {
    const v = window.localStorage.getItem(WEEK_KEY);
    return v === "0" || v === "1" || v === "6" ? v : "auto";
  } catch {
    return "auto";
  }
}

/**
 * The locale dates are written in: the system's (LC_TIME before LANG, src-tauri/src/appearance.rs),
 * which the backend puts in every window before its first line runs (lib.rs, "time-locale"),
 * so the first frame already has the right week; else the engine's language.
 */
function systemTimeLocale(): string | null {
  const tag = typeof window === "undefined" ? null : (window as { __timeLocale?: unknown }).__timeLocale;
  if (typeof tag !== "string" || !tag) return null;
  try {
    new Intl.Locale(tag);
    return tag;
  } catch {
    return null;
  }
}
export const timeLocale =
  systemTimeLocale() ??
  ((typeof navigator !== "undefined" && navigator.language) || Intl.DateTimeFormat().resolvedOptions().locale);

/** The locale's own first day, whatever Settings chose. */
export const localeFirstDay = () => weekInfoOf(timeLocale).firstDay;

/** Told as `quince:week` whenever the week changes (Settings, or another window's choice). */
export const WEEK_CHANGED = "quince:week";

/** The first day of the week now: the one chosen in Settings, else the region's. */
export function firstDayNow(): number {
  const choice = typeof window === "undefined" ? "auto" : weekStartChoice();
  return choice === "auto" ? weekInfoOf(timeLocale).firstDay : Number(choice);
}

/** Calls `run` whenever the first day may have changed; answers the way to stop. */
export function onWeekStart(run: () => void): () => void {
  const stored = (e: StorageEvent) => {
    if (e.key === WEEK_KEY || e.key === null) run();
  };
  window.addEventListener(WEEK_CHANGED, run);
  window.addEventListener("storage", stored);
  return () => {
    window.removeEventListener(WEEK_CHANGED, run);
    window.removeEventListener("storage", stored);
  };
}
