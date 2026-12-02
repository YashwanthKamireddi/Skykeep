// Reminders in a narrow window (a tiled half screen, or 800 px at 125–150 % zoom):
//   - below 720 px its sidebar is a column of its own with the search field on top, and the
//     Float on Top pin (X11, Windows) sat over that field; there it goes, as the sidebar
//     button does, and Ctrl+Shift+P stays;
//   - a reminder's date in its details is never cut off: "02.12.20" lost its year, because the
//     date gave way to the Time switch and the time beside it; the time goes under it instead.
//
//   URL=http://localhost:4173 node .uiverify/reminders-narrow.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/reminders-narrow.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

async function open(width, height, locale = "en-US") {
  const ctx = await b.newContext({ viewport: { width, height }, locale });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Reminders");
  await page.locator(".rx-tile").first().waitFor();
  return { ctx, page };
}

// What of the pin, where it is drawn, lies over the search field.
const pinOverSearch = (page) => page.evaluate(() => {
  const pin = document.querySelector(".float-toggle");
  const field = document.querySelector(".rx .search-field, .rx-side .search-field, .rx-side input[type=search]");
  if (!pin || !field || !pin.getClientRects().length) return { pin: !!pin?.getClientRects().length, over: 0 };
  const a = pin.getBoundingClientRect(), f = field.getBoundingClientRect();
  const x = Math.min(a.right, f.right) - Math.max(a.left, f.left), y = Math.min(a.bottom, f.bottom) - Math.max(a.top, f.top);
  return { pin: true, over: x > 0 && y > 0 ? Math.round(x * y) : 0 };
});

for (const width of [520, 640, 720]) {
  const { ctx, page } = await open(width, 700);
  const r = await pinOverSearch(page);
  ok(r.over === 0, `${width} px: nothing lies over the search field  ${JSON.stringify(r)}`);
  await ctx.close();
}
{
  const { ctx, page } = await open(1100, 760);
  const r = await pinOverSearch(page);
  ok(r.pin && r.over === 0, `1100 px: the pin is beside the sidebar button, clear of the field  ${JSON.stringify(r)}`);
  await ctx.close();
}

// The date in a reminder's details, whole, in the narrowest two-column window and in German.
for (const [width, locale] of [[800, "en-US"], [800, "de-DE"], [880, "fr-FR"]]) {
  const { ctx, page } = await open(width, 760, locale);
  const row = page.locator(".rx-row").nth(1);
  await row.hover();
  await row.locator(".rx-icon-button[aria-expanded]").first().click();
  const day = page.locator(".rx-detail .rx-due-day");
  await day.waitFor();
  // What the date needs: the same field, free to take its own width (Chromium draws a date's
  // text in a box of its own, so the field's scrollWidth never says it is cut).
  const m = await day.evaluate((el) => {
    const probe = el.cloneNode();
    probe.value = el.value;
    probe.style.cssText = "position:absolute;visibility:hidden;flex:none;width:auto;min-width:0";
    el.parentElement.append(probe);
    const needs = Math.max(probe.offsetWidth, el.scrollWidth);
    probe.remove();
    return { shown: el.offsetWidth, needs };
  });
  ok(m.needs <= m.shown + 1, `${width} px ${locale}: the reminder's date is whole  ${JSON.stringify(m)}`);
  const time = await page.locator(".rx-detail .time-field").boundingBox();
  const detail = await page.locator(".rx-detail").boundingBox();
  ok(time && detail && time.x + time.width <= detail.x + detail.width + 1, `${width} px ${locale}: and its time stays inside the details`);
  await ctx.close();
}

await b.close();
console.log(failures ? `\nFAIL ${failures}` : "\nPASS reminders-narrow");
process.exitCode = failures ? 1 : 0;
