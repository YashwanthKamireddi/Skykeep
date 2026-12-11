// A list's sections fold, as on the iPhone (its collapse and expand buttons): a folded section
// keeps its heading and hides only its own reminders, the arrows skip what is hidden, and the
// fold is still there when Reminders opens again. Smart views have none to fold.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
await ctx.addInitScript(() => {
  window.__filterLists = true;
  window.__sections = [
    { guid: "s1", listGuid: "l1", title: "Errands", createdAt: 1 },
    { guid: "s2", listGuid: "l1", title: "At home", createdAt: 2 },
  ];
  const r = (guid, title, sectionGuid) => ({ guid, listGuid: "l1", title, notes: null, dueAt: null, completedAt: null,
    priority: 0, flagged: false, parentGuid: null, sectionGuid, recurFrequency: null, recurInterval: null, etag: null });
  window.__extraReminders = [
    r("x1", "Return the library books", "s1"),
    r("x2", "Buy oat milk", "s1"),
    r("x3", "Fix the balcony light", "s2"),
  ];
});
const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const titles = () => page.evaluate(() => [...document.querySelectorAll(".rx-main .rx-row .rx-title")].map((el) => el.value));
const openList = async () => {
  await openScreen(page, "Reminders");
  await page.locator(".rx-list", { hasText: "Daily" }).click();
  await page.waitForTimeout(400);
};

await page.goto(BASE, { waitUntil: "networkidle" });
await openList();
const fold = page.getByRole("button", { name: "Collapse Errands" });
ok(await fold.count() === 1, "a section heading carries its collapse button");
await fold.click();
await page.waitForTimeout(200);
let shown = await titles();
ok(!shown.includes("Return the library books") && !shown.includes("Buy oat milk"), `the folded section's reminders are hidden  ${JSON.stringify(shown)}`);
ok(shown.includes("Fix the balcony light"), "another section's stay");
ok(await page.locator(".rx-section", { hasText: "Errands" }).count() === 1, "its heading stays");
ok(await page.getByRole("button", { name: "Expand Errands" }).getAttribute("aria-expanded") === "false", "the button says it is folded");

// Opened again (a new page over the same storage): still folded.
await page.reload({ waitUntil: "networkidle" });
await openList();
shown = await titles();
ok(!shown.includes("Buy oat milk") && shown.includes("Fix the balcony light"), `the fold is kept  ${JSON.stringify(shown)}`);
await page.getByRole("button", { name: "Expand Errands" }).click();
await page.waitForTimeout(200);
shown = await titles();
ok(shown.includes("Buy oat milk") && shown.includes("Return the library books"), "unfolded, its reminders are back");

// A smart view groups by list and date: nothing there folds.
await page.locator(".rx-tile", { hasText: "All" }).click();
await page.waitForTimeout(300);
ok(await page.locator(".rx-section-fold").count() === 0, "a smart view has no fold buttons");
ok(errors.length === 0, `no page errors  ${errors.join(" | ")}`);
await b.close();
process.exitCode = failures ? 1 : 0;
