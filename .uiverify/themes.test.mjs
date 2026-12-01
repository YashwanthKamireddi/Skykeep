// Theme files: what is read from one, what is left out and why, and that every theme reads.
import { test } from "node:test";
import assert from "node:assert/strict";
import { parseTheme, resolve, themeSheet } from "../src/lib/themes.ts";
import { contrast, hexRgb } from "../src/lib/palette.ts";

const ok = (text) => parseTheme("t", typeof text === "string" ? text : JSON.stringify(text));

test("a theme sets only what it gives; the rest is Skykeep's", () => {
  const p = ok({ schema: 1, name: "Dusk", dark: { background: "#1c1a29", accent: "#c4a7e7" } });
  assert.equal(p.error, undefined);
  assert.equal(p.theme.name, "Dusk");
  const r = resolve(p.theme.dark, "dark");
  assert.equal(r.surfaces["--bg"], "#1c1a29");
  assert.equal(r.surfaces["--sheet"], undefined, "the sheet is left to Skykeep");
  assert.equal(r.accent.all["--accent"], "#c4a7e7");
});

test("what can't be read is said, never guessed", () => {
  assert.equal(ok("{ not json").error.code, "notJson");
  assert.equal(ok("[1,2]").error.code, "notObject");
  assert.equal(ok({ schema: 2, dark: { text: "#fff" } }).error.code, "newer");
  assert.equal(ok({ schema: 1 }).error.code, "setsNothing");
  const p = ok({ schema: 1, dark: { text: "white", glow: "#fff", accent: "#12345", background: "#000" }, fonts: { ui: "Inter; } body { display:none", serif: "x" }, extra: 1 });
  assert.equal(p.theme.dark.text, undefined);
  assert.equal(p.theme.dark.accent, undefined);
  assert.equal(p.theme.fonts.ui, undefined, "a font that carries CSS is left out");
  assert.deepEqual(p.warnings.map((w) => w.code).sort(), ["colourUnknown", "fontName", "fontUnknown", "notColour", "notColour", "notPart"]);
});

test("nothing in a theme can become CSS of its own", () => {
  const p = ok({ schema: 1, name: "x</style><script>", fonts: { ui: "Comic Sans MS" }, dark: { separator: "#ffffff22", background: "#000" } });
  const { css } = themeSheet(p.theme);
  assert.ok(!/[<>]/.test(css), "no markup");
  assert.ok(!css.includes("script"));
  assert.match(css, /--font-ui: "Comic Sans MS", Inter/);
  assert.match(css, /--separator: #ffffff22/);
  assert.match(css, /--bg: #000000/);
});

test("on a mid grey window, where nothing reaches 7:1, text takes the shade that reads best", () => {
  const r = resolve({ background: "#777777", sheet: "#777777", field: "#777777", text: "#888888" }, "dark");
  const best = Math.max(contrast([0, 0, 0], hexRgb("#777777")), contrast([255, 255, 255], hexRgb("#777777")));
  assert.ok(contrast(hexRgb(r.text["--text"]), hexRgb("#777777")) >= best - 0.01, r.text["--text"]);
  assert.ok(r.adjusted.some((a) => a.key === "dark.text"));
});

test("unreadable text is made to read, and said", () => {
  // Grey on grey: every text colour falls short.
  const r = resolve({ background: "#3a3a3a", sheet: "#404040", text: "#555555", secondaryText: "#4a4a4a", tertiaryText: "#505050" }, "dark");
  for (const [token, need] of [["--text", 7], ["--text-2", 4.5], ["--text-3", 4.5]]) {
    for (const bg of ["#3a3a3a", "#404040"]) assert.ok(contrast(hexRgb(r.text[token]), hexRgb(bg)) >= need - 0.01, `${token} ${r.text[token]} on ${bg}`);
  }
  assert.ok(r.adjusted.length >= 3);
  assert.ok(r.adjusted.every((a) => a.from !== a.to));
});

test("a background alone still keeps Skykeep's text readable on it", () => {
  // A light background in Dark: Skykeep's light text would vanish, so it is darkened.
  const r = resolve({ background: "#e8e8e8", sheet: "#f4f4f4" }, "dark");
  assert.ok(contrast(hexRgb(r.text["--text"]), hexRgb("#e8e8e8")) >= 7, r.text["--text"]);
  assert.ok(r.adjusted.some((a) => a.key === "dark.text"));
});

test("text that already reads is kept exactly", () => {
  const r = resolve({ background: "#1c1a29", sheet: "#25223a", text: "#ebe6f7", secondaryText: "#bdb5d6", tertiaryText: "#a39bbf" }, "dark");
  assert.equal(r.text["--text"], "#ebe6f7");
  assert.equal(r.text["--text-2"], "#bdb5d6");
  assert.deepEqual(r.adjusted, []);
});

test("the accent's text shade reads on the theme's own window", () => {
  const r = resolve({ background: "#fdf6e3", sheet: "#fffdf5", accent: "#b58900" }, "light");
  const strong = r.accent.all["--accent-strong"];
  assert.ok(contrast(hexRgb(strong), hexRgb("#fdf6e3")) >= 4.5, strong);
  assert.ok(contrast(hexRgb(r.accentMore.all["--accent-strong"]), hexRgb("#fdf6e3")) >= 7);
});

test("Notes and Calendar take a theme's own colours for them, and only those", () => {
  const p = ok({ schema: 1, light: { accent: "#6c4fa0", notes: "#d4a017" } });
  const { css } = themeSheet(p.theme);
  assert.match(css, /\[data-app="notes"\]:not\(\[data-contrast="more"\]\) \{ --accent: #d4a017/);
  assert.ok(!css.includes('[data-app="calendar"]:not([data-contrast="more"]) {'), "Calendar keeps its red");
  assert.match(css, /:not\(\[data-app="notes"\]\):not\(\[data-app="calendar"\]\):not\(\[data-contrast="more"\]\) \{ --accent: #6c4fa0/);
});

test("Pure Black and Increase Contrast keep their own say", () => {
  const { css } = themeSheet(ok({ schema: 1, dark: { background: "#1c1a29", text: "#ebe6f7", secondaryText: "#bdb5d6" } }).theme);
  assert.match(css, /\[data-scheme="dark"\]:not\(\[data-black\]\) \{ --bg: #1c1a29/, "surfaces give way to Pure Black");
  assert.match(css, /\[data-scheme="dark"\]:not\(\[data-contrast="more"\]\) \{ --text: #ebe6f7; --text-2: #bdb5d6/, "secondary text gives way to Increase Contrast");
  assert.match(css, /\[data-scheme="dark"\]\[data-contrast="more"\] \{ --text: #ebe6f7;/, "the main text stays");
});

import fs from "node:fs";
const DOCS = new URL("../docs/", import.meta.url);

test("the example themes read whole, nothing left out, no colour moved", () => {
  for (const f of ["dusk", "paper", "midnight"]) {
    const p = parseTheme(f, fs.readFileSync(new URL(`themes/${f}.json`, DOCS), "utf8"));
    assert.equal(p.error, undefined, f);
    assert.deepEqual(p.warnings, [], f);
    assert.deepEqual(themeSheet(p.theme).adjusted, [], f);
  }
});

test("Matugen's and pywal's templates, filled in as each fills them, are themes", () => {
  let n = 0;
  const hex = () => `#${(0x203040 + 0x0a0b0c * ++n).toString(16).slice(-6)}`;
  const matugen = fs.readFileSync(new URL("themes/templates/matugen.json", DOCS), "utf8").replace(/\{\{colors\.[a-z_]+\.(light|dark)\.hex\}\}/g, hex);
  const pywal = fs.readFileSync(new URL("themes/templates/pywal.json", DOCS), "utf8")
    .replace(/\{(background|foreground|color\d+)\}/g, hex).replace(/\{\{/g, "{").replace(/\}\}/g, "}");
  for (const [name, text] of [["matugen", matugen], ["pywal", pywal]]) {
    const p = parseTheme(name, text);
    assert.equal(p.error, undefined, `${name}: ${p.error}`);
    assert.deepEqual(p.warnings, [], `${name}: ${p.warnings}`);
  }
});

test("the published schema names exactly the keys a theme can set", () => {
  const schema = JSON.parse(fs.readFileSync(new URL("theme.schema.json", DOCS), "utf8"));
  const keys = Object.keys(schema.$defs.colours.properties).sort();
  assert.deepEqual(keys, ["accent", "background", "calendar", "danger", "field", "notes", "secondaryText", "separator", "sheet", "tertiaryText", "text"]);
  assert.deepEqual(Object.keys(schema.properties.fonts.properties).sort(), ["mono", "ui"]);
});

test("a dark block with light colours (pywal's light mode) still reads: direction comes from the window", () => {
  const r = resolve({ background: "#f2efe9", sheet: "#e6e1d8", text: "#2b2b2b", accent: "#3a7bd5" }, "dark");
  assert.equal(r.text["--text"], "#2b2b2b", "text that already reads is kept");
  const strong = r.accent.all["--accent-strong"];
  for (const bg of ["#f2efe9", "#e6e1d8"]) assert.ok(contrast(hexRgb(strong), hexRgb(bg)) >= 4.5, `accent text ${strong} on ${bg}`);
  const flipped = resolve({ background: "#202020", sheet: "#2a2a2a", text: "#eeeeee", accent: "#3a7bd5" }, "light");
  const s2 = flipped.accent.all["--accent-strong"];
  for (const bg of ["#202020", "#2a2a2a"]) assert.ok(contrast(hexRgb(s2), hexRgb(bg)) >= 4.5, `accent text ${s2} on ${bg}`);
});

test("a window set with no field gives fields the theme's sheet, not Skykeep's", () => {
  const r = resolve({ background: "#f2efe9", sheet: "#e6e1d8" }, "dark");
  assert.equal(r.surfaces["--field"], "#e6e1d8");
});
