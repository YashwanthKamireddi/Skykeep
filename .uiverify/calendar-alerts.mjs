// An event's alerts and Show As are written only when changed: a save that did not touch them
// sends none, so a slow read can never clear them.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

// An event's alerts: read from Apple when it opens, changed from icloud.com's presets, and
// written only when changed — a save that did not touch them sends none, so a slow read can
// never clear them.
async function calendar_alerts() {
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1300, height: 850 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.waitForTimeout(300);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

await page.locator(".cx-block", { hasText: "Dentist" }).first().dblclick();
await page.waitForTimeout(300);
const shown = await page.getByRole("button", { name: "Alert", exact: true }).innerText();
ok(/15 minutes before/.test(shown), `an event opens with the alert Apple holds  [${shown.trim()}]`);
ok((await page.getByRole("button", { name: "Second alert" }).count()) === 1, "and a second alert can be added");
await page.getByRole("button", { name: "Alert", exact: true }).click();
await page.getByRole("option", { name: "1 hour before" }).click();
await page.locator('input[placeholder="New Event"]').first().press("Enter");
await page.waitForTimeout(300);
let sent = await page.evaluate(() => window.__eventSaves?.at(-1));
ok(JSON.stringify(sent?.alerts) === "[60]", `a changed alert is written  ${JSON.stringify(sent?.alerts)}`);

// More alerts, as Calendar keeps them (up to five): each new one gets its own row, named for
// its place, and five is the last row offered.
await page.locator(".cx-block", { hasText: "Dentist" }).first().dblclick();
await page.waitForTimeout(300);
for (const [name, pick] of [["Second alert", "5 minutes before"], ["Third alert", "30 minutes before"], ["Fourth alert", "1 day before"], ["Fifth alert", "2 days before"]]) {
  const row = page.getByRole("button", { name, exact: true });
  ok(await row.count() === 1, `a row for the ${name.toLowerCase()} once the one before is set`);
  await row.click();
  await page.getByRole("option", { name: pick, exact: true }).click();
  await page.waitForTimeout(100);
}
ok(await page.getByRole("button", { name: /^(Sixth|2nd|Second) alert$/ }).count() === 1, "no sixth row, and only one named second");
await page.locator('input[placeholder="New Event"]').first().press("Enter");
await page.waitForTimeout(300);
sent = await page.evaluate(() => window.__eventSaves?.at(-1));
ok(JSON.stringify(sent?.alerts) === "[15,5,30,1440,2880]", `all five are written, in their rows' order  ${JSON.stringify(sent?.alerts)}`);

await page.locator(".cx-block", { hasText: "Design review" }).first().dblclick();
await page.waitForTimeout(300);
await page.locator('input[placeholder="New Event"]').first().fill("Design review, again");
await page.locator('input[placeholder="New Event"]').first().press("Enter");
await page.waitForTimeout(300);
sent = await page.evaluate(() => window.__eventSaves?.at(-1));
ok(sent && !("alerts" in sent), `an edit that leaves the alerts alone sends none  ${JSON.stringify(Object.keys(sent ?? {}))}`);

// An all-day event's alerts are Apple's: on the day or days before, each at 9 AM.
await page.keyboard.press("Escape");
await page.keyboard.press("Control+3");
await page.waitForTimeout(300);
await page.getByText("Flight to Hyderabad").first().dblclick();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "Alert", exact: true }).click();
const offered = await page.getByRole("option").allInnerTexts();
ok(offered.includes("On day of event (9 AM)") && offered.includes("1 week before (9 AM)"), `an all-day event offers Apple's 9 AM alerts  ${JSON.stringify(offered)}`);
await page.getByRole("option", { name: "1 day before (9 AM)" }).click();
await page.locator('input[placeholder="New Event"]').first().press("Enter");
await page.waitForTimeout(300);
sent = await page.evaluate(() => window.__eventSaves?.at(-1));
ok(JSON.stringify(sent?.alerts) === "[900]", `and rings at 9 AM the day before  ${JSON.stringify(sent?.alerts)}`);
await b.close();
return failures;
}

// Show As, as Calendar's inspector has it: read from Apple when an event opens, Busy or Free,
// and written only when changed — an edit that leaves it alone sends none, so a slow read can
// never set it back. A new event is Busy and sends nothing unless it is changed.
async function calendar_show_as() {
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1300, height: 850 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.waitForTimeout(300);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const showAs = () => page.getByRole("button", { name: "Show As", exact: true });
// The words alone: the picker draws a chevron, and a menu option a tick, beside them.
const words = (s) => s.replace(/[^\p{L} ]/gu, "").trim();
const shownAs = async () => words(await showAs().innerText());
const lastSave = () => page.evaluate(() => window.__eventSaves?.at(-1));
const title = () => page.locator('input[placeholder="New Event"]').first();

// Apple holds Dentist as free.
await page.locator(".cx-block", { hasText: "Dentist" }).first().dblclick();
await page.waitForTimeout(300);
ok((await shownAs()) === "Free", `an event opens showing as Apple holds it  [${await shownAs()}]`);
await showAs().click();
const offered = await page.getByRole("option").allInnerTexts();
ok(JSON.stringify(offered.map(words)) === '["Busy","Free"]', `Busy and Free are offered  ${JSON.stringify(offered)}`);
await page.getByRole("option", { name: "Busy" }).click();
await title().press("Enter");
await page.waitForTimeout(300);
let sent = await lastSave();
ok(sent?.free === false, `a change to Busy is written  ${JSON.stringify(sent?.free)}`);

// Design review is busy; renamed, Show As is left as Apple holds it.
await page.locator(".cx-block", { hasText: "Design review" }).first().dblclick();
await page.waitForTimeout(300);
ok((await shownAs()) === "Busy", `an event Apple sends without it is busy  [${await shownAs()}]`);
await title().fill("Design review, again");
await title().press("Enter");
await page.waitForTimeout(300);
sent = await lastSave();
ok(sent && !("free" in sent), `an edit that leaves Show As alone sends none  ${JSON.stringify(Object.keys(sent ?? {}))}`);

// Set to Free and put away by a click elsewhere: kept, as the popover keeps any change.
await page.locator(".cx-block", { hasText: "Design review" }).first().dblclick();
await page.waitForTimeout(300);
await showAs().click();
await page.getByRole("option", { name: "Free" }).click();
await page.mouse.click(5, 840);
await page.waitForTimeout(300);
sent = await lastSave();
ok(sent?.free === true, `Free, then a click outside, is saved  ${JSON.stringify(sent?.free)}`);

// A new event is Busy and sends nothing for it.
await page.keyboard.press("Control+n");
await page.waitForTimeout(300);
const fresh = (await showAs().count()) ? await shownAs() : "(no row)";
ok(fresh === "Busy", `a new event starts Busy  [${fresh}]`);
await title().fill("Show As fixture");
await title().press("Enter");
await page.waitForTimeout(300);
sent = await lastSave();
ok(sent && sent.title === "Show As fixture" && !("free" in sent), `a new event leaves Show As to Apple  ${JSON.stringify(sent?.free)}`);

await b.close();
return failures;
}

let failed = 0;
for (const part of [calendar_alerts, calendar_show_as]) failed += await part();
if (failed) process.exitCode = 1;
