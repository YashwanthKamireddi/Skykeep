// Settings › Theme › Match Desktop, and Pure Black.
//   - Desktop takes the desktop's accent (Kestrel's, GNOME's, KDE's, Windows'), its shades
//     worked out so text in it reads: a light cyan carries the ink on it, not white.
//   - Notes keeps its amber and Calendar its red unless "Notes and Calendar Too" is on.
//   - Followed live as the desktop changes it; with none set, Skykeep's own and a hint.
//   - Under Increase Contrast its text shade reads at 7:1.
//   - Pure Black: black behind everything in Dark, nothing changed in Light.
//   - Each choice is kept across a restart.
//
//   URL=http://localhost:4173 node .uiverify/appearance-accent.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/appearance-accent.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openPane, openSettings } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

async function fresh(opts = {}, accent = null, app = null) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, ...opts });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
  await ctx.addInitScript((a) => { window.__accent = a; }, accent);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(app ? `${BASE}/?app=${app}` : BASE, { waitUntil: "networkidle" });
  await page.waitForTimeout(300);
  return { ctx, page };
}
const token = (p, n) => p.evaluate((name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim().toLowerCase(), n);
const lum = (hex) => { const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((s) => (s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4)); return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]; };
const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m); return (x + 0.05) / (y + 0.05); };
const CYAN = [116, 227, 255];

async function general(page) {
  await openSettings(page);
  await openPane(page, "General");
}
// Settings › Theme, one picker: Skykeep, Match Desktop, then theme files.
const segment = async (p, name) => ({
  click: async () => {
    await p.getByRole("button", { name: "Theme", exact: true }).or(p.locator(".settings-row", { hasText: "Theme" }).getByRole("combobox")).first().click();
    await p.getByRole("option", { name: name === "Desktop" ? "Match Desktop" : name, exact: true }).click();
    await p.waitForTimeout(200);
  },
});

// ---- The desktop's accent, chosen.
{
  const { ctx, page } = await fresh({ colorScheme: "dark" }, CYAN);
  await general(page);
  ok((await token(page, "--accent")) === "#2f9bff", "Skykeep's own blue until another is chosen");
  await (await segment(page, "Desktop")).click();
  ok((await token(page, "--accent")) === "#74e3ff", "Desktop takes the desktop's accent");
  ok((await token(page, "--on-accent")) === "#151a22", "and a light cyan carries the ink, not white");
  const strong = await token(page, "--accent-strong");
  ok(ratio(strong, "#151a22") >= 4.5 && ratio(strong, "#1e242e") >= 4.5, `its text shade reads on the window and a sheet (${strong})`);
  const deep = await token(page, "--accent-deep");
  ok(ratio(deep, "#ffffff") >= 4.5, `white reads on its filled shade (${deep})`);
  ok(await page.getByRole("switch", { name: "Notes and Calendar Too" }).isVisible(), "the Notes and Calendar switch shows with Desktop chosen");
  // Live: the desktop changes its colour.
  await page.evaluate(() => window.__emit?.("quince://accent", [53, 132, 228]));
  await page.waitForTimeout(100);
  ok((await token(page, "--accent")) === "#3584e4", "a change on the desktop is followed at once");
  await page.evaluate(() => window.__emit?.("quince://accent", null));
  await page.waitForTimeout(100);
  ok((await token(page, "--accent")) === "#2f9bff", "an accent the desktop stops setting falls back to Skykeep's");
  await page.evaluate(() => window.__emit?.("quince://accent", [116, 227, 255]));
  // Increase Contrast.
  await page.evaluate(() => document.documentElement.setAttribute("data-contrast", "more"));
  const firm = await token(page, "--accent-strong");
  ok(ratio(firm, "#151a22") >= 7 && ratio(firm, "#1e242e") >= 7, `under Increase Contrast its text shade reads at 7:1 (${firm})`);
  await ctx.close();
}
// ---- Notes keeps its amber; the switch gives it the accent too. Kept across a restart.
{
  const { ctx, page } = await fresh({ colorScheme: "light" }, CYAN);
  await general(page);
  await (await segment(page, "Desktop")).click();
  const notes = await ctx.newPage();
  await notes.goto(`${BASE}/?app=notes`, { waitUntil: "networkidle" });
  await notes.waitForTimeout(400);
  ok((await token(notes, "--accent")) === "#f2b33d", "Notes keeps its amber");
  await page.getByRole("switch", { name: "Notes and Calendar Too" }).click();
  await notes.waitForTimeout(300);
  ok((await token(notes, "--accent")) === "#74e3ff", "and takes the desktop's accent with Notes and Calendar Too, in its own window at once");
  await notes.reload({ waitUntil: "networkidle" });
  await notes.waitForTimeout(400);
  ok((await token(notes, "--accent")) === "#74e3ff", "kept after a restart");
  const strong = await token(notes, "--accent-strong");
  ok(ratio(strong, "#eef2f7") >= 4.5 && ratio(strong, "#ffffff") >= 4.5, `in Light its text shade is deepened to read (${strong})`);
  await ctx.close();
}
// ---- No desktop accent.
{
  const { ctx, page } = await fresh({ colorScheme: "dark" }, null);
  await general(page);
  await (await segment(page, "Desktop")).click();
  ok((await token(page, "--accent")) === "#2f9bff", "with no desktop accent, Skykeep's own stays");
  ok(await page.getByText("Your desktop doesn't set an accent colour").isVisible(), "and Settings says why");
  await ctx.close();
}
// ---- Pure Black.
{
  const { ctx, page } = await fresh({ colorScheme: "dark" });
  await general(page);
  await page.getByRole("switch", { name: "Pure Black" }).click();
  ok((await token(page, "--bg")) === "#000000", "Pure Black: black behind everything in Dark");
  ok((await page.evaluate(() => getComputedStyle(document.body).backgroundColor)) === "rgb(0, 0, 0)", "the window itself is black");
  await page.emulateMedia({ colorScheme: "light" });
  await page.waitForTimeout(200);
  ok((await token(page, "--bg")) === "#eef2f7", "and Light is unchanged");
  await page.reload({ waitUntil: "networkidle" });
  await page.emulateMedia({ colorScheme: "dark" });
  await page.waitForTimeout(200);
  ok((await token(page, "--bg")) === "#000000", "kept after a restart");
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
