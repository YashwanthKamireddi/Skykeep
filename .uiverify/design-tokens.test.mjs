// The design system's scales are tokens.css's, and stay so: a size of type, a weight, a corner
// or a colour written as a literal anywhere else in src/styles fails here, so the 22 font sizes,
// 11 weights, 35 radii and 155 colours the 23 Dec audit found can't creep back one by one.
//
// tokens.css defines them; a11y.css is the token layer Increase Contrast swaps in. Colours that
// are data (a calendar's colour from iCloud, a note's text colour) come from the data, not CSS,
// and pictures inside url("data:…") are pictures.
//
//   node --test .uiverify/design-tokens.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync, statSync } from "node:fs";

const dir = new URL("../src/styles/", import.meta.url);
const TOKEN_FILES = new Set(["tokens.css", "a11y.css"]);
const files = readdirSync(dir).filter((f) => f.endsWith(".css") && !TOKEN_FILES.has(f));

/** Every declaration in a file, as [property, value, line], comments and pictures taken out. */
function declarations(file) {
  const raw = readFileSync(new URL(file, dir), "utf8");
  // Blanked rather than cut, so line numbers stay true.
  const blank = (m) => m.replace(/[^\n]/g, " ");
  const text = raw.replace(/\/\*[\s\S]*?\*\//g, blank).replace(/url\((["']?)data:[\s\S]*?\1\)/g, blank);
  const out = [];
  for (const m of text.matchAll(/(?<=[{;\s])(-{0,2}[a-z][a-z-]*)\s*:\s*([^;{}]+)/g)) {
    const line = text.slice(0, m.index).split("\n").length;
    out.push([m[1], m[2].trim(), line]);
  }
  return out;
}

/** What is left of a value once its tokens and the expressions built from them are taken out. */
const bare = (value) => value.replace(/calc\([^()]*var\([^()]*\)[^()]*\)/g, "").replace(/var\([^()]*(\([^()]*\))?[^()]*\)/g, "").trim();

const problems = { radius: [], size: [], weight: [], colour: [] };
for (const file of files) {
  for (const [prop, value, line] of declarations(file)) {
    const at = `${file}:${line} ${prop}: ${value}`;
    if (/^border(-[a-z]+)*-radius$/.test(prop) || prop === "border-radius") {
      if (bare(value).split(/\s+/).some((v) => v && !["0", "50%", "inherit", "initial"].includes(v))) problems.radius.push(at);
    }
    if (prop === "font-size" && !/^(var\(--(t-\d+|title-size)\)|inherit)$/.test(value)) problems.size.push(at);
    if (prop === "font" && /(?<![/\d.])\b\d+(\.\d+)?(px|rem|em)\b/.test(value)) problems.size.push(at);
    if (prop === "font-weight" && /^\d+$/.test(value) && !["400", "500", "600", "700"].includes(value)) problems.weight.push(at);
    if (prop === "font" && /\b(?!400|500|600|700)\d00\b/.test(value)) problems.weight.push(at);
    if (/#[0-9a-f]{3,8}\b|\b(rgba?|hsla?)\(|\b(white|black)\b/i.test(value)) problems.colour.push(at);
  }
}

test("corners are the radius tokens (--r-*), a circle's 50% or none", () => {
  assert.deepEqual(problems.radius, []);
});
test("type sizes are the type scale's (--t-*)", () => {
  assert.deepEqual(problems.size, []);
});
test("weights are Regular, Medium, Semibold or Bold (400, 500, 600, 700)", () => {
  assert.deepEqual(problems.weight, []);
});
test("UI colours are tokens; no literal colour outside tokens.css", () => {
  assert.deepEqual(problems.colour, []);
});

/** Every .tsx file under src. */
function sources(at = new URL("../src/", import.meta.url), found = []) {
  for (const name of readdirSync(at)) {
    const url = new URL(name, at);
    if (statSync(url).isDirectory()) sources(new URL(`${name}/`, at), found);
    else if (name.endsWith(".tsx")) found.push(url);
  }
  return found;
}

test("glyphs take their size and stroke from icon() (components/icon.ts), never a number of their own", () => {
  const raw = [];
  for (const url of sources()) {
    readFileSync(url, "utf8").split("\n").forEach((line, i) => {
      if (/\bstrokeWidth=\{|\bsize=\{\d/.test(line)) raw.push(`${url.pathname.split("/src/")[1]}:${i + 1} ${line.trim()}`);
    });
  }
  assert.deepEqual(raw, []);
});
