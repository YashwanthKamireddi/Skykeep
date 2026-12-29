// A change an app asks to make, answered on Skykeep's own card (components/ApprovalCard.tsx):
// the exact change and every item it touches, the whole text added opened on request, "may be
// shared with others" and what can't be undone when the backend says so. For an add, Allow is
// the default and "Allow adding … for the next 30 minutes" a box left unticked — Return allows
// this one change only, never for a while. For a delete, Deny is the default and Delete red.
// Escape is Deny. A press in the first moment after the card appears is not taken. Unanswered,
// the card says by when, and at that time that it was denied. One answered in its notification
// leaves at once; the next waiting follows; asked while the person is elsewhere, it waits in
// Connections with a badge on the section until Review. Every sentence on it is said from the
// broker's parts (quince-connect words.rs) in the reader's language: why a change asks after
// the app read what someone else wrote, and the whole card in German.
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

// Each card as the broker sends it: its sentences in English, for the AI app and the
// notification, and in parts, which the card says.
const sharedEn = (place) => `${place} may be shared with others: whatever is written there can be seen by everyone it is shared with.`;
const adding = (place, title, extra = {}) => ({
  title: `Claude wants to add a reminder to ${place}`,
  action: { act: "reminderAdd", service: "reminders", verb: "create", count: 1, title, place },
  items: [{ title, detail: "Due 2026-12-15", about: { key: "due", at: Date.UTC(2026, 11, 15) / 1000, allDay: true }, full: null }],
  shared: sharedEn(place), sharedIn: { places: [place] },
  allowForAWhile: `Allow adding to ${place} for the next 30 minutes`, allowFor: { place, minutes: 30 },
  ...extra,
});
const ADD = { id: 41, clientId: "c1", clientName: "Claude", service: "reminders", verb: "create", ...adding("Groceries", "Buy milk") };
// A card with no parts for its change (one kept by an older Skykeep), said as it was said.
const DELETE = {
  id: 42, clientId: "c1", clientName: "Claude", service: "reminders", verb: "delete",
  title: "Claude wants to delete a reminder", action: null,
  items: [{ title: "Pay rent", detail: "Home · Due 1 January", about: null, full: null }],
  consequence: "This can be undone in Activity for 30 days.", consequenceKey: "undoInActivity",
};
// An update: each field from what it is to what it will be.
const UPDATE = {
  id: 51, clientId: "c1", clientName: "Claude", service: "reminders", verb: "edit",
  title: "Claude wants to change the reminder “Buy milk”",
  action: { act: "reminderUpdate", service: "reminders", verb: "edit", count: 1, title: "Buy milk" },
  items: [{ title: "Buy milk", detail: "title: “Buy milk” → “Buy oat milk”; due: 2026-12-15 → none", full: null, about: { key: "changes", changes: [
    { field: "title", from: { key: "text", text: "Buy milk" }, to: { key: "text", text: "Buy oat milk" } },
    { field: "due", from: { key: "day", at: Date.UTC(2026, 11, 15) / 1000, allDay: true }, to: { key: "none" } },
    { field: "priority", from: { key: "priority", level: "none" }, to: { key: "priority", level: "high" } },
  ] } }],
};
const NOTE = {
  id: 43, clientId: "c1", clientName: "Claude", service: "notes", verb: "create",
  title: "Claude wants to add a note to Notes",
  action: { act: "noteAdd", service: "notes", verb: "create", count: 1, title: "Trip plan", place: "Notes" },
  items: [{ title: "Trip plan", detail: "adds 1,240 characters", about: { key: "adds", characters: 1240 },
    full: "Day 1: fly to Kochi.\nDay 2: houseboat on the backwaters.\nDay 3: tea gardens in Munnar." }],
  shared: sharedEn("Notes"), sharedIn: { places: ["Notes"] },
  allowForAWhile: "Allow adding to Notes for the next 30 minutes", allowFor: { place: "Notes", minutes: 30 },
};
const BULK = {
  id: 44, clientId: "c1", clientName: "Claude", service: "reminders", verb: "complete",
  title: "Claude wants to complete 7 reminders",
  action: { act: "reminderComplete", service: "reminders", verb: "complete", count: 7 },
  items: ["Eggs", "Bread", "Milk", "Coffee", "Rice", "Lentils", "Oranges"].map((title) => ({ title, detail: "Groceries", about: { key: "inList", place: "Groceries" }, full: null })),
  shared: sharedEn("Groceries"), sharedIn: { places: ["Groceries"] },
};
// An addition to a note, after the app read a note someone shares: it asks, and says why; the
// note is where it writes, named in quotes; nothing is offered for a while.
const OTHERS = {
  id: 50, clientId: "c1", clientName: "Claude", service: "notes", verb: "edit",
  title: "Claude wants to add to the note “Trip plan”",
  action: { act: "noteAppend", service: "notes", verb: "edit", count: 1, title: "Trip plan" },
  items: [{ title: "Trip plan", detail: "adds 12 characters", about: { key: "adds", characters: 12 }, full: "Day 4: Kochi" }],
  why: "Claude read “Shopping with Asha”, a note Asha shared with you. Text someone else wrote could steer Claude. Allow this change?",
  others: { from: "noteShared", title: "Shopping with Asha", owner: "Asha" },
  shared: "“Trip plan” may be shared with others: whatever is written there can be seen by everyone it is shared with.",
  sharedIn: { places: ["Trip plan"], note: true },
};

async function open({ waiting = [], focused = true, locale, before } = {}) {
  const ctx = await b.newContext({ viewport: { width: 1180, height: 820 }, colorScheme: SCHEME, ...(locale ? { locale } : {}) });
  await ctx.addInitScript(seedConnections, { apps: "three", waiting });
  if (before) await ctx.addInitScript(before);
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
  // The page's time stands still from before the card: "the moment it appears" on any machine.
  await page.clock.pauseAt(await page.evaluate(() => Date.now() + 1000));
  await ask(page, ADD);
  await card(page).waitFor();
  const text = await card(page).innerText();
  ok(text.includes("Claude wants to add a reminder to Groceries"), "the card names the exact change");
  ok(text.includes("Buy milk") && text.includes("Due Dec 15, 2026"), "and every item it touches, a day's due date on its own day");
  ok(text.includes("Groceries may be shared with others: whatever is written there can be seen by everyone it is shared with."), "and that the place may be shared with others");
  ok(/If you don't answer by \d{1,2}:\d{2}/.test(text), "it says by when, as a time — no ticking clock");
  ok((await focusedText(page)) === "Allow", "an add: Allow is the default");
  const box = card(page).getByRole("checkbox", { name: "Allow adding to Groceries for the next 30 minutes" });
  ok(!(await box.isChecked()), "and adding for the next 30 minutes is a box left unticked");
  // A key meant for what was under it, the moment the card appeared, answers nothing.
  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  ok((await decisions(page)).length === 0 && (await card(page).isVisible()), "a press the moment it appears is not taken");
  await page.clock.resume();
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
  ok((await card(page).innerText()).includes("You can undo this in Activity for 30 days."), "whether it can be brought back is said");
  ok((await card(page).getByRole("checkbox").count()) === 0, "a delete offers nothing for a while");
  await shot(page, "card-delete");
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Enter");
  await card(page).waitFor({ state: "detached" });
  ok((await decisions(page))[0]?.allow === false, "Return denies a delete");
  await ctx.close();
}

// An update: every field it changes, from what it is to what it will be.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, UPDATE);
  await card(page).waitFor();
  const lines = await card(page).locator(".connect-card-detail").allInnerTexts();
  ok(lines.join("|") === "Title: “Buy milk” → “Buy oat milk”|Due: Dec 15, 2026 → None|Priority: None → High", `an update says each field, old and new (${lines.join("|")})`);
  await shot(page, "card-update");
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
  ok((await card(page).innerText()).includes("Adds 1,240 characters"), "and how much text it adds");
  ok((await card(page).getByRole("button", { name: "Hide Full Text" }).getAttribute("aria-expanded")) === "true", "its button says it is open");
  await shot(page, "card-note");
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Escape");
  await card(page).waitFor({ state: "detached" });
  await ask(page, BULK);
  await card(page).waitFor();
  ok((await card(page).getByRole("heading").innerText()) === "Claude wants to complete 7 reminders", "a bulk change says how many");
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
  await ask(page, { ...ADD, id: 47, ...adding("Errands", "Buy milk") });
  await card(page).waitFor();
  await page.evaluate(() => window.__connAsk({ id: 48, clientId: "c1", clientName: "Claude", service: "notes", verb: "create", title: "Claude wants to add a note to Notes",
    action: { act: "noteAdd", service: "notes", verb: "create", count: 1, title: "Packing list", place: "Notes" }, items: [{ title: "Packing list", detail: null, about: null, full: null }] }));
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

// Having read what someone else wrote: the card says what and whose, the note it writes to is
// named in quotes, and nothing is offered for a while.
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  await ask(page, OTHERS);
  await card(page).waitFor();
  const text = await card(page).innerText();
  ok((await card(page).getByRole("heading").innerText()) === "Claude wants to add to the note “Trip plan”", "the change, the note named in quotes");
  ok(text.includes("Claude read “Shopping with Asha”, a note Asha shared with you. Text someone else wrote could steer Claude. Allow this change?"),
    "why it asks: what it read, and whose");
  ok(text.includes("The note “Trip plan” may be shared with others: whatever is written there can be seen by everyone it is shared with."), "and that the note may be shared");
  ok(text.includes("Adds 12 characters"), "and how much it adds");
  ok((await card(page).getByRole("checkbox").count()) === 0, "after reading others' text, nothing for a while");
  await shot(page, "card-others");
  await ctx.close();
}

// A place the library knows is shared says whom it reaches (quince-core sharing.rs): a list
// shared with 2 people, a note open to anyone with its link, a calendar shared with people Apple
// didn't count — and in German, one person.
const KNOWN = [
  {
    view: { ...ADD, id: 61, ...adding("Groceries", "Buy milk", {
      shared: "Groceries is shared with 2 people: whatever is written there can be seen by all of them.",
      sharedIn: { places: ["Groceries"], reach: { key: "people", count: 2 } },
    }) },
    en: "Groceries is shared with 2 people: whatever is written there can be seen by all of them.",
  },
  {
    view: { ...OTHERS, id: 62, why: null, others: null,
      shared: "“Trip plan” is published: anyone with its link can see whatever is written there.",
      sharedIn: { places: ["Trip plan"], note: true, reach: { key: "public" } } },
    en: "The note “Trip plan” is published: anyone with its link can see whatever is written there.",
  },
  {
    view: { id: 63, clientId: "c1", clientName: "Claude", service: "calendar", verb: "create",
      title: "Claude wants to add an event to Family",
      action: { act: "eventAdd", service: "calendar", verb: "create", count: 1, title: "Dinner", place: "Family" },
      items: [{ title: "Dinner", detail: null, about: null, full: null }],
      shared: "Family is shared with others: whatever is written there can be seen by everyone it is shared with.",
      sharedIn: { places: ["Family"], reach: { key: "people", count: null } } },
    en: "Family is shared with others: whatever is written there can be seen by everyone it is shared with.",
  },
];
{
  const { ctx, page } = await open();
  await page.waitForTimeout(300);
  for (const { view, en } of KNOWN) {
    await ask(page, view);
    await card(page).waitFor();
    const text = await card(page).innerText();
    ok(text.includes(en), `whom it reaches: ${en}`);
    ok(!text.includes("may be shared"), "and not \"may be shared\" where it is known");
    await page.waitForTimeout(SETTLE);
    await page.keyboard.press("Escape");
    await card(page).waitFor({ state: "detached" });
  }
  await ctx.close();
}
{
  const { ctx, page } = await open({ locale: "de-DE", before: () => localStorage.setItem("quince.language", "de") });
  await page.waitForTimeout(300);
  await ask(page, { ...KNOWN[0].view, sharedIn: { places: ["Groceries"], reach: { key: "people", count: 1 } } });
  await card(page).waitFor();
  ok((await card(page).innerText()).includes("Groceries ist mit 1 Person geteilt: Was dort steht, sieht diese Person."), "German: shared with one person");
  await ctx.close();
}

// In German, every sentence on the card is German: the change, its due date, where it may be
// shared, the offer for a while, why it asks, and the answers. Answered, its line in Activity is
// German too.
{
  const { ctx, page } = await open({ locale: "de-DE", before: () => localStorage.setItem("quince.language", "de") });
  await page.waitForTimeout(300);
  await ask(page, ADD);
  await card(page).waitFor();
  const text = await card(page).innerText();
  ok((await card(page).getByRole("heading").innerText()) === "Claude möchte eine Erinnerung zu Groceries hinzufügen", "German: the change");
  ok(text.includes("Fällig am 15.12.2026"), "German: its due date, written as German writes it");
  ok(text.includes("Groceries ist vielleicht mit anderen geteilt: Was dort steht, sehen alle, mit denen es geteilt ist."), "German: where it may be shared");
  ok((await card(page).getByRole("checkbox", { name: "Hinzufügen zu Groceries für die nächsten 30 Minuten erlauben" }).count()) === 1, "German: the offer for a while");
  ok(!/[A-Za-z]+ (wants|may be|Allow adding)/.test(text), "no English sentence on it");
  await shot(page, "card-german");
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Escape");
  await card(page).waitFor({ state: "detached" });
  await ask(page, OTHERS);
  await card(page).waitFor();
  const why = await card(page).innerText();
  ok((await card(page).getByRole("heading").innerText()) === "Claude möchte etwas zur Notiz „Trip plan“ hinzufügen", "German: an addition to a note, in German quotes");
  ok(why.includes("Claude hat Folgendes gelesen: „Shopping with Asha“, eine Notiz, die Asha mit dir geteilt hat. Text, den jemand anderes geschrieben hat, könnte Claude lenken. Diese Änderung erlauben?"),
    "German: why it asks");
  ok(why.includes("Die Notiz „Trip plan“ ist vielleicht mit anderen geteilt"), "German: the note that may be shared");
  ok(why.includes("Fügt 12 Zeichen hinzu"), "German: how much it adds");
  await page.waitForTimeout(SETTLE);
  await page.keyboard.press("Escape");
  await card(page).waitFor({ state: "detached" });
  await page.getByRole("tab", { name: "Verbindungen", exact: true }).click();
  const recent = page.locator("#pane-connections .connect-line-text");
  // Activity is read again a moment after the broker says it changed (connections.ts `coalesced`).
  await page.waitForFunction(() => document.querySelector("#pane-connections .connect-line-text")?.textContent?.includes("Trip plan"), null, { timeout: 3000 }).catch(() => {});
  ok((await recent.first().innerText()) === "Claude wollte etwas zur Notiz „Trip plan“ hinzufügen", "German: the line it left in Activity");
  await ctx.close();
}

await b.close();
if (failures) console.log(`${failures} failed`);
process.exitCode = failures ? 1 : 0;
