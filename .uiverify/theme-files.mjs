// Settings › Theme: a theme file from the themes folder, drawn through Skykeep's design.
//   - Listed by its name; one that can't be read is not offered.
//   - Chosen, its colours apply in its own appearance, nothing in the other.
//   - Edited on disk, it is drawn again within seconds.
//   - Text that wouldn't read is made to, and Settings says so.
//   - Pure Black and the desktop's accent, when chosen, keep their say.
//   - Removed from the folder, Skykeep's own look comes back, and Settings says why.
//   - Themes Folder opens the folder.
//
//   URL=http://localhost:4173 node .uiverify/theme-files.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/theme-files.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openPane, openScreen, openSettings } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

const DUSK = { schema: 1, name: "Dusk", fonts: { ui: "DejaVu Sans" }, dark: { background: "#1c1a29", sheet: "#25223a", text: "#ebe6f7", accent: "#c4a7e7" } };
const GREY = { schema: 1, name: "Fog", dark: { background: "#3a3a3a", sheet: "#404040", secondaryText: "#4a4a4a" } };
const files = (...t) => t.map(([file, theme]) => ({ file, text: typeof theme === "string" ? theme : JSON.stringify(theme) }));

async function fresh(opts = {}, before) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: "dark", ...opts });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  await ctx.addInitScript(before);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openSettings(page);
  await openPane(page, "General");
  await page.waitForTimeout(300);
  return { ctx, page };
}
const token = (p, n) => p.evaluate((name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim().toLowerCase(), n);
const picker = (p) => p.getByRole("button", { name: "Theme", exact: true }).or(p.locator(".settings-row", { hasText: "Theme" }).getByRole("combobox")).first();
async function choose(p, name) {
  await picker(p).click();
  await p.getByRole("option", { name, exact: true }).click();
  await p.waitForTimeout(300);
}
const row = (p) => p.locator(".settings-row").filter({ has: p.getByRole("button", { name: "Themes Folder" }) });

{
  const { ctx, page } = await fresh({}, (f) => { window.__themes = f; }, null);
  await page.evaluate((f) => { window.__themes = f; }, files(["dusk", DUSK], ["broken", "{ not json"]));
  await page.waitForTimeout(2300);
  await picker(page).click();
  const offered = await page.getByRole("option").allInnerTexts();
  ok(offered.map((s) => s.replace("✓", "").trim()).join("|") === "Skykeep|Match Desktop|Dusk", `the themes that can be read are offered by name (${offered.join(", ")})`);
  await page.keyboard.press("Escape");
  await choose(page, "Dusk");
  ok((await token(page, "--bg")) === "#1c1a29" && (await token(page, "--text")) === "#ebe6f7", "chosen, its colours apply");
  ok((await token(page, "--accent")) === "#c4a7e7", "and its accent");
  ok((await token(page, "--font-ui")).startsWith('"dejavu sans"'), "and its font, before Skykeep's own");
  await page.emulateMedia({ colorScheme: "light" });
  await page.waitForTimeout(200);
  ok((await token(page, "--bg")) === "#eef2f7", "a theme with no light colours leaves Light as Skykeep's");
  await page.emulateMedia({ colorScheme: "dark" });
  // Edited on disk.
  await page.evaluate((f) => { window.__themes = f; }, files(["dusk", { ...DUSK, dark: { ...DUSK.dark, background: "#202436" } }]));
  await page.waitForTimeout(2600);
  ok((await token(page, "--bg")) === "#202436", "edited on disk, it is drawn again within seconds");
  // Pure Black keeps its say.
  await page.getByRole("switch", { name: "Pure Black" }).click();
  ok((await token(page, "--bg")) === "#000000" && (await token(page, "--text")) === "#ebe6f7", "Pure Black still blacks out the window; the theme's text stays");
  await page.getByRole("switch", { name: "Pure Black" }).click();
  // The desktop's accent, when chosen, wins.
  await page.evaluate(() => { window.__accent = [116, 227, 255]; window.dispatchEvent(new Event("focus")); });
  await page.waitForTimeout(200);
  await choose(page, "Match Desktop");
  ok((await token(page, "--accent")) === "#74e3ff" && (await token(page, "--bg")) === "#151a22", "Match Desktop takes the desktop's accent on Skykeep's own window, in place of the theme");
  await choose(page, "Dusk");
  ok((await token(page, "--bg")) === "#202436" && (await token(page, "--accent")) === "#c4a7e7", "and choosing the theme again brings it back whole");
  // Themes Folder.
  await row(page).getByRole("button", { name: "Themes Folder" }).click();
  await page.waitForTimeout(200);
  ok((await page.evaluate(() => window.__themesOpened)) === 1, `Themes Folder opens the folder (${await page.evaluate(() => window.__themesOpened)}, ${(await row(page).innerText()).replace(/\n/g, " / ")})`);
  // Removed.
  await page.evaluate(() => { window.__themes = []; });
  await page.waitForTimeout(2600);
  ok((await token(page, "--bg")) === "#151a22", "removed from the folder, Skykeep's own look comes back");
  ok(/no longer in the themes folder/.test(await row(page).innerText()), "and Settings says why");
  await ctx.close();
}
{
  // Text that wouldn't read.
  const { ctx, page } = await fresh({}, (f) => { window.__themes = f; localStorage.setItem("skykeep.theme", "fog"); }, null);
  await page.evaluate((f) => { window.__themes = f; }, files(["fog", GREY]));
  await page.waitForTimeout(2300);
  const t2 = await token(page, "--text-2");
  ok(t2 !== "#4a4a4a", `secondary text that wouldn't read on the window is lightened (${t2})`);
  ok(/made darker or lighter so text stays readable/.test(await row(page).innerText()), `and Settings says so (${(await row(page).innerText()).replace(/\n/g, " / ")})`);
  await page.reload({ waitUntil: "networkidle" });
  await page.evaluate((f) => { window.__themes = f; }, files(["fog", GREY]));
  await page.waitForTimeout(2600);
  ok((await token(page, "--bg")) === "#3a3a3a", "the theme is kept across a restart");
  await ctx.close();
}

{
  // No theme chosen, Settings closed: the folder isn't read at all, so an idle window wakes for nothing.
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: "dark" });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.waitForTimeout(500);
  const before = (await page.evaluate(() => window.__themeReads)) ?? 0;
  await page.waitForTimeout(5000);
  const after = (await page.evaluate(() => window.__themeReads)) ?? 0;
  ok(after === before, `with no theme chosen and Settings closed, an idle window never reads the folder (${after - before} reads in 5 s)`);
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
