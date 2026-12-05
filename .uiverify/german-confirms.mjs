// German: every question asked before something is deleted or removed is asked in German, its
// title and its buttons both, and so are the words an empty Albums page and a library Apple is
// still preparing show. Each of these was typed into the screen in English, so a German reader
// was asked "Delete “Familie”?" and pressed "Delete" beside "Abbrechen".
//
// Each question is opened as a person opens it and read whole: it has to hold the German words
// it is made of and none of the English ones.
//
//   URL=http://localhost:4173 node .uiverify/german-confirms.mjs   (ENGINE=webkit for WebKit)
import { readFileSync } from "node:fs";
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };

const locale = (lang) => JSON.parse(readFileSync(new URL(`../src/locales/${lang}.json`, import.meta.url), "utf8"));
const DE = locale("de");
const EN = locale("en");
const fill = (text, params = {}) => text.replace(/\{(\w+)\}/g, (all, k) => (k in params ? String(params[k]) : all));
const de = (key, params) => fill(key.split(".").reduce((at, k) => at[k], DE), params);
const en = (key, params) => fill(key.split(".").reduce((at, k) => at[k], EN), params);
/** English words a German question must not hold. */
const ENGLISH = /\b(Delete|Remove|Cancel|Make|album|will|the|your|is|it)\b/;

async function open(screen, fixture, setup) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 820 }, locale: "de-DE" });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, ...fixture });
  if (setup) await ctx.addInitScript(setup);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `${screen}: page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, screen);
  await page.waitForTimeout(400);
  return { ctx, page };
}

/** The question open now, read whole, and let go of with its Cancel. */
async function asked(page, what, { title, action, englishTitle }) {
  const sheet = page.getByRole("alertdialog");
  await sheet.waitFor({ timeout: 5000 }).catch(() => {});
  const text = (await sheet.count()) ? await sheet.innerText() : "";
  const buttons = (await sheet.count()) ? await sheet.getByRole("button").allInnerTexts() : [];
  ok(text.includes(title), `${what}: asked in German  ${JSON.stringify(text)}`);
  ok(buttons.map((s) => s.trim()).includes(action), `${what}: its answer is German  ${JSON.stringify(buttons)}`);
  ok(!text.includes(englishTitle) && !ENGLISH.test(text), `${what}: no English in it`);
  if (await sheet.count()) await sheet.getByRole("button", { name: de("common.cancel"), exact: true }).click();
}

// Contacts: deleting a list.
{
  const { ctx, page } = await open("Contacts", { contactsFixture: true });
  await page.locator(".contacts-lists .notes-folder-row", { hasText: "Family" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: de("contacts.deleteList") }).click();
  await asked(page, "Contacts, Delete List", {
    title: de("contacts.deleteListTitle", { name: "Family" }),
    action: de("contacts.delete"),
    englishTitle: en("contacts.deleteListTitle", { name: "Family" }),
  });
  await ctx.close();
}

// Reminders: deleting a list.
{
  const { ctx, page } = await open("Reminders", { remindersFixture: true });
  await page.locator(".rx-list", { hasText: "GYM" }).first().click({ button: "right" });
  await page.getByRole("menuitem", { name: de("reminders.deleteList") }).click();
  await asked(page, "Reminders, Delete List", {
    title: de("reminders.deleteTitle", { title: "GYM" }),
    action: de("reminders.delete"),
    englishTitle: en("reminders.deleteTitle", { title: "GYM" }),
  });
  await ctx.close();
}

// Calendar: deleting an event, a calendar, and removing an account.
{
  const { ctx, page } = await open("Calendar", { calendarFixture: true }, () => {
    window.__davAccounts = [{ id: "n1", kind: "nextcloud", title: "Nextcloud", server: "https://cloud.example.org", username: "felix",
      home: "https://cloud.example.org/remote.php/dav/calendars/felix/", hosts: ["cloud.example.org"], syncedAt: 1, problem: null, needsSignIn: false }];
  });
  // In Week, where every event of the day is drawn; picked, its popover closed, and Delete.
  await page.getByRole("button", { name: de("calendar.views.week"), exact: true }).click();
  await page.locator(".cx-block", { hasText: "Dentist" }).first().click();
  await page.waitForTimeout(200);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Delete");
  await asked(page, "Calendar, an event's Delete key", {
    title: de("calendar.deleteTitle", { title: "Dentist" }),
    action: de("calendar.delete"),
    englishTitle: en("calendar.deleteTitle", { title: "Dentist" }),
  });

  await page.locator(".cx-cal", { hasText: "Work" }).first().click({ button: "right" });
  await page.getByRole("menuitem", { name: de("calendar.deleteCalendar") }).click();
  await asked(page, "Calendar, Delete Calendar", {
    title: de("calendar.deleteTitle", { title: "Work" }),
    action: de("calendar.delete"),
    englishTitle: en("calendar.deleteTitle", { title: "Work" }),
  });

  await page.getByRole("button", { name: /Nextcloud/ }).first().click({ button: "right" });
  await page.getByRole("menuitem", { name: de("calendar.removeAccount") }).click();
  await asked(page, "Calendar, Remove Account", {
    title: de("calendar.removeAccountTitle", { title: "Nextcloud" }),
    action: de("ui.remove"),
    englishTitle: en("calendar.removeAccountTitle", { title: "Nextcloud" }),
  });
  await ctx.close();
}

// Drive: a folder that changed on another device since it was shown, asked about again.
{
  const { ctx, page } = await open("Drive", { driveFixture: true }, () => {
    window.__driveChanged = { "FOLDER::a": { items: 12, added: 3, changed: 0, gone: 0, etag: "w9" } };
  });
  await page.getByRole("button", { name: de("drive.actionsFor", { name: "Downloads" }) }).click();
  await page.getByRole("menuitem", { name: de("drive.delete"), exact: true }).click();
  await asked(page, "Drive, a folder changed since", {
    title: de("drive.deleteNamed", { name: "Downloads" }),
    action: de("drive.deleteAnyway"),
    englishTitle: "Delete “Downloads”?",
  });
  await ctx.close();
}

// Photos: the Albums page with no albums, and a library Apple is still preparing.
{
  const { ctx, page } = await open("Photos", {}, () => {
    window.__albums = [];
  });
  await page.locator(".px-parent", { hasText: de("photos.albums") }).first().click();
  const empty = page.locator(".px-empty");
  await empty.first().waitFor({ timeout: 5000 }).catch(() => {});
  const text = (await empty.count()) ? await empty.first().innerText() : "";
  ok(text.includes(de("photos.emptyAlbums")) && !ENGLISH.test(text), `Photos, no albums: said in German  ${JSON.stringify(text)}`);
  await ctx.close();
}
{
  const { ctx, page } = await open("Photos", {}, () => {
    window.__photos = [];
    window.__syncExtra = [{ service: "photos", label: "Photos", outcome: "preparing", detail: null, lastSyncedAt: null }];
  });
  const empty = page.locator(".px-empty");
  await empty.first().waitFor({ timeout: 5000 }).catch(() => {});
  const text = (await empty.count()) ? await empty.first().innerText() : "";
  ok(text.includes(de("sync.photosPreparing")) && !ENGLISH.test(text), `Photos, being prepared: said in German  ${JSON.stringify(text)}`);
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
