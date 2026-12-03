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
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["dusk", DUSK], ["broken", "{ not json"]));
  await page.waitForTimeout(400);
  await picker(page).click();
  const offered = await page.getByRole("option").allInnerTexts();
  ok(offered.map((s) => s.replace("✓", "").trim()).join("|") === "Skykeep|Dusk", `the themes that can be read are offered by name (${offered.join(", ")})`);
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
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["dusk", { ...DUSK, dark: { ...DUSK.dark, background: "#202436" } }]));
  await page.waitForTimeout(400);
  ok((await token(page, "--bg")) === "#202436", "edited on disk, it is drawn again within seconds");
  // Caught half-saved: the last good version stays, and Settings says what is wrong now.
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["dusk", '{ "schema": 1, "dark": { "backgr']));
  await page.waitForTimeout(400);
  ok((await token(page, "--bg")) === "#202436", "a theme caught half-saved keeps its last good version on screen");
  ok(/Not valid JSON/.test(await row(page).innerText()), "and Settings says the file can't be read as it is now");
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["dusk", { ...DUSK, dark: { ...DUSK.dark, background: "#202436" } }]));
  await page.waitForTimeout(400);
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
  // A window opened while the file is caught half-saved has never read it whole: it keeps the
  // last good version every window drew, rather than Skykeep's look, and so does the next one.
  for (const n of [1, 2]) {
    const mid = await ctx.newPage();
    await mid.addInitScript((f) => { window.__themes = f; }, files(["dusk", '{ "schema": 1, "dark": { "backgr']));
    await mid.goto(BASE, { waitUntil: "networkidle" });
    await mid.waitForTimeout(600);
    const [bg, kept] = await mid.evaluate(() => [getComputedStyle(document.documentElement).getPropertyValue("--bg").trim(), localStorage.getItem("skykeep.themeCss") !== null]);
    ok(bg === "#202436" && kept, `window ${n} opened mid-save draws the last good version and keeps it for the next (${bg}, kept: ${kept})`);
    await mid.close();
  }
  // Pure Black keeps its say.
  await page.getByRole("switch", { name: "Pure Black" }).click();
  ok((await token(page, "--bg")) === "#000000" && (await token(page, "--text")) === "#ebe6f7", "Pure Black still blacks out the window; the theme's text stays");
  await page.getByRole("switch", { name: "Pure Black" }).click();
  // A theme brings its own accent: the desktop's, taken by Skykeep's own look, doesn't cover it.
  await page.evaluate(() => { window.__accent = [116, 227, 255]; window.__emit?.("quince://accent", [116, 227, 255]); });
  await page.waitForTimeout(200);
  ok((await token(page, "--accent")) === "#c4a7e7", "a theme keeps its own accent over the desktop's");
  await choose(page, "Skykeep");
  ok((await token(page, "--accent")) === "#74e3ff" && (await token(page, "--bg")) === "#151a22", "Skykeep's own look takes the desktop's accent");
  await choose(page, "Dusk");
  ok((await token(page, "--bg")) === "#202436" && (await token(page, "--accent")) === "#c4a7e7", "and choosing the theme again brings it back whole");
  // Themes Folder.
  await row(page).getByRole("button", { name: "Themes Folder" }).click();
  await page.waitForTimeout(200);
  ok((await page.evaluate(() => window.__themesOpened)) === 1, `Themes Folder opens the folder (${await page.evaluate(() => window.__themesOpened)}, ${(await row(page).innerText()).replace(/\n/g, " / ")})`);
  // Removed.
  await page.evaluate(() => { window.__themes = []; window.__emit?.("quince://themes"); });
  await page.waitForTimeout(400);
  ok((await token(page, "--bg")) === "#151a22", "removed from the folder, Skykeep's own look comes back");
  ok(/no longer in the themes folder/.test(await row(page).innerText()), "and Settings says why");
  await ctx.close();
}
{
  // Text that wouldn't read.
  const { ctx, page } = await fresh({}, (f) => { window.__themes = f; localStorage.setItem("skykeep.theme", "fog"); }, null);
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["fog", GREY]));
  await page.waitForTimeout(400);
  const t2 = await token(page, "--text-2");
  ok(t2 !== "#4a4a4a", `secondary text that wouldn't read on the window is lightened (${t2})`);
  ok(!/made darker or lighter/.test(await row(page).innerText()), "done quietly: nothing for the person to act on is said");
  await page.reload({ waitUntil: "networkidle" });
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["fog", GREY]));
  await page.waitForTimeout(400);
  ok((await token(page, "--bg")) === "#3a3a3a", "the theme is kept across a restart");
  await ctx.close();
}

{
  // Pure Black is a dark window made black: it never touches a window that is light, whether
  // that is Light or a theme whose Dark is light (pywal's light mode writes its colours there).
  const WAL = { schema: 1, name: "Wal", dark: { background: "#f2efe9", sheet: "#ffffff", text: "#2b2a28", accent: "#7a4b9e" } };
  const PAPER = { schema: 1, name: "Paper", window: { material: "frosted", tint: 0.6 }, light: { background: "#f6f4ef", sheet: "#ffffff", text: "#1d1b16" } };
  const { ctx, page } = await fresh({}, (f) => { window.__themes = f; window.__frost = { now: true, chosen: true }; localStorage.setItem("skykeep.theme", "wal"); localStorage.setItem("skykeep.black", "1"); }, null);
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["wal", WAL], ["paper", PAPER]));
  await page.waitForTimeout(400);
  const black = () => page.evaluate(() => document.documentElement.hasAttribute("data-black"));
  ok((await token(page, "--bg")) === "#f2efe9" && (await token(page, "--sheet")) === "#ffffff" && !(await black()), `Pure Black leaves a theme whose Dark is light as it is, its dark text on its own light window (${await token(page, "--bg")})`);
  await choose(page, "Paper");
  await page.emulateMedia({ colorScheme: "light" });
  await page.waitForTimeout(400);
  const alpha = await page.evaluate(() => (getComputedStyle(document.body).backgroundColor.match(/rgba?\(([^)]+)\)/)?.[1].split(",").map(Number) ?? [])[3] ?? 1);
  ok(!(await black()) && (await page.evaluate(() => document.documentElement.hasAttribute("data-frost"))) && Math.abs(alpha - 0.6) < 0.01, `Pure Black, chosen for Dark, leaves Light's frost (${alpha})`);
  await page.emulateMedia({ colorScheme: "dark" });
  await choose(page, "Skykeep");
  await page.waitForTimeout(200);
  ok((await black()) && (await token(page, "--bg")) === "#000000", "and in Dark on Skykeep's own window it is black");
  await ctx.close();
}

{
  // A window that runs against its appearance's name is drawn as what it is: what the theme
  // leaves out (the sheet, the lines, the edges), Increase Contrast's firmer greys and the
  // controls' own colours are those of a light window on a light one, a dark window on a dark one.
  const WAL = { schema: 1, name: "Wal", dark: { background: "#f2efe9", text: "#2b2a28", accent: "#7a4b9e" } };
  const NIGHT = { schema: 1, name: "Night", light: { background: "#1e1e2e", text: "#cdd6f4" } };
  const { ctx, page } = await fresh({}, (f) => { window.__themes = f; localStorage.setItem("skykeep.theme", "wal"); }, null);
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["wal", WAL], ["night", NIGHT]));
  await page.waitForTimeout(400);
  const scheme = () => page.evaluate(() => getComputedStyle(document.documentElement).colorScheme);
  // As written or as the build minifies it (0.11 or .11).
  const num = (v) => v.replace(/ 0\./g, " .");
  const contrast = (on) => page.evaluate((v) => (v ? document.documentElement.setAttribute("data-contrast", "more") : document.documentElement.removeAttribute("data-contrast")), on);
  ok((await token(page, "--sheet")) === "#ffffff" && num(await token(page, "--separator")) === "rgba(21, 26, 34, .11)" && (await scheme()) === "light",
    `a Dark that runs light takes a light window's sheet, lines and controls (${await token(page, "--sheet")}, ${await token(page, "--separator")}, ${await scheme()})`);
  await contrast(true);
  ok((await token(page, "--text-2")) === "#333c4a" && num(await token(page, "--separator")) === "rgba(0, 0, 0, .42)",
    `and Increase Contrast's dark greys and lines, not white ones on a light window (${await token(page, "--text-2")}, ${await token(page, "--separator")})`);
  await contrast(false);
  await choose(page, "Night");
  await page.emulateMedia({ colorScheme: "light" });
  await page.waitForTimeout(300);
  await contrast(true);
  ok((await token(page, "--text-2")) === "#d3dae3" && num(await token(page, "--separator")) === "rgba(255, 255, 255, .45)" && (await scheme()) === "dark",
    `a Light that runs dark takes Increase Contrast's light greys and lines (${await token(page, "--text-2")}, ${await token(page, "--separator")})`);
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
  // A theme chosen, nothing changing: the app watches the folder (themes.rs), so a window asks
  // nothing at all until it says the folder changed, and then reads it once.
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
  ok(reads2 === reads && stamps2 === stamps, `with a theme chosen and nothing changing, the folder isn't asked at all (${reads2 - reads} reads, ${stamps2 - stamps} stamps in 5 s)`);
  await page.evaluate((f) => { window.__themes = f; window.__emit?.("quince://themes"); }, files(["dusk", { ...DUSK, dark: { ...DUSK.dark, background: "#202436" } }]));
  await page.waitForTimeout(300);
  const reads3 = await page.evaluate(() => window.__themeReads ?? 0);
  ok(reads3 === reads2 + 1 && (await token(page, "--bg")) === "#202436", `told the folder changed, it reads it once and draws the change (${reads3 - reads2} reads)`);
  await ctx.close();
}
{
  // A frosted theme: a window made see-through (frost.rs) wears the theme's tint exactly as set;
  // one made solid stays solid and asks for frosted windows from then on; a desktop that can't
  // keeps it solid. Nothing to choose, nothing to restart.
  const FROST = { ...DUSK, name: "Frost", window: { material: "frosted", tint: 0.42 } };
  const open = async (frost, carries = false) => {
    const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: "dark" });
    await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
    await ctx.addInitScript(([f, fr, c]) => { window.__themes = f; window.__frost = fr; window.__carriesTint = c; localStorage.setItem("skykeep.theme", "frost"); }, [files(["frost", FROST]), frost, carries]);
    const page = await ctx.newPage();
    page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
    await page.goto(BASE, { waitUntil: "networkidle" });
    await openSettings(page);
    await openPane(page, "General");
    await page.waitForTimeout(500);
    return { ctx, page };
  };
  const bodyAlpha = (p) => p.evaluate(() => {
    const m = getComputedStyle(document.body).backgroundColor.match(/rgba?\(([^)]+)\)/);
    const parts = m ? m[1].split(",").map(Number) : [];
    return parts.length === 4 ? parts[3] : 1;
  });
  const frosted = (p) => p.evaluate(() => document.documentElement.hasAttribute("data-frost"));
  const noRow = async (p) => (await p.getByText("Frosted Window").count()) === 0 && (await p.getByRole("button", { name: "Restart" }).count()) === 0;

  {
    const { ctx, page } = await open({ now: true, possible: true, chosen: true });
    const a = await bodyAlpha(page);
    ok((await frosted(page)) && Math.abs(a - 0.42) < 0.01, `a see-through window wears the theme's tint exactly (${a})`);
    ok(await noRow(page), "with no Frosted Window setting and no Restart");
    await choose(page, "Skykeep");
    await page.waitForTimeout(300);
    ok(!(await frosted(page)) && (await bodyAlpha(page)) === 1, "Skykeep's own look draws the window solid at once");
    ok((await page.evaluate(() => window.__frostChosen ?? [])).at(-1) === false, "and windows made from then on are solid");
    await ctx.close();
  }
  {
    // Let go of a frosted theme while the app is slow to answer, as on a real desktop: every
    // frame, the page paints its own colour or the window still has its tint to carry. Marked
    // only once the app answered, the page stayed clear with no tint for some frames and the
    // desktop's light grey flashed through the window.
    const { ctx, page } = await open({ now: true, possible: true, chosen: true }, true);
    await page.evaluate(() => {
      const inner = window.__TAURI_INTERNALS__;
      const invoke = inner.invoke.bind(inner);
      inner.invoke = (cmd, args, opts) =>
        cmd === "frost_choose" || cmd === "window_tint" ? new Promise((r) => setTimeout(() => r(invoke(cmd, args, opts)), 300)) : invoke(cmd, args, opts);
      window.__bare = [];
      const tick = () => {
        const root = document.documentElement;
        const clear = getComputedStyle(document.body).backgroundColor.match(/rgba\([^)]*,\s*0\)$/) !== null;
        const tint = getComputedStyle(root).getPropertyValue("--window-tint").trim();
        if (clear && !tint) window.__bare.push(performance.now());
        if (window.__bare.length < 1000 && performance.now() < (window.__until ??= performance.now() + 3000)) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    });
    await choose(page, "Skykeep");
    await page.waitForTimeout(900);
    const bare = await page.evaluate(() => window.__bare.length);
    ok(bare === 0, `letting go of a frosted theme, no frame leaves the window unpainted (${bare} did)`);
    await ctx.close();
  }
  {
    const { ctx, page } = await open({ now: false, possible: true, chosen: false });
    ok(!(await frosted(page)) && (await bodyAlpha(page)) === 1, "a window made solid stays solid under a frosted theme");
    ok((await page.evaluate(() => window.__frostChosen ?? [])).at(-1) === true, "and windows made from then on are frosted");
    await ctx.close();
  }
  {
    const { ctx, page } = await open({ now: false, possible: false, chosen: false });
    ok(!(await frosted(page)) && (await bodyAlpha(page)) === 1, "where the desktop can't (X11, Windows), the window is solid");
    ok(await noRow(page), "and nothing about it is offered");
    await ctx.close();
  }
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
