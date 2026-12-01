// The Notes folder column: as wide as every app's sidebar (--source-w) whenever the names fit,
// the same on every opening; a double-click on its edge fits the longest name and asks the
// same again on a second double-click (it used to measure the column itself, so it drifted
// 238-244 px from one opening to the next and grew by 2 px on every double-click).
//
//   URL=http://localhost:4173 node .uiverify/notes-folder-width.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/notes-folder-width.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

async function notes(opts = {}) {
  const ctx = await b.newContext({ viewport: { width: 1100, height: 700 }, ...opts });
  if (opts.frozen) await ctx.clock.setFixedTime(new Date("2026-10-21T09:41:00Z"));
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.waitForSelector(".notes-folder");
  await page.waitForTimeout(800);
  return { ctx, page };
}
const width = (p) => p.evaluate(() => Math.round(document.querySelector(".notes-folders").getBoundingClientRect().width));
const sourceW = (p) => p.evaluate(() => Math.round(parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--source-w"))));

const seen = new Set();
for (const opts of [{}, { reducedMotion: "reduce", frozen: true }, { reducedMotion: "reduce", frozen: true }, {}, { reducedMotion: "reduce", frozen: true }]) {
  const { ctx, page } = await notes(opts);
  seen.add(`${await width(page)}/${await sourceW(page)}`);
  await ctx.close();
}
const [first] = seen;
const [w, base] = first.split("/").map(Number);
ok(seen.size === 1, `the column is the same width on every opening (${[...seen].join(", ")})`);
ok(w === base, `and as wide as every app's sidebar when the names fit (${w} px, sidebar ${base} px)`);

{
  const { ctx, page } = await notes();
  const edge = page.locator(".notes-folders-edge");
  await edge.dblclick();
  await page.waitForTimeout(300);
  const once = await width(page);
  await edge.dblclick();
  await page.waitForTimeout(300);
  const twice = await width(page);
  ok(once === twice, `a second double-click on the edge fits to the same width (${once}, then ${twice})`);
  const needed = await page.evaluate(() => {
    const r = document.createRange();
    return Math.max(...[...document.querySelectorAll(".notes-folder-name")].map((n) => { r.selectNodeContents(n); return Math.ceil(r.getBoundingClientRect().width); }));
  });
  const shown = await page.evaluate(() => Math.max(...[...document.querySelectorAll(".notes-folder-name")].map((n) => n.scrollWidth - n.clientWidth)));
  ok(shown <= 0, `and every name shows whole (longest ${needed} px)`);
  ok(once < base, `fitted to the names, narrower than the default for short ones (${once} px)`);
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
