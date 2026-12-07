import { Fragment, createElement, useSyncExternalStore, type ReactNode } from "react";
import en from "../locales/en.json" with { type: "json" };
import { useHourCycle } from "./hourCycle.ts";

/**
 * Every language the interface speaks, by BCP 47 tag, with its own name for the picker. Adding
 * one is a file in src/locales/ and a line here; the picker, the system match and the tests
 * (.uiverify/i18n.test.mjs) follow from this list. English is the source every other file is
 * checked against, and the fallback for any string a translation doesn't have yet.
 *
 * English is part of the page; every other language is a file of its own, read by a window
 * only when it is the one chosen (`loadLanguage`). All six in the page were 0.4 MB of the
 * 0.6 MB of script every window parsed and kept before its first paint, to read one of them.
 */
const LOCALES = {
  en: { name: "English", load: () => Promise.resolve(en) },
  es: { name: "Español", load: () => import("../locales/es.json", { with: { type: "json" } }).then((m) => m.default) },
  de: { name: "Deutsch", load: () => import("../locales/de.json", { with: { type: "json" } }).then((m) => m.default) },
  "zh-CN": { name: "简体中文", load: () => import("../locales/zh-CN.json", { with: { type: "json" } }).then((m) => m.default) },
  id: { name: "Bahasa Indonesia", load: () => import("../locales/id.json", { with: { type: "json" } }).then((m) => m.default) },
  fr: { name: "Français", load: () => import("../locales/fr.json", { with: { type: "json" } }).then((m) => m.default) },
  "zh-TW": { name: "繁體中文", load: () => import("../locales/zh-TW.json", { with: { type: "json" } }).then((m) => m.default) },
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

/** The languages read so far: English always, another once this window has asked for it. */
const loaded: Partial<Record<ResolvedLanguage, object>> = { en };
const reading: Partial<Record<ResolvedLanguage, Promise<void>>> = {};

/**
 * Read a language's strings, once. A window draws after its language is in (main.tsx), and a
 * language chosen later is in before any window redraws in it. A file that cannot be read
 * leaves English showing, as a string missing from a translation does.
 */
export function loadLanguage(lang: ResolvedLanguage): Promise<void> {
  if (loaded[lang]) return Promise.resolve();
  // Asked once: a file that failed is not asked for again on every string drawn.
  return (reading[lang] ??= LOCALES[lang].load().then(
    (strings) => {
      loaded[lang] = strings;
    },
    () => {},
  ));
}

const listeners = new Set<() => void>();
const notify = () => listeners.forEach((l) => l());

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

/**
 * A string in the active language, else English, with `{name}` filled from `params`. `lang`
 * asks for one language whatever is active.
 */
export function t(key: Key, params?: Params, lang: ResolvedLanguage = activeLanguage()): string {
  const strings = loaded[lang];
  // Not read yet (the system's language changed under "auto"): English this once, and the
  // window redrawn in it as soon as it is in.
  if (!strings && !reading[lang]) void loadLanguage(lang).then(notify);
  const text = lookup(strings ?? en, key) ?? lookup(en, key) ?? key;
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
  return lookup(en, k) === undefined ? null : t(k as Key);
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

/** The language and `t`, redrawing the component when the language changes, or the clock its
 * times are written in (Settings › Time Format, hourCycle.ts), which is the locale's too. */
export function useI18n() {
  const lang = useSyncExternalStore(subscribeLanguage, activeLanguage, activeLanguage);
  useHourCycle();
  return { t, lang, choice: storedLanguage(), setLanguage };
}
