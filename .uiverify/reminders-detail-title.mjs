// A reminder's title edited in its details, as in the Mac's info popover: Return saves it,
// Escape puts it back, and the field is named for the reminder it renames.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
await ctx.addInitScript(() => {
  window.__filterLists = true;
  window.__extraReminders = [{ guid: "t1", listGuid: "l1", title: "Buy oat milk", notes: null, dueAt: null, completedAt: null,
    priority: 0, flagged: false, parentGuid: null, sectionGuid: null, recurFrequency: null, recurInterval: null, etag: null }];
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
await page.getByRole("button", { name: "Details for Buy oat milk" }).click();
await page.waitForTimeout(300);
const field = page.locator(".rx-detail").getByLabel("Rename Buy oat milk");
ok(await field.count() === 1, "the details have a title field named for the reminder");
await field.fill("Buy oat milk and bread");
await page.keyboard.press("Escape");
await page.waitForTimeout(200);
ok(!(await page.evaluate(() => (window.__edits ?? []).some((e) => "title" in e))), "Escape changes nothing");
// Still open after Escape (it only left the field); opened again if it closed.
if (await page.locator(".rx-detail").count() === 0) {
  await page.getByRole("button", { name: "Details for Buy oat milk" }).click();
  await page.waitForTimeout(200);
}
const again = page.locator(".rx-detail").getByLabel(/^Rename Buy oat milk/);
await again.fill("Buy oat milk and bread");
await page.keyboard.press("Enter");
await page.waitForTimeout(400);
const edit = await page.evaluate(() => (window.__edits ?? []).filter((e) => "title" in e).at(-1));
ok(edit?.title === "Buy oat milk and bread", `Return saves the new title  ${JSON.stringify(edit)}`);
ok(errors.length === 0, `no page errors  ${errors.join(" | ")}`);
await b.close();
process.exitCode = failures ? 1 : 0;
