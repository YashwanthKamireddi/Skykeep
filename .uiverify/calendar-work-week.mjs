// Days per week and the working day, as Calendar on a Mac has them in Settings › General:
// Week shows seven days or Monday to Friday; Day and Week open at the hour before the day
// starts and shade the hours outside it. Apple's defaults: 7 days, 8 AM to 6 PM.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen, openSettings, openPane } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1300, height: 850 }, locale: "en-US" });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const words = (s) => s.replace(/[^\p{L}\p{N} ]/gu, "").trim();
const heads = () => page.locator(".cal-col-head .cx-col-weekday").allInnerTexts();
const hours = () => page.evaluate(() => {
  const s = getComputedStyle(document.querySelector(".cx-columns"));
  return [s.getPropertyValue("--day-starts").trim(), s.getPropertyValue("--day-ends").trim()];
});

// Apple's defaults.
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.waitForTimeout(300);
ok((await heads()).length === 7, `Week shows seven days by default  ${JSON.stringify(await heads())}`);
ok(JSON.stringify(await hours()) === '["384px","864px"]', `the working day is 8 AM to 6 PM by default  ${JSON.stringify(await hours())}`);
const shade = await page.evaluate(() => getComputedStyle(document.querySelector(".cx-column"), "::before").backgroundImage);
ok(/linear-gradient/.test(shade), `the hours outside it are shaded  ${shade.slice(0, 60)}`);

// Chosen in Settings › General.
await openSettings(page);
await openPane(page, "General");
const days = page.getByRole("button", { name: /Days per Week/ });
ok(words(await days.innerText()) === "7", `Settings shows 7 days per week  [${words(await days.innerText())}]`);
await days.click();
await page.getByRole("option", { name: "5" }).click();
const starts = page.getByRole("button", { name: /Day Starts At/ });
const ends = page.getByRole("button", { name: /Day Ends At/ });
ok(words(await starts.innerText()) === "8 AM" && words(await ends.innerText()) === "6 PM", `and 8 AM to 6 PM  [${words(await starts.innerText())} – ${words(await ends.innerText())}]`);
await starts.click();
await page.getByRole("option", { name: "7 PM" }).click();
ok(words(await ends.innerText()) === "8 PM", `a start after the end moves the end along  [${words(await ends.innerText())}]`);
await starts.click();
await page.getByRole("option", { name: "10 AM" }).click();
await ends.click();
await page.getByRole("option", { name: "4 PM" }).click();
const kept = await page.evaluate(() => [localStorage.getItem("quince.calendar.daysPerWeek"), localStorage.getItem("quince.calendar.dayStarts"), localStorage.getItem("quince.calendar.dayEnds")]);
ok(JSON.stringify(kept) === '["5","10","16"]', `kept on this computer  ${JSON.stringify(kept)}`);

// Calendar follows at once: Monday to Friday, the new working day, opened at 9 AM.
await openScreen(page, "Calendar");
await page.keyboard.press("Control+3");
await page.waitForTimeout(200);
// Two months on: a week that holds today opens at the time of day instead.
await page.keyboard.press("Control+ArrowRight");
await page.keyboard.press("Control+ArrowRight");
await page.keyboard.press("Control+2");
await page.waitForTimeout(400);
ok(JSON.stringify(await heads()) === '["Mon","Tue","Wed","Thu","Fri"]', `Week shows Monday to Friday  ${JSON.stringify(await heads())}`);
ok(JSON.stringify(await hours()) === '["480px","768px"]', `the working day is 10 AM to 4 PM  ${JSON.stringify(await hours())}`);
const top = await page.evaluate(() => document.querySelector(".cx-scroll")?.scrollTop);
ok(top === 9 * 48 - 12, `a week without today opens at the hour before the day starts  [${top}]`);

// Seven again.
await openSettings(page);
await openPane(page, "General");
await page.getByRole("button", { name: /Days per Week/ }).click();
await page.getByRole("option", { name: "7" }).click();
ok(await page.evaluate(() => localStorage.getItem("quince.calendar.daysPerWeek")) === null, "seven is Apple's default, kept as nothing");
await openScreen(page, "Calendar");
await page.waitForTimeout(300);
ok((await heads()).length === 7, `Week shows seven days again  ${JSON.stringify(await heads())}`);
await b.close();
process.exitCode = failures ? 1 : 0;
