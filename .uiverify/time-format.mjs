// #405: times on the clock this computer uses, or the one chosen in Settings › General › Time
// Format, whatever the window's language says. An English (en-US) window on a desktop set to
// 24 hours read "1 PM" in Calendar, with no way to change it.
//
// The desktop's clock is what the backend puts in the window before its first line runs
// (`__hourCycle`, hour_cycle.rs) and says again later (`quince://hour-cycle`).
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen, openSettings, openPane } from "./stub.mjs";

const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const BASE_URL = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";

async function open({ locale, system, chosen }) {
  const ctx = await b.newContext({ viewport: { width: 1300, height: 850 }, locale });
  await ctx.addInitScript(({ system, chosen }) => {
    window.__hourCycle = system;
    if (chosen && !sessionStorage.getItem("chosen-set")) {
      localStorage.setItem("skykeep.timeFormat", chosen);
      sessionStorage.setItem("chosen-set", "1");
    }
  }, { system, chosen });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
  const page = await ctx.newPage();
  await page.goto(BASE_URL, { waitUntil: "networkidle" });
  return { ctx, page };
}

const read = (page) =>
  page.evaluate(() => ({
    hours: [...document.querySelectorAll(".cx-hour-labels span:not(.cx-now-label)")].map((s) => s.textContent),
    times: [...document.querySelectorAll(".cx-block-time")].map((s) => s.textContent),
  }));

/** What the open view reads once `want` holds, or after a second of not holding: a change must
 *  show in place, with no view switched to draw it again. */
async function settled(page, want) {
  const until = Date.now() + 1000;
  let w = await read(page);
  while (!want(w) && Date.now() < until) {
    await page.waitForTimeout(50);
    w = await read(page);
  }
  return w;
}

async function week(page) {
  await page.getByRole("button", { name: "Week", exact: true }).click();
  await page.locator(".cx-block-time").first().waitFor();
  return page.evaluate(() => ({
    hours: [...document.querySelectorAll(".cx-hour-labels span:not(.cx-now-label)")].map((s) => s.textContent),
    times: [...document.querySelectorAll(".cx-block-time")].map((s) => s.textContent),
  }));
}

const twentyFour = (w) => w.hours.includes("13:00") && !w.hours.includes("Noon") && w.times.length > 0 && w.times.every((t) => /^\d{2}:\d{2}$/.test(t));
// "1 PM" in American English, "1 pm" in British: each language's own way of writing it.
const twelve = (w) => w.hours.includes("Noon") && w.hours.some((h) => /^1\spm$/i.test(h)) && w.times.length > 0 && w.times.some((t) => /am|pm/i.test(t));
const show = (w) => `[${w.hours.slice(11, 14).join(" | ")}] [${w.times.slice(0, 3).join(" | ")}]`;

// Automatic follows the desktop: 24 hours on an English window.
{
  const { ctx, page } = await open({ locale: "en-US", system: "h23" });
  await openScreen(page, "Calendar");
  const w = await week(page);
  ok(twentyFour(w), `en-US window, desktop on 24 hours: Week's hours and events read 13:00  ${show(w)}`);

  // The desktop changes its clock while the window is open (GNOME's Settings): the open Week
  // follows at once, in place.
  await page.evaluate(() => window.__emit("quince://hour-cycle", "h12"));
  const back = await settled(page, twelve);
  ok(twelve(back), `the desktop switched to 12 hours: the open Week follows without a reload  ${show(back)}`);

  // 24-hour chosen in Settings' own window: the Calendar window follows, in place.
  const settings = await ctx.newPage();
  await settings.goto(BASE_URL, { waitUntil: "networkidle" });
  await openSettings(settings);
  await openPane(settings, "General");
  const row = settings.getByRole("group", { name: "Time Format" });
  if (await row.count()) await row.getByRole("button", { name: "24-hour" }).click();
  else ok(false, "Settings › General has a Time Format row");
  const chosen = await settled(page, twentyFour);
  ok(twentyFour(chosen), `24-hour chosen in Settings' window, desktop on 12: Calendar reads 13:00  ${show(chosen)}`);

  await page.getByRole("button", { name: "Day", exact: true }).click();
  await page.locator(".cx-hour-labels span").first().waitFor();
  const day = await read(page);
  ok(day.hours.includes("13:00") && !day.hours.includes("Noon"), `Day's hours too  [${day.hours.slice(11, 14).join(" | ")}]`);
  await ctx.close();
}

// Automatic on a 12-hour desktop, even under a 24-hour language: 1 PM and Noon.
{
  const { ctx, page } = await open({ locale: "en-GB", system: "h12" });
  await openScreen(page, "Calendar");
  const w = await week(page);
  ok(twelve(w), `en-GB window, desktop on 12 hours: Week reads 1 PM and Noon  ${show(w)}`);
  await ctx.close();
}

// No desktop setting (null): the window's own language decides, as before.
for (const [locale, want] of [["en-US", twelve], ["en-GB", twentyFour]]) {
  const { ctx, page } = await open({ locale, system: null });
  await openScreen(page, "Calendar");
  const w = await week(page);
  ok(want(w), `${locale}, no desktop setting: the language's own clock  ${show(w)}`);
  await ctx.close();
}

// 12-hour chosen over a 24-hour desktop.
{
  const { ctx, page } = await open({ locale: "en-US", system: "h23", chosen: "12" });
  await openScreen(page, "Calendar");
  const w = await week(page);
  ok(twelve(w), `12-hour chosen, desktop on 24: Week reads 1 PM  ${show(w)}`);
  await ctx.close();
}

// Settings › General › Time Format: three choices, Automatic pressed at first, the hint a time
// as it now reads; a choice is kept and told to the backend (for the alerts it writes).
{
  const { ctx, page } = await open({ locale: "en-US", system: "h23" });
  await openSettings(page);
  await openPane(page, "General");
  const group = page.getByRole("group", { name: "Time Format" });
  const pressed = () => group.locator('[aria-pressed="true"]').textContent();
  const hint = () => page.locator("[data-time-example]").textContent();
  if (!(await group.count())) {
    ok(false, "Settings › General has a Time Format row");
    await ctx.close();
    await b.close();
    process.exit(1);
  }
  ok((await group.getByRole("button").allTextContents()).join("|") === "Automatic|12-hour|24-hour", "Time Format offers Automatic, 12-hour and 24-hour");
  ok((await pressed()) === "Automatic", "Automatic is the default");
  ok((await hint()) === "13:30", `Automatic on a 24-hour desktop says 13:30  [${await hint()}]`);
  await group.getByRole("button", { name: "12-hour" }).click();
  ok((await pressed()) === "12-hour", "12-hour is pressed once chosen");
  ok(/^1:30\sPM$/.test(await hint()), `and times read 1:30 PM  [${await hint()}]`);
  const kept = await page.evaluate(() => ({ stored: localStorage.getItem("skykeep.timeFormat"), told: window.__timeFormatSet }));
  ok(kept.stored === "12" && kept.told?.at(-1) === "12", `kept on this computer and told to the backend  [${JSON.stringify(kept)}]`);
  await group.getByRole("button", { name: "Automatic" }).click();
  ok((await hint()) === "13:30" && (await page.evaluate(() => localStorage.getItem("skykeep.timeFormat"))) === null, "Automatic again: the desktop's clock, nothing kept");
  await ctx.close();
}

await b.close();
process.exitCode = failures ? 1 : 0;
