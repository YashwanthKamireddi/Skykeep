// Sort By, as Contacts on the Mac has it (Settings > General): last name (Apple's default) or
// first name. Chosen in Skykeep's own window, Contacts' window sorts again at once, its
// letters follow, and each name bolds the part it is sorted by.
// node .uiverify/contacts-sort-by.mjs [shots-dir]   (ENGINE=webkit for WebKit)
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openPane, openScreen } from "./stub.mjs";

const shots = process.argv[2];
const url = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, yes, no) => { console.log(pass ? `PASS ${yes}` : `FAIL ${no}`); if (!pass) failures++; };

for (const scheme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: scheme });
  // Two people whose first and last names sort differently.
  await ctx.addInitScript(() => {
    const card = (guid, firstName, lastName) => ({ guid, firstName, lastName, company: null, isCompany: false,
      birthday: null, notes: null, etag: null, methods: [] });
    window.__contactsExtra = [card("x1", "Bob", "Young"), card("x2", "Yara", "Baker")];
  });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, contactsFixture: true });
  // Contacts' window and Skykeep's own (Settings) side by side, as two windows of one app.
  const contacts = await ctx.newPage();
  await contacts.goto(url, { waitUntil: "networkidle" });
  await openScreen(contacts, "Contacts");
  await contacts.locator(".contact-row").first().waitFor();
  const settings = await ctx.newPage();
  await settings.goto(url, { waitUntil: "networkidle" });
  // Skykeep's own window: the address with no app (openSettings, given the time a cold start takes).
  await settings.locator(".settings").first().waitFor({ timeout: 120000 });
  await openPane(settings, "General");

  const names = () => contacts.locator(".contact-row-name").allInnerTexts().then((l) => l.map((t) => t.trim()).filter(Boolean));
  const bold = (name) => contacts.locator(".contact-row-name", { hasText: name }).locator("b").first().innerText().catch(() => "");
  const letters = () => contacts.locator(".contact-letter").allInnerTexts();

  const before = await names();
  ok(before.indexOf("Yara Baker") < before.indexOf("Bob Young"), `${scheme}: by last name, as Apple's default`, `${scheme}: default order ${JSON.stringify(before)}`);
  ok(await bold("Bob Young") === "Young", `${scheme}: the last name is in bold`, `${scheme}: bold part is ${JSON.stringify(await bold("Bob Young"))}`);

  const group = settings.getByRole("group", { name: "Sort By" });
  ok(await group.count() === 1, `${scheme}: Settings › General has Contacts' Sort By`, `${scheme}: no Sort By in Settings`);
  ok(await group.getByRole("button", { name: "Last Name" }).getAttribute("aria-pressed") === "true", `${scheme}: Last Name is chosen to begin with`, `${scheme}: Last Name is not shown as chosen`);
  await group.scrollIntoViewIfNeeded();
  if (shots) await settings.screenshot({ path: `${shots}/contacts-sort-by-settings-${engineName}-${scheme}.png` });

  await group.getByRole("button", { name: "First Name" }).click();
  await contacts.waitForFunction(() => {
    const l = [...document.querySelectorAll(".contact-row-name")].map((e) => e.textContent.trim());
    return l.indexOf("Bob Young") >= 0 && l.indexOf("Bob Young") < l.indexOf("Yara Baker");
  }, null, { timeout: 5000 }).catch(() => {});
  const after = await names();
  ok(after.indexOf("Bob Young") < after.indexOf("Yara Baker") && after.indexOf("Yara Baker") < after.indexOf("Zoya Ahuja"),
    `${scheme}: First Name sorts Contacts' window again at once`, `${scheme}: order after First Name ${JSON.stringify(after)}`);
  ok(await bold("Bob Young") === "Bob", `${scheme}: and the first name is in bold`, `${scheme}: bold part is ${JSON.stringify(await bold("Bob Young"))}`);
  const ls = await letters();
  ok(ls.includes("B") && ls.includes("Y") && ls.indexOf("B") < ls.indexOf("Y"), `${scheme}: the letters follow the first names`, `${scheme}: letters ${JSON.stringify(ls)}`);
  if (shots) await contacts.screenshot({ path: `${shots}/contacts-sort-by-list-${engineName}-${scheme}.png` });

  // Remembered: Contacts' window opened again sorts by first name too.
  if (scheme === "light") {
    await contacts.reload({ waitUntil: "networkidle" });
    await contacts.locator(".contact-row").first().waitFor({ timeout: 30000 });
    const kept = await names();
    ok(kept.indexOf("Bob Young") < kept.indexOf("Yara Baker"), "the choice is remembered", `opened again it sorted ${JSON.stringify(kept)}`);
  }
  await ctx.close();
}

await b.close();
process.exitCode = failures === 0 ? 0 : 1;
