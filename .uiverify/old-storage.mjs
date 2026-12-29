// Whatever an older Skykeep left in this computer's storage, every window still opens and draws.
//
// Each key the window reads is filled with a value it never wrote itself — broken JSON, a
// number, a string, a list, an object of the wrong shape — and the main window, every app's
// own window and the capture windows are opened over it. None may throw or stay blank.
//
//   BASE=http://localhost:4173 ENGINE=webkit node .uiverify/old-storage.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };
const fixtures = { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true, calendarFixture: true,
  remindersFixture: true, contactsFixture: true, driveFixture: true };

const APPS = ["notes", "reminders", "calendar", "contacts", "photos", "drivews"];
const KEYS = [
  "quince.calendar.dayEnds", "quince.calendar.daysPerWeek", "quince.calendar.dayStarts", "quince.calendar.defaultAlerts",
  "quince.calendar.folded", "quince.calendar.hidden", "quince.calendar.view", "quince.calendar.weekNumbers",
  "quince.drive.sort", "quince.drive.sortReversed", "quince.drive.view", "quince.firstSyncHint", "quince.language",
  "quince.notes.foldersWidth", "quince.photos.branches", "quince.photos.fit", "quince.photos.fullThumbs",
  "quince.photos.level", "quince.photos.sort", "quince.reminders.defaultList", "quince.reminders.folded",
  "quince.reminders.hiddenSubtasks", "quince.theme", "quince.weekStart", "skykeep.accent", "skykeep.black",
  "skykeep.frost", "skykeep.openWith", "skykeep.theme", "skykeep.themeCss", "skykeep.timeFormat", "skykeep.zoom",
  "notes.order", "notes.moveChecked", "contacts.sortBy",
  ...APPS.flatMap((a) => [`quince.${a}.place`, `skykeep.sidebar.${a}`, `skykeep.float.${a}`]),
];
// Broken JSON, each JSON type, and objects of shapes the readers don't expect.
// Names every object inherits too ("constructor", "__proto__"): a check by `in` took them for a
// language, and Calendar failed to draw.
const VALUES = ["{", "null", "-1", '"x"', "true", "[1,null]", "{}", "constructor", "__proto__",
  '{"container":5,"item":3,"timed":5,"allDay":"x","by":7,"file":"x","css":5,"attrs":"x","library":"taken","recents":{"by":5}}'];

// Waited for, not timed: a busy machine draws late, never blank.
const draws = async (page) => page.waitForFunction(() => (document.getElementById("root")?.textContent ?? "").trim().length > 0,
  null, { timeout: 20000 }).then(() => true, () => false);

for (const value of VALUES) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 760 } });
  await ctx.addInitScript(([keys, v]) => { for (const k of keys) window.localStorage.setItem(k, v); }, [KEYS, value]);
  await ctx.addInitScript(installStub, fixtures);
  const urls = [["main", "/"], ...APPS.map((a) => [a, `/?app=${a}`]), ["capture reminder", "/?capture=reminder"], ["capture note", "/?capture=note"]];
  // Side by side, as they are open on a desktop, and closed together: they share one clock
  // (engine.mjs), and one closing as another moved it on failed the other.
  await Promise.all(urls.map(async ([name, path]) => {
    const page = await ctx.newPage();
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.goto(`${BASE}${path}`, { waitUntil: "networkidle" });
    const drawn = await draws(page);
    const failed = await page.locator(".screen-failed").count();
    ok(drawn && !errors.length && !failed, `${JSON.stringify(value)} → ${name}: draws${errors.length ? ` (threw: ${errors[0]})` : ""}${failed ? " (a screen failed)" : ""}${drawn ? "" : " (blank)"}`);
  }));
  await ctx.close();
}
await b.close();
process.exitCode = failures ? 1 : 0;
