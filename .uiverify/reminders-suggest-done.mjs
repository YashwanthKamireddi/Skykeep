// Show Suggestions, as Reminders has it on the Mac and iPhone (support.apple.com): a title typed
// that matches a reminder completed in the same list offers it; choosing it brings that reminder
// back rather than making another; one still to do, or from another list, is never offered.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
import AxeBuilder from "@axe-core/playwright";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
await ctx.addInitScript(() => {
  window.__filterLists = true;
  const r = (guid, listGuid, title, completedAt) => ({ guid, listGuid, title, notes: null, dueAt: null, completedAt,
    priority: 0, flagged: false, parentGuid: null, sectionGuid: null, recurFrequency: null, recurInterval: null, etag: null });
  window.__extraReminders = [
    r("d1", "l1", "Buy oat milk", 1_700_000_000_000),
    r("d2", "l1", "Buy oranges", 1_700_000_100_000),
    r("o1", "l1", "Buy olive oil", null),
    r("x1", "l2", "Buy oat bars", 1_700_000_200_000),
  ];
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

const field = page.locator("form.rx-add input").first();
await field.click();
await field.type("oat");
await page.waitForTimeout(400);
const offered = await page.locator(".rx-suggest-item .rx-suggest-title").allInnerTexts();
ok(JSON.stringify(offered) === JSON.stringify(["Buy oat milk"]), `only this list's completed match is offered  ${JSON.stringify(offered)}`);
await field.fill("buy o");
await page.waitForTimeout(200);
const more = await page.locator(".rx-suggest-item .rx-suggest-title").allInnerTexts();
ok(more.includes("Buy oranges") && more.includes("Buy oat milk") && !more.includes("Buy olive oil"), `one still to do is never offered  ${JSON.stringify(more)}`);
// Open, the field and its suggestions pass the same audit as the rest of the app.
const { violations } = await new AxeBuilder({ page }).include(".rx-add").withTags(["wcag2a", "wcag2aa", "wcag21aa"]).analyze();
const serious = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
ok(serious.length === 0, `no serious accessibility faults while suggesting  ${serious.map((v) => v.id).join(", ")}`);
ok(await field.getAttribute("aria-activedescendant") !== null, "the suggestion the arrows are on is the one read out");
await page.keyboard.press("Escape");
await page.waitForTimeout(100);
ok(await page.locator(".rx-suggest").count() === 0, "Escape puts the suggestions away");
await field.fill("oat m");
await page.waitForTimeout(200);
await page.locator(".rx-suggest-item", { hasText: "Buy oat milk" }).click();
await page.waitForTimeout(300);
const done = await page.evaluate(() => window.__done?.at(-1));
ok(done?.guid === "d1" && done?.done === false, `choosing it brings that reminder back  ${JSON.stringify(done)}`);
ok(!(await page.evaluate(() => (window.__creates ?? []).length)), "and no new reminder is made");
ok(await field.inputValue() === "", "the field is empty again");
ok(errors.length === 0, `no page errors  ${errors.join(" | ")}`);
await b.close();
process.exitCode = failures ? 1 : 0;
