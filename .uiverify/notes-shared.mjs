// A folder someone shares with this account, and the note in it (#385): listed with whose it is,
// read as on the phone, and never changed here. There is no box to type into, no menu to
// rename or delete the folder, no New Note in it, no Pin, Move or Delete on the note, and the
// note says it is read-only here and why. This account's own folders and notes are unchanged.
// node .uiverify/notes-shared.mjs   (ENGINE=webkit for WebKit)
import { engine, engineName } from "./engine.mjs";
import { choices, SERVICES, installStub, openScreen } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const SHARED = "shared/_4f1c/Notes/";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName}: ${m}`); if (!p) failures++; };
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript((SHARED) => {
  window.__noteFolders = [
    { guid: "f1", title: "Notes", sortOrder: 0, parentGuid: null, sharedBy: null },
    { guid: "f2", title: "Recently Deleted", sortOrder: 1, parentGuid: null, sharedBy: null },
    { guid: `${SHARED}F`, title: "Trip plans", sortOrder: 0, parentGuid: `${SHARED}PARENT`, sharedBy: "Ana Lima" },
  ];
  window.__notesExtra = [{ guid: `${SHARED}N`, folderGuid: `${SHARED}F`, title: "Lisbon", snippet: "Tram 28 at nine",
    body: "Lisbon\nTram 28 at nine", locked: false, editable: false, pinned: false, createdAt: null,
    modifiedAt: 1789900000, etag: null, sharedBy: "Ana Lima" }];
}, SHARED);
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
const page = await ctx.newPage();
page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); failures++; });
await page.goto(BASE, { waitUntil: "networkidle" });
await openScreen(page, "Notes");

// The folder: listed at the top level (its parent is Ana's, not shared), with whose it is and
// no menu of its own.
const folderRow = page.locator(".notes-folder-row", { hasText: "Trip plans" });
await folderRow.waitFor({ timeout: 5000 });
ok((await folderRow.getByLabel("Shared by Ana Lima").count()) === 1, "the folder says who shares it");
ok((await folderRow.locator(".notes-folder-more").count()) === 0, "no rename or delete menu on it");
const own = page.locator(".notes-folder-row", { hasText: "Notes" }).first();
ok((await own.getByLabel("Shared by Ana Lima").count()) === 0, "this account's own folder is not marked");
await folderRow.locator(".notes-folder").click();
const newNote = page.getByRole("button", { name: /new note/i }).first();
ok(await newNote.isDisabled(), "New Note is dimmed in it");

// The note: read, not edited, and said why.
await page.locator(`.note-row[data-guid="${SHARED}N"]`).click();
await page.waitForTimeout(500);
ok((await page.locator(".note-rich[contenteditable='true']").count()) === 0, "no box to type into");
const editor = await page.locator(".note-editor").innerText();
ok(/Tram 28 at nine/.test(editor), "its words are shown");
ok(/Shared with you by Ana Lima/.test(editor), "it says who shares it and that it is read-only here");
ok((await page.getByRole("button", { name: "Delete", exact: true }).count()) === 0, "no Delete");
ok((await page.getByRole("button", { name: /^(Pin|Unpin)/ }).count()) === 0, "no Pin");
await page.locator(".note-editor").click();
await page.keyboard.type("xyz");
await page.keyboard.press("Control+Backspace");
await page.locator(`.note-row[data-guid="${SHARED}N"]`).click({ button: "right" });
await page.waitForTimeout(1300);
const asked = await page.evaluate(() => ({
  saves: (window.__noteSaves ?? []).length, deletes: (window.__noteDeletes ?? []).length,
  menus: document.querySelectorAll(".row-menu").length,
}));
ok(asked.saves === 0 && asked.deletes === 0, `nothing typed or deleted is sent  (${JSON.stringify(asked)})`);
ok(asked.menus === 0, "no row menu to move, pin or delete it");

// An own note cannot be moved into the shared folder.
await page.keyboard.press("Escape");
await own.locator(".notes-folder").click();
await page.locator(".note-row", { hasText: "Curtains" }).click({ button: "right" });
await page.locator(".row-menu").first().waitFor({ timeout: 3000 }).catch(() => {});
await page.getByRole("menuitem", { name: /move to folder/i }).hover().catch(() => {});
await page.waitForTimeout(300);
const targets = await choices(page, "menuitemcheckbox", page.locator(".row-menu").nth(1));
ok(targets.length > 0 && !targets.join("\n").includes("Trip plans"), "Move to Folder leaves the shared folder out");

await b.close();
process.exitCode = failures ? 1 : 0;
