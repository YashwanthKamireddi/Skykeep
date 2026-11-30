// Search across every app, from Home (components/HomeSearch): one field at the top of Home;
// typing lists the library's notes, reminders, events, contacts and files grouped under each
// app; Up and Down move, Return opens the selected one in its app's window — the same
// `app_reveal` hand-off a desktop search result makes; nothing found is said plainly; an older
// answer landing late never replaces a newer one; Ctrl+F and Ctrl+K come to the field from
// another section; and it all works with the network gone (it reads the library alone).
// node .uiverify/home-search.mjs [shots-dir]   (ENGINE=webkit for WebKit)
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openSettings } from "./stub.mjs";

const shots = process.argv[2];
const b = await engine.launch();
let failures = 0;
const ok = (pass, yes, no) => { console.log(pass ? `PASS ${yes}` : `FAIL ${no}`); if (!pass) failures++; };
const URL = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const FIXTURES = { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true, remindersFixture: true, calendarFixture: true, contactsFixture: true, driveFixture: true };

for (const scheme of (process.env.SCHEMES ?? "light,dark").split(",")) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: scheme });
  await ctx.addInitScript(installStub, FIXTURES);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, "", `${scheme}: page error: ${e.message}`));
  await page.goto(URL, { waitUntil: "networkidle" });
  await openSettings(page);
  await page.locator(".launch-tile").first().waitFor();

  const field = page.getByRole("combobox", { name: "Search all apps" });
  const groups = page.locator(".home-results .home-group");
  const windows = () => page.evaluate(() => window.__windows ?? []);
  const selected = () => page.locator('.home-hit[aria-selected="true"]').innerText().catch(() => "");

  // Offline from here on: the search reads the library on this computer, nothing else.
  await ctx.setOffline(true);

  // Typing: a word typed fast asks once; results grouped by app, in the apps' order.
  await field.click();
  await page.keyboard.type("plan");
  await groups.first().waitFor({ timeout: 5000 }).catch(() => {});
  const asked = await page.evaluate(() => (window.__searches ?? []).map((s) => s.query));
  ok(asked.at(-1) === "plan" && asked.length < 4, `${scheme}: a word typed fast asks fewer times than its keys, last for the whole word`, `${scheme}: asked ${JSON.stringify(asked)}`);
  const heads = await page.locator(".home-group-head").allInnerTexts();
  ok(JSON.stringify(heads.map((h) => h.trim())) === JSON.stringify(["Notes", "Reminders", "Calendar", "Drive"]),
    `${scheme}: offline, results come grouped by app in the apps' order`, `${scheme}: groups ${JSON.stringify(heads)}`);
  ok(/Semester Plan\.pdf/.test(await groups.filter({ hasText: "Drive" }).innerText()), `${scheme}: a file is found by its name`, `${scheme}: no Semester Plan.pdf under Drive`);
  ok(await page.locator(".home-hit mark").first().innerText().catch(() => "") !== "", `${scheme}: the words found are marked`, `${scheme}: nothing marked`);
  ok(await page.locator(".prefs-hero").count() === 0 && await page.locator(".launcher").count() === 0,
    `${scheme}: the results take the place of the account and the apps`, `${scheme}: Home still shows under the results`);
  ok(await field.evaluate((el) => el === document.activeElement), `${scheme}: the field keeps the keys`, `${scheme}: the focus left the field`);
  if (shots) await page.screenshot({ path: `${shots}/home-search-${engineName}-${scheme}.png` });

  if (scheme === "light") {
    // The keys: the first result is selected; Down moves; Up comes back; Return opens.
    ok(/These sources/.test(await selected()), "the first result is selected", `selected ${JSON.stringify(await selected())}`);
    await page.keyboard.press("ArrowDown");
    ok(/Plan tomorrow/.test(await selected()), "Down selects the next result", `selected ${JSON.stringify(await selected())}`);
    await page.keyboard.press("ArrowDown");
    ok(/Water the plants/.test(await selected()), "Down goes on through the app's results", `selected ${JSON.stringify(await selected())}`);
    await page.keyboard.press("ArrowDown");
    ok(/Sprint planning/.test(await selected()), "and on into the next app's", `selected ${JSON.stringify(await selected())}`);
    ok(await field.getAttribute("aria-activedescendant") === await page.locator('.home-hit[aria-selected="true"]').getAttribute("id"),
      "the field names the selected result to a screen reader", "aria-activedescendant does not name the selected result");
    await page.keyboard.press("Enter");
    const opened = (await windows()).at(-1);
    ok(opened?.cmd === "app_reveal" && opened.key === "calendar" && opened.reveal?.screen === "calendar" && opened.reveal?.id === "e3"
      && opened.reveal?.within === "work" && typeof opened.reveal?.at === "number" && opened.reveal?.query === "plan",
      "Return opens the event in Calendar's window, on its calendar and day", `opened ${JSON.stringify(opened)}`);
    await page.keyboard.press("ArrowUp");
    await page.keyboard.press("ArrowUp");
    ok(/Plan tomorrow/.test(await selected()), "Up comes back", `selected ${JSON.stringify(await selected())}`);
    await page.keyboard.press("Enter");
    const reminder = (await windows()).at(-1);
    ok(reminder?.cmd === "app_reveal" && reminder.key === "reminders" && reminder.reveal?.id === "r1" && reminder.reveal?.within === "l1",
      "a reminder opens in Reminders, in its list", `opened ${JSON.stringify(reminder)}`);

    // A click opens too, and leaves the keys in the field.
    await groups.filter({ hasText: "Drive" }).locator(".home-hit").first().click();
    const file = (await windows()).at(-1);
    ok(file?.cmd === "app_reveal" && file.key === "drivews" && file.reveal?.id === "FILE::d", "a click opens the file in Drive", `opened ${JSON.stringify(file)}`);
    ok(await field.evaluate((el) => el === document.activeElement), "and the keys stay in the field", "the click took the focus");

    // A person, by name: in Contacts, and their birthday in Calendar.
    await field.fill("zoya");
    await page.waitForFunction(() => [...document.querySelectorAll(".home-group-head")].some((h) => h.textContent.includes("Contacts")), null, { timeout: 5000 }).catch(() => {});
    // Calendar comes before Contacts, as the apps are ordered: the birthday first, then the card.
    await page.keyboard.press("Enter");
    const birthday = (await windows()).at(-1);
    ok(birthday?.key === "calendar" && /birthdays/.test(birthday.reveal?.within ?? ""), "the birthday comes first and opens in Calendar", `opened ${JSON.stringify(birthday)}`);
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    const person = (await windows()).at(-1);
    ok(person?.key === "contacts" && person.reveal?.id === "c1", "Return on a person opens their card in Contacts", `opened ${JSON.stringify(person)}`);

    // An older answer landing late never replaces a newer one.
    await page.evaluate(() => { window.__searchDelay = (q) => (q === "dent" ? 700 : 0); });
    await field.fill("dent");
    await page.waitForTimeout(250);
    await field.fill("curtains");
    await page.waitForTimeout(900);
    const late = await page.locator(".home-results").innerText().catch(() => "");
    ok(/Curtains/.test(late) && !/Dentist/.test(late), "an older answer landing late is dropped", `shown ${JSON.stringify(late.slice(0, 120))}`);
    await page.evaluate(() => { window.__searchDelay = 0; });

    // Nothing found: said plainly, once, in Apple's words.
    await field.fill("zzzz");
    await page.locator(".home-results-none").waitFor({ timeout: 5000 }).catch(() => {});
    ok(await page.locator(".home-results-none").innerText().catch(() => "") === "No Results for “zzzz”", "nothing found is said plainly", "no word for nothing found");
    ok(await page.getByRole("status").filter({ hasText: "No Results" }).count() === 1, "and told to a screen reader", "no status for nothing found");

    // Escape clears the field and gives Home back; a second leaves the field.
    await field.press("Escape");
    await page.locator(".launch-tile").first().waitFor({ timeout: 2000 }).catch(() => {});
    ok(await field.inputValue() === "" && await page.locator(".prefs-hero").isVisible() && await page.locator(".launch-tile").count() === 6,
      "Escape clears it, and Home is back as it was", "Home did not come back after Escape");
    await field.press("Escape");
    ok(await field.evaluate((el) => el !== document.activeElement), "a second Escape leaves the field", "the field kept the focus");

    // Ctrl+K and Ctrl+F, from another section: back to Home, in the field, what is in it selected.
    for (const keys of ["Control+k", "Control+f"]) {
      await field.fill("plan");
      await page.locator(".prefs-side").getByRole("tab", { name: "Backup" }).click();
      await page.keyboard.press(keys);
      await page.waitForTimeout(150);
      const back = await page.locator("#pane-home").isVisible();
      const focused = await field.evaluate((el) => el === document.activeElement && el.selectionStart === 0 && el.selectionEnd === el.value.length);
      ok(back && focused, `${keys} from another section comes to Home's field, its words selected`, `${keys}: home shown ${back}, focused and selected ${focused}`);
    }
  }
  await ctx.close();
}

// The smallest window Skykeep is made for: the field and a result fit, whole.
{
  const ctx = await b.newContext({ viewport: { width: 800, height: 600 } });
  await ctx.addInitScript(installStub, FIXTURES);
  const page = await ctx.newPage();
  await page.goto(URL, { waitUntil: "networkidle" });
  await openSettings(page);
  const field = page.getByRole("combobox", { name: "Search all apps" });
  await field.fill("plan");
  await page.locator(".home-hit").first().waitFor({ timeout: 5000 }).catch(() => {});
  const fit = await page.evaluate(() => {
    const main = document.querySelector(".prefs-main").getBoundingClientRect();
    return [".home-search .search-field", ".home-hit"].every((s) => {
      const r = document.querySelector(s)?.getBoundingClientRect();
      return r && r.width > 200 && r.left >= main.left && r.right <= main.right;
    });
  });
  ok(fit, "at 800×600 the field and the results fit the window", "at 800×600 something spills out of the window");
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exitCode = failures ? 1 : 0;
