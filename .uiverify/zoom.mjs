// Zoom (discussion #313): Ctrl + / Ctrl − / Ctrl 0 in any window and Settings › General's row
// zoom the window — the engine's own page zoom, asked of the app (`window_zoom`) — remembered and
// said again by a window opened later. Photos keeps Ctrl + / − for its own grid, as Photos does.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openSettings, openPane } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const ctx = await b.newContext({ viewport: { width: 1180, height: 820 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
const page = await ctx.newPage();
page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
const asks = (p = page) => p.evaluate(() => window.__zoomAsks ?? []);
const reset = (p = page) => p.evaluate(() => { window.__zoomAsks = []; });
await page.goto(BASE, { waitUntil: "networkidle" });
ok(JSON.stringify(await asks()) === "[]", `at actual size a window starts without asking for a zoom  ${JSON.stringify(await asks())}`);

await openSettings(page);
await openPane(page, "General");
const row = page.getByRole("group", { name: "Zoom" });
const shown = () => row.getByRole("button", { name: "Actual Size" }).innerText();
ok((await shown()) === "100%", `Settings says 100%  (${await shown()})`);

await reset();
await page.keyboard.press("Control+Equal");
await page.waitForTimeout(150);
ok(JSON.stringify(await asks()) === "[1.1]", `Ctrl + zooms the window to 110%  ${JSON.stringify(await asks())}`);
ok((await shown()) === "110%", `and Settings follows  (${await shown()})`);

await reset();
await row.getByRole("button", { name: "Zoom In" }).click();
await page.waitForTimeout(150);
ok(JSON.stringify(await asks()) === "[1.25]" && (await shown()) === "125%", `Zoom In steps to 125%  ${JSON.stringify(await asks())}`);

await reset();
await page.keyboard.press("Control+Minus");
await page.waitForTimeout(150);
ok(JSON.stringify(await asks()) === "[1.1]", `Ctrl − steps back to 110%  ${JSON.stringify(await asks())}`);

// A window opened now starts at the size chosen, asked before it is shown.
const later = await ctx.newPage();
await later.goto(`${BASE}/?app=notes`, { waitUntil: "networkidle" });
ok(JSON.stringify(await asks(later)) === "[1.1]", `a window opened later starts at 110%  ${JSON.stringify(await asks(later))}`);

await reset();
await page.keyboard.press("Control+0");
await page.waitForTimeout(150);
ok(JSON.stringify(await asks()) === "[1]" && (await shown()) === "100%", `Ctrl 0 is Actual Size again  ${JSON.stringify(await asks())}`);

// Bounded: never past 200% or under 50%, however often it is pressed.
await reset();
for (let i = 0; i < 20; i++) await page.keyboard.press("Control+Equal");
await page.waitForTimeout(150);
ok((await shown()) === "200%" && (await row.getByRole("button", { name: "Zoom In" }).isDisabled()), `at most 200%, Zoom In then off  (${await shown()})`);
await page.keyboard.press("Control+0");

// Photos' grid keeps Ctrl + / − for its own zoom: the window is not zoomed by them there.
const photos = await ctx.newPage();
await photos.goto(`${BASE}/?app=photos`, { waitUntil: "networkidle" });
await photos.waitForTimeout(800);
await reset(photos);
await photos.keyboard.press("Control+Equal");
await photos.waitForTimeout(200);
ok(JSON.stringify(await asks(photos)) === "[]", `in Photos, Ctrl + zooms the grid, not the window  ${JSON.stringify(await asks(photos))}`);
await b.close();
process.exitCode = failures ? 1 : 0;
