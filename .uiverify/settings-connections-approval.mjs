// A change an app asks to make, answered on Skykeep's own card (components/ApprovalCard.tsx):
// the exact change and every item it touches, the whole text added opened on request, "may be
// shared with others" and what can't be undone when the backend says so. For an add, Allow is
// the default and "Allow adding … for the next 30 minutes" a box left unticked — Return allows
// this one change only, never for a while. For a delete, Deny is the default and Delete red.
// Escape is Deny. A press in the first moment after the card appears is not taken. Unanswered,
// the card says by when, and at that time that it was denied. One answered in its notification
// leaves at once; the next waiting follows; asked while the person is elsewhere, it waits in
// Connections with a badge on the section until Review.
//
//   URL=http://localhost:4199 ENGINE=chromium node .uiverify/settings-connections-approval.mjs
//   URL=http://localhost:4199 ENGINE=webkit node .uiverify/settings-connections-approval.mjs
//   SHOTS=~/.cache/skykeep-screen-shots SCHEME=dark …   screenshots of each card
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

/** The card's answers take a press only after it has been up a moment (SETTLE_MS, 500 ms). */
const SETTLE = 650;

const ADD = {
  id: 41, clientId: "c1", clientName: "Claude", service: "reminders", verb: "create",
  title: "Claude wants to add a reminder to Groceries",
  items: [{ title: "Buy milk", detail: "Due 15 December", full: null }],
  shared: "Groceries may be shared with others: whatever is written there can be seen by everyone it is shared with.",
  allowForAWhile: "Allow adding to Groceries for the next 30 minutes",
};
const DELETE = {
  id: 42, clientId: "c1", clientName: "Claude", service: "reminders", verb: "delete",
  title: "Claude wants to delete a reminder",
  items: [{ title: "Pay rent", detail: "Home · Due 1 January", full: null }],
  consequence: "Reminders has no Recently Deleted. Once this syncs, it can't be brought back.",
};
const NOTE = {
  id: 43, clientId: "c1", clientName: "Claude", service: "notes", verb: "create",
  title: "Claude wants to add a note to Notes",
  items: [{ title: "Trip plan", detail: "adds 1,240 characters", full: "Day 1: fly to Kochi.\nDay 2: houseboat on the backwaters.\nDay 3: tea gardens in Munnar." }],
  allowForAWhile: "Allow adding to Notes for the next 30 minutes",
};
const BULK = {
  id: 44, clientId: "c1", clientName: "Claude", service: "reminders", verb: "complete",
  title: "Claude wants to complete 7 reminders",
  items: ["Eggs", "Bread", "Milk", "Coffee", "Rice", "Lentils", "Oranges"].map((title) => ({ title, detail: "Groceries", full: null })),
};

async function open({ waiting = [], focused = true } = {}) {
  const ctx = await b.newContext({ viewport: { width: 1180, height: 820 }, colorScheme: SCHEME });
  await ctx.addInitScript(seedConnections, { apps: "three", waiting });
  // A window out of focus: what asks then waits in Connections rather than coming up over it.
  if (!focused) await ctx.addInitScript(() => { document.hasFocus = () => false; });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openSettings(page);
  return { ctx, page };
}
const card = (page) => page.getByRole("alertdialog");
const decisions = (page) => page.evaluate(() => window.__decisions ?? []);
const ask = (page, view) => page.evaluate((v) => window.__connAsk({ ...v, createdAt: Math.floor(Date.now() / 1000), expiresAt: Math.floor(Date.now() / 1000) + (v.expiresIn ?? 180) }), view);
const focusedText = (page) => page.evaluate(() => document.activeElement?.textContent ?? "");

// An add, asked while the person is here: the card, Allow the default, the box unticked.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, ADD);
  await card(page).waitFor();
  const text = await card(page).innerText();
  ok(text.includes("Claude wants to add a reminder to Groceries"), "the card names the exact change");
  ok(text.includes("Buy milk") && text.includes("Due 15 December"), "and every item it touches");
  ok(text.includes("Groceries may be shared with others: whatever is written there can be seen by everyone it is shared with."), "and that the place may be shared with others");
  ok(/If you don't answer by \d{1,2}:\d{2}/.test(text), "it says by when, as a time — no ticking clock");
  ok((await focusedText(page)) === "Allow", "an add: Allow is the default");
  const box = card(page).getByRole("checkbox", { name: "Allow adding to Groceries for the next 30 minutes" });
  ok(!(await box.isChecked()), "and adding for the next 30 minutes is a box left unticked");
  // A key meant for what was under it, the moment the card appeared, answers nothing.
  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  ok((await decisions(page)).length === 0 && (await card(page).isVisible()), "a press the moment it appears is not taken");
  await shot(page, "card-add");
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Enter");
  await card(page).waitFor({ state: "detached" });
  const [d] = await decisions(page);
  ok(d?.id === 41 && d.allow === true && d.forAWhile === false, "Return allows this change only, never adds for a while");
  await ctx.close();
}

// The box ticked: Allow with it. Escape: Deny.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, ADD);
  await card(page).waitFor();
  await page.waitForTimeout(SETTLE);
  await card(page).getByRole("checkbox").check();
  await card(page).getByRole("button", { name: "Allow", exact: true }).click();
  await card(page).waitFor({ state: "detached" });
  ok((await decisions(page))[0]?.forAWhile === true, "ticked, Allow allows adds there for the next 30 minutes");
  await ask(page, { ...ADD, id: 45 });
  await card(page).waitFor();
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Escape");
  await card(page).waitFor({ state: "detached" });
  const last = (await decisions(page)).at(-1);
  ok(last?.id === 45 && last.allow === false, "Escape is Deny");
  await ctx.close();
}

// A delete: Deny the default, Delete red, what can't be undone said.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, DELETE);
  await card(page).waitFor();
  ok((await focusedText(page)) === "Deny", "a delete: Deny is the default");
  const del = card(page).getByRole("button", { name: "Delete", exact: true });
  ok((await del.getAttribute("class")).includes("danger") && !(await del.getAttribute("class")).includes("primary"), "Delete is red and never the default");
  ok((await card(page).innerText()).includes("Reminders has no Recently Deleted. Once this syncs, it can't be brought back."), "what can't be brought back is said");
  ok((await card(page).getByRole("checkbox").count()) === 0, "a delete offers nothing for a while");
  await shot(page, "card-delete");
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Enter");
  await card(page).waitFor({ state: "detached" });
  ok((await decisions(page))[0]?.allow === false, "Return denies a delete");
  await ctx.close();
}

// The whole text a note would get, opened up; a bulk change's items all listed on request.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, NOTE);
  await card(page).waitFor();
  await card(page).getByRole("button", { name: "Show Full Text" }).click();
  const full = card(page).locator(".connect-card-full");
  ok((await full.innerText()).includes("Day 3: tea gardens in Munnar."), "the whole text added, never only its start");
  ok((await card(page).getByRole("button", { name: "Hide Full Text" }).getAttribute("aria-expanded")) === "true", "its button says it is open");
  await shot(page, "card-note");
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Escape");
  await card(page).waitFor({ state: "detached" });
  await ask(page, BULK);
  await card(page).waitFor();
  ok((await card(page).locator(".connect-card-items li").count()) === 5 && (await card(page).getByRole("button", { name: "and 2 more" }).isVisible()), "a bulk change: the first five, and how many more");
  await card(page).getByRole("button", { name: "and 2 more" }).click();
  ok((await card(page).locator(".connect-card-items li").count()) === 7, "all seven on request, one decision for them all");
  await shot(page, "card-bulk");
  await ctx.close();
}

// No answer in time: the card says it was denied; OK puts it away.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, { ...ADD, id: 46, expiresIn: 2 });
  await card(page).waitFor();
  await card(page).getByText("No answer in time, so it was denied. Nothing changed.").waitFor({ timeout: 5000 });
  ok((await card(page).getByRole("button", { name: "Allow", exact: true }).count()) === 0, "out of time: no answer is offered any more");
  ok((await focusedText(page)) === "OK", "and OK has the focus");
  await shot(page, "card-expired");
  await card(page).getByRole("button", { name: "OK" }).click();
  await card(page).waitFor({ state: "detached" });
  ok((await decisions(page)).length === 0, "nothing was answered for the person");
  await ctx.close();
}

// Answered in its notification (or withdrawn by the app): the card goes at once.
// Then the next waiting follows an answer, oldest first.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, ADD);
  await card(page).waitFor();
  await page.evaluate(() => window.__connExpire(41));
  await card(page).waitFor({ state: "detached", timeout: 3000 });
  ok(true, "answered elsewhere, the card goes");
  await ask(page, { ...ADD, id: 47, title: "Claude wants to add a reminder to Errands" });
  await card(page).waitFor();
  await page.evaluate(() => window.__connAsk({ id: 48, clientId: "c1", clientName: "Claude", service: "notes", verb: "create", title: "Claude wants to add a note to Notes", items: [{ title: "Packing list", detail: null, full: null }] }));
  ok((await card(page).innerText()).includes("Errands"), "one card at a time, the first asked");
  await page.waitForTimeout(SETTLE);
  await card(page).getByRole("button", { name: "Deny" }).click();
  await page.waitForFunction(() => document.querySelector('[role="alertdialog"]')?.textContent?.includes("Claude wants to add a note to Notes"));
  ok(true, "answered, the next one waiting follows");
  await page.waitForTimeout(SETTLE);
  await card(page).getByRole("button", { name: "Allow", exact: true }).click();
  await card(page).waitFor({ state: "detached" });
  ok((await decisions(page)).map((d) => d.id).join() === "47,48", "each answered on its own card");
  await ctx.close();
}

// An answer the backend can't take (the change stopped waiting a moment before): said plainly
// on the card, which stays to be read.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, ADD);
  await card(page).waitFor();
  await page.evaluate(() => { window.__decideFails = "This request is no longer waiting: it was answered, it timed out, or the AI app stopped it."; });
  await page.waitForTimeout(SETTLE);
  await card(page).getByRole("button", { name: "Allow", exact: true }).click();
  await card(page).getByText("This request is no longer waiting: it was answered, it timed out, or the app stopped it.").waitFor({ timeout: 3000 });
  ok((await card(page).getByRole("alert").count()) === 1, "an answer the backend can't take says why, in the reader's words");
  await ctx.close();
}

// Withdrawn without a word on the card (the backend no longer lists it): the card goes.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, ADD);
  await card(page).waitFor();
  await page.evaluate(() => { window.__approvalRows.splice(0); window.__emit("quince://connections-changed", null); });
  await card(page).waitFor({ state: "detached", timeout: 3000 });
  ok((await decisions(page)).length === 0, "a change the backend no longer lists takes its card down, unanswered");
  await ctx.close();
}

// Asked while the person is elsewhere: it waits in Connections, the section badged; Review shows it.
{
  const { ctx, page } = await open({ focused: false });
  await page.waitForTimeout(300);
  await ask(page, DELETE);
  await page.locator(".prefs-badge").waitFor();
  ok((await card(page).count()) === 0, "a window in the background doesn't put a card over what someone comes back to");
  ok((await page.locator(".prefs-badge").innerText()) === "1", "the section shows one waiting, in the red capsule");
  const tab = page.getByRole("tab", { name: "Connections", exact: true });
  ok((await tab.count()) === 1 && (await tab.getAttribute("aria-describedby")) === "connections-waiting", "the tab keeps its name");
  ok((await page.locator("#connections-waiting").textContent()) === "1 change waiting for you", "and is described by what waits");
  await openPane(page, "Connections");
  const group = page.locator("#pane-connections").getByRole("region", { name: "Waiting for You" });
  await group.waitFor();
  ok((await group.innerText()).includes("Claude wants to delete a reminder"), "Waiting for You lists it");
  ok((await page.locator('#pane-connections .connect-row', { hasText: "Claude" }).innerText()).includes("Waiting for you"), "and its app's row says so");
  await shot(page, "waiting");
  await group.getByRole("button", { name: "Review" }).click();
  await card(page).waitFor();
  ok((await card(page).innerText()).includes("Claude wants to delete a reminder"), "Review brings up its card");
  await ctx.close();
}

// The window opened with changes waiting (a notification's Review): the oldest comes up at once;
// a Review for a later one shows that one.
{
  const { ctx, page } = await open({ waiting: [DELETE, { ...ADD, id: 49 }] });
  await card(page).waitFor({ timeout: 5000 });
  ok((await card(page).innerText()).includes("Claude wants to delete a reminder"), "opened with changes waiting, the oldest is shown");
  await page.evaluate(() => window.__emit("quince://connections-review", { id: 49 }));
  await page.waitForFunction(() => document.querySelector('[role="alertdialog"]')?.textContent?.includes("Claude wants to add a reminder to Groceries"));
  ok(true, "a notification's Review shows its own change");
  await ctx.close();
}

await b.close();
if (failures) console.log(`${failures} failed`);
process.exitCode = failures ? 1 : 0;
