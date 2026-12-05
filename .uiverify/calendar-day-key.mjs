// The minute moving on draws only what shows the minute. Calendar reads the clock once a minute
// for the line marking now in Day and Week; the views that show whole days (the sidebar's month,
// Month, Year) only need to know which day is today, so they are handed that as a string and
// their memo holds all day. Handed the minute's Date, every one of them was drawn again every
// minute. And at midnight they still move today on.
//
// Measured by the props each view was last drawn with: a view its memo kept as it was holds the
// props object it had; one drawn again was handed new ones.
//
//   URL=http://localhost:4173 node .uiverify/calendar-day-key.mjs   (ENGINE=webkit for WebKit)
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const URL = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

// (Each sent into the page whole, so each carries its own fiberOf.)
const mark = (sel) => {
  const fiberOf = (el) => {
    const key = el && Object.keys(el).find((k) => k.startsWith("__reactFiber$"));
    let f = key ? el[key] : null;
    while (f && ![0, 14, 15].includes(f.tag)) f = f.return;
    return f;
  };
  const f = fiberOf(document.querySelector(sel));
  (window.__props ??= {})[sel] = new Set([f?.memoizedProps, f?.alternate?.memoizedProps].filter(Boolean));
  return Boolean(f);
};
const drawnAgain = (sel) => {
  const fiberOf = (el) => {
    const key = el && Object.keys(el).find((k) => k.startsWith("__reactFiber$"));
    let f = key ? el[key] : null;
    while (f && ![0, 14, 15].includes(f.tag)) f = f.return;
    return f;
  };
  const f = fiberOf(document.querySelector(sel));
  return [f?.memoizedProps, f?.alternate?.memoizedProps].filter(Boolean).some((p) => !window.__props[sel].has(p));
};

const ctx = await b.newContext({ viewport: { width: 1300, height: 850 }, locale: "en-US" });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
// A quarter to midnight, so a few minutes on is tomorrow.
await page.clock.install({ time: new Date(2026, 8, 29, 23, 50, 0) });
await page.goto(URL, { waitUntil: "networkidle" });
await openScreen(page, "Calendar");

for (const [view, sel] of [["Month", ".cx-month"], ["Year", ".cal-year"]]) {
  await page.getByRole("button", { name: view, exact: true }).click();
  await page.locator(sel).first().waitFor();
  await page.clock.runFor(1000);
  ok(await page.evaluate(mark, sel), `${view}: the view's component is found`);
  ok(await page.evaluate(mark, ".cx-minimonth"), `${view}: the sidebar's month is found`);
  // Two minutes on, the same day.
  await page.clock.runFor(120_000);
  await page.waitForTimeout(200);
  ok(!(await page.evaluate(drawnAgain, sel)), `${view}: the minute moving on does not draw it again`);
  ok(!(await page.evaluate(drawnAgain, ".cx-minimonth")), `${view}: …nor the sidebar's month`);
}

// Past midnight: today moves on in the views that show days.
await page.getByRole("button", { name: "Month", exact: true }).click();
await page.locator(".cx-month").first().waitFor();
await page.clock.runFor(10 * 60_000);
await page.waitForTimeout(200);
const today = await page.evaluate(() => ({
  month: document.querySelector(".cx-month .cx-daynum.is-today")?.textContent?.trim(),
  mini: document.querySelector(".cx-minimonth [aria-current='date']")?.textContent?.trim(),
}));
ok(today.month?.startsWith("30") && today.mini === "30", `past midnight, today is the 30th in Month and the sidebar (${JSON.stringify(today)})`);

await ctx.close();
await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
