// i18n lookup and fallback rules, checked directly.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { t, setLanguage, activeLanguage, languageName, appName, plural, systemLanguage, LANGUAGES } from "../src/lib/i18n.ts";

const locales = new URL("../src/locales/", import.meta.url);
const read = (file) => JSON.parse(readFileSync(new URL(file, locales), "utf8"));
const leaves = (o, p = "") =>
  Object.entries(o).flatMap(([k, v]) => (typeof v === "string" ? [[p + k, v]] : leaves(v, `${p}${k}.`)));
const placeholders = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
const tags = (s) => [...s.matchAll(/<\/?(\w+)>/g)].map((m) => m[0]).join("");

test("a key translates to English when English is active", async () => {
  await setLanguage("en");
  assert.equal(activeLanguage(), "en");
  assert.equal(t("common.cancel"), "Cancel");
  assert.equal(t("settings.general"), "General");
  assert.equal(t("settings.appearance"), "Appearance");
});

test("a key translates to Simplified Chinese when zh-CN is active", async () => {
  await setLanguage("zh-CN");
  assert.equal(activeLanguage(), "zh-CN");
  assert.equal(t("common.cancel"), "取消");
  assert.equal(t("settings.general"), "通用");
  assert.equal(t("settings.appearance"), "外观");
});

test("a key translates to Traditional Chinese when zh-TW is active", async () => {
  await setLanguage("zh-TW");
  assert.equal(activeLanguage(), "zh-TW");
  assert.equal(t("common.cancel"), "取消");
  assert.equal(t("settings.general"), "一般");
  assert.equal(t("sync.updatedMinAgo", { count: 5 }), "5 分鐘前更新");
  assert.equal(appName("notes"), "備忘錄");
  assert.equal(appName("drivews"), "雲碟");
});

test("Traditional Chinese, by region or script, is zh-TW, and Simplified stays zh-CN", () => {
  const real = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  const prefer = (tag) =>
    Object.defineProperty(globalThis, "navigator", { value: { languages: [tag, "en-US"], language: tag }, configurable: true });
  try {
    for (const tag of ["zh-TW", "zh-Hant", "zh-Hant-TW", "zh-HK", "zh-Hant-HK", "zh-MO"]) {
      prefer(tag);
      assert.equal(systemLanguage(), "zh-TW", tag);
    }
    for (const tag of ["zh", "zh-CN", "zh-Hans", "zh-Hans-CN", "zh-SG", "zh-Hans-SG", "zh-Hans-HK"]) {
      prefer(tag);
      assert.equal(systemLanguage(), "zh-CN", tag);
    }
  } finally {
    if (real) Object.defineProperty(globalThis, "navigator", real);
    else delete globalThis.navigator;
  }
});

test("a key translates to German when de is active", async () => {
  await setLanguage("de");
  assert.equal(activeLanguage(), "de");
  assert.equal(t("common.cancel"), "Abbrechen");
  assert.equal(t("settings.general"), "Allgemein");
  assert.equal(t("sync.updatedMinAgo", { count: 5 }), "Vor 5 Min. aktualisiert");
  assert.equal(appName("drivews"), "Drive");
  assert.equal(appName("reminders"), "Erinnerungen");
});

test("a key translates to Indonesian when id is active", async () => {
  await setLanguage("id");
  assert.equal(activeLanguage(), "id");
  assert.equal(t("common.cancel"), "Batalkan");
  assert.equal(t("settings.general"), "Umum");
  assert.equal(t("sync.updatedMinAgo", { count: 5 }), "Diperbarui 5 mnt lalu");
  assert.equal(appName("drivews"), "Drive");
  assert.equal(appName("reminders"), "Pengingat");
});

test("Indonesian from Indonesia is Indonesian", () => {
  const real = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  try {
    for (const tag of ["id", "id-ID"]) {
      Object.defineProperty(globalThis, "navigator", { value: { languages: [tag, "en-US"], language: tag }, configurable: true });
      assert.equal(systemLanguage(), "id", tag);
    }
  } finally {
    if (real) Object.defineProperty(globalThis, "navigator", real);
    else delete globalThis.navigator;
  }
});

test("German from Germany, Austria or Switzerland is German, and a language not offered is English", () => {
  const real = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  const prefer = (...languages) =>
    Object.defineProperty(globalThis, "navigator", { value: { languages, language: languages[0] }, configurable: true });
  try {
    for (const tag of ["de", "de-DE", "de-AT", "de-CH"]) {
      prefer(tag, "en-US");
      assert.equal(systemLanguage(), "de", tag);
    }
    prefer("fr-FR", "de-DE");
    assert.equal(systemLanguage(), "fr", "the first preference the interface speaks");
    prefer("fr-FR");
    assert.equal(systemLanguage(), "fr");
    prefer("it-IT");
    assert.equal(systemLanguage(), "en");
  } finally {
    if (real) Object.defineProperty(globalThis, "navigator", real);
    else delete globalThis.navigator;
  }
});

test("a language asked for by name answers in it, whatever is active", async () => {
  await setLanguage("zh-CN");
  assert.equal(t("common.cancel", undefined, "en"), "Cancel");
});

test("missing string falls back to key when absent from all dictionaries", () => {
  assert.equal(t("nonexistent.key.test"), "nonexistent.key.test");
});

test("parameters interpolate into template placeholders in English and Chinese", async () => {
  await setLanguage("en");
  assert.equal(t("sync.updatedMinAgo", { count: 5 }), "Updated 5 min ago");
  assert.equal(t("sync.appUpdating", { name: "Notes" }), "Updating Notes…");

  await setLanguage("zh-CN");
  assert.equal(t("sync.updatedMinAgo", { count: 5 }), "更新于 5 分钟前");
  assert.equal(t("sync.appUpdating", { name: "备忘录" }), "正在更新备忘录…");
});

test("language name helper returns readable name", () => {
  assert.equal(languageName("en"), "English");
  assert.equal(languageName("zh-CN"), "简体中文");
  assert.equal(languageName("zh-TW"), "繁體中文");
  assert.equal(languageName("de"), "Deutsch");
  assert.equal(languageName("id"), "Bahasa Indonesia");
});

test("an app's name comes from its screen key or its service, and nothing else is an app", async () => {
  await setLanguage("en");
  assert.equal(appName("drivews"), "Drive");
  assert.equal(appName("drive"), "Drive");
  await setLanguage("zh-CN");
  assert.equal(appName("notes"), "备忘录");
  assert.equal(appName("settings-extra"), null);
});

test("every file in src/locales is a language the picker offers, and every language has its file", () => {
  const files = readdirSync(locales).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5)).sort();
  assert.deepEqual(files, [...LANGUAGES].sort());
});

// A translation is checked against English: the same keys (none missing, none left over from a
// removed string), the same {placeholders} (a translation may leave out a plural's count word,
// never add one), and the same bold parts, so no string loses its emphasis or shows a raw tag.
for (const lang of LANGUAGES.filter((l) => l !== "en")) {
  test(`${lang} has every English string, with the same placeholders and bold parts`, () => {
    const en = new Map(leaves(read("en.json")));
    const other = new Map(leaves(read(`${lang}.json`)));
    assert.deepEqual([...other.keys()].filter((k) => !en.has(k)), [], "keys English doesn't have");
    assert.deepEqual([...en.keys()].filter((k) => !other.has(k)), [], "English keys not translated");
    for (const [k, v] of other) {
      const extra = placeholders(v).filter((p) => !placeholders(en.get(k)).includes(p));
      assert.deepEqual(extra, [], `${k}: placeholders English doesn't fill`);
      assert.equal(tags(v), tags(en.get(k)), `${k}: bold parts differ from English`);
    }
  });
}

test("French translates labels and keeps interpolation parameters", async () => {
  await setLanguage("fr");
  assert.equal(t("common.cancel"), "Annuler");
  assert.equal(appName("reminders"), "Rappels");
  assert.equal(t("sync.updatedMinAgo", { count: 5 }), "Mis à jour il y a 5 min");
});

test("Spanish translates labels, keeps parameters where Spanish puts them, and is any Spanish region's match", async () => {
  await setLanguage("es");
  assert.equal(t("common.cancel"), "Cancelar");
  assert.equal(appName("reminders"), "Recordatorios");
  assert.equal(t("reminders.every.YearMany", { count: 2 }), "Cada 2 años");
  assert.equal(t("photos.removePhotosFromAlbum", { count: 3 }), "Quitar 3 fotos del álbum");
  assert.equal(languageName("es"), "Español");
  const real = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  try {
    for (const tag of ["es", "es-ES", "es-MX", "es-419"]) {
      Object.defineProperty(globalThis, "navigator", { value: { languages: [tag, "en-US"], language: tag }, configurable: true });
      assert.equal(systemLanguage(), "es", tag);
    }
  } finally {
    if (real) Object.defineProperty(globalThis, "navigator", real);
    else delete globalThis.navigator;
  }
  // Spanish counts one in the singular and zero in the plural, as English does.
  assert.deepEqual([0, 1, 2].map((n) => plural(n, "es")), ["Many", "One", "Many"]);
});

test("a count takes its language's own form, not English's", () => {
  // English: one photo, and every other count (zero too) in the plural.
  assert.deepEqual([0, 1, 2, 1000].map((n) => plural(n, "en")), ["Many", "One", "Many", "Many"]);
  // French counts zero, and anything under two, in the singular: "0 photo".
  assert.deepEqual([0, 1, 1.5, 2].map((n) => plural(n, "fr")), ["One", "One", "One", "Many"]);
  // Chinese and Indonesian have one form for every count.
  for (const lang of ["zh-CN", "zh-TW", "id"]) assert.deepEqual([0, 1, 2].map((n) => plural(n, lang)), ["Many", "Many", "Many"]);
});
