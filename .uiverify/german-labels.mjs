// In German, the names a screen reader hears and the tooltips are German too: an event's date
// and time fields, a contact's birthday fields, a photo's stars and the viewer's Favorite button
// (each was put together in English around a translated word).
//
//   ENGINE=webkit node .uiverify/german-labels.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };

const ctx = await b.newContext({ viewport: { width: 1280, height: 820 } });
await ctx.addInitScript(() => window.localStorage.setItem("quince.language", "de"));
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true, contactsFixture: true });
await ctx.addInitScript(() => {
  const internals = window.__TAURI_INTERNALS__;
  const invoke = internals.invoke;
  internals.invoke = async (cmd, args) => {
    const answer = await invoke(cmd, args);
    if (cmd === "contacts_list" && Array.isArray(answer)) return answer.map((c) => (c.guid === "c1" ? { ...c, birthday: "1604-03-17" } : c));
    return answer;
  };
});
const page = await ctx.newPage();
await page.goto(BASE, { waitUntil: "networkidle" });

// Calendar: the event's date and time fields.
await openScreen(page, "Calendar");
await page.keyboard.press("Control+2");
await page.locator(".cx-block", { hasText: "Design review" }).first().click();
const date = page.locator('.cx-when input[type="date"]').first();
await date.waitFor();
ok(await date.getAttribute("aria-label") === "Beginn, Datum", `an event's date field  [${await date.getAttribute("aria-label")}]`);
ok(await page.getByLabel("Beginn, Uhrzeit").count() > 0, "and its time field");
await page.keyboard.press("Escape");

// Contacts: a birthday's day and year.
await openScreen(page, "Contacts");
await page.locator(".contact-row", { hasText: "Zoya" }).click();
await page.getByRole("button", { name: "Bearbeiten", exact: true }).click();
const day = page.locator(".date-field-day").first();
await day.waitFor();
const dayName = await day.getAttribute("aria-label");
const yearName = await page.locator(".date-field-year").first().getAttribute("aria-label");
ok(/, Tag$/.test(dayName) && /, Jahr$/.test(yearName), `a birthday's day and year  [${dayName} | ${yearName}]`);

// Photos: a rated photo's stars, and the viewer's Favorite button.
await openScreen(page, "Photos");
const stars = page.locator(".px-stars").first();
await stars.waitFor();
ok(await stars.getAttribute("aria-label") === "5 Sterne", `a photo's stars  [${await stars.getAttribute("aria-label")}]`);
await page.locator(".px-tile").first().dblclick();
const fav = page.locator('[aria-pressed][title$="(.)"]').first();
await fav.waitFor();
ok(/^Favorit/.test(await fav.getAttribute("title")) && await fav.getAttribute("title") !== "Favorite (.)", `the viewer's Favorite button  [${await fav.getAttribute("title")}]`);

await b.close();
process.exitCode = failures ? 1 : 0;
