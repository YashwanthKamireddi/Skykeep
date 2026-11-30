// Calendar's Mac keys for events, Ctrl for ⌘: Tab and Shift-Tab pick the next and previous event,
// soonest first; ⌘E (Edit Event) and ⌘I (Get Info) open the picked one. The toolbar still Tabs
// as before, and Tab past the last event moves the focus on rather than getting stuck.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1300, height: 850 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.waitForTimeout(400);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const picked = () => page.evaluate(() => document.querySelector(".is-picked[data-event]")?.getAttribute("data-event") ?? null);
const title = () => page.locator('input[placeholder="New Event"]').first();

// The events drawn this week, soonest first, all-day before timed on the same start.
const order = await page.evaluate(async () => {
  const drawn = new Set([...document.querySelectorAll("[data-event]")].map((x) => x.getAttribute("data-event")));
  const all = await window.__TAURI_INTERNALS__.invoke("calendar_events", { from: 0, to: 4102444800 });
  return all.filter((e) => drawn.has(e.guid))
    .sort((a, b) => a.startsAt - b.startsAt || Number(b.allDay) - Number(a.allDay) || a.title.localeCompare(b.title))
    .map((e) => ({ guid: e.guid, title: e.title }));
});
ok(order.length >= 3, `the week has events to step through  ${order.length}`);

await page.evaluate(() => document.activeElement?.blur());
await page.keyboard.press("Tab");
ok((await picked()) === order[0].guid, `Tab picks the soonest event  [${await picked()} / ${order[0].guid}]`);
await page.keyboard.press("Tab");
ok((await picked()) === order[1].guid, `Tab again, the next  [${await picked()} / ${order[1].guid}]`);
await page.keyboard.press("Shift+Tab");
ok((await picked()) === order[0].guid, `Shift-Tab, the one before  [${await picked()}]`);
ok(await page.evaluate(() => document.activeElement?.getAttribute("data-event")) === order[0].guid, "the focus is on the picked event");

await page.keyboard.press("Control+e");
await page.waitForTimeout(300);
ok((await title().count()) === 1 && (await title().inputValue()) === order[0].title, `Ctrl+E opens the picked event  [${(await title().count()) ? await title().inputValue() : "nothing"}]`);
await page.keyboard.press("Escape");
await page.waitForTimeout(200);
await page.evaluate(() => document.activeElement?.blur());
await page.keyboard.press("Tab");
await page.keyboard.press("Control+i");
await page.waitForTimeout(300);
ok((await title().count()) === 1 && (await title().inputValue()) === order[1].title, `Ctrl+I opens its info  [${(await title().count()) ? await title().inputValue() : "nothing"}]`);
await page.keyboard.press("Escape");
await page.waitForTimeout(200);

// Past the last event, the focus moves on as usual; nothing is held.
await page.evaluate(() => document.activeElement?.blur());
for (let i = 0; i < order.length + 1; i++) await page.keyboard.press("Tab");
const last = order[order.length - 1].guid;
ok((await picked()) === last, `the last event stays picked  [${await picked()}]`);
ok(await page.evaluate((g) => document.activeElement?.getAttribute("data-event") !== g, last), "and Tab past it moves the focus on, as Tab does anywhere");

// The toolbar Tabs as it did: from Today, Tab goes to the next control, picking nothing new.
const today = page.getByRole("button", { name: "Today", exact: true });
await today.focus();
await page.keyboard.press("Tab");
const after = await page.evaluate(() => document.activeElement?.getAttribute("aria-label") ?? document.activeElement?.textContent?.trim());
ok((await picked()) === last && !(await page.evaluate(() => document.activeElement?.hasAttribute("data-event"))), `Tab in the toolbar moves along it  [${after}]`);
await b.close();
process.exitCode = failures ? 1 : 0;
