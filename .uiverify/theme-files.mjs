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
  ok(offered.map((s) => s.replace("✓", "").trim()).join("|") === "Skykeep|Desktop Accent Colour|Dusk", `the themes that can be read are offered by name (${offered.join(", ")})`);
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
  // Caught half-saved: the last good version stays, and Settings says what is wrong now.
  await page.evaluate((f) => { window.__themes = f; }, files(["dusk", '{ "schema": 1, "dark": { "backgr']));
  await page.waitForTimeout(2600);
  ok((await token(page, "--bg")) === "#202436", "a theme caught half-saved keeps its last good version on screen");
  ok(/Not valid JSON/.test(await row(page).innerText()), "and Settings says the file can't be read as it is now");
  await page.evaluate((f) => { window.__themes = f; }, files(["dusk", { ...DUSK, dark: { ...DUSK.dark, background: "#202436" } }]));
  await page.waitForTimeout(2600);
  // A new window draws the theme before the folder is even read.
  const fresh2 = await ctx.newPage();
  await fresh2.addInitScript((f) => {
    window.__themes = f;
    // The folder slow to answer: whatever the first paint shows can't have come from it.
    let answered = false;
    const hold = () => {
      const inner = window.__TAURI_INTERNALS__;
      if (!inner?.invoke || inner.__held) return;
      const invoke = inner.invoke.bind(inner);
      inner.invoke = (cmd, args, opts) =>
        cmd === "themes_read" || cmd === "themes_stamp"
          ? new Promise((r) => setTimeout(() => { answered = true; r(invoke(cmd, args, opts)); }, 1000))
          : invoke(cmd, args, opts);
      inner.__held = true;
    };
    hold();
    document.addEventListener("readystatechange", hold);
    document.addEventListener("DOMContentLoaded", () => {
      window.__first = [getComputedStyle(document.documentElement).getPropertyValue("--bg").trim(), answered ? 1 : 0];
    });
  }, files(["dusk", { ...DUSK, dark: { ...DUSK.dark, background: "#202436" } }]));
  await fresh2.goto(BASE, { waitUntil: "networkidle" });
  const early = await fresh2.evaluate(() => window.__first);
  ok(early[0] === "#202436" && early[1] === 0, `a new window draws the theme at its first paint, before the folder has answered (${early.join(", ")})`);
  await fresh2.close();
  // Pure Black keeps its say.
  await page.getByRole("switch", { name: "Pure Black" }).click();
  ok((await token(page, "--bg")) === "#000000" && (await token(page, "--text")) === "#ebe6f7", "Pure Black still blacks out the window; the theme's text stays");
  await page.getByRole("switch", { name: "Pure Black" }).click();
  // The desktop's accent, when chosen, wins.
  await page.evaluate(() => { window.__accent = [116, 227, 255]; window.__emit?.("quince://accent", [116, 227, 255]); });
  await page.waitForTimeout(200);
  await choose(page, "Desktop Accent Colour");
  ok((await token(page, "--accent")) === "#74e3ff" && (await token(page, "--bg")) === "#151a22", "Desktop Accent Colour takes the desktop's accent on Skykeep's own window, in place of the theme");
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
  await row(page).getByRole("button", { name: "Details" }).click();
  ok(/dark\.secondaryText: #4a4a4a → #/.test(await row(page).innerText()), "Details lists each colour moved, from and to, for anyone, not only on hover");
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
{
  // A theme chosen, nothing changing: the folder is only listed, never every file read again.
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: "dark" });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  await ctx.addInitScript((f) => { window.__themes = f; localStorage.setItem("skykeep.theme", "dusk"); }, files(["dusk", DUSK]));
  const page = await ctx.newPage();
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.waitForTimeout(800);
  const [reads, stamps] = await page.evaluate(() => [window.__themeReads ?? 0, window.__themeStamps ?? 0]);
  await page.waitForTimeout(5000);
  const [reads2, stamps2] = await page.evaluate(() => [window.__themeReads ?? 0, window.__themeStamps ?? 0]);
  ok(reads2 === reads && stamps2 > stamps, `with a theme chosen and nothing changing, only the folder's stamp is asked (${reads2 - reads} reads, ${stamps2 - stamps} stamps in 5 s)`);
  await ctx.close();
}
{
  // A frosted theme: the window see-through (frost.rs) shows its tint, raised to what reads;
  // Off draws it solid at once and offers Restart; a window made solid stays solid; a desktop
  // that can't is said so.
  const FROST = { ...DUSK, name: "Frost", window: { material: "frosted", tint: 0.3 } };
  const open = async (frost) => {
    const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: "dark" });
    await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
    await ctx.addInitScript(([f, fr]) => { window.__themes = f; window.__frost = fr; localStorage.setItem("skykeep.theme", "frost"); }, [files(["frost", FROST]), frost]);
    const page = await ctx.newPage();
    page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
    await page.goto(BASE, { waitUntil: "networkidle" });
    await openSettings(page);
    await openPane(page, "General");
    await page.waitForTimeout(500);
    return { ctx, page };
  };
  const frostRow = (p) => p.locator(".settings-row").filter({ has: p.getByRole("group", { name: "Frosted Window" }) });
  const bodyAlpha = (p) => p.evaluate(() => {
    const m = getComputedStyle(document.body).backgroundColor.match(/rgba?\(([^)]+)\)/);
    const parts = m ? m[1].split(",").map(Number) : [];
    return parts.length === 4 ? parts[3] : 1;
  });
  const frosted = (p) => p.evaluate(() => document.documentElement.hasAttribute("data-frost"));

  {
    const { ctx, page } = await open({ now: true, possible: true, chosen: true });
    const a = await bodyAlpha(page);
    ok((await frosted(page)) && a > 0.3 && a < 1, `a see-through window wears the theme's tint, raised from 0.3 to what reads (${a})`);
    ok(await frostRow(page).isVisible(), "Settings shows Frosted Window");
    ok((await frostRow(page).getByRole("button", { name: "Restart" }).count()) === 0, "with nothing to change, no Restart");
    await frostRow(page).getByRole("button", { name: "Off" }).click();
    await page.waitForTimeout(300);
    ok(!(await frosted(page)) && (await bodyAlpha(page)) === 1, "Off draws the window solid at once");
    ok((await page.evaluate(() => window.__frostChosen ?? [])).at(-1) === false, "and asks the next start for a solid window");
    await frostRow(page).getByRole("button", { name: "Restart" }).click();
    ok((await page.evaluate(() => window.__frostRestarts)) === 1, "Restart restarts Skykeep");
    await ctx.close();
  }
  {
    const { ctx, page } = await open({ now: false, possible: true, chosen: false });
    ok(!(await frosted(page)) && (await bodyAlpha(page)) === 1, "a window made solid stays solid under a frosted theme");
    ok((await page.evaluate(() => window.__frostChosen ?? [])).at(-1) === true, "and the next start is asked for a frosted one");
    ok(await frostRow(page).getByRole("button", { name: "Restart" }).isVisible(), "with Restart offered");
    await ctx.close();
  }
  {
    const { ctx, page } = await open({ now: false, possible: false, chosen: false });
    ok(!(await frosted(page)) && (await bodyAlpha(page)) === 1, "where the desktop can't (X11, Windows), the window is solid");
    ok(await frostRow(page).getByRole("button", { name: "Automatic" }).isDisabled(), "and Frosted Window can't be chosen");
    ok(await frostRow(page).getByText("needs a Wayland desktop").isVisible(), "and says why");
    await ctx.close();
  }
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
