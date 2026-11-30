// Default Calendar, as Calendar on a Mac has it in Settings › General: Apple's own default is
// shown; another chosen shows at once, is set at Apple, and new events go in it; turned down by
// Apple, the choice goes back to the one Apple still has and says why. Only iCloud's own
// writable calendars are offered.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen, openSettings, openPane } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1300, height: 850 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const words = (s) => s.replace(/[^\p{L} ]/gu, "").trim();

await openSettings(page);
await openPane(page, "General");
const row = page.getByRole("button", { name: /Default Calendar/ });
await row.waitFor();
ok(words(await row.innerText()) === "Home", `Apple's default is shown  [${words(await row.innerText())}]`);
await row.click();
const offered = (await page.getByRole("option").allInnerTexts()).map(words);
ok(JSON.stringify(offered) === '["Work","Home","Personal"]', `only iCloud's writable calendars are offered  ${JSON.stringify(offered)}`);
await page.getByRole("option", { name: "Work" }).click();
ok(words(await row.innerText()) === "Work", "the choice shows at once");
ok(JSON.stringify(await page.evaluate(() => window.__defaultSets)) === '["work"]', "and is set at Apple");

// New events go in it.
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.waitForTimeout(300);
await page.keyboard.press("Control+n");
await page.waitForTimeout(400);
const pop = page.locator("form", { has: page.locator('input[placeholder="New Event"]') }).first();
const into = words(await pop.getByRole("button", { name: "Calendar", exact: true }).innerText());
ok(into === "Work", `a new event goes in it  [${into}]`);
await page.keyboard.press("Escape");

// Turned down: back to the one Apple has, and said.
await openSettings(page);
await openPane(page, "General");
await page.evaluate(() => { window.__defaultRefused = true; });
await row.click();
await page.getByRole("option", { name: "Personal" }).click();
await page.waitForTimeout(300);
ok(words(await row.innerText()) === "Work", `refused, it goes back to Apple's  [${words(await row.innerText())}]`);
ok(await page.getByText("iCloud did not keep that change.").count() > 0, "and says so");
await b.close();
process.exitCode = failures ? 1 : 0;
