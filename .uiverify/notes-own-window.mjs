// A note in a window of its own, as Notes on a Mac opens one (Window > Open Note in New Window,
// or the note double-clicked in the list: support.apple.com/guide/notes/apd8b73d28be/mac). In
// Notes' window: the note bar's Open Note in New Window and a double-click ask for the note's
// window, what was typed saved first. In the note's own window (`?app=notes&float=<id>`): the
// note alone with its bar, named for the note, Float on Top at its top left, no keys for a list
// it does not have, and the window closed once its note is deleted or gone. The window itself is
// made natively (apps.rs note_window_open); this is what the page does.
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };
const fixtures = { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true };
const asked = (page) => page.evaluate(() => (window.__windows ?? []).filter((w) => w.cmd === "note_window_open"));

// Notes' own window.
{
  const ctx = await b.newContext({ viewport: { width: 1200, height: 760 } });
  await ctx.addInitScript(installStub, fixtures);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(`${BASE}/?app=notes`, { waitUntil: "networkidle" });
  await page.locator(".note-row", { hasText: "Curtains" }).first().click();
  const button = page.locator(".note-bar").getByRole("button", { name: "Open Note in New Window", exact: true });
  ok(await button.waitFor({ timeout: 3000 }).then(() => true, () => false), "the note bar has Open Note in New Window");

  // Typed, then asked at once: the words are saved before the window is asked for.
  await page.locator(".note-rich .nf-p", { hasText: /^Fan/ }).first().click();
  await page.keyboard.press("End");
  await page.keyboard.type(" and a lamp");
  await button.click();
  await page.waitForFunction(() => (window.__windows ?? []).some((w) => w.cmd === "note_window_open"), null, { timeout: 3000 }).catch(() => {});
  let got = await asked(page);
  ok(got.length === 1 && got[0].guid === "n1", `it asks for the open note's window (${JSON.stringify(got)})`);
  const saves = await page.evaluate(() => window.__noteSaves ?? []);
  ok(got[0]?.savesBefore >= 1 && saves.slice(0, got[0]?.savesBefore).some((s) => s.guid === "n1" && s.body.includes("Fan and a lamp")),
    "with what was typed saved first");

  // A double-click on a row opens that note in its window; a single click only opens it here.
  const other = page.locator(".note-row", { hasText: "These sources outline" }).first();
  await other.click();
  await page.waitForTimeout(150);
  ok((await asked(page)).length === 1, "a single click opens a note here, not in a window");
  await other.dblclick();
  await page.waitForFunction(() => (window.__windows ?? []).filter((w) => w.cmd === "note_window_open").length > 1, null, { timeout: 3000 }).catch(() => {});
  got = await asked(page);
  ok(got.length === 2 && got[1].guid === "n3", `a double-click opens the note in its own window (${JSON.stringify(got.map((w) => w.guid))})`);
  ok((await page.locator(".is-float").count()) === 0, "and Notes' window stays as it was");
  await ctx.close();
}

// The note's own window.
const noteWindow = async (guid) => {
  const ctx = await b.newContext({ viewport: { width: 460, height: 580 } });
  await ctx.addInitScript((label) => { window.__windowLabel = label; }, `note-${guid}`);
  await ctx.addInitScript(installStub, fixtures);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(`${BASE}/?app=notes&float=${guid}`, { waitUntil: "networkidle" });
  return { ctx, page };
};
{
  const { ctx, page } = await noteWindow("n1");
  const title = page.locator(".note-rich").first();
  ok(await title.waitFor({ timeout: 5000 }).then(() => true, () => false), "the note's window shows its note");
  ok((await page.locator(".note-rich").innerText()).startsWith("Curtains"), "the one it was opened for");
  ok(!(await page.locator(".notes-folders").isVisible()) && !(await page.locator(".notes-list").isVisible()), "with no folders and no list beside it");
  ok((await page.locator(".note-row:visible").count()) === 0, "and no list row shown");
  ok((await page.locator(".side-toggle").count()) === 0, "no sidebar button, as there is no sidebar");
  ok((await page.getByRole("button", { name: "Open Note in New Window" }).count()) === 0, "no Open Note in New Window in the note's own window");
  ok(await page.locator(".note-bar").getByRole("button", { name: "Delete", exact: true }).isVisible(), "the note bar is there");
  await page.waitForFunction(() => document.title === "Curtains", null, { timeout: 3000 }).catch(() => {});
  ok((await page.evaluate(() => document.title)) === "Curtains", `the window is named for the note (${await page.evaluate(() => document.title)})`);
  const titles = await page.evaluate(() => window.__titles ?? []);
  ok(titles.at(-1) === "Curtains", `and its title bar too (${JSON.stringify(titles)})`);

  // Float on Top at the top left, clear of the note bar's controls.
  const pin = page.getByRole("button", { name: "Float on Top" });
  ok(await pin.isVisible(), "Float on Top is offered");
  const p = await pin.boundingBox();
  const clear = await page.locator(".note-bar button:visible, .note-bar p:visible").evaluateAll((els, p) => els.every((el) => {
    const r = el.getBoundingClientRect();
    return r.width === 0 || r.right <= p.x || r.left >= p.x + p.width || r.bottom <= p.y || r.top >= p.y + p.height;
  }), p);
  ok(p && p.x < 40 && p.y < 40 && clear, `at the top left, over none of the note bar (${p && `${Math.round(p.x)},${Math.round(p.y)}`})`);
  await pin.click();
  await page.waitForTimeout(100);
  ok(JSON.stringify(await page.evaluate(() => window.__floatAsks ?? [])) === "[true]" && (await pin.getAttribute("aria-pressed")) === "true", "and keeps the window in front when pressed");
  ok((await page.evaluate(() => localStorage.getItem("skykeep.float.note"))) === "1" && (await page.evaluate(() => localStorage.getItem("skykeep.float.notes"))) === null,
    "remembered for note windows, apart from Notes' own window");

  // Typing saves the note.
  await page.locator(".note-rich .nf-p", { hasText: /^Fan/ }).first().click();
  await page.keyboard.press("End");
  await page.keyboard.type(" too");
  await page.waitForFunction(() => (window.__noteSaves ?? []).some((s) => s.guid === "n1" && s.body.includes("Fan too")), null, { timeout: 4000 }).catch(() => {});
  ok(await page.evaluate(() => (window.__noteSaves ?? []).some((s) => s.guid === "n1" && s.body.includes("Fan too"))), "typing in it saves the note");

  // Ctrl+N makes no note here: the note stays.
  await page.keyboard.press("Control+n");
  await page.waitForTimeout(200);
  ok((await page.locator(".note-rich").innerText()).startsWith("Curtains"), "Ctrl+N starts no new note in a note's window");

  // Deleted from its own bar: the window goes with it.
  await page.locator(".note-bar").getByRole("button", { name: "Delete", exact: true }).click();
  await page.waitForFunction(() => (window.__closed ?? []).length > 0, null, { timeout: 3000 }).catch(() => {});
  ok(JSON.stringify(await page.evaluate(() => window.__noteDeletes ?? [])) === '["n1"]', "Delete deletes the note");
  ok(JSON.stringify(await page.evaluate(() => window.__closed ?? [])) === '["note-n1"]', "and closes its window");
  await ctx.close();
}
{
  // A note no longer in the library (deleted for good elsewhere): its window closes.
  const { ctx, page } = await noteWindow("gone1");
  await page.waitForFunction(() => (window.__closed ?? []).length > 0, null, { timeout: 3000 }).catch(() => {});
  ok(JSON.stringify(await page.evaluate(() => window.__closed ?? [])) === '["note-gone1"]', "a note gone from the library closes its window");
  await ctx.close();
}
await b.close();
console.log(failures ? `${failures} FAILED` : "all passed");
process.exit(failures ? 1 : 0);
