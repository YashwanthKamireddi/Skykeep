// An event the backend sends to ONE window reaches that window alone (lib/listenHere.ts).
// The bug (2 Dec 2026): opening a note from Home's search, the backend told the Notes window
// to show it (`emit_to("app-notes", "quince://reveal")`); Skykeep's own window heard it too,
// took it for a request to show Notes, and asked `app_reveal` again, which reopened the Notes
// window and sent the reveal again, round and round: a closed Notes window kept coming back.
// node .uiverify/reveal-addressed.mjs   (ENGINE=webkit for WebKit)
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openSettings } from "./stub.mjs";

const b = await engine.launch();
let failures = 0;
const ok = (pass, yes, no) => { console.log(pass ? `PASS ${yes}` : `FAIL ${no}`); if (!pass) failures++; };
const URL = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const FIXTURES = { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true, calendarFixture: true };

// Skykeep's own window ("main"): hears a reveal sent to the Notes window and must ask nothing.
{
  const ctx = await b.newContext({ viewport: { width: 1100, height: 760 } });
  await ctx.addInitScript(installStub, FIXTURES);
  const page = await ctx.newPage();
  await page.goto(URL, { waitUntil: "networkidle" });
  await openSettings(page);
  await page.locator(".launch-tile").first().waitFor();
  const asked = () => page.evaluate(() => (window.__windows ?? []).filter((w) => w.cmd === "app_reveal" || w.cmd === "app_open").length);
  const before = await asked();
  for (const [label, event, payload] of [
    ["app-notes", "quince://reveal", { screen: "notes", id: "n1" }],
    ["app-calendar", "quince://new-event", null],
  ]) {
    await page.evaluate(([l, e, p]) => window.__emitTo(l, e, p), [label, event, payload]);
    await page.waitForTimeout(400);
  }
  ok(await asked() === before, "Skykeep's window ignores a reveal and a New Event sent to another window",
    `Skykeep's window asked ${(await asked()) - before} more time(s): it would pass the reveal back and forth`);
  // What is sent to this window is still heard: a reveal for Notes sent to "main" hands it on once.
  await page.evaluate(() => window.__emitTo("main", "quince://reveal", { screen: "notes", id: "n1" }));
  await page.waitForTimeout(400);
  ok(await asked() === before + 1, "a reveal sent to Skykeep's window is still handed to the Notes window, once",
    `asked ${(await asked()) - before} time(s)`);
  await ctx.close();
}

// The Notes window: a reveal sent to it is taken by its own screen, with nothing asked again.
{
  const ctx = await b.newContext({ viewport: { width: 1100, height: 760 } });
  await ctx.addInitScript(installStub, FIXTURES);
  const page = await ctx.newPage();
  await page.goto(`${URL}/?app=notes`, { waitUntil: "networkidle" });
  await page.locator(".notes").first().waitFor();
  const asked = () => page.evaluate(() => (window.__windows ?? []).filter((w) => w.cmd === "app_reveal" || w.cmd === "app_open").length);
  const before = await asked();
  await page.evaluate(() => window.__emitTo("app-notes", "quince://reveal", { screen: "notes", id: "n1" }));
  await page.waitForTimeout(600);
  ok(await asked() === before, "the Notes window takes its own reveal without asking for another", `asked ${(await asked()) - before} more`);
  await page.evaluate(() => window.__emitTo("app-reminders", "quince://reveal", { screen: "reminders", id: "r1" }));
  await page.waitForTimeout(400);
  ok(await asked() === before, "and ignores one sent to the Reminders window", `asked ${(await asked()) - before} more`);
  await ctx.close();
}

await b.close();
process.exit(failures ? 1 : 0);
