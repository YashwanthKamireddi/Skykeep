// Delete and Ctrl+D while the event's alerts and repeat are still on their way from Apple (held
// here for 2 s, as a slow network holds them): the grid changes before they come, and the copy,
// the deletion and its Undo carry them once they do — never made or queued without them.
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1300, height: 850 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
await ctx.addInitScript(() => {
  const wrap = () => {
    const t = window.__TAURI_INTERNALS__;
    if (!t || t.__slow) return;
    const inner = t.invoke;
    t.invoke = async (cmd, args) => {
      if (cmd === "event_alerts" || cmd === "event_repeat") await new Promise((r) => setTimeout(r, 2000));
      return inner(cmd, args);
    };
    t.__slow = true;
  };
  wrap(); document.addEventListener("DOMContentLoaded", wrap);
});
const page = await ctx.newPage();
page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); failures++; });
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
await page.goto(BASE, { waitUntil: "networkidle" });
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.waitForTimeout(400);
const saves = () => page.evaluate(() => window.__eventSaves ?? []);

// Ctrl+D on Dentist (whose alert, 15 minutes, the stub keeps at Apple): the copy is drawn at
// once, and made with the alert once it comes.
// One click picks it and opens nothing (#752: a double click or Return opens it); Escape would let
// the pick go, so Ctrl+D comes straight after the click.
const dentist = page.locator(".cx-block", { hasText: "Dentist" });
await dentist.first().click();
await page.waitForTimeout(200);
ok((await page.getByRole("dialog").count()) === 0, `${engineName}: one click picks the event and opens nothing`);
const before = await dentist.count();
// Watched frame by frame until the copy is made: never two of it (the stand-in and the copy).
// (The stub keeps no saved event, so the copy goes again on the read after; that is the stub.)
const watch = (text, until) => page.evaluate(([text, until]) => {
  window.__most = 0; window.__least = Infinity;
  const look = () => {
    if ((window[until] ?? []).length) return;
    const n = [...document.querySelectorAll(".cx-block")].filter((el) => el.textContent.includes(text)).length;
    window.__most = Math.max(window.__most, n); window.__least = Math.min(window.__least, n);
    requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
}, [text, until]);
await watch("Dentist", "__eventSaves");
await page.keyboard.press("Control+d");
await page.waitForFunction((n) => [...document.querySelectorAll(".cx-block")].filter((el) => el.textContent.includes("Dentist")).length > n, before, { timeout: 5000 }).catch(() => {});
ok((await dentist.count()) === before + 1 && (await saves()).length === 0, `${engineName}: Ctrl+D draws the copy before its alerts come, and makes nothing yet`);
await page.waitForFunction(() => (window.__eventSaves ?? []).length > 0, null, { timeout: 8000 }).catch(() => {});
const s = await saves();
ok(s.length === 1 && s[0].guid === null && JSON.stringify(s[0].alerts) === "[15]",
  `the copy is made with the event's alerts  ${JSON.stringify(s[0]?.alerts)}`);
ok(await page.evaluate(() => window.__most) === before + 1, "one copy on the grid until it is made, never the stand-in and the copy both");

// Delete: gone from the grid at once; Undo makes it again with its alert.
const review = page.locator(".cx-block", { hasText: "Design review" });
await review.first().click();
await page.waitForTimeout(250);
await page.evaluate(() => document.activeElement?.blur());
await page.keyboard.press("Delete");
await page.getByRole("alertdialog").getByRole("button", { name: "Delete" }).click();
await watch("Design review", "__eventDeletes");
const deletes = () => page.evaluate(() => (window.__eventDeletes ?? []).length);
await page.waitForFunction(() => ![...document.querySelectorAll(".cx-block")].some((el) => el.textContent.includes("Design review")), null, { timeout: 5000 }).catch(() => {});
ok((await review.count()) === 0 && (await deletes()) === 0, `${engineName}: a deleted event leaves the grid before its alerts are read, and nothing is queued yet`);
await page.waitForFunction(() => (window.__eventDeletes ?? []).length > 0, null, { timeout: 8000 }).catch(() => {});
ok((await deletes()) === 1, "the deletion is queued once the alerts are in hand");
ok(await page.evaluate(() => window.__most) === 0, "and it stays off the grid while its alerts are read");
const made = (await saves()).length;
await page.getByRole("button", { name: "Undo" }).click();
await page.waitForFunction((n) => (window.__eventSaves ?? []).length > n, made, { timeout: 5000 }).catch(() => {});
const again = (await saves()).at(-1);
ok(again?.title === "Design review" && again?.guid === null, `Undo makes it again  ${JSON.stringify(again?.title)}`);

await b.close();
process.exitCode = failures ? 1 : 0;
