// Long lists stay instant: a Drive folder and an address book of tens of thousands, opened,
// scrolled end to end, walked with the arrows and selected whole. Each step is timed from the
// action to the next frame drawn, with the longest frame the window held up along the way.
// Fails above a budget. Run it alone (nothing heavy beside it), after a warm-up.
//
//   URL=http://localhost:4173 node .uiverify/long-lists.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/long-lists.mjs
//   SIZES=10000,50000 BUDGET=250 …   (defaults: 50000 rows, 250 ms)
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const SIZES = (process.env.SIZES ?? "50000").split(",").map(Number);
// Which lists: all by default, or some (LISTS=notes,drive).
const LISTS = (process.env.LISTS ?? "drive,contacts,notes,reminders").split(",");
const BUDGET = Number(process.env.BUDGET ?? 250);
const URL = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName}: ${m}`); if (!p) failures++; };

/** Frames watched in the page: the longest gap between two since the last reset. */
function watchFrames() {
  // worstEver counts from the window's first frame, so an open's own long frames show.
  window.__frames = { worst: 0, worstEver: 0, last: performance.now() };
  const tick = (t) => {
    const f = window.__frames;
    f.worst = Math.max(f.worst, t - f.last);
    f.worstEver = Math.max(f.worstEver, t - f.last);
    f.last = t;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

/** Runs `act` in the page and times it to the frame after it has drawn; with the worst frame. */
async function timed(page, act, arg) {
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  await page.evaluate(() => { window.__frames.worst = 0; window.__frames.last = performance.now(); });
  const took = await page.evaluate(async ([src, a]) => {
    const t0 = performance.now();
    await (0, eval)(src)(a);
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0)));
    return performance.now() - t0;
  }, [act.toString(), arg]);
  // Whatever the action left for later (effects, observers) lands in the frames after it.
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(r, 50)))));
  const worst = await page.evaluate(() => window.__frames.worst);
  return { took, worst: Math.max(took, worst) };
}

const say = (what, n, { took, worst }) => {
  console.log(`  ${engineName} ${what} (${n.toLocaleString("en")}): ${took.toFixed(0)} ms, longest frame ${worst.toFixed(0)} ms`);
  ok(worst < BUDGET, `${what} with ${n.toLocaleString("en")} rows within ${BUDGET} ms (${worst.toFixed(0)} ms)`);
};

const b = await engine.launch({ realTime: true });

async function open(n, fixture, extra) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
  await ctx.addInitScript(extra, n);
  // Each reply in a task of its own, as Tauri's are (stub.mjs).
  await ctx.addInitScript(() => { window.__ipcTask = true; });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, [fixture]: true });
  await ctx.addInitScript(watchFrames);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); failures++; });
  await page.goto(URL, { waitUntil: "networkidle" });
  return { ctx, page };
}

/** How many rows the list says it holds (aria-setsize), and how many are in the document. */
const counted = (page, row, list) => page.evaluate(([row, list]) => ({
  said: Number(document.querySelector(row)?.getAttribute("aria-setsize") ?? NaN),
  drawn: document.querySelectorAll(`${list} > li:not(.list-skip)`).length,
}), [row, list]);
/** Whether the row matching `sel` is inside the list's box, as drawn. */
const inView = (page, sel, list) => page.evaluate(([sel, list]) => {
  const row = document.querySelector(sel)?.getBoundingClientRect();
  const box = document.querySelector(list).getBoundingClientRect();
  return !!row && row.height > 0 && row.top >= box.top - 1 && row.bottom <= box.bottom + 1;
}, [sel, list]);

for (const n of SIZES) {
  // ---- Drive: a folder of n files.
  if (LISTS.includes("drive")) {
    const { ctx, page } = await open(n, "driveFixture", (count) => {
      window.__driveExtra = Array.from({ length: count }, (_, i) => ({
        drivewsid: `FILE::bulk${i}`, parentId: null, name: `Scan ${String(i).padStart(6, "0")}`, extension: "pdf",
        kind: "FILE", size: 1000 + i, childCount: null, createdAt: 1780000000 + i, modifiedAt: 1780000000 + i, etag: null,
      }));
    });
    const t0 = Date.now();
    await openScreen(page, "Drive");
    await page.locator(".drive-rows [data-id]").first().waitFor();
    const first = Date.now() - t0;
    await page.waitForTimeout(1000);
    say("Drive: open", n, { took: first, worst: await page.evaluate(() => window.__frames.worstEver) });
    say("Drive: to the foot", n, await timed(page, () => { const l = document.querySelector(".drive-rows"); l.scrollTop = l.scrollHeight; }));
    ok(await inView(page, `.drive-rows [data-id="FILE::bulk${n - 1}"]`, ".drive-rows"), `Drive: the foot shows the last row (${n.toLocaleString("en")})`);
    say("Drive: back to the top", n, await timed(page, () => { document.querySelector(".drive-rows").scrollTop = 0; }));
    await page.locator(".drive-rows [data-id] .drive-row-hit").first().click();
    say("Drive: arrow down", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }))));
    say("Drive: End", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true, cancelable: true }))));
    ok(await page.locator(`.drive-rows [data-id="FILE::bulk${n - 1}"]`).isVisible(), `Drive: End shows the last row (${n.toLocaleString("en")})`);
    say("Drive: select all", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "a", ctrlKey: true, bubbles: true, cancelable: true }))));
    // Recently Deleted and back: the list is a new element, and it is followed as the first was.
    await page.getByRole("button", { name: "Recently Deleted" }).click();
    await page.getByText("Old notes").first().waitFor();
    await page.getByRole("button", { name: "iCloud Drive", exact: true }).first().click();
    await page.locator(".drive-rows [data-id]").first().waitFor();
    await page.evaluate(() => { const l = document.querySelector(".drive-rows"); l.scrollTop = l.scrollHeight; });
    await page.waitForTimeout(200);
    ok(await inView(page, `.drive-rows [data-id="FILE::bulk${n - 1}"]`, ".drive-rows"), "Drive: back from Recently Deleted, the foot still shows the last row");
    const drive = await counted(page, ".drive-rows > li[data-id]", ".drive-rows");
    console.log(`  Drive rows in the document: ${drive.drawn} of ${drive.said}`);
    ok(drive.said === n + 4, `Drive: every row is counted for assistive technology (${drive.said})`);
    ok(drive.drawn < 300, `Drive: only the rows near the view are drawn (${drive.drawn})`);
    ok(await page.locator(".drive-rows .drive-row.is-selected").count() >= 20, "Drive: the rows in view show as selected after select all");
    await ctx.close();
  }
  // ---- Contacts: an address book of n cards.
  if (LISTS.includes("contacts")) {
    const { ctx, page } = await open(n, "contactsFixture", (count) => {
      const first = ["Asha", "Ben", "Chen", "Dara", "Eli", "Farah", "Gus", "Hana", "Ivo", "Jun", "Kai", "Lena", "Mo", "Nia", "Omar", "Priya", "Quinn", "Rosa", "Sam", "Tara", "Uma", "Vik", "Wen", "Xia", "Yara", "Zed"];
      window.__contactsExtra = Array.from({ length: count }, (_, i) => ({
        guid: `bulk${i}`, firstName: "Pat", lastName: `${first[i % 26]} ${String(i).padStart(6, "0")}`, company: null, isCompany: false,
        birthday: null, notes: null, etag: null, methods: [{ kind: "phone", label: "mobile", value: `+1 555 ${String(i).padStart(7, "0")}` }],
      }));
    });
    const t0 = Date.now();
    await openScreen(page, "Contacts");
    await page.locator(".contact-row").first().waitFor();
    const first = Date.now() - t0;
    await page.waitForTimeout(1000);
    say("Contacts: open", n, { took: first, worst: await page.evaluate(() => window.__frames.worstEver) });
    say("Contacts: to the foot", n, await timed(page, () => { const l = document.querySelector(".contact-rows"); l.scrollTop = l.scrollHeight; }));
    // The last in the order: Zed, with the highest number of those named Zed.
    const last = 25 + 26 * Math.floor((n - 26) / 26);
    ok(await inView(page, `.contact-row[data-guid="bulk${last}"]`, ".contact-rows"), `Contacts: the foot shows the last person (${n.toLocaleString("en")})`);
    // Midway down a letter's run, that letter still heads the list (position: sticky).
    await page.evaluate(() => { const l = document.querySelector(".contact-rows"); l.scrollTop = l.scrollHeight * (12.5 / 26); });
    await page.waitForTimeout(100);
    const heading = await page.evaluate(() => {
      const box = document.querySelector(".contact-rows").getBoundingClientRect();
      const under = document.elementFromPoint(box.left + 20, box.top + 8);
      return under?.closest(".contact-letter")?.textContent ?? null;
    });
    ok(heading === "M", `Contacts: halfway down a letter its heading stays at the top (${heading})`);
    // The letters down the edge go to theirs.
    await page.locator('.contact-index button[data-letter="W"]').click();
    await page.waitForTimeout(100);
    ok(await inView(page, '.contact-letter[data-letter="W"]', ".contact-rows"), "Contacts: the index goes to its letter");
    say("Contacts: back to the top", n, await timed(page, () => { document.querySelector(".contact-rows").scrollTop = 0; }));
    await page.locator(".contact-row").first().click();
    say("Contacts: arrow down", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }))));
    say("Contacts: select all", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "a", ctrlKey: true, bubbles: true, cancelable: true }))));
    const book = await counted(page, ".contact-row", ".contact-rows");
    console.log(`  Contacts rows in the document: ${book.drawn} of ${book.said}`);
    ok(book.said === n + 4, `Contacts: every person is counted for assistive technology (${book.said})`);
    ok(book.drawn < 300, `Contacts: only the rows near the view are drawn (${book.drawn})`);
    await ctx.close();
  }
  // ---- Notes: n notes in one folder, one every six hours, under Today, Previous 7 Days and a
  // heading for each month, as Notes groups them.
  if (LISTS.includes("notes")) {
    const { ctx, page } = await open(n, "notesFixture", (count) => {
      const now = Math.floor(Date.now() / 1000);
      window.__notesExtra = Array.from({ length: count }, (_, i) => ({
        guid: `bulk${i}`, folderGuid: "f1", title: `Note ${String(i).padStart(6, "0")}`, snippet: "A line of it",
        body: null, locked: false, editable: true, pinned: false, createdAt: null, modifiedAt: now - 600 - i * 21600, etag: null,
      }));
    });
    const t0 = Date.now();
    await openScreen(page, "Notes");
    await page.locator(".note-row").first().waitFor();
    const first = Date.now() - t0;
    await page.waitForTimeout(1000);
    say("Notes: open", n, { took: first, worst: await page.evaluate(() => window.__frames.worstEver) });
    say("Notes: to the foot", n, await timed(page, () => { const l = document.querySelector(".note-rows"); l.scrollTop = l.scrollHeight; }));
    ok(await inView(page, `.note-row[data-guid="bulk${n - 1}"]`, ".note-rows"), `Notes: the foot shows the oldest note (${n.toLocaleString("en")})`);
    // Halfway, every heading drawn there sits right over its own first note. Only the list box's
    // own headings: Pinned's heading is a button over the list box (NotesView's NoteList), so its
    // next element is the whole list, whose first row drawn halfway is a long way down; it was
    // counted here and failed this every time since Pinned folds (13 Dec). Halfway is years back,
    // a heading a year (some 1,460 notes), so none may be drawn there: the list is moved on to
    // the next year's heading, found from the notes' own times, so the check never passes on none.
    await page.evaluate(() => { const l = document.querySelector(".note-rows"); l.scrollTop = l.scrollHeight / 2; });
    await page.waitForTimeout(200);
    await page.evaluate(() => {
      const l = document.querySelector(".note-rows");
      const rows = [...l.querySelectorAll(".note-row[data-guid^=bulk]")];
      const at = rows.find((r) => r.getBoundingClientRect().top >= l.getBoundingClientRect().top) ?? rows[0];
      const i = Number(at.dataset.guid.slice(4));
      const pitch = rows[1].getBoundingClientRect().top - rows[0].getBoundingClientRect().top;
      // As the fixture made them: note i, 6 hours older than note i − 1.
      const now = Math.floor(Date.now() / 1000);
      const year = new Date((now - 600 - i * 21600) * 1000).getFullYear();
      const next = Math.ceil((now - 600 - new Date(year, 0, 1).getTime() / 1000) / 21600);
      l.scrollTop += (next - i) * pitch - l.clientHeight / 2;
    });
    await page.waitForTimeout(200);
    for (let i = 0; i < 20 && (await page.locator(".note-list > .notes-section").count()) === 0; i++) {
      await page.evaluate(() => { const l = document.querySelector(".note-rows"); l.scrollTop += l.clientHeight / 2; });
      await page.waitForTimeout(100);
    }
    const tidy = await page.evaluate(() => {
      const heads = [...document.querySelectorAll(".note-list > .notes-section")];
      return heads.length > 0 && heads.every((h) => {
        const row = h.nextElementSibling?.querySelector(".note-row");
        return !!row && Math.abs(row.getBoundingClientRect().top - h.getBoundingClientRect().bottom - 2) < 1.5;
      });
    });
    ok(tidy, `Notes: each heading drawn sits over its first note (${await page.locator(".note-list > .notes-section").allInnerTexts()})`);
    say("Notes: back to the top", n, await timed(page, () => { document.querySelector(".note-rows").scrollTop = 0; }));
    // At the top, Pinned's heading sits right over the first pinned note.
    ok(await page.evaluate(() => {
      const fold = document.querySelector(".note-rows > .notes-section-fold");
      const row = document.querySelector(".note-list .note-row");
      return !!fold && !!row && fold.nextElementSibling?.contains(row) && Math.abs(row.getBoundingClientRect().top - fold.getBoundingClientRect().bottom - 2) < 1.5;
    }), "Notes: at the top, Pinned's heading sits over its first note");
    await page.locator(".note-row").first().click();
    await page.locator(".note-row").first().focus();
    say("Notes: arrow down", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }))));
    // Thirty down: the open note's row is drawn, in view, with the focus.
    for (let k = 0; k < 30; k++) await page.keyboard.press("ArrowDown");
    await page.waitForTimeout(200);
    const focused = await page.evaluate(() => document.activeElement?.closest?.(".note-row")?.getAttribute("aria-selected"));
    ok(focused === "true", "Notes: the arrows keep the open note's row in the page, with the focus");
    ok(await inView(page, '.note-row[aria-selected="true"]', ".note-rows"), "Notes: and in view");
    const notes = await page.evaluate(() => ({
      said: Number(document.querySelector(".note-row")?.getAttribute("aria-setsize") ?? NaN),
      drawn: document.querySelectorAll(".note-rows .note-row").length,
    }));
    console.log(`  Notes rows in the document: ${notes.drawn} of ${notes.said}`);
    ok(notes.said >= n, `Notes: every note is counted for assistive technology (${notes.said})`);
    ok(notes.drawn < 300, `Notes: only the rows near the view are drawn (${notes.drawn})`);
    await ctx.close();
  }
  // ---- Reminders: a list of n (a multiple of ten), a third in each of two sections and a third
  // in none, which Reminders shows last, under Others. In each ten the first has a subtask (the sixth), every seventh has notes and
  // every third a date, so rows are one, two and three lines tall.
  if (LISTS.includes("reminders")) {
    const { ctx, page } = await open(n, "remindersFixture", (count) => {
      window.__filterLists = true;
      window.__sections = [{ guid: "s1", listGuid: "l1", title: "Errands", createdAt: 1 }, { guid: "s2", listGuid: "l1", title: "At home", createdAt: 2 }];
      const now = Math.floor(Date.now() / 1000);
      // A ten is never split between sections, so a subtask is in its reminder's.
      const third = Math.ceil(count / 30) * 10;
      window.__extraReminders = Array.from({ length: count }, (_, i) => ({
        guid: `bulk${i}`, listGuid: "l1", title: `Errand ${String(i).padStart(6, "0")}`, notes: i % 7 === 0 ? "Some notes on it" : null,
        dueAt: i % 3 === 0 ? now + 86400 + i * 60 : null, allDay: false, completedAt: null, priority: 0, flagged: false,
        parentGuid: i % 10 === 5 ? `bulk${i - 5}` : null, sectionGuid: i < third ? "s1" : i < 2 * third ? "s2" : null,
        recurFrequency: null, recurInterval: null, etag: null,
      }));
    });
    // In the order shown: each ten's first, its subtask, then the other eight.
    const order = (i) => `bulk${10 * Math.floor(i / 10) + [0, 5, 1, 2, 3, 4, 6, 7, 8, 9][i % 10]}`;
    // Each section is a list of its own, and its rows say how many it holds: the first's,
    // Errands, a third of them.
    const third = Math.ceil(n / 30) * 10;
    const counts = () => page.evaluate(() => ({
      said: Number(document.querySelector('.rx-row[data-guid="bulk0"]')?.getAttribute("aria-setsize") ?? NaN),
      drawn: document.querySelectorAll(".rx-main .rx-rows > .rx-row").length,
    }));
    // What the list shows, top to bottom, is rows and headings: never space held for rows not drawn.
    const filled = () => page.evaluate(() => {
      const box = document.querySelector(".rx-main").getBoundingClientRect();
      const ys = [0.05, 0.25, 0.5, 0.75, 0.95].map((f) => box.top + 40 + (box.height - 40) * f);
      // Within a heading's margin of something drawn (space held is a screenful or more).
      const drawn = [...document.querySelectorAll(".rx-main .rx-row, .rx-main .rx-section, .rx-main .rx-head, .rx-main .rx-add, .rx-main .rx-add-section")].map((el) => el.getBoundingClientRect());
      return ys.every((y) => drawn.some((r) => r.height > 0 && r.top - 24 <= y && y <= r.bottom + 24));
    });
    // A scroll is drawn in the frame it lands in: two frames on, whatever it drew is there.
    const settled = () => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    await openScreen(page, "Reminders");
    await page.locator(".rx-list", { hasText: "Daily" }).first().waitFor();
    await page.waitForTimeout(300);
    await page.evaluate(() => { window.__frames.worstEver = 0; });
    const t0 = Date.now();
    await page.locator(".rx-list", { hasText: "Daily" }).first().click();
    await page.locator('.rx-row[data-guid="bulk0"]').waitFor({ timeout: 60000 });
    const first = Date.now() - t0;
    await page.waitForTimeout(1000);
    say("Reminders: open", n, { took: first, worst: await page.evaluate(() => window.__frames.worstEver) });
    say("Reminders: to the foot", n, await timed(page, () => { const l = document.querySelector(".rx-main"); l.scrollTop = l.scrollHeight; }));
    ok(await inView(page, `.rx-row[data-guid="${order(n - 1)}"]`, ".rx-main"), `Reminders: the foot shows the last reminder (${n.toLocaleString("en")})`);
    // Up from the foot a screen at a time, and jumps to places never drawn: rows fill the view.
    let full = await filled();
    for (let k = 0; k < 6; k++) {
      await page.evaluate(() => { document.querySelector(".rx-main").scrollTop -= 700; });
      await settled();
      full &&= await filled();
    }
    for (const f of [0.1, 0.5, 0.8]) {
      await page.evaluate((f) => { const l = document.querySelector(".rx-main"); l.scrollTop = l.scrollHeight * f; }, f);
      await settled();
      full &&= await filled();
    }
    ok(full, "Reminders: wherever the list is scrolled, rows fill the view");
    // A third of the way down, each section's heading drawn sits right over its first reminder.
    await page.evaluate(() => { const l = document.querySelector(".rx-main"); l.scrollTop = l.scrollHeight / 3; });
    await settled();
    const tidy = await page.evaluate(() => [...document.querySelectorAll(".rx-main h2.rx-section")].map((h) => {
      const row = h.nextElementSibling?.querySelector(".rx-row");
      return row ? Math.round(row.getBoundingClientRect().top - h.getBoundingClientRect().bottom) : null;
    }));
    ok(tidy.length > 0 && tidy.every((d) => d !== null && d >= 0 && d <= 8), `Reminders: each heading drawn sits over its first reminder (${tidy})`);
    say("Reminders: back to the top", n, await timed(page, () => { document.querySelector(".rx-main").scrollTop = 0; }));
    await page.locator('.rx-row[data-guid="bulk0"]').focus();
    say("Reminders: arrow down", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }))));
    // Forty more, past the rows drawn at first: the focus goes row by row, and is in view.
    for (let k = 0; k < 40; k++) await page.keyboard.press("ArrowDown");
    await settled();
    const walked = await page.evaluate(() => document.activeElement?.closest?.(".rx-row")?.dataset.guid ?? null);
    ok(walked === order(41), `Reminders: the arrows go row by row, past the rows drawn at first (${walked})`);
    ok(!!walked && await inView(page, `.rx-row[data-guid="${walked}"]`, ".rx-main"), "Reminders: and the row with the focus is in view");
    say("Reminders: End", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true, cancelable: true }))));
    const ended = await page.evaluate(() => document.activeElement?.closest?.(".rx-row")?.dataset.guid ?? null);
    // The last reminder is the last of the last section, Others: its place is its section's size
    // (the stub's own loose reminders sit there too, after the bulk ones).
    const endRow = page.locator(`.rx-row[data-guid="${ended}"]`);
    const [endPos, endSize] = ended ? [await endRow.getAttribute("aria-posinset"), await endRow.getAttribute("aria-setsize")] : [null, null];
    ok(endPos !== null && endPos === endSize, `Reminders: End goes to the last reminder (${ended}, ${endPos} of ${endSize})`);
    ok(!!ended && await inView(page, `.rx-row[data-guid="${ended}"]`, ".rx-main"), "Reminders: and shows it");
    // Its details opened, and the list scrolled to the top: its row stays in the page, open.
    await page.keyboard.press("Control+i");
    await page.locator(".rx-row.is-open").waitFor();
    await page.locator(".rx-pop.rx-detail").waitFor();
    await page.evaluate(() => { document.querySelector(".rx-main").scrollTop = 0; });
    await settled();
    ok(await page.locator(".rx-row.is-open").count() === 1, "Reminders: the open reminder's row stays in the page, scrolled away");
    // Every subtask hidden (Ctrl+Shift+E) and shown again (Ctrl+E).
    await page.locator('.rx-row[data-guid="bulk0"]').focus();
    say("Reminders: hide all subtasks", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "E", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }))));
    const folded = await counts();
    ok(folded.said === third - third / 10, `Reminders: folded away, subtasks are not rows at all (${folded.said})`);
    say("Reminders: show all subtasks", n, await timed(page, () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "e", ctrlKey: true, bubbles: true, cancelable: true }))));
    const rows = await counts();
    console.log(`  Reminders rows in the document: ${rows.drawn} of ${rows.said}`);
    ok(rows.said === third, `Reminders: every reminder in a section is counted for assistive technology (${rows.said})`);
    ok(endPos !== null && endPos === endSize, `Reminders: the last says it is the last of its section (${endPos} of ${endSize})`);
    ok(rows.drawn < 300, `Reminders: only the rows near the view are drawn (${rows.drawn})`);
    await ctx.close();
  }
}

await b.close();
process.exitCode = failures ? 1 : 0;
