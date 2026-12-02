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
  assert.deepEqual(keys, ["accent", "background", "calendar", "danger", "field", "notes", "secondaryText", "separator", "sheet", "sidebar", "tertiaryText", "text"]);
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

import { frostFloor } from "../src/lib/themes.ts";

test("a frosted window keeps enough of its colour for every text to read over any wallpaper", () => {
  const p = ok({ schema: 1, window: { material: "frosted", tint: 0.3 }, dark: { background: "#1c1a29", text: "#ebe6f7" } });
  assert.equal(p.error, undefined);
  assert.deepEqual(p.theme.window, { material: "frosted", tint: 0.3 });
  const { css } = themeSheet(p.theme);
  const m = css.match(/\[data-scheme="dark"\]\[data-frost\]:not\(\[data-black\]\):not\(\[data-contrast="more"\]\) \{ --window-tint: rgba\(28, 26, 41, ([\d.]+)\)/);
  assert.ok(m, css);
  const alpha = Number(m[1]);
  assert.ok(alpha > 0.3 && alpha < 1, `asked 0.3, raised to the floor: ${alpha}`);
  // Composited over pure white and pure black at that alpha, every text role still reads: the
  // theme's text, and Skykeep's own secondary, tertiary and red, which it left as they are.
  const roles = [["#ebe6f7", 7], ["#b4bdc9", 4.5], ["#9aa4b2", 4.5], ["#ff6b6b", 4.5]];
  for (const back of [0, 255]) {
    const c = hexRgb("#1c1a29").map((v) => alpha * v + (1 - alpha) * back);
    for (const [t, need] of roles) assert.ok(contrast(hexRgb(t), c) >= need - 0.01, `${t} over ${back}: ${contrast(hexRgb(t), c).toFixed(2)}`);
  }
  // And it is the least that does: a hundredth less fails one of them.
  const less = alpha - 0.01;
  const fails = [0, 255].some((back) => {
    const c = hexRgb("#1c1a29").map((v) => less * v + (1 - less) * back);
    return roles.some(([t, need]) => contrast(hexRgb(t), c) < need);
  });
  assert.ok(fails, "the floor is the least that reads");
});

test("a tint asked above the floor is kept as asked", () => {
  const { css } = themeSheet(ok({ schema: 1, window: { material: "frosted", tint: 0.9 }, dark: { background: "#000000", text: "#ffffff" } }).theme);
  assert.match(css, /\[data-scheme="dark"\]\[data-frost\][^{]*\{ --window-tint: rgba\(0, 0, 0, 0\.900\)/);
});

test("the floor matches the arithmetic: white text on black reads at 7:1 from 0.651", () => {
  assert.equal(frostFloor("#000000", [["#ffffff", 7]]), 0.651);
  assert.equal(frostFloor("#1c1a29", [["#ebe6f7", 7]]), 0.786);
  assert.equal(frostFloor("#808080", [["#888888", 7]]), 1, "a window that can't carry its text at all stays solid");
});

test("a window the theme doesn't describe properly is said and read as solid; colours still apply", () => {
  for (const w of ["glass", { material: "glass" }, { material: "frosted", tint: 2 }, []]) {
    const p = ok({ schema: 1, window: w, dark: { background: "#101010" } });
    assert.equal(p.error, undefined);
    assert.ok(p.warnings.some((x) => x.code === "windowShape"), JSON.stringify(w));
    assert.equal(p.theme.dark.background, "#101010");
    if (!(w && w.material === "frosted")) assert.equal(p.theme.window, undefined);
  }
  assert.equal(themeSheet(ok({ schema: 1, dark: { background: "#101010" } }).theme).css.includes("--window-tint"), false, "no frost unless asked");
});

import { layerFloor } from "../src/lib/themes.ts";

test("a frosted window's sidebars and covers are see-through, from the theme's own colours, and every text on them reads", () => {
  // Kestrel's colours, as it writes them; Skykeep's own in either appearance; a light theme.
  const kestrel = { background: "#000000", sheet: "#141414", field: "#272727", separator: "#2e2e2e", text: "#f5f5f5", accent: "#69b2ff" };
  const paper = { background: "#f6f4ef", sheet: "#ffffff", text: "#1d1b16", accent: "#2a6fdb" };
  for (const [scheme, colours] of [["dark", kestrel], ["light", {}], ["dark", {}], ["light", paper]]) {
    const { css } = themeSheet(ok({ schema: 1, window: { material: "frosted", tint: 0.42 }, [scheme]: colours }).theme);
    const line = css.split("\n").find((l) => l.includes(`[data-scheme="${scheme}"][data-frost]`));
    const rgba = (name) => {
      const m = new RegExp(`${name}: rgba\\((\\d+), (\\d+), (\\d+), ([\\d.]+)\\)`).exec(line);
      assert.ok(m, `${scheme} ${name} in ${line}`);
      return [[+m[1], +m[2], +m[3]], +m[4]];
    };
    const [win, a] = rgba("--window-tint");
    const [glass, p] = rgba("--plate");
    const [cover, c] = rgba("--cover");
    const [scrim, sc] = rgba("--scrim");
    assert.deepEqual(cover, win, "the cover is the window's own colour");
    assert.deepEqual(scrim, win, "and so is the scrim");
    assert.equal(sc, Math.max(0.9, c), "the scrim hides a heading under a header, and never thins below what the words read on");
    assert.ok(c <= a, `the cover is no denser than the window (${c} ≤ ${a})`);
    assert.ok(p >= 0.4 && p < 1, `the sidebar is glass, not a slab (${p})`);
    // Every text role, over the sidebar laid on the window's tint over black and over white, and
    // over a cover laid on anything at all.
    const r = resolve(colours, scheme);
    const d = scheme === "dark"
      ? { "--text": "#eef2f7", "--text-2": "#b4bdc9", "--text-3": "#9aa4b2", "--danger": "#ff6b6b" }
      : { "--text": "#151a22", "--text-2": "#475161", "--text-3": "#556070", "--danger": "#c1121f" };
    const roles = [["--text", 7], ["--text-2", 4.5], ["--text-3", 4.5], ["--danger", 4.5]];
    const lay = (col, al, back) => col.map((v, i) => al * v + (1 - al) * back[i]);
    for (const back of [[0, 0, 0], [255, 255, 255]]) {
      for (const [role, need] of roles) {
        const t = hexRgb(r.text[role] ?? d[role]);
        const onPlate = contrast(t, lay(glass, p, lay(win, a, back)));
        const onCover = contrast(t, lay(cover, c, back));
        assert.ok(onPlate >= need - 0.01, `${scheme} ${role} on the sidebar over ${back[0]}: ${onPlate.toFixed(2)}`);
        assert.ok(onCover >= need - 0.01, `${scheme} ${role} on a cover over ${back[0]}: ${onCover.toFixed(2)}`);
      }
    }
    if (colours === kestrel) {
      // Kestrel's sidebar is its own sheet's glass, not Skykeep's blue-grey.
      const want = hexRgb("#141414").map((v, i) => Math.round(v * 0.98 + hexRgb("#f5f5f5")[i] * 0.02));
      assert.deepEqual(glass, want);
    }
  }
  assert.equal(themeSheet(ok({ schema: 1, dark: { background: "#101010" } }).theme).css.includes("--plate"), false, "unfrosted, the sidebar is Skykeep's own");
});

test("a glass layer that can't carry its text is drawn solid, and one whose text reads on anything asks for nothing", () => {
  const ends = [[0, 0, 0], [255, 255, 255]];
  assert.equal(layerFloor("#808080", ends, [["#888888", 7]]), 1);
  assert.equal(layerFloor("#000000", [[0, 0, 0], [10, 10, 10]], [["#ffffff", 7]]), 0, "on what is already dark enough, white text needs no layer");
  assert.equal(layerFloor("#000000", ends, [["#ffffff", 7]]), 0.651, "over black and white it is the window's own floor");
});

test("a theme can colour the sidebars; their text is made to read on them, solid and frosted", () => {
  const p = ok({ schema: 1, dark: { background: "#101418", sidebar: "#2a3340", text: "#f0f0f0", tertiaryText: "#3a4450" } });
  assert.equal(p.error, undefined);
  assert.equal(p.warnings.length, 0, JSON.stringify(p.warnings));
  const r = resolve(p.theme.dark, "dark");
  assert.equal(r.surfaces["--plate-rgb"], "42 51 64", "the sidebar's own colour, drawn as its glass");
  // Tertiary text that wouldn't read on the sidebar is moved until it does.
  const t3 = hexRgb(r.text["--text-3"]);
  assert.ok(contrast(t3, hexRgb("#2a3340")) >= 4.5 - 0.01, `tertiary text on the sidebar: ${contrast(t3, hexRgb("#2a3340")).toFixed(2)}`);
  assert.ok(r.adjusted.some((a) => a.key === "dark.tertiaryText"));
  // Frosted, the sidebars' glass is the sidebar's own colour.
  const { css } = themeSheet(ok({ schema: 1, window: { material: "frosted", tint: 0.5 }, dark: { background: "#101418", sidebar: "#2a3340" } }).theme);
  assert.match(css, /--plate-rgb: 42 51 64;/);
  assert.match(css, /--plate: rgba\(42, 51, 64, [\d.]+\)/);
  // Left out, the sidebar is the glass worked out from the sheet, as before.
  assert.equal(resolve({ background: "#101418", sheet: "#1c2128" }, "dark").surfaces["--plate-rgb"], undefined);
});
