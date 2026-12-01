// An accent's shades, worked out from one colour: every one readable where it is used.
import { test } from "node:test";
import assert from "node:assert/strict";
import { accentShades, contrast, hexRgb, readableAgainst } from "../src/lib/palette.ts";

const SURFACES = { light: ["#eef2f7", "#ffffff"], dark: ["#151a22", "#1e242e"], black: ["#000000", "#0e0e10"] };
const SEEDS = ["#2f9bff", "#74e3ff", "#f2b33d", "#e0313f", "#3584e4", "#2ec27e", "#c4a7e7", "#ffffff", "#000000", "#808080", "#ffff00", "#0000ff", "#ff00ff", "#00ffaa", "#7a5600"];

for (const seed of SEEDS) {
  for (const [scheme, black] of [["light", false], ["dark", false], ["dark", true]]) {
    for (const more of [false, true]) {
      test(`${seed} in ${scheme}${black ? " black" : ""}${more ? " more contrast" : ""}: every shade reads`, () => {
        const s = accentShades(hexRgb(seed), scheme, { black, more });
        const target = more ? 7 : 4.5;
        for (const bg of SURFACES[black ? "black" : scheme]) {
          assert.ok(contrast(hexRgb(s.strong), hexRgb(bg)) >= target - 0.01, `strong ${s.strong} on ${bg}: ${contrast(hexRgb(s.strong), hexRgb(bg)).toFixed(2)}`);
        }
        assert.ok(contrast(hexRgb(s.deep), [255, 255, 255]) >= 4.49, `white on deep ${s.deep}`);
        assert.ok(contrast(hexRgb(s.on), hexRgb(s.accent)) >= Math.min(4.5, Math.max(contrast([255, 255, 255], hexRgb(seed)), contrast(hexRgb("#151a22"), hexRgb(seed)))) - 0.01, `on ${s.on} on ${s.accent}`);
        assert.equal(s.accent, seed);
      });
    }
  }
}

test("a colour that already reads is kept as it is", () => {
  assert.equal(accentShades(hexRgb("#0068d6"), "light").strong, "#0068d6");
  assert.equal(accentShades(hexRgb("#2f9bff"), "dark").strong, "#2f9bff");
});

test("Skykeep's own blue comes out near the shades tokens.css chose by hand", () => {
  const s = accentShades(hexRgb("#2f9bff"), "light");
  // tokens.css: #0068d6, 4.7:1 on the window. Derived: the nearest shade that reads, so a touch lighter.
  assert.ok(contrast(hexRgb(s.strong), hexRgb("#eef2f7")) >= 4.5 && contrast(hexRgb(s.strong), hexRgb("#eef2f7")) < 4.9, s.strong);
  assert.equal(s.on, "#ffffff".replace("#ffffff", contrast([255, 255, 255], hexRgb("#2f9bff")) >= 4.5 ? "#ffffff" : "#151a22"));
});

test("a light accent like Kestrel's cyan carries the ink, not white", () => {
  const s = accentShades(hexRgb("#74e3ff"), "dark");
  assert.equal(s.on, "#151a22");
  assert.equal(s.strong, "#74e3ff", "and reads on the dark window as it is");
});

test("the hue is kept: only lightness moves", () => {
  const s = hexRgb(accentShades(hexRgb("#2ec27e"), "light").strong);
  const [r, g, b] = s;
  assert.ok(g > r && g > b, `still green: ${s}`);
});

test("moving a colour stops at black or white when nothing nearer reads", () => {
  const c = readableAgainst(hexRgb("#808080"), [hexRgb("#808080")], 21, "darker");
  assert.deepEqual(c, [0, 0, 0]);
});
