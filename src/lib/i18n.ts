import { Fragment, createElement, useSyncExternalStore, type ReactNode } from "react";
// Its shape only, for `Key`: the strings themselves are read as every other language is.
import type en from "../locales/en.json";
import { onHourCycle, said as clockSaid, twelveHour, withHourCycle } from "./hourCycle.ts";
import { dateLocale, dateParts, dateText, rangeText, timeText, twelveHourClock } from "./when.ts";

/**
 * Every language the interface speaks, by BCP 47 tag, with its own name for the picker. Adding
 * one is a file in src/locales/ and a line here; the picker, the system match and the tests
 * (.uiverify/i18n.test.mjs) follow from this list. English is the source every other file is
 * checked against, and the fallback for any string a translation doesn't have yet.
 *
 * Each language is a file of its own, read by a window only when it is the one chosen
 * (`loadLanguage`), English too. All six in the page were 0.4 MB of the 0.6 MB of script every
 * window parsed and kept before its first paint, to read one of them; English stayed in the
 * page as the fallback, 83 kB that a window in any other language parsed and held for nothing,
 * since every translation has every string (.uiverify/i18n.test.mjs). It is read only when a
 * string is missing from the language shown, or that language's file can't be read.
 */
const LOCALES = {
  en: { name: "English", load: () => import("../locales/en.json", { with: { type: "json" } }).then((m) => m.default) },
  de: { name: "Deutsch", load: () => import("../locales/de.json", { with: { type: "json" } }).then((m) => m.default) },
  "zh-CN": { name: "简体中文", load: () => import("../locales/zh-CN.json", { with: { type: "json" } }).then((m) => m.default) },
  id: { name: "Bahasa Indonesia", load: () => import("../locales/id.json", { with: { type: "json" } }).then((m) => m.default) },
  fr: { name: "Français", load: () => import("../locales/fr.json", { with: { type: "json" } }).then((m) => m.default) },
  "zh-TW": { name: "繁體中文", load: () => import("../locales/zh-TW.json", { with: { type: "json" } }).then((m) => m.default) },
  es: { name: "Español", load: () => import("../locales/es.json", { with: { type: "json" } }).then((m) => m.default) },
} as const satisfies Record<string, { name: string; load: () => Promise<object> }>;

export type ResolvedLanguage = keyof typeof LOCALES;
export type LanguageChoice = "auto" | ResolvedLanguage;

/** Every string's key, from the English file: a key that isn't there fails the type check. */
type Leaves<T, P extends string = ""> = {
  [K in keyof T & string]: T[K] extends string ? `${P}${K}` : Leaves<T[K], `${P}${K}.`>;
}[keyof T & string];
export type Key = Leaves<typeof en>;
export type Params = Record<string, string | number>;
export type Translate = (key: Key, params?: Params) => string;

const KEY = "quince.language";

/** The languages in the picker's order. */
export const LANGUAGES = Object.keys(LOCALES) as ResolvedLanguage[];

// Own keys only: `in` also finds what every object inherits, so a stored "constructor" or
// "__proto__" passed as a language and Calendar failed to draw on "Invalid language tag".
const isLanguage = (s: string | null): s is ResolvedLanguage => s !== null && Object.prototype.hasOwnProperty.call(LOCALES, s);

/** The languages this window has read so far. */
const loaded: Partial<Record<ResolvedLanguage, object>> = {};
const reading: Partial<Record<ResolvedLanguage, Promise<void>>> = {};

/**
 * Read a language's strings, once. A window draws after its language is in (main.tsx), and a
 * language chosen later is in before any window redraws in it. A file that cannot be read
 * leaves English showing, read in its place, as a string missing from a translation does.
 */
export function loadLanguage(lang: ResolvedLanguage): Promise<void> {
  if (loaded[lang]) return Promise.resolve();
  // Asked once: a file that failed is not asked for again on every string drawn.
  return (reading[lang] ??= LOCALES[lang].load().then(
    (strings) => {
      loaded[lang] = strings;
    },
    () => (lang === "en" ? undefined : loadLanguage("en")),
  ));
}

const listeners = new Set<() => void>();
/** Counts every change of language, or of its strings coming in (`useI18n`'s snapshot). */
let generation = 0;
const notify = () => {
  generation++;
  listeners.forEach((l) => l());
};

/** Subscribe to language changes (compatible with useSyncExternalStore). */
/** Hear every change of language, in this window or another (`followLanguage`). */
export function onLanguage(listener: () => void) {
  return subscribeLanguage(listener);
}

function subscribeLanguage(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * The language of the system's first preference that the interface speaks: the whole tag first
 * ("zh-CN"), then its language alone ("zh-Hans-SG" → "zh-CN"), else English. Traditional Chinese
 * ("zh-Hant", "zh-HK", "zh-MO") is zh-TW: by its language alone it would get the first Chinese
 * in the list, which is Simplified.
 */
export function systemLanguage(): ResolvedLanguage {
  const wanted = typeof navigator === "undefined" ? [] : navigator.languages?.length ? navigator.languages : [navigator.language];
  for (const tag of wanted) {
    if (!tag) continue;
    const exact = LANGUAGES.find((l) => l.toLowerCase() === tag.toLowerCase());
    if (exact) return exact;
    if (/^zh-(hant|tw|hk|mo)\b/i.test(tag)) return "zh-TW";
    const base = tag.split("-")[0].toLowerCase();
    const near = LANGUAGES.find((l) => l.split("-")[0].toLowerCase() === base);
    if (near) return near;
  }
  return "en";
}

let memoryLanguage: LanguageChoice | null = null;

/** The language chosen in Settings, or "auto" to follow the system. */
export function storedLanguage(): LanguageChoice {
  if (memoryLanguage !== null) return memoryLanguage;
  try {
    const saved = window.localStorage.getItem(KEY);
    return isLanguage(saved) ? saved : "auto";
  } catch {
    return "auto";
  }
}

/** The language the interface is in now. */
export function activeLanguage(): ResolvedLanguage {
  const choice = storedLanguage();
  return choice === "auto" ? systemLanguage() : choice;
}

/** The document's lang attribute, for screen readers, fonts and hyphenation. */
export function applyLanguage(lang: ResolvedLanguage) {
  if (typeof document !== "undefined") document.documentElement.lang = lang;
}

/** Save the choice and redraw every window's strings, once the language is read. */
export function setLanguage(choice: LanguageChoice): Promise<void> {
  memoryLanguage = choice;
  try {
    if (choice === "auto") window.localStorage.removeItem(KEY);
    else window.localStorage.setItem(KEY, choice);
  } catch {
    // Kept for this window only.
  }
  const lang = activeLanguage();
  applyLanguage(lang);
  return loadLanguage(lang).then(notify);
}

/** Follow a choice made in another window, as followTheme() does. */
export function followLanguage() {
  if (typeof window === "undefined") return;
  window.addEventListener("storage", (e) => {
    if (e.key === KEY || e.key === null) {
      memoryLanguage = null;
      const lang = activeLanguage();
      applyLanguage(lang);
      void loadLanguage(lang).then(notify);
    }
  });
}

/** A language's own name ("简体中文"), as the picker shows it. */
export function languageName(lang: ResolvedLanguage): string {
  return LOCALES[lang].name;
}

function lookup(strings: object, key: string): string | undefined {
  let at: unknown = strings;
  for (const part of key.split(".")) {
    if (at === null || typeof at !== "object") return undefined;
    at = (at as Record<string, unknown>)[part];
  }
  return typeof at === "string" ? at : undefined;
}

/** A string in English, read first if it hasn't been: the window is redrawn once it is in. */
function english(key: string): string | undefined {
  if (!loaded.en && !reading.en) void loadLanguage("en").then(notify);
  return loaded.en && lookup(loaded.en, key);
}

/**
 * A string in the active language, else English, with `{name}` filled from `params`. `lang`
 * asks for one language whatever is active.
 */
export function t(key: Key, params?: Params, lang: ResolvedLanguage = activeLanguage()): string {
  const strings = loaded[lang];
  // Not read yet (the system's language changed under "auto"): what is read this once, and
  // the window redrawn in it as soon as it is in.
  if (!strings && !reading[lang]) void loadLanguage(lang).then(notify);
  const shown = strings ? undefined : (loaded[activeLanguage()] ?? loaded.en);
  const text = (strings ? (lookup(strings, key) ?? english(key)) : shown && lookup(shown, key)) ?? key;
  return params ? text.replace(/\{(\w+)\}/g, (all, k: string) => (k in params ? String(params[k]) : all)) : text;
}

const pluralRules = new Map<ResolvedLanguage, Intl.PluralRules>();

/**
 * Which of a key's two forms a count takes in the language shown: "One" for the singular,
 * "Many" for the rest (`photos.photoOne`, `photos.photoMany`). Asked of the language's own
 * rules, not `n === 1`: French says "0 photo", and Chinese and Indonesian have one form for
 * every count.
 */
export function plural(n: number, lang: ResolvedLanguage = activeLanguage()): "One" | "Many" {
  let rules = pluralRules.get(lang);
  if (!rules) pluralRules.set(lang, (rules = new Intl.PluralRules(lang)));
  return rules.select(n) === "one" ? "One" : "Many";
}

/**
 * An app's name as the sidebar says it, by its screen key or its service ("drivews" and
 * "drive" are both Drive), or null for something that isn't an app.
 */
export function appName(key: string): string | null {
  const k = `sidebar.${key === "drivews" ? "drive" : key}`;
  // Every language has the same keys: whichever is read says what is an app.
  const strings = loaded[activeLanguage()] ?? loaded.en;
  return strings && lookup(strings, k) !== undefined ? t(k as Key) : null;
}

/**
 * A translated string whose `<b>…</b>` and `<strong>…</strong>` parts are drawn as those
 * elements (names of buttons, settings and sites), so a translation keeps them where its own
 * word order puts them. Nothing else in a string is markup.
 */
export function rich(text: string): ReactNode {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const m of text.matchAll(/<(b|strong)>(.*?)<\/\1>/g)) {
    parts.push(text.slice(at, m.index), createElement(m[1], { key: parts.length }, m[2]));
    at = m.index + m[0].length;
  }
  parts.push(text.slice(at));
  return createElement(Fragment, null, ...parts);
}

/**
 * Everything a component writes words and times with, in the language and the clock now in
 * effect. The functions read the window's language and clock when called; what makes them
 * safe to draw with is that the whole set is a new value whenever either changes (or a
 * language's strings come in), so the React Compiler's memoized output that used one of them
 * is worked out again, and a row drawn in English is redrawn in German. Read with `useI18n`
 * while drawing. Called directly instead (`t`, `dateText`, … imported), they suit only an
 * event handler, an effect or code outside React, which always run at the moment they mean.
 */
export type Words = {
  t: Translate;
  plural: (n: number) => "One" | "Many";
  appName: (key: string) => string | null;
  dateText: typeof dateText;
  dateParts: typeof dateParts;
  timeText: typeof timeText;
  rangeText: typeof rangeText;
  withHourCycle: typeof withHourCycle;
  dateLocale: typeof dateLocale;
  twelveHourClock: typeof twelveHourClock;
  twelveHour: typeof twelveHour;
  /** The language shown, and the choice in Settings ("auto" follows the system). */
  lang: ResolvedLanguage;
  choice: LanguageChoice;
  setLanguage: typeof setLanguage;
};

const snapshot = () => `${generation}:${storedLanguage()}:${activeLanguage()}:${clockSaid()}`;
function subscribeWords(fn: () => void) {
  const stopLanguage = subscribeLanguage(fn);
  const stopClock = onHourCycle(fn);
  return () => {
    stopLanguage();
    stopClock();
  };
}

let made: { at: string; words: Words } | null = null;
function wordsAt(at: string): Words {
  if (made?.at !== at) {
    made = {
      at,
      words: {
        t: (key, params) => t(key, params),
        plural: (n) => plural(n),
        appName: (key) => appName(key),
        dateText: (date, options) => dateText(date, options),
        dateParts: (date, options) => dateParts(date, options),
        timeText: (date, options) => timeText(date, options),
        rangeText: (start, end, options) => rangeText(start, end, options),
        withHourCycle: (options) => withHourCycle(options),
        dateLocale: () => dateLocale(),
        twelveHourClock: () => twelveHourClock(),
        twelveHour: (locale) => twelveHour(locale),
        lang: activeLanguage(),
        choice: storedLanguage(),
        setLanguage,
      },
    };
  }
  return made.words;
}

/** The window's words as they are now (`Words`), redrawing the component when they change. */
export function useI18n(): Words {
  return wordsAt(useSyncExternalStore(subscribeWords, snapshot, snapshot));
}

/** The same set outside drawing: for a handler or effect handing a helper its `Words`. */
export const wordsNow = (): Words => wordsAt(snapshot());
