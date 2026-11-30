// A note's own menu, from its row in the list: a right-click (or the menu key, or Shift-F10)
// opens the note and offers Pin Note, Move to Folder and Delete, as the note's bar does — the
// menu every other app's rows already have here. In Recently Deleted: Recover and Delete Now.
// node .uiverify/notes-row-menu.mjs [shots-dir]   (ENGINE=webkit for WebKit)
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const shots = process.argv[2];
const b = await engine.launch();
let failures = 0;
const ok = (pass, yes, no) => { console.log(pass ? `PASS ${yes}` : `FAIL ${no}`); if (!pass) failures++; };

for (const scheme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 820 }, colorScheme: scheme });
  // A second folder of the account's own, to move a note into.
  await ctx.addInitScript(() => {
    window.__noteFolders = [
      { guid: "f1", title: "Notes", sortOrder: 0 },
      { guid: "f9", title: "Ideas", sortOrder: 1 },
    ];
  });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null,
    calendarFixture: false, notesFixture: true, contactsFixture: false, driveFixture: false, remindersFixture: false });
  const page = await ctx.newPage();
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.locator(".note-row").first().waitFor();

  const row = page.locator(".note-row", { hasText: "Curtains" });
  const menu = page.locator(".row-menu").first();

  // A right-click on a note that isn't open: it opens, and its menu shows.
  const closed = page.locator(".note-row", { hasText: "These sources" });
  ok(await closed.getAttribute("aria-selected") !== "true", `${scheme}: (another note is open to begin with)`, `${scheme}: the note to right-click was open already`);
  await closed.click({ button: "right" });
  await menu.waitFor({ timeout: 3000 }).catch(() => {});
  ok(await closed.getAttribute("aria-selected") === "true", `${scheme}: the right-clicked note opens`, `${scheme}: the right-clicked note did not open`);
  await page.keyboard.press("Escape");
  await row.click({ button: "right" });
  await menu.waitFor({ timeout: 3000 }).catch(() => {});
  const items = await menu.getByRole("menuitem").allTextContents().catch(() => []);
  const want = ["Pin Note", "Move to Folder", "Delete"];
  ok(want.every((w) => items.some((i) => i.includes(w))), `${scheme}: its menu offers ${want.join(", ")}`, `${scheme}: the menu offered ${JSON.stringify(items)}`);
  if (shots) await page.screenshot({ path: `${shots}/notes-row-menu-${engineName}-${scheme}.png` });

  if (scheme === "light") {
    // Pin Note, from the menu: sent for that note, as the bar's pin sends it.
    await menu.getByRole("menuitem", { name: "Pin Note" }).click();
    await page.waitForTimeout(300);
    const pins = await page.evaluate(() => window.__pins ?? []);
    ok(JSON.stringify(pins) === JSON.stringify([["n1", true]]), "Pin Note pins that note", `pins sent: ${JSON.stringify(pins)}`);

    // Move to Folder › Ideas: the note goes there, and its bar says so.
    await row.click({ button: "right" });
    await menu.waitFor();
    ok(await menu.getByRole("menuitem", { name: "Unpin Note" }).count() === 1, "a pinned note's menu offers Unpin Note", "a pinned note's menu has no Unpin Note");
    await menu.getByRole("menuitem", { name: "Move to Folder" }).hover();
    // The folders are choices, the one it is in ticked (menuitemcheckbox).
    await page.getByRole("menuitemcheckbox", { name: "Ideas" }).click();
    await page.waitForTimeout(400);
    const where = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("notes_in", { folderGuid: null }).then((l) => l.find((n) => n.guid === "n1")?.folderGuid).catch(() => null));
    const picker = await page.getByRole("button", { name: /Folder for Curtains/ }).textContent().catch(() => "");
    ok(where === "f9" || /Ideas/.test(picker ?? ""), "Move to Folder › Ideas moves the note there", `the note is in ${where}, its bar says ${JSON.stringify(picker)}`);

    // From the keys: Shift-F10 on a focused row opens the same menu, under the row.
    await page.keyboard.press("Escape");
    const other = page.locator(".note-row").nth(1);
    await other.focus();
    await page.keyboard.press("Shift+F10");
    await menu.waitFor({ timeout: 3000 }).catch(() => {});
    const box = await other.boundingBox();
    const at = await menu.boundingBox().catch(() => null);
    ok(Boolean(at && box && at.y >= box.y + box.height - 2), "Shift-F10 opens the row's menu under it", `menu at ${JSON.stringify(at)}, row ${JSON.stringify(box)}`);
    await page.keyboard.press("Escape");
    await page.waitForTimeout(150);
    ok(await menu.count() === 0, "Escape closes it", "the menu stayed open after Escape");

    // Delete, from the menu: the note goes, as the bar's Delete sends it.
    await row.click({ button: "right" });
    await menu.waitFor();
    await menu.getByRole("menuitem", { name: "Delete" }).click();
    await page.waitForTimeout(400);
    const deletes = await page.evaluate(() => window.__noteDeletes ?? []);
    ok(deletes.includes("n1"), "Delete deletes that note", `deletes sent: ${JSON.stringify(deletes)}`);
  }
  await ctx.close();
}

await b.close();
process.exitCode = failures === 0 ? 0 : 1;
