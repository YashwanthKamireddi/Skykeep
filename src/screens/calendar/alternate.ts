/*
 * Calendar's alternate calendar (Settings › General › "Show alternate calendar" on the Mac,
 * "Alternate Calendars" on the iPhone): beside each day, its date in the Chinese, Hebrew or
 * Islamic calendar. Read from the engine's own calendars (Intl), nothing bundled.
 *
 * Chinese is written as Calendar writes it in every language: the day (初五), the month on its
 * first day (十一月), the solar term on its day (冬至) and the New Year (春节). Hebrew and Islamic
 * are written in the interface's language: the day, and the month with it on the month's first.
 * Islamic is the civil (tabular) Hijri calendar, as icloud.com's Calendar reckons it.
 */
import { activeLanguage } from "../../lib/i18n.ts";
import { dateLocale } from "../../lib/when.ts";

export type AlternateCalendar = "chinese" | "hebrew" | "islamic";
export const ALTERNATE_CALENDARS: readonly AlternateCalendar[] = ["chinese", "hebrew", "islamic"];

const INTL: Record<AlternateCalendar, string> = { chinese: "chinese", hebrew: "hebrew", islamic: "islamic-civil" };

/** A day's date in an alternate calendar, short for the grid and whole for a screen reader. */
export type AlternateDay = {
  /** What the grid shows: the day, or the month, term or festival that falls on it. */
  text: string;
  /** The whole date ("5 Tevet 5787"), for the day's label. */
  full: string;
  /** The first day of a month: Calendar marks it in red. */
  monthStarts: boolean;
};

const formatters = new Map<string, Intl.DateTimeFormat>();
function format(locale: string | undefined, options: Intl.DateTimeFormatOptions): Intl.DateTimeFormat {
  const key = `${locale ?? ""}|${JSON.stringify(options)}`;
  let f = formatters.get(key);
  if (!f) {
    f = new Intl.DateTimeFormat(locale, options);
    formatters.set(key, f);
  }
  return f;
}
function parts(f: Intl.DateTimeFormat, d: Date): Record<string, string> {
  const out: Record<string, string> = {};
  for (const p of f.formatToParts(d)) out[p.type] = p.value;
  return out;
}

/*
 * The 24 solar terms, from Minor Cold, by the formula icloud.com's Calendar uses: the instant of
 * term `i` in `year` is a tropical year per year after 1900 plus the term's minutes into it, from
 * 1900's Minor Cold (6 January 1900, 02:05 UT), its day read in UT. Read so, as icloud.com
 * reads it, it lands on the day China has the term (the formula runs some hours late, which
 * China's UT+8 takes back): checked against the 2025–26 solstices and equinoxes.
 */
const TERM_MINUTES = [
  0, 21208, 42467, 63836, 85337, 107014, 128867, 150921, 173149, 195551, 218072, 240693, 263343,
  285989, 308563, 331033, 353350, 375494, 397447, 419210, 440795, 462224, 483532, 504758,
];
const TERMS_HANS = "小寒 大寒 立春 雨水 惊蛰 春分 清明 谷雨 立夏 小满 芒种 夏至 小暑 大暑 立秋 处暑 白露 秋分 寒露 霜降 立冬 小雪 大雪 冬至".split(" ");
const TERMS_HANT = "小寒 大寒 立春 雨水 驚蟄 春分 清明 穀雨 立夏 小滿 芒種 夏至 小暑 大暑 立秋 處暑 白露 秋分 寒露 霜降 立冬 小雪 大雪 冬至".split(" ");

/** The solar term on a day (its index from Minor Cold), or -1. Each month holds two. */
export function solarTermOn(year: number, month: number, day: number): number {
  for (const i of [2 * month, 2 * month + 1]) {
    const at = 31556925974.7 * (year - 1900) + 60_000 * TERM_MINUTES[i] + Date.UTC(1900, 0, 6, 2, 5);
    if (new Date(at).getUTCDate() === day) return i;
  }
  return -1;
}

function traditional(): boolean {
  return activeLanguage() === "zh-TW";
}

// A lunar day as Chinese calendars write it, 初一 to 三十: written here, as an engine's own
// Chinese dates write the day as a number in some (WebKit's ICU) and in characters in others.
const DIGITS = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];
function chineseDay(n: number): string {
  if (n <= 10) return `初${DIGITS[n]}`;
  if (n < 20) return `十${DIGITS[n - 10]}`;
  if (n === 20) return "二十";
  if (n < 30) return `廿${DIGITS[n - 20]}`;
  return "三十";
}

function chinese(d: Date): AlternateDay {
  const hant = traditional();
  const zh = hant ? "zh-TW" : "zh";
  // The month and day as numbers ("6bis" for a leap sixth month), the same in every engine.
  const n = parts(format("en-u-nu-latn", { month: "numeric", day: "numeric", calendar: "chinese" }), d);
  const day = Number.parseInt(n.day, 10);
  const monthStarts = day === 1;
  const month = format(zh, { month: "long", calendar: "chinese" }).format(d);
  const year = parts(format(zh, { dateStyle: "long", calendar: "chinese" }), d).yearName;
  const term = solarTermOn(d.getFullYear(), d.getMonth(), d.getDate());
  const newYear = monthStarts && /^0?1$/.test(n.month);
  const text = newYear
    ? hant ? "春節" : "春节"
    : term >= 0
      ? (hant ? TERMS_HANT : TERMS_HANS)[term]
      : monthStarts
        ? month
        : chineseDay(day);
  return { text, full: `${year ? `${year}年` : ""}${month}${chineseDay(day)}`, monthStarts };
}

function lunar(d: Date, kind: "hebrew" | "islamic"): AlternateDay {
  const calendar = INTL[kind];
  const locale = dateLocale();
  const day = Number(parts(format("en-u-nu-latn", { day: "numeric", calendar }), d).day);
  const monthStarts = day === 1;
  const text = format(locale, monthStarts ? { month: "short", day: "numeric", calendar } : { day: "numeric", calendar }).format(d);
  const full = format(locale, { year: "numeric", month: "long", day: "numeric", calendar }).format(d);
  return { text, full, monthStarts };
}

// A month's cells and a week's heads ask for the same days on every draw: kept, by calendar,
// language and day. Cleared when it grows past a few years of days.
const kept = new Map<string, AlternateDay>();

/** `d`'s date in `kind`. */
export function alternateDay(d: Date, kind: AlternateCalendar): AlternateDay {
  const key = `${kind}|${activeLanguage()}|${dateLocale() ?? ""}|${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
  let day = kept.get(key);
  if (!day) {
    if (kept.size > 2000) kept.clear();
    // At noon: a day's date, whatever its first hour does in a zone that skips midnight.
    const noon = new Date(d.getFullYear(), d.getMonth(), d.getDate(), 12);
    day = kind === "chinese" ? chinese(noon) : lunar(noon, kind);
    kept.set(key, day);
  }
  return day;
}
