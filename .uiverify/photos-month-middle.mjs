// A month of tens of thousands of photos (a phone's burst of screen recordings, a scanned
// archive dated alike), jumped into at its exact middle — the scrollbar dragged there. The rows
// in view are built first and the month grows outward from them; built from either end, the
// view showed a blank block while half the month was built before it (20,000 photos: about
// six seconds). Times the jump to the first frame with tiles across the view, and fails above
// a budget.
//
//   URL=http://localhost:4173 node .uiverify/photos-month-middle.mjs   (ENGINE=webkit for WebKit)
//   BUDGET=1500 …   (ms; the default)
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BIG = 20_000;
const BUDGET = Number(process.env.BUDGET ?? 1500);
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };

const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
await ctx.addInitScript((big) => {
  const P = (id, t) => ({ id, master: `m${id}`, takenAt: t, addedAt: t, kind: "image", width: 4032, height: 3024, duration: null,
    filename: `IMG_${id}.JPG`, size: 2400000, uti: "public.jpeg", favorite: false, hidden: false, deleted: false, deletedAt: null,
    subtype: 0, changeTag: null });
  // Newest first, as the library lists them: three ordinary months, then the long one (March
  // 2026, a photo every 2 minutes), so it is far above the months the view opens on.
  const day = 86400;
  const may = Date.UTC(2026, 6, 20) / 1000, june = Date.UTC(2026, 5, 20) / 1000, april = Date.UTC(2026, 4, 20) / 1000;
  const march = Date.UTC(2026, 2, 31, 12) / 1000;
  window.__photos = [
    ...Array.from({ length: 300 }, (_, i) => P(`a${i}`, may - i * 600)),
    ...Array.from({ length: 300 }, (_, i) => P(`b${i}`, june - i * 600)),
    ...Array.from({ length: 300 }, (_, i) => P(`c${i}`, april - i * 600)),
    ...Array.from({ length: big }, (_, i) => P(`m${i}`, march - Math.floor(i * (28 * day) / big))),
  ];
}, BIG);
const page = await ctx.newPage();
page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Photos");
await page.locator(".px-tile").first().waitFor();
await page.waitForTimeout(1500);

// The long month's block, and the view put at its middle in one jump.
const jumped = await page.evaluate(() => {
  const sc = document.querySelector(".px-scroll");
  const months = [...document.querySelectorAll(".px-month")];
  const big = months.reduce((a, m) => (m.getBoundingClientRect().height > a.getBoundingClientRect().height ? m : a));
  const box = big.getBoundingClientRect(), view = sc.getBoundingClientRect();
  sc.scrollTop += box.top - view.top + box.height / 2 - view.height / 2;
  window.__jumpedAt = performance.now();
  return { month: big.dataset.month, height: Math.round(box.height) };
});
console.log(`  ${engineName}: jumped to the middle of ${jumped.month} (${jumped.height.toLocaleString("en")} px tall)`);

/** Tiles across the middle of the view, and no block still to be built there. */
const filled = () => page.evaluate(() => {
  const view = document.querySelector(".px-scroll").getBoundingClientRect();
  const y = view.top + view.height / 2;
  const tiles = [...document.querySelectorAll(".px-tile")].filter((t) => { const r = t.getBoundingClientRect(); return r.top <= y && r.bottom >= y; });
  return tiles.length > 0 ? performance.now() - window.__jumpedAt : null;
});
let took = null;
const end = Date.now() + 30000;
while (took === null && Date.now() < end) {
  took = await filled();
  if (took === null) await page.waitForTimeout(16);
}
console.log(`  ${engineName}: the middle of a ${BIG.toLocaleString("en")}-photo month drawn ${took === null ? "never (30 s)" : `${took.toFixed(0)} ms`} after the jump`);
ok(took !== null && took < BUDGET, `jumped into the middle of a long month, its rows there are drawn within ${BUDGET} ms`);

// Grown outward, every tile stays where it was put: the row drawn first does not move.
const at = await page.evaluate(() => {
  const view = document.querySelector(".px-scroll").getBoundingClientRect();
  const y = view.top + view.height / 2;
  const t = [...document.querySelectorAll(".px-tile")].find((x) => { const r = x.getBoundingClientRect(); return r.top <= y && r.bottom >= y; });
  return t ? { id: t.dataset.id ?? t.getAttribute("aria-label"), top: t.getBoundingClientRect().top } : null;
});
await page.waitForTimeout(1500);
const still = await page.evaluate((id) => {
  const t = [...document.querySelectorAll(".px-tile")].find((x) => (x.dataset.id ?? x.getAttribute("aria-label")) === id);
  return t ? t.getBoundingClientRect().top : null;
}, at?.id);
ok(at !== null && still !== null && Math.abs(still - at.top) < 2, `the row drawn first stays where it is while the month grows around it (${at?.top} → ${still})`);

await b.close();
console.log(failures ? `\n${failures} FAILED` : "\nall passed");
process.exit(failures ? 1 : 0);
