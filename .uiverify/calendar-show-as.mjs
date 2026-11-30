// Show As, as Calendar's inspector has it: read from Apple when an event opens, Busy or Free,
// and written only when changed — an edit that leaves it alone sends none, so a slow read can
// never set it back. A new event is Busy and sends nothing unless it is changed.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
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
await page.locator(".cx-block", { hasText: "Dentist" }).first().click();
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
await page.locator(".cx-block", { hasText: "Design review" }).first().click();
await page.waitForTimeout(300);
ok((await shownAs()) === "Busy", `an event Apple sends without it is busy  [${await shownAs()}]`);
await title().fill("Design review, again");
await title().press("Enter");
await page.waitForTimeout(300);
sent = await lastSave();
ok(sent && !("free" in sent), `an edit that leaves Show As alone sends none  ${JSON.stringify(Object.keys(sent ?? {}))}`);

// Set to Free and put away by a click elsewhere: kept, as the popover keeps any change.
await page.locator(".cx-block", { hasText: "Design review" }).first().click();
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
process.exitCode = failures ? 1 : 0;
