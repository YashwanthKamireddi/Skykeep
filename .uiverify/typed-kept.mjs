// What was typed is never lost to a save this computer or Apple couldn't take: a note's edit is
// held for its own note and goes once it can, whatever is typed in another meanwhile; an event's
// popover comes back with everything in it.
import { engine } from "./engine.mjs";
import { SERVICES, installStub } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

async function open(app, fixture) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, ...fixture });
  const page = await ctx.newPage();
  await page.goto(`${BASE}/?app=${app}`, { waitUntil: "networkidle" });
  // The named command refused while `__refuse` holds it.
  await page.evaluate(() => {
    const inside = window.__TAURI_INTERNALS__;
    const real = inside.invoke;
    inside.invoke = (cmd, args, o) => (cmd === window.__refuse ? Promise.reject("The disk is full.") : real(cmd, args, o));
  });
  return page;
}

{
  const page = await open("notes", { notesFixture: true });
  const editor = page.locator(".notes .note-rich");
  const rows = page.locator(".note-row");
  const type = async (words) => {
    await editor.locator("p").last().click();
    await page.keyboard.press("Control+End");
    await page.keyboard.type(words);
    await page.waitForTimeout(1200);
  };
  const first = (await rows.nth(0).locator(".note-row-name").innerText()).trim();
  await rows.nth(0).click();
  await page.waitForTimeout(400);
  await page.evaluate(() => (window.__refuse = "note_save"));
  await type(" FIRST");
  await rows.nth(1).click();
  await page.waitForTimeout(400);
  await type(" SECOND");
  await page.locator(".note-row", { hasText: first }).first().click();
  await page.waitForTimeout(400);
  ok((await editor.innerText()).includes("FIRST"), "back at a note whose save was refused, what was typed is there");
  await page.evaluate(() => (window.__refuse = null));
  await type("!");
  await page.waitForTimeout(1200);
  const sent = await page.evaluate(() => (window.__noteSaves ?? []).map((s) => s.body));
  ok(sent.some((s) => s.includes("FIRST")) && sent.some((s) => s.includes("SECOND")), `both notes' edits go once they can  (${sent.length} saves)`);
  await page.context().close();
}

{
  const page = await open("calendar", { calendarFixture: true });
  await page.waitForTimeout(300);
  await page.getByText("Design review").first().dblclick();
  await page.waitForTimeout(300);
  await page.evaluate(() => (window.__refuse = "event_save"));
  const title = page.locator('input[placeholder="New Event"]').first();
  await title.fill("Design review, moved");
  await title.press("Enter");
  await page.waitForTimeout(600);
  ok((await title.count()) === 1 && (await title.inputValue()) === "Design review, moved", "an event iCloud refuses is back in front as it was typed");
  await page.context().close();
}

{
  const page = await open("reminders", { remindersFixture: true });
  const lists = page.locator(".rx-side .source-row.rx-list:not(.rx-smart-row)");
  const field = page.locator("form.rx-add input").last();
  await lists.nth(0).click();
  await page.waitForTimeout(300);
  await field.fill("half a rem");
  await lists.nth(1).click();
  await page.waitForTimeout(300);
  ok((await field.inputValue()) === "", "half a reminder isn't carried into another list");
  await lists.nth(0).click();
  await page.waitForTimeout(300);
  ok((await field.inputValue()) === "half a rem", "and is still in its own on coming back");
  await page.context().close();
}

await b.close();
process.exitCode = failures ? 1 : 0;
