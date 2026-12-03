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

test("on a mid grey window, where nothing reaches 7:1, Skykeep's own text takes the shade that reads best", () => {
  const r = resolve({ background: "#777777", sheet: "#777777", field: "#777777" }, "dark");
  const best = Math.max(contrast([0, 0, 0], hexRgb("#777777")), contrast([255, 255, 255], hexRgb("#777777")));
  assert.ok(contrast(hexRgb(r.text["--text"]), hexRgb("#777777")) >= best - 0.01, r.text["--text"]);
  assert.ok(r.adjusted.some((a) => a.key === "dark.text"));
});

test("unreadable text is made to read, and said", () => {
  // Grey on grey: every text colour falls short.
  const r = resolve({ background: "#3a3a3a", sheet: "#404040", text: "#555555", secondaryText: "#4a4a4a", tertiaryText: "#505050" }, "dark");
  for (const [token, need] of [["--text", 4.5], ["--text-2", 4.5], ["--text-3", 4.5]]) {
    for (const bg of ["#3a3a3a", "#404040"]) assert.ok(contrast(hexRgb(r.text[token]), hexRgb(bg)) >= need - 0.01, `${token} ${r.text[token]} on ${bg}`);
  }
  assert.ok(r.adjusted.length >= 3);
  assert.ok(r.adjusted.every((a) => a.from !== a.to));
});

test("a theme's own text is kept wherever it reads at WCAG AA; Increase Contrast takes it to 7:1", () => {
  // Catppuccin Latte: its text is 7.1:1 on its window and 6.6:1 on its own sheet.
  const latte = { background: "#eff1f5", sheet: "#e6e9ef", field: "#ffffff", text: "#4c4f69" };
  const r = resolve(latte, "light");
  assert.equal(r.text["--text"], "#4c4f69");
  assert.deepEqual(r.adjusted, []);
  for (const bg of ["#eff1f5", "#e6e9ef", "#ffffff"]) assert.ok(contrast(hexRgb(r.firm["--text"]), hexRgb(bg)) >= 7, `${r.firm["--text"]} on ${bg}`);
  // Below AA it is still moved, and said.
  assert.ok(resolve({ ...latte, text: "#8c8fa1" }, "light").adjusted.some((a) => a.key === "light.text"));
});

test("a background alone still keeps Skykeep's text readable on it", () => {
  // A light background in Dark: the window runs light, so what the theme leaves out is Skykeep's
  // own for a light window (tokens.css under data-ground), its text included: nothing is moved.
  const r = resolve({ background: "#e8e8e8", sheet: "#f4f4f4" }, "dark");
  assert.equal(r.text["--text"], undefined, "Skykeep's light window's text, drawn by tokens.css");
  assert.deepEqual(r.adjusted, []);
  for (const bg of ["#e8e8e8", "#f4f4f4"]) assert.ok(contrast(hexRgb("#151a22"), hexRgb(bg)) >= 7);
  // A dark window in Light, the same the other way.
  const l = resolve({ background: "#1e1e2e" }, "light");
  assert.equal(l.text["--text"], undefined);
  assert.deepEqual(l.adjusted, []);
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
  assert.deepEqual(Object.keys(schema.properties).sort(), ["$schema", "author", "dark", "design", "fonts", "light", "name", "schema", "window"]);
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

test("which way each appearance's window runs is marked on the root only where it runs against its name", () => {
  const marks = (t) => themeSheet(ok({ schema: 1, ...t }).theme).attrs;
  assert.deepEqual(marks({ dark: { background: "#f2efe9" } }), { groundDark: "light" }, "pywal's light mode in the dark block");
  assert.deepEqual(marks({ light: { background: "#202020" } }), { groundLight: "dark" });
  assert.deepEqual(marks({ dark: { background: "#1c1a29" }, light: { background: "#fafafa" } }), {}, "a theme that runs as named marks nothing");
  assert.deepEqual(marks({ dark: { accent: "#3a7bd5" } }), {}, "nor one that leaves the window as Skykeep's");
});

test("a window set with no field gives fields the theme's sheet, not Skykeep's", () => {
  const r = resolve({ background: "#f2efe9", sheet: "#e6e1d8" }, "dark");
  assert.equal(r.surfaces["--field"], "#e6e1d8");
});

import { frostFloor } from "../src/lib/themes.ts";

test("a frosted window keeps the tint its theme sets, exactly, as the desktop's own windows do", () => {
  const p = ok({ schema: 1, window: { material: "frosted", tint: 0.3 }, dark: { background: "#1c1a29", text: "#ebe6f7" } });
  assert.equal(p.error, undefined);
  assert.deepEqual(p.theme.window, { material: "frosted", tint: 0.3 });
  const { css } = themeSheet(p.theme);
  assert.match(css, /\[data-scheme="dark"\]\[data-frost\]:not\(\[data-black\]\):not\(\[data-contrast="more"\]\) \{ --window-tint: rgba\(28, 26, 41, 0\.300\); --plate: rgba\([\d, ]+, 0\.400\)/);
});

test("a frosted window whose theme sets no tint keeps enough of its colour for every text to read over any wallpaper", () => {
  const p = ok({ schema: 1, window: { material: "frosted" }, dark: { background: "#1c1a29", text: "#ebe6f7" } });
  assert.equal(p.error, undefined);
  const { css } = themeSheet(p.theme);
  const m = css.match(/\[data-scheme="dark"\]\[data-frost\]:not\(\[data-black\]\):not\(\[data-contrast="more"\]\) \{ --window-tint: rgba\(28, 26, 41, ([\d.]+)\)/);
  assert.ok(m, css);
  const alpha = Number(m[1]);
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

test("a frosted window with no tint set: its sidebars and covers are see-through, from the theme's own colours, and every text on them reads", () => {
  // Kestrel's colours, as it writes them; Skykeep's own in either appearance; a light theme.
  const kestrel = { background: "#000000", sheet: "#141414", field: "#272727", separator: "#2e2e2e", text: "#f5f5f5", accent: "#69b2ff" };
  const paper = { background: "#f6f4ef", sheet: "#ffffff", text: "#1d1b16", accent: "#2a6fdb" };
  for (const [scheme, colours] of [["dark", kestrel], ["light", {}], ["dark", {}], ["light", paper]]) {
    // No tint set: the floor, at which every text reads on everything laid on the window.
    const { css } = themeSheet(ok({ schema: 1, window: { material: "frosted" }, [scheme]: colours }).theme);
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

// ---- A theme's design (lib/themeDesign.ts): shape and states, as data.
import { DESIGN, inkCeiling } from "../src/lib/themes.ts";
import { DESIGN_THEMES } from "./design-themes.mjs";

const TOKENS = fs.readFileSync(new URL("../src/styles/tokens.css", import.meta.url), "utf8");
const token = (name) => new RegExp(`\\n\\s*${name}:\\s*([^;]+);`).exec(TOKENS)?.[1].trim();

test("no design, nothing of the design is drawn: Skykeep's own shape, to the property", () => {
  for (const t of [{ schema: 1, dark: { background: "#101010" } }, { schema: 1, fonts: { ui: "Inter" } }]) {
    const { css, attrs } = themeSheet(ok(t).theme);
    assert.deepEqual(attrs, {});
    for (const v of ["--r-", "--fill-", "--card-", "--seg-", "--switch-", "--title-", "--row-weight", "--side-flush"]) assert.ok(!css.includes(v), `${v} in ${css}`);
  }
});

test("Skykeep's own values, as the schema and docs give them, are what tokens.css draws", () => {
  const px = (n) => `${n}px`;
  assert.equal(token("--r-window"), px(DESIGN.radius.window.own));
  assert.equal(token("--r-float"), px(DESIGN.radius.window.own));
  assert.equal(token("--r-plateau"), px(DESIGN.radius.card.own));
  assert.equal(token("--r-row"), px(DESIGN.radius.row.own));
  assert.equal(token("--r-field"), px(DESIGN.radius.control.own));
  const ink = (name) => Number(/var\(--text\) ([\d.]+)%/.exec(token(name))[1]) / 100;
  assert.equal(ink("--fill-hover"), DESIGN.states.hover.own);
  assert.equal(ink("--fill-press"), DESIGN.states.press.own);
  assert.equal(ink("--fill-selected"), DESIGN.states.selected.own);
  assert.equal(ink("--card-fill"), DESIGN.cards.fill.own);
  assert.equal(ink("--fill"), DESIGN.segmented.track.own, "the track is --fill");
  assert.equal(token("--seg-track"), "var(--fill)");
  assert.equal(token("--title-size"), "var(--t-22)");
  assert.equal(DESIGN.type.title.own, 22);
  assert.equal(token("--title-weight"), String(DESIGN.type.titleWeight.own));
  assert.equal(token("--row-weight"), String(DESIGN.type.rowWeight.own));
  const schema = JSON.parse(fs.readFileSync(new URL("theme.schema.json", DOCS), "utf8")).properties.design.properties;
  // Every key the schema names is one Skykeep reads, with the same range, choices and default.
  const walk = (spec, sch, at) => {
    assert.deepEqual(Object.keys(sch).sort(), Object.keys(spec).sort(), at);
    for (const [k, s] of Object.entries(sch)) {
      const own = spec[k];
      if (s.properties) {
        walk(own, s.properties, `${at}.${k}`);
        continue;
      }
      if (own.of) assert.deepEqual(s.enum, [...own.of], `${at}.${k}`);
      if (own.min !== undefined) {
        const n = s.oneOf ? s.oneOf[0] : s;
        assert.deepEqual([n.minimum, n.maximum], [own.min, own.max], `${at}.${k}`);
      }
      if (s.default !== undefined) assert.equal(s.default, own.own, `${at}.${k}`);
    }
  };
  walk(DESIGN, schema, "design");
});

test("a design is checked: unknown keys and values of the wrong kind are left out and said", () => {
  const p = ok({ schema: 1, design: { radius: { card: "12px", row: 9, corner: 3 }, sidebar: "floating", pill: "yes", cards: { style: "filled", fill: "card" }, shadow: 1, headings: "label", segmented: [] } });
  assert.equal(p.error, undefined);
  assert.deepEqual(p.theme.design, { radius: { row: 9 }, cards: { style: "filled" }, headings: "label" });
  const said = p.warnings.map((w) => `${w.code} ${w.params.key}`).sort();
  assert.deepEqual(said, [
    "designUnknown design.radius.corner", "designUnknown design.shadow",
    "designValue design.cards.fill", "designValue design.pill", "designValue design.radius.card",
    "designValue design.segmented", "designValue design.sidebar",
  ]);
  assert.ok(ok({ schema: 1, design: "round" }).warnings.some((w) => w.code === "designValue" && w.params.key === "design"));
  // A design alone is a theme; one with nothing usable sets nothing.
  assert.equal(ok({ schema: 1, design: { sidebar: "flush" } }).error, undefined);
  assert.equal(ok({ schema: 1, design: { sidebar: "floating" } }).error.code, "setsNothing");
  // Nothing in it becomes CSS of its own.
  const p2 = ok({ schema: 1, fonts: { ui: "Inter" }, design: { sidebar: "flush} body{display:none", radius: { card: "1px; }" } } });
  assert.ok(!/display|\}\s*body/.test(themeSheet(p2.theme).css));
});

test("numbers are brought into their range and said; shapes and type become custom properties", () => {
  const p = ok({ schema: 1, design: { radius: { window: 40, card: 12.4, row: -3, control: 8 }, pill: false, type: { title: 30, titleWeight: 650, rowWeight: 300 } } });
  const { css, adjusted } = themeSheet(p.theme);
  assert.match(css, /--r-window: 28px; --r-float: 28px;/);
  assert.match(css, /--r-plateau: 12px;/);
  assert.match(css, /--r-row: 0px;/);
  assert.match(css, /--r-field: 8px;/);
  assert.match(css, /--r-button: var\(--r-field\); --r-group: calc\(var\(--r-field\) \+ 2px\);/);
  assert.match(css, /--title-size: 1\.75rem; --title-weight: 650; --row-weight: 400;/);
  assert.deepEqual(adjusted.map((a) => `${a.key} ${a.from}→${a.to}`).sort(), [
    "design.radius.card 12.4→12", "design.radius.row -3→0", "design.radius.window 40→28", "design.type.rowWeight 300→400", "design.type.title 30→28",
  ]);
  assert.ok(adjusted.every((a) => a.kind === "design"));
});

test("the marks a design sets on the root, and only those", () => {
  const { attrs, css } = themeSheet(ok({ schema: 1, design: { sidebar: "flush", cards: { style: "filled" }, states: { selection: "accent" }, headings: "label" } }).theme);
  assert.deepEqual(attrs, { sidebar: "flush", cards: "filled", selection: "accent", headings: "label" });
  // Skykeep's own choices set no mark at all.
  assert.deepEqual(themeSheet(ok({ schema: 1, design: { sidebar: "inset", cards: { style: "outlined" }, states: { selection: "neutral" }, headings: "heading", pill: true } }).theme).attrs, {});
  // Filled with no fill named: Skykeep's own strength, still checked.
  assert.match(css, /\[data-scheme="dark"\]:not\(\[data-contrast="more"\]\) \{ --card-fill: color-mix\(in srgb, var\(--text\) 4%, transparent\);/);
});


/** Every text role on every fill a design draws, with the colours the sheet ends with. */
const designReads = (css, scheme, bases) => {
  const lines = css.split("\n").filter((l) => l.includes(`[data-scheme="${scheme}"]`) && l.includes(':not([data-contrast="more"]) {'));
  const get = (name, own) => { for (const l of lines) { const m = new RegExp(`${name}: (#[0-9a-f]{6})`).exec(l); if (m) return m[1]; } return own; };
  const strength = (name) => { for (const l of lines) { const m = new RegExp(`${name}: color-mix\\(in srgb, var\\(--text\\) ([\\d.]+)%`).exec(l); if (m) return Number(m[1]) / 100; } return null; };
  const own = scheme === "dark" ? ["#eef2f7", "#b4bdc9", "#9aa4b2"] : ["#151a22", "#475161", "#556070"];
  const text = hexRgb(get("--text", own[0]));
  const roles = [[text, 7], [hexRgb(get("--text-2", own[1])), 4.5], [hexRgb(get("--text-3", own[2])), 4.5]];
  const worst = [];
  for (const fill of ["--card-fill", "--fill-selected", "--fill-hover", "--fill-press"]) {
    const a = strength(fill);
    if (a === null) continue;
    for (const b of bases) {
      const s = hexRgb(b).map((v, i) => v + (text[i] - v) * a);
      for (const [c, need] of roles) worst.push([contrast(c, s) / need, `${fill} over ${b}`]);
    }
  }
  return { worst: worst.sort((x, y) => x[0] - y[0])[0], strength };
};

test("text is moved to read on every fill a design draws, as on the window; Increase Contrast keeps its own", () => {
  // Grey secondary text near its limit on a dark window: a heavy selection would bury it.
  const t = ok({ schema: 1, dark: { background: "#202020", sheet: "#262626", text: "#f0f0f0", secondaryText: "#9a9a9a", tertiaryText: "#949494", accent: "#4da3ff" }, design: { states: { selected: 0.2, hover: 0.02 }, cards: { style: "filled", fill: 0.15 } } }).theme;
  const { css, adjusted } = themeSheet(t);
  const { worst, strength } = designReads(css, "dark", ["#202020", "#262626"]);
  assert.ok(worst[0] >= 0.998, `${worst[1]}: ${worst[0]}`);
  assert.equal(strength("--fill-hover"), 0.02, "the strengths asked are kept where text can be made to read on them");
  assert.equal(strength("--fill-selected"), 0.2);
  assert.equal(strength("--card-fill"), 0.15);
  assert.ok(adjusted.some((a) => a.key === "dark.secondaryText") && adjusted.some((a) => a.key === "dark.tertiaryText"), JSON.stringify(adjusted));
  // Never under Increase Contrast, whose firmer fills stay.
  assert.ok(css.split("\n").every((l) => !/--fill-selected|--card-fill/.test(l) || l.includes(':not([data-contrast="more"]) {')), css);
});

test("where no text colour can read on a fill, the fill is eased until it does", () => {
  // A mid grey window: nothing reaches 7:1 on it with a heavy ink laid over it.
  const t = ok({ schema: 1, dark: { background: "#5a5a5a", sheet: "#5a5a5a", field: "#5a5a5a", text: "#ffffff" }, design: { cards: { style: "filled", fill: 0.2 }, states: { selected: 0.3 } } }).theme;
  const { css, adjusted } = themeSheet(t);
  const { worst, strength } = designReads(css, "dark", ["#5a5a5a"]);
  assert.ok(strength("--card-fill") < 0.2 && strength("--fill-selected") < 0.3, css);
  assert.ok(adjusted.some((a) => a.key === "dark.design.cards.fill" && a.kind === "design"));
  // What can still read does: text over the eased fill is at least what it is on the window.
  assert.ok(worst[0] >= 0.6, String(worst));
});

test("the most ink that reads is the most: half a percent more fails", () => {
  const roles = [[hexRgb("#bbbbbb"), 4.5]];
  const a = inkCeiling(0.3, hexRgb("#eeeeee"), [hexRgb("#202020")], roles);
  assert.ok(a > 0 && a < 0.3, String(a));
  const at = (x) => contrast(hexRgb("#bbbbbb"), hexRgb("#202020").map((v) => v + (0xee - v) * x));
  assert.ok(at(a) >= 4.5 && at(a + 0.005) < 4.5, `${a}: ${at(a)} / ${at(a + 0.005)}`);
  assert.equal(inkCeiling(0.1, hexRgb("#ffffff"), [hexRgb("#000000")], [[hexRgb("#ffffff"), 7]]), 0.1, "asked and reading, kept");
});

test("a frosted window's fills are checked over any wallpaper, as its text is", () => {
  const theme = ok({ schema: 1, window: { material: "frosted", tint: 0.5 }, dark: { background: "#101418", text: "#e8e8e8", secondaryText: "#a0a0a0" }, design: { cards: { style: "filled", fill: 0.2 } } }).theme;
  const fill = (css) => Number(/--card-fill: color-mix\(in srgb, var\(--text\) ([\d.]+)%/.exec(css)[1]);
  const frosted = fill(themeSheet(theme).css);
  const solid = fill(themeSheet({ ...theme, window: undefined }).css);
  assert.ok(frosted <= solid, `${frosted} ≤ ${solid}`);
});

test("segmented controls: raised or sunken, track and cap in the ink, each readable", () => {
  const raised = themeSheet(ok({ schema: 1, design: { segmented: { chosen: "raised", track: 0.08, cap: 0.14 } } }).theme).css;
  assert.match(raised, /--seg-track: color-mix\(in srgb, var\(--text\) 8%, transparent\); --seg-cap: color-mix\(in srgb, var\(--text\) 14%, transparent\); --seg-cap-shadow: none;/);
  const sunken = themeSheet(ok({ schema: 1, dark: { background: "#000000", sheet: "#0a0a0a", text: "#ffffff", secondaryText: "#d0d0d0", tertiaryText: "#c0c0c0" }, design: { segmented: { chosen: "sunken" }, states: { selected: 0.15 } } }).theme).css;
  const dark = sunken.split("\n").find((l) => l.includes('[data-scheme="dark"]:not([data-contrast="more"])') && l.includes("--seg-cap"));
  assert.match(dark, /--seg-cap: color-mix\(in srgb, var\(--text\) 15%, transparent\); --seg-cap-shadow: inset /, "sunken, the cap is the selection's strength, pressed in");
  // With Skykeep's own text colours, a selection that strong moves the quiet text to read on it.
  assert.match(sunken, /\[data-scheme="light"\]:not\(\[data-contrast="more"\]\) \{[^}]*--text-3: #/);
  assert.ok(designReads(sunken, "light", ["#eef2f7", "#ffffff"]).worst[0] >= 0.998);
  // Raised with no cap: Skykeep's own sheet-coloured cap on its shadow.
  assert.ok(!themeSheet(ok({ schema: 1, design: { segmented: { track: 0.1 } } }).theme).css.includes("--seg-cap"));
});

test("a switch on the accent takes a knob that reads on it, for every app's accent, Skykeep's own too", () => {
  for (const t of [{ schema: 1, design: { switchKnob: "on-accent" } }, DESIGN_THEMES.kestrel]) {
    const { css } = themeSheet(ok(t).theme);
    const blocks = css.split("\n").filter((l) => l.includes("--switch-knob-on"));
    assert.equal(blocks.length, 6, "light and dark, for every app, Notes and Calendar");
    for (const l of blocks) {
      const on = /--switch-on: (#[0-9a-f]{6})/.exec(l)[1];
      const knob = /--switch-knob-on: (#[0-9a-f]{6})/.exec(l)[1];
      assert.ok(contrast(hexRgb(on), hexRgb(knob)) >= 3, `${knob} on ${on}: ${contrast(hexRgb(on), hexRgb(knob)).toFixed(2)}`);
    }
  }
  assert.ok(!themeSheet(ok({ schema: 1, design: { switchKnob: "light" } }).theme).css.includes("--switch"));
});

test("cards on the theme's sheet colour, and a flush sidebar in the theme's sidebar colour", () => {
  const { css } = themeSheet(ok({ schema: 1, light: { sidebar: "#ebebed" }, design: { cards: { fill: "sheet" }, sidebar: "flush" } }).theme);
  assert.match(css, /--card-fill: var\(--sheet\)/);
  assert.match(css, /\[data-scheme="light"\]:not\(\[data-contrast="more"\]\) \{[^}]*--side-flush: var\(--plate\)/);
  assert.ok(!/\[data-scheme="dark"\][^{]*\{[^}]*--side-flush/.test(css), "Dark sets no sidebar colour: its flush sidebar is the window");
});

test("three desktops' themes (Kestrel, libadwaita, Breeze) are read whole, every value in range", () => {
  for (const [name, t] of Object.entries(DESIGN_THEMES)) {
    const p = ok(t);
    assert.equal(p.error, undefined, name);
    assert.deepEqual(p.warnings, [], name);
    assert.deepEqual(p.theme.design, t.design, name);
    const { adjusted } = themeSheet(p.theme);
    assert.deepEqual(adjusted.filter((a) => a.kind === "design" && !a.key.includes(".design.")), [], `${name}: nothing out of range`);
  }
});

test("a frosted theme that sets its tint keeps its own text and its hover, press and selection fills", () => {
  // Kestrel's theme as it writes it: glass at 0.42, neutral states, a flush sidebar the window's colour.
  const kestrel = ok({
    schema: 1, window: { material: "frosted", tint: 0.42 },
    dark: { background: "#000000", sheet: "#141414", field: "#272727", sidebar: "#000000", text: "#f5f5f5", secondaryText: "#cacaca", tertiaryText: "#929292", accent: "#69b2ff" },
    design: { sidebar: "flush", cards: { style: "filled", fill: 0.08 }, states: { hover: 0.08, press: 0.14, selected: 0.14, selection: "neutral" } },
  });
  const { css, adjusted } = themeSheet(kestrel.theme);
  const dark = css.split("\n").filter((l) => l.includes('[data-scheme="dark"]')).join("\n");
  assert.match(dark, /--fill-selected: color-mix\(in srgb, var\(--text\) 14%, transparent\)/, "selection is seen");
  assert.match(dark, /--fill-hover: color-mix\(in srgb, var\(--text\) 8%, transparent\)/);
  assert.match(dark, /--card-fill: color-mix\(in srgb, var\(--text\) 8%, transparent\)/);
  assert.ok(!adjusted.some((a) => a.key === "dark.text" || a.key === "dark.secondaryText"), JSON.stringify(adjusted));
  assert.ok(!/--side-flush/.test(dark), "a sidebar the window's own colour adds no second coat");
});

test("popular palettes keep their own colours and fills wherever they read (theme-palettes.mjs)", async () => {
  // What each palette really needs moved: a colour it sets that falls short on its own window,
  // sheet, field or sidebar (Tokyo Night's comment grey is 2.8:1, Nord's red 3.1:1), or on a
  // fill its design lays under it (Kestrel's tertiary grey on a selected row of a sheet, 4.4:1),
  // or, on a dark-only theme in Light, Skykeep's own text on the theme's cards.
  const NEEDED = {
    catppuccin: ["light.danger", "light.tertiaryText"],
    gruvbox: ["dark.danger", "dark.tertiaryText", "light.tertiaryText"],
    kestrel: ["dark.tertiaryText", "light.design.cards.fill", "light.tertiaryText"],
    nord: ["dark.danger", "light.danger"],
    "rose-pine": ["dark.secondaryText", "dark.tertiaryText", "light.danger", "light.secondaryText", "light.tertiaryText"],
    "tokyo-night": ["dark.tertiaryText"],
  };
  const { PALETTES } = await import("./theme-palettes.mjs");
  assert.deepEqual(Object.keys(PALETTES).sort(), Object.keys(NEEDED).sort());
  for (const [name, palette] of Object.entries(PALETTES)) {
    const p = parseTheme(name, JSON.stringify(palette));
    assert.equal(p.error, undefined, name);
    assert.deepEqual(p.warnings, [], `${name}: every key read`);
    const { css, adjusted } = themeSheet(p.theme);
    assert.deepEqual(adjusted.map((a) => a.key).sort(), NEEDED[name], `${name}: ${JSON.stringify(adjusted)}`);
    for (const a of adjusted) {
      // Moved only as far as it needs: never to white or black, never a fill to nothing.
      assert.ok(a.kind === "design" ? a.to !== "0%" : !["#ffffff", "#000000"].includes(a.to), `${name}: ${JSON.stringify(a)}`);
    }
    // A button under the pointer or pressed is never paler than at rest (7%).
    for (const [, v] of css.matchAll(/--fill-raised-(?:hover|press): color-mix\(in srgb, var\(--text\) ([\d.]+)%/g)) {
      assert.ok(Number(v) >= 7, `${name}: a raised fill at ${v}%`);
    }
  }
});
