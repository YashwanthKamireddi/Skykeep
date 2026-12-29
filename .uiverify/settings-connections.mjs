// Settings › Connections: the apps that use iCloud through Skykeep, what each may use, and
// everything each one did (components/Connections.tsx).
import fs from "node:fs";
import path from "node:path";
import { engine, engineName } from "./engine.mjs";
import { choices, installStub, openPane, openSettings, SERVICES } from "./stub.mjs";
import { seedConnections } from "./connections-fixture.mjs";

// Settings › Connections (components/Connections.tsx): the apps on this computer that use iCloud
// through Skykeep. Empty, it shows the list the apps will be in and offers Add App. Each app
// is a row saying what it may use and where it stands, in words: used when, in use now (and the
// sidebar's foot says so too), paused and why, with Resume on the row. Its page sets each
// service's level, Ask First and Limits, its name, pause and remove — every change read back from
// the backend, one it refuses put back with its reason, and Remove asked first. Privacy names the
// apps connected. In German it speaks German.
//
//   URL=http://localhost:4199 ENGINE=chromium node .uiverify/settings-connections.mjs
//   URL=http://localhost:4199 ENGINE=webkit node .uiverify/settings-connections.mjs
//   SHOTS=~/.cache/skykeep-screen-shots SCHEME=dark …   screenshots of each state, in that appearance
async function settings_connections() {
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const SCHEME = process.env.SCHEME === "dark" ? "dark" : "light";
const SHOTS = process.env.SHOTS ? path.resolve(process.env.SHOTS.replace(/^~/, process.env.HOME)) : null;
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };

async function open(seed, { locale, search = "", before } = {}) {
  const ctx = await b.newContext({ viewport: { width: 1180, height: 820 }, colorScheme: SCHEME, ...(locale ? { locale } : {}) });
  await ctx.addInitScript(seedConnections, seed);
  if (before) await ctx.addInitScript(before);
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(`${BASE}/${search}`, { waitUntil: "networkidle" });
  return { ctx, page };
}
const pane = (page) => page.locator("#pane-connections");
// A page's head is its back link and its title, and nothing under them: the lines that only
// explained a page (how long Activity is kept) are gone (#749).
const headAlone = async (p, title) => {
  const head = p.locator(".connect-head");
  await head.getByRole("heading", { name: title, exact: true }).waitFor();
  const back = await head.locator(".connect-back").innerText();
  return (await head.innerText()).replace(back, "").trim() === title && !(await p.innerText()).includes("30 days");
};
const calls = (page, cmd) => page.evaluate((c) => (window.__connCalls ?? []).filter(([x]) => x === c).map(([, a]) => a), cmd);
const waitCall = (page, cmd) => page.waitForFunction((c) => (window.__connCalls ?? []).some(([x]) => x === c), cmd, { timeout: 5000 });
// After a moment: a sheet fades in (lib/fade, 140 ms), and the shot is of it whole.
const shot = async (page, name) => { if (!SHOTS) return; await page.waitForTimeout(400); await page.screenshot({ path: `${SHOTS}/${name}-${SCHEME}.png` }); };
const value = (picker) => picker.locator(".picker-value").innerText();
const choose = async (page, label, option) => {
  await pane(page).getByRole("button", { name: label, exact: true }).click();
  await page.getByRole("option", { name: option, exact: true }).click();
};

// Empty: what it is for, in one line, and the one thing to do.
{
  const { ctx, page } = await open({ apps: "none" });
  await openSettings(page);
  await openPane(page, "Connections");
  await pane(page).locator(".connect-none").waitFor();
  ok(await pane(page).getByText("No apps connected").isVisible(), "empty: the list the apps will be in, saying none are yet");
  ok(await pane(page).getByRole("button", { name: "Add App…" }).isVisible(), "empty: Add App is the one thing to do");
  ok((await pane(page).getByText("Recent Activity").count()) === 0, "empty: no activity to show yet");
  // The pane is its title and its list, as System Settings has it: no line under the title
  // explaining what Connections are, and so no maker named in one.
  ok((await pane(page).locator(".connect-head").innerText()).trim() === "Connections" && !/AI apps|Claude|OpenAI|Anthropic/.test(await pane(page).innerText()),
    "the pane is its title alone, no line explaining it, naming no maker");
  await shot(page, "empty");
  await openPane(page, "Privacy");
  ok((await page.locator("#pane-privacy .settings-row", { hasText: "Apps on This Computer" }).innerText()).includes("None"),
    "Privacy: no app connected, said plainly");
  await ctx.close();
}

// The list couldn't be read: why, with Try Again — and Privacy claims nothing it didn't read.
{
  const { ctx, page } = await open({ apps: "three" }, { before: () => { window.__connListFails = "The library is busy. Try again in a moment."; } });
  await openSettings(page);
  await openPane(page, "Connections");
  const problem = pane(page).getByRole("alert");
  await problem.waitFor();
  ok((await problem.innerText()) === "Connections couldn't be read: The library is busy. Try again in a moment.", "a list that can't be read says why");
  await shot(page, "read-failed");
  await openPane(page, "Privacy");
  const row = page.locator("#pane-privacy .settings-row", { hasText: "Apps on This Computer" });
  ok(!(await row.innerText()).includes("None"), "Privacy doesn't say none of a list it couldn't read");
  await page.evaluate(() => { window.__connListFails = null; });
  await openPane(page, "Connections");
  await pane(page).getByRole("button", { name: "Try Again" }).click();
  await pane(page).locator(".connect-row").first().waitFor();
  ok((await pane(page).locator(".connect-row").count()) === 3, "Try Again reads it again");
  await ctx.close();
}

// The list: every app, what it may use, where it stands, in words.
{
  const { ctx, page } = await open({ apps: "three" });
  await openSettings(page);
  await openPane(page, "Connections");
  const rows = pane(page).locator(".connect-row");
  await rows.first().waitFor();
  ok((await rows.count()) === 3, "three apps, three rows");
  const claude = rows.filter({ hasText: "Claude" });
  const cursor = rows.filter({ hasText: "Cursor" });
  const lm = rows.filter({ hasText: "LM Studio" });
  ok((await claude.innerText()).includes("Notes and Reminders · Used 4 min ago"), "a row says what the app may use and when it was last used");
  ok((await cursor.innerText()).includes("Paused after 3 months unused"), "paused for being unused, and why");
  ok((await lm.innerText()).includes("Choose what it can use · Not used yet"), "an app given nothing yet, never used");
  ok((await claude.getByRole("button", { name: "Resume" }).count()) === 0 && (await cursor.getByRole("button", { name: "Resume" }).isVisible()),
    "only the paused app has Resume on its row");
  ok(await pane(page).getByRole("heading", { name: "Recent Activity" }).isVisible(), "recent activity beside the apps");
  const recent = pane(page).locator(".connect-line");
  ok((await recent.count()) === 5 && (await recent.first().innerText()).includes("Claude added 2 reminders to Groceries"), "the five newest lines, newest first");
  ok(await pane(page).getByText("Skykeep opens in the background when a connected AI app needs it.").isVisible(), "how connections reach Skykeep, at the foot");
  await shot(page, "list");

  // In use now: the row says what it is using, and so does the sidebar's foot.
  await page.evaluate(() => window.__connUse("c1", "notes"));
  await page.waitForFunction(() => document.querySelector(".prefs-foot .in-use")?.textContent?.includes("Claude is using Notes"));
  ok((await claude.innerText()).includes("Notes and Reminders · Using Notes now"), "in use: the row says what it is using now");
  ok(await claude.locator(".connect-live").count() === 1, "with the green dot beside the words");
  await page.evaluate(() => window.__connUse("c1", "reminders"));
  await page.waitForFunction(() => document.querySelector(".prefs-foot .in-use")?.textContent === "Claude is using Notes and Reminders");
  ok(true, "a second service joins the line, in Settings' order");
  await shot(page, "in-use");
  await page.locator(".prefs-foot .in-use").click();
  await pane(page).getByRole("heading", { name: "Activity", exact: true }).waitFor();
  ok(await headAlone(pane(page), "Activity"), "the line opens Connections' Activity, its title with no line under it");
  await pane(page).locator(".connect-back").click();

  // Resume, on the row.
  await cursor.getByRole("button", { name: "Resume" }).click();
  await waitCall(page, "connections_resume");
  await page.waitForFunction(() => [...document.querySelectorAll(".connect-row")].some((r) => r.textContent.includes("Cursor") && r.textContent.includes("Used just now")));
  ok((await calls(page, "connections_resume"))[0]?.id === "c2", "Resume asks the backend for that app");
  ok((await cursor.getByRole("button", { name: "Resume" }).count()) === 0, "resumed: the row says it is used now, and Resume goes");

  // Privacy names every app connected, and opens Connections.
  await openPane(page, "Privacy");
  const reach = page.locator("#pane-privacy");
  const apps = reach.locator(".settings-fact", { hasText: "Apps on This Computer" });
  ok((await apps.innerText()).includes("Claude, Cursor, and LM Studio"), "Privacy: the apps connected");
  await apps.locator(".settings-label").click();
  ok((await apps.innerText()).includes("Each with only the access you give it in Connections, over a private channel on this computer."),
    "and, opened, what they can reach");
  await shot(page, "privacy");
  await reach.locator(".settings-row", { hasText: "Apps on This Computer" }).getByRole("button", { name: "Open" }).click();
  ok(await page.locator("#pane-connections").isVisible(), "Privacy's Open goes to Connections");
  await ctx.close();
}

// An app's page: levels, Ask First, Limits, its name, pause and resume, and the way back.
{
  const { ctx, page } = await open({ apps: "three" });
  await openSettings(page);
  await openPane(page, "Connections");
  await pane(page).locator('[data-connection="c1"]').click();
  const title = pane(page).getByRole("heading", { name: "Claude", exact: true });
  await title.waitFor();
  ok(await page.evaluate(() => document.activeElement?.matches("[data-page-title]") && document.activeElement.textContent === "Claude"),
    "the page opens on its title, for the keys and a screen reader");
  ok(/^Named by you · Added .+ · Used 4 min ago$/.test(await pane(page).locator(".connect-title .connect-subtitle").innerText()), "named by you, when added, when last used");
  ok((await value(pane(page).getByRole("button", { name: "Notes access" }))) === "Read and Add" && (await value(pane(page).getByRole("button", { name: "Reminders access" }))) === "Full Access",
    "each service's level as the backend holds it");
  const notesRow = pane(page).locator(".settings-row", { hasText: "Notes" }).filter({ has: page.getByRole("button", { name: "Notes access" }) });
  ok((await notesRow.innerText()).includes("Can see your notes and add new ones. Can't change or delete."), "under each level, what it lets the app do");
  await choose(page, "Notes access", "Read Only");
  await waitCall(page, "connections_set_level");
  const level = (await calls(page, "connections_set_level"))[0];
  ok(level?.id === "c1" && level.service === "notes" && level.level === "read", "a level chosen is asked of the backend");
  ok((await notesRow.innerText()).includes("Can see your notes. Can't add, change or delete."), "and the line under it says what it means now");
  await pane(page).getByRole("button", { name: "Contacts access" }).click();
  await page.getByRole("option").first().waitFor();
  const offered = (await page.locator('[role="option"] .picker-label').allInnerTexts()).join();
  ok(offered === "Off,Read Only", `Contacts can only be read, so nothing more is offered (${offered})`);
  await page.keyboard.press("Escape");
  await choose(page, "Contacts access", "Read Only");
  await page.waitForFunction(() => (window.__connCalls ?? []).filter(([c]) => c === "connections_set_level").length === 2);
  ok((await value(pane(page).getByRole("button", { name: "Contacts access" }))) === "Read Only", "read back as the backend holds it");
  await pane(page).getByRole("button", { name: "Photos access" }).click();
  ok((await choices(page)).map((c) => c.replace("✓", "").trim()).join() === "Off,Read Only", "Photos can be read and nothing more");
  await page.getByRole("option", { name: "Read Only", exact: true }).click();
  ok((await pane(page).innerText()).includes("Can find your photos by date, name or album. Never sees the pictures."), "and what that lets the app do, said under it");
  await shot(page, "detail");

  // Refused by the backend: back as it was, with the reason.
  await page.evaluate(() => { window.__levelFails = "Skykeep couldn't keep that change. Try again."; });
  await choose(page, "Calendar access", "Read Only");
  await page.locator(".toast", { hasText: "Skykeep couldn't keep that change. Try again." }).waitFor({ timeout: 5000 });
  ok((await value(pane(page).getByRole("button", { name: "Calendar access" }))) === "Off", "a level the backend refuses goes back, and the reason is said");
  await page.evaluate(() => { window.__levelFails = null; });

  // Ask First: two switches the backend keeps; deleting and sharing are fixed, with a lock.
  const ask = pane(page).getByRole("switch", { name: "Before adding or changing anything" });
  ok((await ask.getAttribute("aria-checked")) === "true", "asks before changes, until turned off");
  await ask.click();
  await waitCall(page, "connections_set_options");
  ok((await calls(page, "connections_set_options"))[0]?.options?.askChanges === false && (await ask.getAttribute("aria-checked")) === "false", "turned off, as the backend keeps it");
  ok((await pane(page).getByRole("switch", { name: "After it reads something others can edit" }).getAttribute("aria-checked")) === "true", "asks after reading what others can edit");
  const fixed = (label) => pane(page).locator(".settings-row").filter({ has: page.getByText(label, { exact: true }) });
  ok((await fixed("Deleting").innerText()).includes("Always asks"), "deleting always asks, and can't be changed");
  ok((await fixed("Sharing, inviting, sending").innerText()).includes("Never allowed"), "sharing is never allowed");

  // Limits.
  ok((await value(pane(page).getByRole("button", { name: "Pause after" }))) === "20 changes in 10 minutes", "the change limit as kept");
  await choose(page, "Pause after", "No limit");
  await page.waitForFunction(() => (window.__connCalls ?? []).some(([c, a]) => c === "connections_set_options" && a.options.changeLimit === 0));
  ok((await value(pane(page).getByRole("button", { name: "Pause after" }))) === "No limit", "no limit, chosen and kept");
  const unused = pane(page).getByRole("switch", { name: "Pause if unused for 3 months" });
  await unused.click();
  await page.waitForFunction(() => (window.__connCalls ?? []).some(([c, a]) => c === "connections_set_options" && a.options.pauseUnused === false));
  ok((await unused.getAttribute("aria-checked")) === "false", "pause when unused, turned off");

  // Its name, typed where it is shown.
  const name = pane(page).getByLabel("Name", { exact: true });
  await name.fill("Claude (work laptop)");
  await name.press("Enter");
  await waitCall(page, "connections_rename");
  ok((await calls(page, "connections_rename"))[0]?.name === "Claude (work laptop)", "a name typed is kept on Return");
  await pane(page).getByRole("heading", { name: "Claude (work laptop)" }).waitFor();
  ok(true, "and the page is called by it");

  // Pause, with why at the head of the page and Resume beside it.
  await pane(page).getByRole("button", { name: "Pause", exact: true }).click();
  await waitCall(page, "connections_pause");
  const paused = pane(page).locator(".connect-paused");
  await paused.waitFor();
  ok((await paused.innerText()).includes("Paused. Claude (work laptop) can't use your iCloud until you resume it."), "paused: why, at the head of its page");
  await shot(page, "detail-paused");
  await paused.getByRole("button", { name: "Resume" }).click();
  await waitCall(page, "connections_resume");
  await paused.waitFor({ state: "detached" });
  ok(true, "Resume takes the pause away");

  // Its own activity, and Show All Activity: Activity for this app alone, the way back named for it.
  ok((await pane(page).locator(".connect-line").count()) === 5, "its page lists its own activity");
  await pane(page).getByRole("button", { name: "Show All Activity" }).click();
  await pane(page).getByRole("heading", { name: "Activity", exact: true }).waitFor();
  ok((await value(pane(page).getByRole("button", { name: "App", exact: true }))) === "Claude (work laptop)", "Show All opens Activity on this app alone");
  ok((await pane(page).locator(".connect-back").innerText()) === "Claude (work laptop)", "and the way back is named for its page");
  await pane(page).locator(".connect-back").click();
  await pane(page).getByRole("heading", { name: "Claude (work laptop)" }).waitFor();
  ok(true, "back to its page");

  // The way back: to the list, on the row it was opened from.
  await pane(page).locator(".connect-back").click();
  await pane(page).locator(".connect-row").first().waitFor();
  ok(await page.evaluate(() => document.activeElement?.getAttribute("data-connection") === "c1"), "back on the list, on the row the page was opened from");
  await ctx.close();
}

// Remove: asked first, Cancel keeps it; removed, it is gone from the list.
{
  const { ctx, page } = await open({ apps: "three" });
  await openSettings(page);
  await openPane(page, "Connections");
  await pane(page).locator('[data-connection="c3"]').click();
  await pane(page).getByRole("button", { name: "Remove Connection" }).click();
  const sheet = page.getByRole("alertdialog", { name: "Remove LM Studio?" });
  await sheet.waitFor();
  ok((await sheet.innerText()).includes("LM Studio won't be able to use your iCloud through Skykeep. Changes it already made stay in iCloud. You can still undo them in Activity for 30 days."),
    "Remove says what happens, and what stays");
  ok(await page.evaluate(() => document.activeElement?.textContent === "Cancel"), "Cancel has the focus: Return never removes by accident");
  await shot(page, "remove");
  await page.keyboard.press("Escape");
  await sheet.waitFor({ state: "detached" });
  ok((await calls(page, "connections_remove")).length === 0, "Escape keeps it");
  await pane(page).getByRole("button", { name: "Remove Connection" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Remove", exact: true }).click();
  await waitCall(page, "connections_remove");
  await page.waitForFunction(() => document.querySelectorAll(".connect-row").length === 2);
  ok((await calls(page, "connections_remove"))[0]?.id === "c3" && (await pane(page).locator(".connect-row", { hasText: "LM Studio" }).count()) === 0,
    "removed: off the list");
  ok(await page.evaluate(() => document.activeElement?.hasAttribute("data-connection")), "and the focus is on the list, not lost");
  await ctx.close();
}

// Paused over its limit: said in the system's orange, the limit named on its page.
{
  const { ctx, page } = await open({ apps: "limit" });
  await openSettings(page);
  await openPane(page, "Connections");
  const row = pane(page).locator(".connect-row").first();
  await row.waitFor();
  ok((await row.innerText()).includes("Paused after going over its limit") && (await row.locator(".settings-hint.is-limit").count()) === 1, "over its limit: said, in the orange");
  await row.locator(".connect-open").click();
  const why = pane(page).locator(".connect-paused.is-limit");
  await why.waitFor();
  ok((await why.innerText()).includes("Paused after more than 20 changes, or too many turned-down requests, in 10 minutes. Check its activity, then resume it."),
    "its page says the limit and what to do");
  await shot(page, "detail-limit");
  await ctx.close();
}

// A removed app still trying its old setup: said, with Add Again (its name kept).
{
  const { ctx, page } = await open({ apps: "three", removedTrying: true });
  await openSettings(page);
  await openPane(page, "Connections");
  const stale = pane(page).locator(".connect-row.is-stale");
  await stale.waitFor();
  ok((await stale.innerText()).includes("Old Claude (removed)") && (await stale.innerText()).includes("Removed, but it tried its old setup"), "a removed app still trying its old setup is said");
  await stale.getByRole("button", { name: "Add Again" }).click();
  const sheet = page.getByRole("dialog", { name: "Connect an AI App" });
  await sheet.waitFor();
  ok((await sheet.getByLabel("Name", { exact: true }).inputValue()) === "Old Claude", "Add Again starts from its name");
  await page.keyboard.press("Escape");
  await ctx.close();
}

// The line in an app's own window, and Skykeep's window taking it to Activity.
{
  const { ctx, page } = await open({ apps: "three" }, { search: "?app=notes" });
  await page.locator(".notes").first().waitFor();
  await page.evaluate(() => window.__connUse("c1", "notes"));
  const line = page.locator(".app-foot .in-use");
  await line.waitFor();
  ok((await line.innerText()) === "Claude is using Notes", "an app's window says the app at work at its sidebar's foot");
  await line.click();
  ok(await page.evaluate(() => (window.__windows ?? []).some((w) => w.cmd === "settings_open")), "pressed, it opens Skykeep's window");
  ok(await page.evaluate(() => Boolean(localStorage.getItem("skykeep.connections.open"))), "leaving it the word to show Activity");
  // Skykeep's window, opening on that word.
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openSettings(page);
  await pane(page).getByRole("heading", { name: "Activity", exact: true }).waitFor({ timeout: 5000 });
  ok(await page.locator("#pane-connections").isVisible(), "Skykeep's window opens on Connections' Activity");
  ok(await page.evaluate(() => localStorage.getItem("skykeep.connections.open") === null), "and takes the word once");
  await ctx.close();
}

// The line goes 30 seconds after the last request.
{
  const ctx = await b.newContext({ viewport: { width: 1180, height: 820 }, colorScheme: SCHEME });
  await ctx.addInitScript(seedConnections, { apps: "three" });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  await page.clock.install();
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openSettings(page);
  await page.evaluate(() => window.__connUse("c1", "notes"));
  await page.locator(".prefs-foot .in-use").waitFor();
  await page.clock.fastForward(20_000);
  ok(await page.locator(".prefs-foot .in-use").isVisible(), "still there 20 seconds after a request");
  await page.clock.fastForward(11_000);
  await page.locator(".prefs-foot .in-use").waitFor({ state: "detached", timeout: 3000 });
  ok(true, "gone 30 seconds after the last one");
  await ctx.close();
}

// German: the pane, its levels and its line speak German.
{
  const { ctx, page } = await open({ apps: "three" }, { locale: "de-DE", before: () => localStorage.setItem("quince.language", "de") });
  await openSettings(page);
  await page.getByRole("tab", { name: "Verbindungen", exact: true }).click();
  const p = page.locator("#pane-connections");
  await p.locator(".connect-row").first().waitFor();
  ok((await p.locator(".connect-head").innerText()).trim() === "Verbindungen" && !(await p.innerText()).includes("KI-Apps"), "German: the pane's title, with no line under it");
  ok((await p.locator(".connect-row", { hasText: "Cursor" }).innerText()).includes("Pausiert nach 3 Monaten ohne Nutzung"), "German: a paused row");
  // Activity said from its parts (quince-connect words.rs): every line German, titles in German quotes.
  const recent = await p.locator(".connect-line-text").allInnerTexts();
  ok(recent.join("|") === ["Claude hat 2 Erinnerungen zu Groceries hinzugefügt", "Claude hat „Buy milk“ zu Groceries hinzugefügt",
    "Claude wollte 3 Erinnerungen zu Groceries hinzufügen", "Claude hat die Notiz „Packing list“ zu Notes hinzugefügt",
    "Cursor hat „Call the bank“ als erledigt markiert"].join("|"), `German: Activity's lines (${recent.join(" | ")})`);
  await p.locator('[data-connection="c1"]').click();
  ok((await value(p.getByRole("button", { name: "Zugriff auf Notizen" }))) === "Lesen und hinzufügen", "German: a level's name");
  ok(await p.getByText("Kann deine Notizen sehen und neue hinzufügen. Kann nichts ändern oder löschen.").isVisible(), "German: what it means");
  ok((await p.locator(".connect-line-text").allInnerTexts()).includes("Claude hat 3 Notizen gelesen"), "German: a read, counted");
  await ctx.close();
}

await b.close();
if (failures) console.log(`${failures} failed`);
return failures;
}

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
async function settings_connections_activity() {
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
// A page's head is its back link and its title, and nothing under them: the lines that only
// explained a page (how long Activity is kept) are gone (#749).
const headAlone = async (p, title) => {
  const head = p.locator(".connect-head");
  await head.getByRole("heading", { name: title, exact: true }).waitFor();
  const back = await head.locator(".connect-back").innerText();
  return (await head.innerText()).replace(back, "").trim() === title && !(await p.innerText()).includes("30 days");
};
const line = (page, text) => pane(page).locator(".connect-line", { hasText: text });
const chip = (l) => l.locator(".connect-chip").innerText();

// The whole of Activity: days, sentences, states, reasons, items.
{
  const { ctx, page } = await open();
  await line(page, "Buy milk").waitFor();
  ok(await headAlone(pane(page), "Activity"), "Activity is its title alone: no line under it explaining how long it is kept");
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
  ok((await choices(page)).map((o) => o.replace("✓", "").trim()).join() === "All Apps,Claude,Cursor,LM Studio,Old Claude (removed)",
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
return failures;
}

let failed = 0;
for (const part of [settings_connections, settings_connections_activity]) failed += await part();
if (failed) process.exitCode = 1;
