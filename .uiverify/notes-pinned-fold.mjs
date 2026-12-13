// Pinned folds away under its heading (NotesView.tsx), in each folder on its own, and stays as
// it was left from one run to the next. Folded: its rows leave the windowed list (the heading is
// a line of its own, the rows below it start right under it), the arrows walk only the notes
// shown, a screen reader counts only those, the note open stays open in the editor, and focus on
// one of its rows moves to the heading rather than falling out of the list. A search shows the
// pinned notes it finds whatever the fold.
//   BASE=http://localhost:4173 ENGINE=webkit node .uiverify/notes-pinned-fold.mjs
import AxeBuilder from "@axe-core/playwright";
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1280, height: 820 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null,
  calendarFixture: false, notesFixture: true, contactsFixture: false, driveFixture: false, remindersFixture: false });
const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${m}`); if (!pass) failures++; };
const until = (fn, arg) => page.waitForFunction(fn, arg, { timeout: 8000, polling: "raf" }).then(() => true, () => false);

const fold = page.locator(".note-rows button.notes-section-fold");
const expanded = async () => (await fold.getAttribute("aria-expanded")) === "true";
const shownGuids = () => page.evaluate(() => [...document.querySelectorAll(".note-rows .note-row")].map((r) => r.dataset.guid));
const selected = () => page.evaluate(() => document.querySelector('.note-row[aria-selected="true"]')?.dataset.guid ?? null);
const folder = (name) => page.locator(".notes-folder", { hasText: new RegExp(`^${name}`) });

async function start() {
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.locator(".note-row").first().waitFor();
}
await start();

// The heading: a button with its state, named by its words.
ok(await fold.count() === 1, "Pinned's heading is a button");
ok((await fold.innerText()).trim() === "Pinned" && await expanded(), "named Pinned, and open");
ok((await shownGuids()).includes("n2"), "its note shows under it");
ok(await fold.evaluate((el) => !el.closest('[role="listbox"]')), "the fold button is outside the listbox");
ok(await page.evaluate(() => [...document.querySelectorAll(".note-rows [data-line]")].every((el) =>
  el.parentElement?.getAttribute("role") === "listbox")), "the windowed lines are direct listbox children");
const { violations } = await new AxeBuilder({ page })
  .include(".note-rows")
  .withRules(["aria-required-children", "aria-required-parent"])
  .analyze();
ok(violations.length === 0, "the notes list passes the ARIA structure audit");

// Open the pinned note, then fold Pinned with the focus on its row.
await page.locator('.note-row[data-guid="n2"]').click();
await until(() => document.querySelector('.note-row[aria-selected="true"]')?.dataset.guid === "n2");
await page.locator('.note-row[data-guid="n2"]').focus();
await fold.evaluate((el) => el.click());
await until(() => document.querySelector(".notes-section-fold")?.getAttribute("aria-expanded") === "false");
ok(!(await shownGuids()).includes("n2"), "folded, the pinned note leaves the list");
ok(await page.evaluate(() => document.querySelector(".note-rows")?.textContent.includes("UNIT 1") === false), "and nothing of it is drawn");
ok(await page.evaluate(() => document.activeElement?.classList.contains("notes-section-fold")), "focus on its row moves to the heading, still in the list");
ok(await page.evaluate(() => [...document.querySelectorAll(".ProseMirror, h1.note-title")].some((el) => el.textContent.includes("SOFTWARE TESTING METHODOLOGIES"))),
  "the pinned note stays open in the editor");
// The windowed list: the rows after it start right under the heading, with no space held for
// the rows folded away and none drawn over it.
const gap = await page.evaluate(() => {
  const head = document.querySelector(".notes-section-fold").getBoundingClientRect();
  const next = document.querySelector(".note-rows .notes-section:not(.notes-section-fold)")?.getBoundingClientRect();
  return next ? next.top - head.bottom : null;
});
ok(gap !== null && gap >= 0 && gap < 8, `the next section starts right under the heading (gap ${gap})`);
// A screen reader counts only the notes shown.
const places = await page.evaluate(() => [...document.querySelectorAll(".note-rows .note-row")].map((r) => `${r.getAttribute("aria-posinset")}/${r.getAttribute("aria-setsize")}`));
ok(JSON.stringify(places) === JSON.stringify(["1/2", "2/2"]), `the notes shown are counted 1 and 2 of 2  ${JSON.stringify(places)}`);

// The arrows walk only what is shown.
const firstUnpinned = page.locator('.note-row[data-guid="n1"]');
await firstUnpinned.focus();
await page.keyboard.press("Enter");
await until(() => document.querySelector('.note-row[aria-selected="true"]')?.dataset.guid === "n1");
await page.keyboard.press("ArrowDown");
await until(() => document.querySelector('.note-row[aria-selected="true"]')?.dataset.guid === "n3");
ok(await selected() === "n3", "↓ moves to the next note shown");
await page.keyboard.press("ArrowUp");
await until(() => document.querySelector('.note-row[aria-selected="true"]')?.dataset.guid === "n1");
await page.keyboard.press("ArrowUp");
await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
ok(await selected() === "n1", "↑ stops at the top of the notes shown, not on the pinned note folded away");

// Another folder has its own fold: open there.
await folder("Notes").click();
await until(() => document.querySelector(".notes-section-fold")?.getAttribute("aria-expanded") === "true");
ok(await expanded() && (await shownGuids()).includes("n2"), "the Notes folder keeps its own fold: Pinned open there");
await folder("All iCloud").click();
await until(() => document.querySelector(".notes-section-fold")?.getAttribute("aria-expanded") === "false");
ok(!(await expanded()), "and All iCloud is still folded");

// From one run to the next.
await start();
ok(!(await expanded()) && !(await shownGuids()).includes("n2"), "after a restart, All iCloud is still folded");
await folder("Notes").click();
await until(() => document.querySelector(".notes-section-fold")?.getAttribute("aria-expanded") === "true");
ok(await expanded(), "and the Notes folder still open");
await folder("All iCloud").click();
await until(() => document.querySelector(".notes-section-fold")?.getAttribute("aria-expanded") === "false");

// A search shows the pinned notes it finds, the fold set aside.
await page.getByLabel("Search notes").fill("unit");
await until(() => [...document.querySelectorAll(".note-row")].some((r) => r.dataset.guid === "n2"));
ok((await shownGuids()).includes("n2"), "a search finds the pinned note while Pinned is folded");
ok(await fold.count() === 0, "and its Pinned heading does not fold while searching");
await page.getByLabel("Search notes").fill("");
await until(() => document.querySelector(".notes-section-fold")?.getAttribute("aria-expanded") === "false");
ok(!(await expanded()), "out of the search, Pinned is folded again");

// Unfolded by keyboard: Space on the heading.
await fold.focus();
await page.keyboard.press("Space");
await until(() => document.querySelector(".notes-section-fold")?.getAttribute("aria-expanded") === "true");
ok(await expanded() && (await shownGuids()).includes("n2"), "Space on the heading unfolds it");

ok(errors.length === 0, `no page errors  ${errors.join(" | ")}`);
await b.close();
process.exitCode = failures ? 1 : 0;
