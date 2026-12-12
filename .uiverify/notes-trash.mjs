// Recently Deleted, as on the phone: a deleted note can be recovered, the only final delete is
// the one asked about first, and a note there is read, never edited.
import { openScreen, SERVICES, installStub } from "./stub.mjs";
import { engine as chromium, engine } from "./engine.mjs";

// Recently Deleted behaves as it does on the phone: a deleted note can be recovered, and the
// only final delete is the one asked about first.
async function notes_trash() {
const b = await chromium.launch();
const ctx = await b.newContext({ viewport: { width: 1280, height: 820 } });
await ctx.addInitScript(() => {
  window.__deletes = 0;
  window.__moves = [];
  const trashed = { guid: "T1", folderGuid: "TrashFolder-CloudKit", title: "Old list", snippet: "eggs",
    body: null, locked: false, pinned: false, createdAt: 1, modifiedAt: 1, editable: true, etag: "e" };
  window.__TAURI_INTERNALS__ = {
    transformCallback: (cb) => cb,
    invoke: async (cmd, args) => {
      if (cmd === "auth_status") return { hasStoredSession: true, signedIn: true };
      if (cmd === "auth_resume") return "library";
      if (cmd === "account_services") return ["notes", "ckdatabasews"];
      if (cmd === "note_folders")
        return [{ guid: "TrashFolder-CloudKit", title: "Recently Deleted", sortOrder: 9, parentGuid: null }];
      if (cmd === "notes_in") return args.folderGuid === "TrashFolder-CloudKit" ? [trashed] : [];
      if (cmd === "note_body") return "Old list\neggs";
      if (cmd === "note_delete") { window.__deletes++; return null; }
      if (cmd === "note_move") { window.__moves.push(args); return null; }
      if (cmd === "sync_all" || cmd === "sync_status") return { services: [], asOf: 1, tookMs: 0 };
      if (cmd === "plugin:event|listen") return 0;
      return [];
    },
  };
});
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Notes");
await page.getByRole("button", { name: "Recently Deleted" }).click();
await page.waitForTimeout(500);

let failures = 0;
const ok = (pass, yes, no) => { console.log(pass ? `PASS ${yes}` : `FAIL ${no}`); if (!pass) failures++; };

const offered = await page.locator(".note-bar-actions button").allInnerTexts();
ok(offered.includes("Recover") && offered.includes("Delete Now"),
  "a deleted note offers Recover and Delete Now", `it offered ${JSON.stringify(offered)}`);

// Nothing is begun in Recently Deleted: New Note is dimmed there, and Ctrl+N starts nothing.
ok(await page.getByRole("button", { name: "New note" }).isDisabled(), "New Note is dimmed in Recently Deleted",
  "New Note could be pressed in Recently Deleted");
await page.locator(".note-row").first().focus();
await page.keyboard.press("Control+n");
await page.waitForTimeout(300);
ok(await page.locator('[aria-label="New note"][role="textbox"]').count() === 0, "and Ctrl+N begins no note there",
  "Ctrl+N began a note inside Recently Deleted");

await page.getByRole("button", { name: "Delete Now" }).click();
await page.locator(".confirm").getByRole("button", { name: "Cancel" }).click();
await page.waitForTimeout(300);
ok(await page.evaluate(() => window.__deletes === 0),
  "Delete Now does nothing until it is confirmed", "Delete Now deleted without asking");

await page.getByRole("button", { name: "Delete Now" }).click();
await page.locator(".confirm .confirm-answer").click();
await page.waitForTimeout(300);
ok(await page.evaluate(() => window.__deletes === 1), "confirmed, it deletes", "confirmed, nothing happened");

await page.getByRole("button", { name: "Recover" }).click();
await page.waitForTimeout(300);
const moves = await page.evaluate(() => window.__moves);
ok(moves.length === 1 && moves[0].guid === "T1" && !moves[0].folderGuid,
  "Recover puts it back in Notes", `Recover sent ${JSON.stringify(moves)}`);
await b.close();
return failures;
}

// A note in Recently Deleted is read, not edited, as on the phone and icloud.com: there is no
// box to type into, and nothing typed there is saved — recovering it is how to edit it again.
async function notes_trash_readonly() {
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(() => {
  window.__notesExtra = [{ guid: "nTr", folderGuid: "TrashFolder-CloudKit", title: "Old packing list", snippet: "", body: "Old packing list\nSocks",
    locked: false, editable: true, pinned: false, createdAt: null, modifiedAt: 1789900000, etag: null }];
});
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
const page = await ctx.newPage();
page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); failures++; });
await page.goto(BASE, { waitUntil: "networkidle" });
await openScreen(page, "Notes");
await page.locator('.note-row[data-guid="nTr"]').click();
await page.waitForTimeout(500);
ok((await page.locator(".note-rich[contenteditable='true']").count()) === 0, "no box to type into");
ok(/Socks/.test(await page.locator(".note-editor").innerText()), "its words are shown");
ok((await page.getByRole("button", { name: "Recover" }).count()) === 1, "Recover is offered");
await page.locator(".note-editor").click();
await page.keyboard.type("xyz");
await page.waitForTimeout(1300);
const saves = await page.evaluate(() => (window.__noteSaves ?? []).filter((s) => s.guid === "nTr").length);
ok(saves === 0, `nothing typed is saved  (${saves} saves)`);
await b.close();
return failures;
}

let failed = 0;
for (const part of [notes_trash, notes_trash_readonly]) failed += await part();
if (failed) process.exitCode = 1;
