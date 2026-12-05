// A background pass that stored nothing draws no screen again. Each pass that lands sends
// `quince://synced`; one with `changed: []` changed nothing a screen shows, so the screen's own
// component, and every list inside it, has to stay as it was drawn. While the sync state was a
// context value, each such pass handed every screen root in every window a new value and drew
// it whole again, and its long lists measured their rows again.
//
// Measured by the screen component's hooks: React makes a new list of them each time it draws
// a function component, and both halves of its fiber pair keep the lists they last held. A list
// neither half held before means the screen was drawn again.
//
//   URL=http://localhost:4173 node .uiverify/sync-store.mjs   (ENGINE=webkit for WebKit)
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const URL = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

/** The screen in front's own component: the first one drawn by a function below its slot. */
const screenFiber = () => {
  const slot = document.querySelector(".screen-slot:not([hidden])");
  const key = slot && Object.keys(slot).find((k) => k.startsWith("__reactFiber$"));
  let f = key ? slot[key] : null;
  while (f && ![0, 11, 15].includes(f.tag)) f = f.child;
  return f;
};

const mark = (find) => {
  const f = (0, eval)(`(${find})`)();
  window.__heads = new Set([f?.memoizedState, f?.alternate?.memoizedState].filter(Boolean));
  window.__marked = Boolean(f);
};
/** Whether the screen was drawn again since it was marked. */
const drawnAgain = (find) => {
  const f = (0, eval)(`(${find})`)();
  return [f?.memoizedState, f?.alternate?.memoizedState].filter(Boolean).some((h) => !window.__heads.has(h));
};

const QUIET = { services: [], asOf: Math.floor(Date.now() / 1000), tookMs: 1, changed: [] };
const quiet = (page) => page.evaluate((report) => window.__emit("quince://synced", report), QUIET);

for (const [name, fixture] of [
  ["Notes", { notesFixture: true }],
  ["Reminders", { remindersFixture: true }],
  ["Contacts", { contactsFixture: true }],
  ["Calendar", { calendarFixture: true }],
  ["Drive", { driveFixture: true }],
  ["Photos", {}],
]) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, ...fixture });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `${name}: page error: ${e.message}`));
  await page.goto(URL, { waitUntil: "networkidle" });
  await openScreen(page, name);
  // Let the window's own first pass land and every first read settle.
  await page.waitForTimeout(1200);
  await page.evaluate(mark, screenFiber.toString());
  ok(await page.evaluate(() => window.__marked), `${name}: the screen's component is found`);
  // Two passes that stored nothing, the second with the very report the first brought.
  await quiet(page);
  await page.waitForTimeout(300);
  await quiet(page);
  await page.waitForTimeout(500);
  ok(!(await page.evaluate(drawnAgain, screenFiber.toString())), `${name}: a pass that changed nothing does not draw the screen again (0 renders)`);
  // And one that did change its service still reaches it.
  const service = { Drive: "drive" }[name] ?? name.toLowerCase();
  await page.evaluate((s) => window.__emit("quince://synced", { services: [], asOf: Math.floor(Date.now() / 1000), tookMs: 1, changed: [s] }), service);
  await page.waitForTimeout(500);
  ok(await page.evaluate(drawnAgain, screenFiber.toString()), `${name}: a pass that changed ${service} still reaches its screen`);
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
