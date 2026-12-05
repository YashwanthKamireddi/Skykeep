// A right-click on a calendar in Calendar's sidebar opens its menu and nothing else, as on the
// Mac: it never ticks or unticks the calendar. WebKit counted the secondary button's press on
// the row's label as a click on its box, so the calendar shown went away with the menu.
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); process.exitCode = 1; });
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Calendar");
await page.locator(".cx-cal").first().waitFor();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName}: ${m}`); if (!p) failures++; };
const ticked = () => page.locator(".cx-cal input[type=checkbox]").evaluateAll((els) => els.map((e) => e.checked));
const names = await page.locator(".cx-cal-name").allInnerTexts();

for (const [i, name] of names.entries()) {
  const row = page.locator(".cx-cal").nth(i);
  const was = await ticked();
  // On its name, and on its box.
  for (const part of [".cx-cal-name", "input[type=checkbox]"]) {
    await row.locator(part).click({ button: "right" });
    await page.waitForTimeout(150);
    const now = await ticked();
    ok(JSON.stringify(now) === JSON.stringify(was), `right-click on ${name}'s ${part.startsWith("input") ? "box" : "name"} leaves every calendar as it was  ${JSON.stringify(was)} -> ${JSON.stringify(now)}`);
    await page.keyboard.press("Escape");
    await page.waitForTimeout(80);
  }
}
// A left click still ticks and unticks.
const first = page.locator(".cx-cal").first();
const before = (await ticked())[0];
await first.locator(".cx-cal-name").click();
await page.waitForTimeout(150);
ok((await ticked())[0] === !before, "a click on the name still unticks it");
await first.locator(".cx-cal-name").click();
await page.waitForTimeout(150);
ok((await ticked())[0] === before, "and ticks it again");
await b.close();
process.exitCode = failures ? 1 : (process.exitCode ?? 0);
