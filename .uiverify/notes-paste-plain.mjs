// Plain text pasted into a note keeps its blank lines, as Notes keeps them: paragraphs copied
// from a text editor or a terminal (or pasted with Ctrl+Shift+V) arrive one blank line apart,
// never run together. ProseMirror's own reading of plain text folded every run of line breaks
// into one, so the empty lines between paragraphs were dropped from the note.
//
// The note and its save are stand-ins (names and text invented).
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
await ctx.addInitScript(() => {
  const t = window.__TAURI_INTERNALS__;
  const inner = t.invoke;
  const at = Math.floor(Date.now() / 1000) - 3600;
  const store = [{ guid: "nP", folderGuid: "f1", title: "Packing", snippet: "Socks", body: "Packing\nSocks",
    locked: false, editable: true, pinned: false, createdAt: at, modifiedAt: at, etag: null }];
  window.__fx = store;
  t.invoke = async (cmd, args) => {
    const n = store.find((x) => x.guid === args?.guid);
    switch (cmd) {
      case "notes_in": return store.map((x) => ({ ...x, body: null }));
      case "note_counts": return [store.length, [["f1", store.length]]];
      case "note_body": return n ? n.body : null;
      case "note_runs": return [];
      case "note_row": return n ? { ...n, body: null } : null;
      case "notes_search": return [];
      case "note_save": {
        (window.__saves ??= []).push(args.body);
        if (n) n.body = args.body;
        return args.body;
      }
      default: return inner(cmd, args);
    }
  };
});
const page = await ctx.newPage();
page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); process.exitCode = 1; });
await page.goto(process.env.URL ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Notes");
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

await page.locator('.note-row[data-guid="nP"]').click();
await page.locator(".notes .note-rich p").last().click();
await page.keyboard.press("Control+End");
await page.waitForTimeout(150);
const pasted = "\nDay one\n\nHike to the lake\n\n\nDay two\r\n\r\nRest";
await page.evaluate((text) => {
  const dt = new DataTransfer();
  dt.setData("text/plain", text);
  document.querySelector(".notes .note-rich").dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
}, pasted);
await page.waitForFunction(() => (window.__saves ?? []).length > 0, null, { timeout: 5000 }).catch(() => {});
const saved = await page.evaluate(() => window.__saves?.at(-1) ?? null);
const want = "Packing\nSocks\nDay one\n\nHike to the lake\n\n\nDay two\n\nRest";
ok(saved === want, `plain text pasted keeps its blank lines  saved=${JSON.stringify(saved)}`);

await b.close();
if (failures) process.exitCode = 1;
console.log(failures ? `${failures} failed` : "all passed");
