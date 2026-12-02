// Checks the README's media before a commit: every picture the README names exists, each
// light still has its dark pair, nothing is over its size limit, and the social preview and the
// metainfo screenshots have the sizes their places ask for. Needs ImageMagick (`magick`).
//
//   node .uiverify/media-check.mjs
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..");
const MEDIA = path.join(ROOT, "docs/media");
const KB = 1024;
const problems = [];
const size = (f) => fs.statSync(f).size;
const dims = (f) => execFileSync("magick", ["identify", "-format", "%w %h ", f]).toString().trim().split(" ").slice(0, 2).map(Number);

// Every docs/media path in the README exists.
const readme = fs.readFileSync(path.join(ROOT, "README.md"), "utf8");
const named = [...new Set([...readme.matchAll(/docs\/media\/[\w/.-]+\.(?:webp|png)/g)].map((m) => m[0]))];
for (const rel of named) if (!fs.existsSync(path.join(ROOT, rel))) problems.push(`${rel}: named in README.md, missing`);

// Light and dark come in pairs.
for (const rel of named) {
  const pair = rel.includes("-light.") ? rel.replace("-light.", "-dark.") : rel.includes("-dark.") ? rel.replace("-dark.", "-light.") : null;
  if (pair && !fs.existsSync(path.join(ROOT, pair))) problems.push(`${pair}: the pair of ${rel} is missing`);
}

// Limits, in bytes, for load time (GitHub itself allows 10 MB).
const limit = (f) => {
  const b = path.basename(f);
  if (f.includes(`${path.sep}android${path.sep}`)) return 100 * KB;
  if (f.includes(`${path.sep}icons${path.sep}`)) return 20 * KB;
  if (b.startsWith("hero-anim-")) return 1536 * KB;
  if (b.startsWith("hero-")) return 450 * KB;
  if (b.endsWith(".webp")) return 200 * KB;
  return 1000 * 1000;
};
const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? walk(path.join(d, e.name)) : [path.join(d, e.name)]);
for (const f of walk(MEDIA).filter((f) => /\.(webp|png)$/.test(f))) {
  if (size(f) > limit(f)) problems.push(`${path.relative(ROOT, f)}: ${Math.round(size(f) / KB)} KB, over ${Math.round(limit(f) / KB)} KB`);
}

// The README stills are 1676 wide; the social preview is exactly 1280 x 640, under 1 MB; the
// metainfo screenshots fit 2000 x 1400.
for (const f of fs.readdirSync(MEDIA).filter((f) => f.endsWith(".webp") && !f.startsWith("hero-anim-"))) {
  const [w] = dims(path.join(MEDIA, f));
  if (w !== 1676) problems.push(`docs/media/${f}: ${w} px wide, not 1676`);
}
const social = path.join(MEDIA, "social-preview.png");
if (!fs.existsSync(social)) problems.push("docs/media/social-preview.png: missing");
else {
  const [w, h] = dims(social);
  if (w !== 1280 || h !== 640) problems.push(`social-preview.png: ${w} x ${h}, not 1280 x 640`);
  if (size(social) >= 1000 * 1000) problems.push("social-preview.png: 1 MB or more; GitHub refuses it");
}
for (const f of fs.readdirSync(path.join(MEDIA, "screenshots"))) {
  const [w, h] = dims(path.join(MEDIA, "screenshots", f));
  if (w > 2000 || h > 1400) problems.push(`screenshots/${f}: ${w} x ${h}, over 2000 x 1400`);
}

if (problems.length) {
  for (const p of problems) console.log(`✗ ${p}`);
  process.exit(1);
}
console.log(`media ok: ${named.length} pictures in the README, every limit met`);
