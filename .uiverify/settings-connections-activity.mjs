// Activity (components/Connections.tsx): everything a connected app did, newest first, grouped
// by day — one plain sentence each, where each change stands (Waiting to sync, Synced, Refused,
// Undone; Denied for a request turned down), Apple's own reason for one it refused, and what a
// read or a bulk change touched on request. Undo is honest: the backend's answer is said as it
// gives it, and its refusal on the line itself. Filtered by app and service, paged with Show More,
// cleared after a question (what still waits to sync stays). Up and Down move between lines.
//
//   URL=http://localhost:4199 ENGINE=chromium node .uiverify/settings-connections-activity.mjs
//   URL=http://localhost:4199 ENGINE=webkit node .uiverify/settings-connections-activity.mjs
//   SHOTS=~/.cache/skykeep-screen-shots SCHEME=dark …   screenshots of Activity
import fs from "node:fs";
import path from "node:path";
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openPane, openSettings } from "./stub.mjs";
import { seedConnections } from "./connections-fixture.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const SCHEME = process.env.SCHEME === "dark" ? "dark" : "light";
const SHOTS = process.env.SHOTS ? path.resolve(process.env.SHOTS.replace(/^~/, process.env.HOME)) : null;
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };
// After a moment: a sheet fades in (lib/fade, 140 ms), and the shot is of it whole.
const shot = async (page, name) => { if (!SHOTS) return; await page.waitForTimeout(400); await page.screenshot({ path: `${SHOTS}/${name}-${SCHEME}.png` }); };

async function open(seed = { apps: "three", removedTrying: true }, before, toActivity = true) {
  const ctx = await b.newContext({ viewport: { width: 1180, height: 820 }, colorScheme: SCHEME });
  // An afternoon on this machine's clock, so the fixture's day of lines never straddles midnight
  // (run at 00:10, "15 minutes ago" was yesterday) wherever the suite runs.
  await ctx.clock.setFixedTime(new Date(2026, 11, 9, 15, 0));
  await ctx.addInitScript(seedConnections, seed);
  if (before) await ctx.addInitScript(before);
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openSettings(page);
  await openPane(page, "Connections");
  if (toActivity) {
    await page.locator("#pane-connections").getByRole("button", { name: "Show All Activity" }).click();
    await page.locator("#pane-connections").getByRole("heading", { name: "Activity", exact: true }).waitFor();
  }
  return { ctx, page };
}
const pane = (page) => page.locator("#pane-connections");
const line = (page, text) => pane(page).locator(".connect-line", { hasText: text });
const chip = (l) => l.locator(".connect-chip").innerText();

// The whole of Activity: days, sentences, states, reasons, items.
{
  const { ctx, page } = await open();
  await line(page, "Buy milk").waitFor();
  ok(await pane(page).getByText("Kept for 30 days, on this computer only.").isVisible(), "kept 30 days, on this computer only — said");
  const days = await pane(page).locator(".connect-day-head").allInnerTexts();
  ok(days[0] === "Today" && days[1] === "Yesterday" && days.length === 3, "grouped by day: Today, Yesterday, then the date");
  ok((await line(page, "Buy milk").locator(".connect-line-text").innerText()) === "Claude added “Buy milk” to Groceries", "one plain sentence, named for the app");
  ok((await chip(line(page, "Buy milk"))) === "Waiting to sync", "a change on its way: Waiting to sync");
  ok((await chip(line(page, "Call the bank"))) === "Synced", "one iCloud has: Synced");
  ok((await chip(line(page, "Packing list"))) === "Refused", "one Apple refused: Refused");
  ok((await line(page, "Packing list").innerText()).includes("Apple refused it: iCloud refused this note."), "with Apple's own reason");
  ok((await chip(line(page, "wanted to add 3 reminders"))) === "Denied", "a request turned down: Denied");
  ok((await line(page, "read 3 notes").locator(".connect-chip").count()) === 0, "a read has no state: it changed nothing");
  ok((await line(page, "wanted to add 3 reminders").getByRole("button", { name: "Undo" }).count()) === 0 &&
    (await line(page, "Packing list").getByRole("button", { name: "Undo" }).count()) === 0, "Undo only where there is something to undo");
  // What a read touched, on request.
  const show = line(page, "read 3 notes").getByRole("button", { name: "Show" });
  ok((await show.getAttribute("aria-expanded")) === "false", "what it read, folded");
  await show.click();
  ok((await line(page, "read 3 notes").locator(".connect-line-items li").allInnerTexts()).join() === "Trip plan,Groceries,Books to read", "opened: every note it read");
  await shot(page, "activity");

  // Undo before it was sent: dropped exactly, and said so.
  await line(page, "Buy milk").getByRole("button", { name: "Undo" }).click();
  await page.locator(".toast", { hasText: "Undone before it was sent: iCloud never had it." }).waitFor({ timeout: 3000 });
  await page.waitForFunction(() => [...document.querySelectorAll(".connect-line")].some((l) => l.textContent.includes("Buy milk") && l.textContent.includes("Undone")));
  ok((await line(page, "Buy milk").getByRole("button", { name: "Undo" }).count()) === 0, "undone before it was sent: said, and Undone on the line");
  // Undo after it synced: the opposite change on its way.
  await line(page, "added 2 reminders").getByRole("button", { name: "Undo" }).click();
  await page.locator(".toast", { hasText: "Undone: the opposite change is on its way to iCloud." }).waitFor({ timeout: 3000 });
  ok(true, "undone after it synced: the opposite change on its way, said so");
  // Undo the backend won't do: its reason, on the line.
  await page.evaluate(() => { window.__undoRefusals = { 2: "This was changed after it was added, so Undo won't delete it: that would take the later changes with it." }; });
  await line(page, "Call the bank").getByRole("button", { name: "Undo" }).click();
  const why = line(page, "Call the bank").locator(".connect-line-note.is-trouble");
  await why.waitFor();
  ok((await why.innerText()) === "This was changed after it was added, so Undo won't delete it: that would take the later changes with it." && (await why.getAttribute("role")) === "alert",
    "an Undo the backend refuses says why, on the line");
  await shot(page, "activity-undo");

  // Keys: Up and Down between lines; Tab on to a line's own button.
  await pane(page).locator(".connect-line").first().focus();
  await page.keyboard.press("ArrowDown");
  ok(await page.evaluate(() => document.activeElement === document.querySelectorAll(".connect-line")[1]), "Down moves to the next line");
  await page.keyboard.press("ArrowUp");
  ok(await page.evaluate(() => document.activeElement === document.querySelectorAll(".connect-line")[0]), "Up moves back");
  await line(page, "Call the bank").focus();
  await page.keyboard.press("Tab");
  ok(await page.evaluate(() => document.activeElement?.textContent === "Undo" && document.activeElement.closest(".connect-line")?.textContent.includes("Call the bank")),
    "Tab goes on to the line's own Undo");

  // Filters: one app (a removed one too, marked), one service.
  await pane(page).getByRole("button", { name: "App", exact: true }).click();
  ok((await page.getByRole("option").allInnerTexts()).map((o) => o.replace("✓", "").trim()).join() === "All Apps,Claude,Cursor,LM Studio,Old Claude (removed)",
    "every app can be chosen, a removed one marked as removed");
  await page.getByRole("option", { name: "Cursor" }).click();
  await page.waitForFunction(() => document.querySelectorAll(".connect-line").length === 1);
  ok((await pane(page).locator(".connect-line-text").innerText()) === "Cursor completed “Call the bank”", "one app's activity alone");
  await pane(page).getByRole("button", { name: "App", exact: true }).click();
  await page.getByRole("option", { name: "All Apps" }).click();
  await pane(page).getByRole("button", { name: "Service", exact: true }).click();
  await page.getByRole("option", { name: "Notes" }).click();
  await page.waitForFunction(() => [...document.querySelectorAll(".connect-line-text")].every((t) => /note/.test(t.textContent)));
  ok((await pane(page).locator(".connect-line").count()) === 2, "one service's activity alone");
  await ctx.close();
}

// Clear: asked first; what still waits to sync stays, so its Undo isn't lost.
{
  const { ctx, page } = await open();
  await pane(page).getByRole("button", { name: "Clear Activity" }).click();
  const q = page.getByRole("alertdialog", { name: "Clear all activity?" });
  await q.waitFor();
  ok((await q.innerText()).includes("Changes still waiting to sync stay, so you can still undo them."), "Clear says what stays");
  await q.getByRole("button", { name: "Clear", exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll(".connect-line").length === 1);
  ok((await pane(page).locator(".connect-line-text").innerText()).includes("Buy milk"), "cleared: only the change still waiting to sync stays");
  await ctx.close();
}

// A removed app's lines keep its name, marked; a long history pages back with Show More. The
// oldest line was kept before lines had parts: it shows the sentence it was kept with.
{
  const { ctx, page } = await open({ apps: "three", removedTrying: true, lines: false }, () => {
    const now = Math.floor(Date.now() / 1000);
    window.__activity = Array.from({ length: 130 }, (_, i) => ({
      id: i + 1, clientId: i === 129 ? "c9" : "c1", at: now - (130 - i) * 60, service: "reminders", tool: "reminders_list", what: "read",
      sentence: i === 0 ? "read 1 reminder" : `read ${i + 1} reminders`, items: "[]", count: i + 1,
      ...(i === 0 ? {} : { words: { key: "read", noun: "reminder", count: i + 1 } }),
    }));
  });
  await line(page, "read 130 reminders").waitFor();
  ok((await line(page, "read 130 reminders").locator(".connect-line-text").innerText()) === "Old Claude (removed) read 130 reminders", "a removed app's lines keep its name, marked removed");
  ok((await pane(page).locator(".connect-line").count()) === 100, "a hundred lines at a time");
  await pane(page).getByRole("button", { name: "Show More" }).click();
  await page.waitForFunction(() => document.querySelectorAll(".connect-line").length === 130);
  ok((await pane(page).getByRole("button", { name: "Show More" }).count()) === 0, "Show More brings the rest, then goes");
  ok((await pane(page).locator(".connect-line-text").last().innerText()) === "Claude read 1 reminder", "a line kept before lines had parts shows its sentence");
  await ctx.close();
}

// Nothing yet: said plainly, and nothing more to show.
{
  const { ctx, page } = await open({ apps: "three", lines: false }, undefined, false);
  await pane(page).getByText("Nothing yet. What connected apps read and change shows here.").waitFor();
  ok((await pane(page).getByRole("button", { name: "Show All Activity" }).count()) === 0, "no activity yet, said plainly, with nothing more to show");
  await ctx.close();
}

await b.close();
if (failures) console.log(`${failures} failed`);
process.exitCode = failures ? 1 : 0;
