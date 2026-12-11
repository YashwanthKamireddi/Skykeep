// A reminder's details close as the Mac's info popover does (RemindersView.tsx): a press
// anywhere outside the reminder, or Escape. Escape in a field acts on the field first: the
// title keeps its own Escape (put back, focus to the row) with the details still open; in the
// details' notes it leaves the field, keeping and saving what was typed, and the next Escape
// closes them. A press that dismisses a picker's list is used up by it. A field still being
// typed in when a press closes the details is saved, not lost with it. The outside-press
// listener is taken away again each time the details close.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 900 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
// Every mousedown and mouseup listener on the document, counted, to see none is left behind.
await ctx.addInitScript(() => {
  const live = new Set();
  const add = Document.prototype.addEventListener;
  const remove = Document.prototype.removeEventListener;
  Document.prototype.addEventListener = function (type, fn, opts) {
    if (type === "mousedown" || type === "mouseup") live.add(fn);
    return add.call(this, type, fn, opts);
  };
  Document.prototype.removeEventListener = function (type, fn, opts) {
    if (type === "mousedown" || type === "mouseup") live.delete(fn);
    return remove.call(this, type, fn, opts);
  };
  window.__mousedowns = () => live.size;
});
const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
await page.goto(BASE, { waitUntil: "networkidle" });
await openScreen(page, "Reminders");
await page.locator(".rx-list", { hasText: "Daily" }).click();
await page.locator(".rx-row .rx-title").first().waitFor();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

const TITLE = "Pick up the parcel";
const detail = page.locator(".rx-detail");
const row = page.locator('.rx-row[data-guid="r2"]');
const open = async () => {
  await page.getByRole("button", { name: `Details for ${TITLE}` }).click();
  await detail.waitFor();
};
const closed = () => detail.waitFor({ state: "detached", timeout: 2000 }).then(() => true, () => false);
const stillOpen = async () => (await detail.count()) === 1;
const focusedGuid = () => page.evaluate(() => document.activeElement?.closest?.(".rx-row")?.dataset.guid ?? null);
const focusIsRow = () => page.evaluate(() => document.activeElement?.classList.contains("rx-row") ?? false);
const outside = () => page.locator(".pane-title").first().click({ position: { x: 4, y: 4 } });
const notesSent = (text) => page.waitForFunction((t) => (window.__edits ?? []).some((e) => e.notes === t), text, { timeout: 2000 }).then(() => true, () => false);

const baseline = await page.evaluate(() => window.__mousedowns());

// The title's own Escape: the typing is put back and the row takes the keys; the details stay.
await open();
const title = row.locator(".rx-title");
await title.click();
await title.fill("Pick up the parcel today");
await page.keyboard.press("Escape");
ok(await stillOpen(), "Escape in the title leaves the details open");
ok((await title.inputValue()) === TITLE, "and puts the title back");
ok((await focusIsRow()) && (await focusedGuid()) === "r2", "and gives the row the keys");
// From the row, Escape closes them.
await page.keyboard.press("Escape");
ok(await closed(), "Escape from the row then closes the details");
ok((await focusIsRow()) && (await focusedGuid()) === "r2", "and the row keeps the keys");

// The notes: Escape leaves the field (kept and sent), then closes.
await open();
// The notes, by name: the details also hold the title's own field (#580).
const notes = detail.getByRole("textbox", { name: "Notes" });
await notes.click();
await page.keyboard.type("Bring the slip");
await page.keyboard.press("Escape");
ok(await stillOpen(), "Escape in the notes leaves the details open");
ok(await notesSent("Bring the slip"), "and what was typed is kept and sent");
ok((await focusIsRow()) && (await focusedGuid()) === "r2", "and the row takes the keys");
await page.keyboard.press("Escape");
ok(await closed(), "a second Escape closes them");

// A press inside the details or on its row leaves them open.
await open();
await detail.locator(".rx-field-notes > span").click();
ok(await stillOpen(), "a press inside the details leaves them open");
await row.locator(".rx-title").click();
ok(await stillOpen(), "a press on the reminder's own title leaves them open");
// A press outside closes them.
await outside();
ok(await closed(), "a press outside closes the details");

// A button below the details, pressed: the press lands on it. Closed as the press began, the
// details took their height away and the button moved out from under the pointer.
await open();
await page.getByRole("button", { name: "Add Section" }).click();
ok(await closed(), "a press on Add Section below closes the details");
ok(await page.locator("input.rx-section-name").count() === 1, "and Add Section still takes the press: its name field opens");
await page.keyboard.press("Escape");

// Typing in the notes, then a press outside: closed, and what was typed is saved.
await open();
await detail.getByRole("textbox", { name: "Notes" }).click();
await page.keyboard.press("ControlOrMeta+a");
await page.keyboard.type("Ring the bell");
await outside();
ok(await closed(), "a press outside closes the details while typing in them");
ok(await notesSent("Ring the bell"), "and the notes typed are saved, not lost with them");

// A picker's list open: the press outside closes only the list.
await open();
await page.getByRole("button", { name: new RegExp(`Priority for ${TITLE}`) }).click();
await page.getByRole("listbox").waitFor();
await outside();
await page.getByRole("listbox").waitFor({ state: "detached" });
ok(await stillOpen(), "a press that closes a picker's list leaves the details open");
await page.getByRole("button", { name: new RegExp(`Priority for ${TITLE}`) }).click();
await page.getByRole("listbox").waitFor();
await page.keyboard.press("Escape");
await page.getByRole("listbox").waitFor({ state: "detached" });
ok(await stillOpen(), "Escape that closes a picker's list leaves the details open");
await outside();
ok(await closed(), "and the next press outside closes them");

// The ⓘ button still closes what it opened, once, not closed and opened again.
await open();
await page.getByRole("button", { name: `Close details for ${TITLE}` }).click();
ok(await closed(), "the details button closes the details");
// Another reminder's ⓘ moves the details to that one.
await open();
await page.getByRole("button", { name: "Details for Plan tomorrow" }).click();
await page.waitForFunction(() => document.querySelectorAll(".rx-detail").length === 1 && document.querySelector(".rx-detail")?.closest(".rx-row")?.dataset.guid === "r1");
ok(true, "another reminder's details button opens its details instead");
await page.keyboard.press("Escape");
ok(await closed(), "and Escape closes those");

ok((await page.evaluate(() => window.__mousedowns())) === baseline, "no outside-press listeners are left behind once the details close");
ok(errors.length === 0, `no page errors  ${errors.join(" | ")}`);
await b.close();
process.exitCode = failures ? 1 : 0;
