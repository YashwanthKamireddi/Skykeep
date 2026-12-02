// Settings › Open Items (#369): Double-Click, Single-Click, or Automatic, following the desktop
// (File Explorer's "Single-click to open an item", Plasma's "Clicking files or folders").
//   - Double-Click (the default): a click selects, a double-click opens, and the pointer over a
//     Drive row, a Drive tile or a photo is the arrow, as in Finder and Photos.
//   - Single-Click: a plain click opens (a folder goes in, a file downloads, a photo opens),
//     Ctrl- and Shift-clicks still select, a habitual double-click opens once (never the row
//     under the second click, nor a zoom of the photo just opened), and the pointer is the hand.
//   - The keys are the same in both: arrows select, Return opens.
//   - Automatic is offered only where the desktop has the setting, and follows it live (asked
//     again when a window is focused); a choice made in one window reaches every other.
//
//   URL=http://localhost:4173 node .uiverify/open-items.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/open-items.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openPane, openScreen, openSettings } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

async function fresh({ mode = null, system = null, grid = false } = {}) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, driveFixture: true });
  await ctx.addInitScript(({ mode, system, grid }) => {
    window.__singleClick = system;
    if (!sessionStorage.getItem("__seeded")) {
      sessionStorage.setItem("__seeded", "1");
      if (mode) localStorage.setItem("skykeep.openWith", mode);
      if (grid) localStorage.setItem("quince.drive.view", "grid");
    }
  }, { mode, system, grid });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  return { ctx, page };
}
const cursor = (loc) => loc.evaluate((el) => getComputedStyle(el).cursor);
const row = (page, name) => page.locator(".drive-row:not(.drive-head) > .drive-row-hit", { hasText: name }).first();
const depth = (page) => page.locator(".pane-title .crumbs .crumb").count();
const chosen = (page) => page.locator('.drive-row-hit[aria-pressed="true"] .drive-name').allInnerTexts();
const downloads = (page) => page.evaluate(() => (window.__singleDownloads ?? []).length);
const viewer = (page) => page.locator(".px-viewer").count();
const tile = (page, n) => page.locator(".px-scroll .px-tile").nth(n);
const picked = (page) => page.locator('.px-scroll .px-tile[aria-selected="true"]').count();
const settle = (page, ms = 250) => page.waitForTimeout(ms);
// Escape closes the photo (a zoomed one first fits it, then closes).
async function closeViewer(page) {
  for (let i = 0; i < 3 && (await viewer(page)); i++) {
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => !document.querySelector(".px-viewer"), null, { timeout: 2000 }).catch(() => {});
  }
  await settle(page, 300);
}
async function drive(page) {
  await openScreen(page, "Drive");
  await page.waitForSelector(".drive-row-hit");
  await settle(page, 300);
}
async function photos(page) {
  await openScreen(page, "Photos");
  await page.locator(".px-scroll .px-tile").first().waitFor();
  await settle(page, 400);
}

// ---- Double-Click, the default: the arrow, a click selects, a double-click opens.
{
  const { ctx, page } = await fresh();
  ok((await page.evaluate(() => document.documentElement.dataset.click)) === undefined, "nothing marked on the root by default");
  await drive(page);
  ok((await cursor(row(page, "Downloads"))) === "default", `Drive: the arrow over a row (${await cursor(row(page, "Downloads"))})`);
  ok((await cursor(row(page, "Semester Plan"))) === "default", "Drive: the arrow over a file's row");
  ok((await cursor(page.locator(".drive-head .drive-row-hit"))) === "default", "Drive: the arrow over the headings' strip");
  const d0 = await depth(page);
  await row(page, "Downloads").click();
  await settle(page);
  ok((await depth(page)) === d0 && JSON.stringify(await chosen(page)) === '["Downloads"]', "Drive: a click selects a folder and stays");
  await row(page, "Semester Plan").click();
  await settle(page);
  ok((await downloads(page)) === 0, "Drive: a click on a file downloads nothing");
  await row(page, "Downloads").dblclick();
  await settle(page, 500);
  ok((await depth(page)) === d0 + 1, `Drive: a double-click goes into the folder (${d0} → ${await depth(page)})`);
  await photos(page);
  ok((await cursor(tile(page, 1))) === "default", `Photos: the arrow over a photo (${await cursor(tile(page, 1))})`);
  await tile(page, 1).click();
  await settle(page, 400);
  ok((await viewer(page)) === 0 && (await picked(page)) === 1, "Photos: a click selects the photo, nothing opens");
  await tile(page, 1).dblclick();
  await settle(page, 700);
  ok((await viewer(page)) === 1, "Photos: a double-click opens it");
  await closeViewer(page);
  await ctx.close();
}

// ---- Drive's Grid in Double-Click: the arrow over a tile.
{
  const { ctx, page } = await fresh({ grid: true });
  await drive(page);
  ok((await page.locator(".drive-rows.is-grid").count()) === 1, "Drive shows Grid");
  ok((await cursor(row(page, "Downloads"))) === "default", "Drive Grid: the arrow over a tile");
  await ctx.close();
}

// ---- Settings: with no desktop setting, Single-Click and Double-Click only; the choice reaches
//      every window at once.
{
  const { ctx, page } = await fresh();
  await openSettings(page);
  await openPane(page, "General");
  const group = page.getByRole("group", { name: "Open Items" });
  const names = await group.getByRole("button").allInnerTexts();
  ok(JSON.stringify(names) === '["Single-Click","Double-Click"]', `no Automatic without a desktop setting ${JSON.stringify(names)}`);
  ok((await group.getByRole("button", { name: "Double-Click" }).getAttribute("aria-pressed")) === "true", "Double-Click is chosen");
  const other = await ctx.newPage();
  await other.goto(`${BASE}/?app=drivews`, { waitUntil: "networkidle" });
  await other.waitForSelector(".drive-row-hit");
  await settle(other, 300);
  ok((await cursor(row(other, "Downloads"))) === "default", "another window: the arrow");
  await group.getByRole("button", { name: "Single-Click" }).click();
  await settle(page, 300);
  ok((await page.locator(".settings-row", { hasText: "Open Items" }).locator(".settings-hint").innerText()).includes("one click opens"), "the hint says what one click does");
  ok((await other.evaluate(() => document.documentElement.dataset.click)) === "single", "the other window follows at once");
  ok((await cursor(row(other, "Downloads"))) === "pointer", "and draws the hand over its rows");
  await group.getByRole("button", { name: "Double-Click" }).click();
  await settle(page, 300);
  ok((await cursor(row(other, "Downloads"))) === "default", "and the arrow again with Double-Click");
  await ctx.close();
}

// ---- Single-Click in Drive.
{
  const { ctx, page } = await fresh({ mode: "single" });
  ok((await page.evaluate(() => document.documentElement.dataset.click)) === "single", "Single-Click is marked before the first paint");
  await drive(page);
  ok((await cursor(row(page, "Downloads"))) === "pointer", `Drive: the hand over a row (${await cursor(row(page, "Downloads"))})`);
  ok((await cursor(row(page, "Semester Plan"))) === "pointer", "Drive: the hand over a file's row");
  ok((await cursor(page.locator(".drive-head .drive-row-hit"))) === "default", "Drive: never over the headings' strip");
  // Ctrl and Shift select, and open nothing.
  const d0 = await depth(page);
  await row(page, "Downloads").click({ modifiers: ["Control"] });
  await row(page, "Semester Plan").click({ modifiers: ["Control"] });
  await settle(page);
  ok((await depth(page)) === d0 && (await downloads(page)) === 0 && (await chosen(page)).length === 2, `Ctrl-click selects, opening nothing ${JSON.stringify(await chosen(page))}`);
  await row(page, "Keynote").click({ modifiers: ["Shift"] });
  await settle(page);
  ok((await depth(page)) === d0 && (await downloads(page)) === 0 && (await chosen(page)).length >= 2, `Shift-click takes a run, opening nothing ${JSON.stringify(await chosen(page))}`);
  // The keys: arrows select, Return opens.
  await page.keyboard.press("Home");
  await settle(page);
  ok((await depth(page)) === d0 && (await chosen(page)).length === 1, "Home selects the first row, opening nothing");
  // A file: one click downloads it, once.
  await row(page, "Semester Plan").click();
  await settle(page, 400);
  ok((await downloads(page)) === 1 && (await depth(page)) === d0, `one click downloads a file, once (${await downloads(page)})`);
  // A folder: one click goes in.
  await row(page, "Downloads").click();
  await settle(page, 500);
  ok((await depth(page)) === d0 + 1, `one click goes into a folder (${d0} → ${await depth(page)})`);
  await page.keyboard.press("Control+ArrowUp");
  await settle(page, 500);
  ok((await depth(page)) === d0, "Ctrl-Up comes back out");
  // A habitual double-click opens once: its second click lands on whatever row of the folder
  // just opened is under the pointer (here every one a folder) and must not open that too.
  await page.evaluate(() => {
    const f = (id, name) => ({ drivewsid: `FOLDER::${id}`, parentId: "FOLDER::a", name, extension: null, kind: "FOLDER",
      size: null, childCount: 0, createdAt: 1, modifiedAt: 1, etag: null });
    window.__driveIn = { "FOLDER::a": [f("w", "Archive"), f("x", "Bills"), f("y", "Cards"), f("z", "Drafts"), f("v", "Extras")] };
  });
  await row(page, "Downloads").dblclick();
  await settle(page, 800);
  const names = await page.locator(".drive-name").allInnerTexts();
  ok((await depth(page)) === d0 + 1 && names.includes("Archive"), `a double-click goes into the folder once, not on into the next (${d0} → ${await depth(page)})`);
  await page.keyboard.press("Control+ArrowUp");
  await settle(page, 500);
  await row(page, "Semester Plan").dblclick();
  await settle(page, 400);
  ok((await downloads(page)) === 2, `a double-click on a file downloads it once (${await downloads(page)})`);
  // Keyboard: select, then Return opens.
  await row(page, "Downloads").click({ modifiers: ["Control"] });
  await row(page, "Semester Plan").click({ modifiers: ["Control"] });
  await settle(page);
  ok((await depth(page)) === d0 && JSON.stringify(await chosen(page)) === '["Downloads"]', `Ctrl-click selects the folder, opening nothing ${JSON.stringify(await chosen(page))}`);
  await page.keyboard.press("Enter");
  await settle(page, 500);
  ok((await depth(page)) === d0 + 1, "Return opens it, as before");
  await ctx.close();
}

// ---- Single-Click in Drive's Grid.
{
  const { ctx, page } = await fresh({ mode: "single", grid: true });
  await drive(page);
  ok((await cursor(row(page, "Downloads"))) === "pointer", "Drive Grid: the hand over a tile");
  const d0 = await depth(page);
  await row(page, "Downloads").click();
  await settle(page, 500);
  ok((await depth(page)) === d0 + 1, "Drive Grid: one click goes in");
  await ctx.close();
}

// ---- Single-Click in Photos.
{
  const { ctx, page } = await fresh({ mode: "single" });
  await photos(page);
  ok((await cursor(tile(page, 1))) === "pointer", `Photos: the hand over a photo (${await cursor(tile(page, 1))})`);
  await tile(page, 0).click({ modifiers: ["Control"] });
  await tile(page, 1).click({ modifiers: ["Control"] });
  await settle(page, 400);
  ok((await viewer(page)) === 0 && (await picked(page)) === 2, "Photos: Ctrl-click selects, nothing opens");
  await tile(page, 3).click({ modifiers: ["Shift"] });
  await settle(page, 400);
  ok((await viewer(page)) === 0 && (await picked(page)) === 3, `Photos: Shift-click takes a run, nothing opens (${await picked(page)})`);
  await tile(page, 2).click();
  await page.locator(".px-viewer").waitFor({ timeout: 5000 }).catch(() => {});
  await settle(page, 400);
  ok((await viewer(page)) === 1, "Photos: one click opens the photo");
  ok((await picked(page)) === 1, "and it is the one selected");
  await closeViewer(page);
  ok((await viewer(page)) === 0, "Escape closes it");
  // A habitual double-click opens it, and does not zoom it.
  await tile(page, 4).dblclick();
  await page.locator(".px-viewer").waitFor({ timeout: 5000 }).catch(() => {});
  await settle(page, 700);
  const k = await page.locator(".px-pan").evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a).catch(() => NaN);
  ok((await viewer(page)) === 1 && k === 1, `a double-click opens it once, unzoomed (×${k})`);
  // Zoom by a double-click inside it still works, once the opening is past.
  await settle(page, 900);
  const box = await page.locator(".px-pan").boundingBox();
  await page.mouse.dblclick(box.x + box.width / 2, box.y + box.height / 2);
  await settle(page, 500);
  const k2 = await page.locator(".px-pan").evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).a);
  ok(k2 > 2, `a later double-click in the photo zooms it, as before (×${k2.toFixed(2)})`);
  await closeViewer(page);
  // The keys: Return opens the selected photo.
  await tile(page, 1).click({ modifiers: ["Control"] });
  await tile(page, 1).click({ modifiers: ["Control"] });
  await tile(page, 1).click({ modifiers: ["Control"] });
  await settle(page, 300);
  await page.keyboard.press("Enter");
  await page.locator(".px-viewer").waitFor({ timeout: 5000 }).catch(() => {});
  ok((await viewer(page)) === 1, "Return opens the selected photo, as before");
  await closeViewer(page);
  await ctx.close();
}

// ---- Automatic: offered where the desktop has the setting, and followed live.
{
  const { ctx, page } = await fresh({ system: true });
  await page.waitForFunction(() => document.documentElement.dataset.click === "single");
  ok(true, "Automatic follows a desktop set to one click");
  await openSettings(page);
  await openPane(page, "General");
  const group = page.getByRole("group", { name: "Open Items" });
  const names = await group.getByRole("button").allInnerTexts();
  ok(JSON.stringify(names) === '["Automatic","Single-Click","Double-Click"]', `Automatic is offered ${JSON.stringify(names)}`);
  ok((await group.getByRole("button", { name: "Automatic" }).getAttribute("aria-pressed")) === "true", "and chosen");
  const hint = page.locator(".settings-row", { hasText: "Open Items" }).locator(".settings-hint");
  ok(/As (File Explorer|Plasma) is set: one click opens/.test(await hint.innerText()), `the hint names the desktop's setting: ${await hint.innerText()}`);
  await drive(page);
  ok((await cursor(row(page, "Downloads"))) === "pointer", "Drive: the hand");
  // The desktop changes to double-click; the window asks again when it is focused.
  await page.evaluate(() => { window.__singleClick = false; window.dispatchEvent(new Event("focus")); });
  await settle(page, 300);
  ok((await cursor(row(page, "Downloads"))) === "default", "the desktop switched to double-click: the arrow again, on focus");
  const d0 = await depth(page);
  await row(page, "Downloads").click();
  await settle(page, 400);
  ok((await depth(page)) === d0, "and a click selects again");
  // Double-Click chosen outright overrides a single-click desktop.
  await page.evaluate(() => { localStorage.setItem("skykeep.openWith", "double"); window.__singleClick = true; window.dispatchEvent(new Event("focus")); });
  await settle(page, 300);
  ok((await cursor(row(page, "Downloads"))) === "default", "Double-Click chosen keeps the arrow whatever the desktop says");
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} FAILED` : "all passed");
process.exit(failures ? 1 : 0);
