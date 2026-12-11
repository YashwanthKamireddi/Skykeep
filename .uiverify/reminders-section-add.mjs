// A reminder typed at the foot of a section, as on the Mac: it shows in that section the moment
// Return is pressed, before Apple answers, and is made there; the field is named for its section
// and is empty again for the next.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
await ctx.addInitScript(() => {
  window.__filterLists = true;
  window.__createDelay = 1500;
  window.__sections = [
    { guid: "s1", listGuid: "l1", title: "Errands", createdAt: 1 },
    { guid: "s2", listGuid: "l1", title: "At home", createdAt: 2 },
  ];
  const r = (guid, title, sectionGuid) => ({ guid, listGuid: "l1", title, notes: null, dueAt: null, completedAt: null,
    priority: 0, flagged: false, parentGuid: null, sectionGuid, recurFrequency: null, recurInterval: null, etag: null });
  window.__extraReminders = [r("x1", "Return the library books", "s1"), r("x3", "Fix the balcony light", "s2")];
});
const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
await page.goto(BASE, { waitUntil: "networkidle" });
await openScreen(page, "Reminders");
await page.locator(".rx-list", { hasText: "Daily" }).click();
await page.waitForTimeout(400);
const order = () => page.evaluate(() =>
  [...document.querySelectorAll(".rx-main .rx-section, .rx-main .rx-row .rx-title")].map((el) =>
    el.classList.contains("rx-section") ? `## ${el.textContent}` : el.value));

const field = page.getByLabel("New Reminder in Errands");
ok(await field.count() === 1 && await page.getByLabel("New Reminder in At home").count() === 1, "each section has a field named for it");
await field.fill("Buy stamps");
await field.press("Enter");
await page.waitForTimeout(200);
const now = await order();
const at = (x) => now.indexOf(x);
ok(at("Buy stamps") > at("## Errands") && at("Buy stamps") < at("## At home"), `shown in Errands at once, before Apple answers  ${JSON.stringify(now)}`);
ok(await field.inputValue() === "", "the field is empty for the next");
await page.waitForTimeout(2200);
const made = await page.evaluate(() => window.__creates?.at(-1));
const filed = await page.evaluate(() => (window.__detailWrites ?? []).filter((w) => w.cmd === "reminder_section_move").at(-1));
ok(made?.title === "Buy stamps", `made at Apple  ${JSON.stringify(made)}`);
ok(filed?.section === "s1", `and filed in Errands  ${JSON.stringify(filed)}`);
const after = await order();
ok(after.indexOf("Buy stamps") > after.indexOf("## Errands") && after.indexOf("Buy stamps") < after.indexOf("## At home"), "still in Errands once Apple has it");
ok(after.filter((x) => x === "Buy stamps").length === 1, "once, not twice");
ok(errors.length === 0, `no page errors  ${errors.join(" | ")}`);
await b.close();
process.exitCode = failures ? 1 : 0;
