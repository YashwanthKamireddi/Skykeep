// Repeat › Custom and End Repeat, as Calendar's event editor has them: a schedule the simple
// menu has no entry for is made here — every N weeks on chosen days, a month's "second
// Tuesday", a year's months — and ends never, after a number of times, or on a date. What is
// saved is Apple's own Recurrence shape (docs/icloud-web/calendar.md §5, proven live).
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1300, height: 900 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.waitForTimeout(300);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const lastSave = () => page.evaluate(() => window.__eventSaves?.at(-1));
const pop = page.locator(".cx-popover");
const choose = async (picker, option) => {
  await pop.getByRole("button", { name: picker, exact: true }).click();
  await page.getByRole("option", { name: option, exact: true }).click();
  await page.waitForTimeout(120);
};
const open = async (title) => {
  await page.keyboard.press("Escape");
  await page.waitForTimeout(150);
  await page.locator(".cx-block", { hasText: title }).first().dblclick();
  await page.waitForTimeout(300);
};
// The editor saves as it is changed, as Calendar's inspector does; Escape puts it away, keeping
// what is left to keep.
const save = async () => {
  await page.keyboard.press("Escape");
  await page.waitForTimeout(300);
};
// The start's weekday as Apple's code, read on the event's own clock (Asia/Kolkata).
const startCode = await page.evaluate(() => {
  const d = new Date();
  d.setHours(14, 0, 0, 0);
  const w = new Intl.DateTimeFormat("en-US", { timeZone: "Asia/Kolkata", weekday: "short" }).format(d);
  return w.slice(0, 2).toUpperCase();
});

// 1. Custom is always on the menu; choosing it opens the rows, at Daily, every 1.
await open("Dentist");
const repeatOptions = await (async () => {
  await pop.getByRole("button", { name: "Repeat", exact: true }).click();
  const all = (await page.getByRole("option").allInnerTexts()).map((s) => s.replace(/^✓\s*/, ""));
  await page.keyboard.press("Escape");
  return all;
})();
ok(repeatOptions.join("|") === "Never|Every Day|Every Week|Every Month|Every Year|Custom", `the Repeat menu offers Custom beside the simple choices  ${JSON.stringify(repeatOptions)}`);
await choose("Repeat", "Custom");
ok(await pop.getByRole("group", { name: "Custom repeat" }).isVisible(), "Custom opens its rows under Repeat");
ok(/Daily/.test(await pop.getByRole("button", { name: "Frequency", exact: true }).innerText()), "starting at Daily");

// 2. Weekly, every 2 weeks, on two more days; the start's own day stays chosen.
await choose("Frequency", "Weekly");
const days = pop.getByRole("group", { name: "Days of the week" }).getByRole("button");
ok((await days.count()) === 7, "seven weekday toggles");
const own = pop.locator('.cx-repeat-days button[aria-disabled="true"]');
// aria-disabled, so Playwright would wait for it to be enabled: pressed as a person would.
await own.click({ force: true });
ok((await own.getAttribute("aria-pressed")) === "true", "the start's own weekday cannot be turned off");
const others = await days.evaluateAll((els) => els.filter((e) => e.getAttribute("aria-disabled") !== "true").slice(0, 2).map((e) => e.getAttribute("aria-label")));
for (const name of others) await pop.getByRole("button", { name, exact: true }).click();
await pop.getByRole("button", { name: "More", exact: true }).click();
await page.waitForTimeout(120);
const summary = await pop.locator(".cx-repeat-custom .cx-pop-row-note").innerText();
ok(/^Every 2 weeks on /.test(summary), `the rule is said in words as it is made  "${summary}"`);
await save();
let s = await lastSave();
ok(s?.repeatChanged === true && s.repeat?.freq === "weekly" && s.repeat.interval === 2 && s.repeat.weekDays?.length === 3 && s.repeat.weekDays.includes(startCode),
  `saved as Apple's weekly rule, its start's day among the days  ${JSON.stringify(s?.repeat)}`);

// 3. End Repeat: After a number of times, then On Date.
await open("Dentist");
await choose("Repeat", "Every Week");
ok(await pop.getByRole("button", { name: "End Repeat", exact: true }).isVisible(), "a repeating event has End Repeat");
await choose("End Repeat", "After");
const count = pop.getByRole("textbox", { name: "Number of times" });
await count.fill("3");
await count.press("Enter");
await page.waitForTimeout(120);
ok(/Every Week/.test(await pop.getByRole("button", { name: "Repeat", exact: true }).innerText()), "an end keeps the simple choice, not Custom");
await save();
s = await lastSave();
ok(s?.repeat?.freq === "weekly" && s.repeat.count === 3 && !s.repeat.until && !s.repeat.weekDays, `ends after 3 times  ${JSON.stringify(s?.repeat)}`);
ok((await pop.count()) === 0, "Return in the count field kept it and Escape closed the editor");

await open("Dentist");
await choose("Repeat", "Every Month");
await choose("End Repeat", "On Date");
const until = pop.getByLabel("End repeat date");
ok(/\d{4}$/.test(await until.inputValue()), "On Date starts from a day a month on");
// Written over, the date field reads a date typed as a person writes one.
await until.focus();
await page.keyboard.press("Backspace");
await page.keyboard.type("2027-03-01");
await page.keyboard.press("Enter");
await save();
s = await lastSave();
ok(s?.repeat?.freq === "monthly" && s.repeat.until === "2027-03-01" && s.repeat.count === null, `ends on that day  ${JSON.stringify(s?.repeat)}`);

// 4. Monthly "On the": a position and a weekday, Apple's frequencyDays + weekDays.
await open("Dentist");
await choose("Repeat", "Custom");
await choose("Frequency", "Monthly");
ok((await pop.getByRole("group", { name: "Days of the month" }).getByRole("button").count()) === 31, "Each: the month's 31 days");
await choose("Repeat on", "On the");
await choose("Which in the month", "second");
await choose("Weekday", "Tuesday");
await save();
s = await lastSave();
ok(s?.repeat?.freq === "monthly" && s.repeat.position === "2nd" && JSON.stringify(s.repeat.weekDays) === '["TU"]' && !s.repeat.monthDays,
  `monthly on the second Tuesday  ${JSON.stringify(s?.repeat)}`);

// 5. Yearly in two months.
await open("Dentist");
await choose("Repeat", "Custom");
await choose("Frequency", "Yearly");
const months = pop.getByRole("group", { name: "Months of the year" }).getByRole("button");
ok((await months.count()) === 12, "twelve months");
const other = await months.evaluateAll((els) => els.find((e) => e.getAttribute("aria-disabled") !== "true").getAttribute("aria-label"));
await pop.getByRole("button", { name: other, exact: true }).click();
await save();
s = await lastSave();
ok(s?.repeat?.freq === "yearly" && s.repeat.months?.length === 2, `yearly in two months  ${JSON.stringify(s?.repeat)}`);

// 6. A rule Apple holds opens as it is: the custom rows, filled in.
await page.evaluate(() => { window.__repeat = { freq: "monthly", interval: 1, count: null, position: "last", weekDays: ["FR"], until: "2027-06-30" }; });
await open("Weekly standup");
ok(/Custom/.test(await pop.getByRole("button", { name: "Repeat", exact: true }).innerText()), "Apple's custom rule shows as Custom");
ok(/On the/.test(await pop.getByRole("button", { name: "Repeat on", exact: true }).innerText())
  && /last/.test(await pop.getByRole("button", { name: "Which in the month", exact: true }).innerText())
  && /Friday/.test(await pop.getByRole("button", { name: "Weekday", exact: true }).innerText()), "with its last Friday filled in");
ok(/On Date/.test(await pop.getByRole("button", { name: "End Repeat", exact: true }).innerText()) && (await pop.getByLabel("End repeat date").inputValue()) === "Jun 30, 2027", "and its end date");
// Never: the end goes, the rule stays; a repeat change is for the whole series, unasked.
await choose("End Repeat", "Never");
await save();
s = await lastSave();
ok(s?.scope === "all" && s.repeat?.position === "last" && !s.repeat.until && s.repeat.count === null, `End Repeat Never keeps the rule and drops the end  ${JSON.stringify({ scope: s?.scope, r: s?.repeat })}`);

// 7. Fits: the editor never runs off a short window; it scrolls inside.
await page.setViewportSize({ width: 800, height: 600 });
await open("Dentist");
await choose("Repeat", "Custom");
await choose("Frequency", "Monthly");
const box = await pop.boundingBox();
ok(box && box.y >= 0 && box.y + box.height <= 600, `the custom editor stays inside an 800×600 window  ${JSON.stringify(box)}`);
await b.close();
process.exitCode = failures ? 1 : 0;
