// One switch per appearance: data-scheme (light or dark) and data-contrast, which theme.ts sets
// from Settings and the system, are the only things the stylesheets read.
//   - Increase Contrast from the Linux desktop (the Settings portal, no media query) draws every
//     contrast rule, edges included, as the engine's own setting does.
//   - Automatic follows the system as it changes; a choice in Settings outranks it.
//
//   URL=http://localhost:4173 node .uiverify/appearance-switch.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/appearance-switch.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

async function fresh(opts = {}, before) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 760 }, ...opts });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  if (before) await ctx.addInitScript(before);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await page.waitForSelector("main.content[data-screen]", { state: "attached" });
  await page.waitForTimeout(300);
  return { ctx, page };
}
const token = (p, name) => p.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), name);
const root = (p, name) => p.evaluate((n) => document.documentElement.dataset[n] ?? null, name);
/** A quiet button's drawn edge, the rule Increase Contrast adds to a fill-only control. */
const quietEdge = (p) => p.evaluate(() => {
  const q = document.querySelector(".quiet");
  return q ? getComputedStyle(q).boxShadow : "(no quiet button)";
});

// ---- Increase Contrast read from the Linux desktop, with no media query to go on.
{
  const { ctx, page } = await fresh({ colorScheme: "light" }, () => { window.__contrast = true; });
  await page.waitForFunction(() => document.documentElement.dataset.contrast === "more", null, { timeout: 3000 }).catch(() => {});
  ok((await root(page, "contrast")) === "more", "the desktop's Increase Contrast marks the window");
  ok((await token(page, "--text-2")) === "#333c4a", "its colours apply");
  const edge = await quietEdge(page);
  ok(edge !== "none" && edge.includes("inset"), `and its edges too: a quiet button is edged (${edge})`);
  await ctx.close();
}
// ---- The engine's own Increase Contrast, in the dark: the dark contrast set, written once.
{
  const { ctx, page } = await fresh({ colorScheme: "dark", contrast: "more" });
  ok((await root(page, "contrast")) === "more", "the engine's Increase Contrast marks the window");
  ok((await root(page, "scheme")) === "dark" && (await token(page, "--text-2")) === "#d3dae3", "and in the dark draws the dark contrast set");
  await ctx.close();
}
// ---- No contrast setting: nothing marked, nothing edged.
{
  const { ctx, page } = await fresh({ colorScheme: "light" });
  ok((await root(page, "contrast")) === null, "no contrast setting, no mark");
  ok((await quietEdge(page)) === "none", "and a quiet button is its fill alone");
  await ctx.close();
}
// ---- Automatic follows the system; Settings' choice outranks it.
{
  const { ctx, page } = await fresh({ colorScheme: "dark" });
  ok((await root(page, "scheme")) === "dark" && (await token(page, "--bg")) === "#151a22", "Automatic on a dark system draws dark");
  await page.emulateMedia({ colorScheme: "light" });
  await page.waitForTimeout(200);
  ok((await root(page, "scheme")) === "light" && (await token(page, "--bg")) === "#eef2f7", "and turns light with the system");
  await ctx.close();
}
{
  const { ctx, page } = await fresh({ colorScheme: "dark" }, () => localStorage.setItem("quince.theme", "light"));
  ok((await root(page, "scheme")) === "light" && (await token(page, "--bg")) === "#eef2f7", "Light chosen in Settings outranks a dark system");
  await page.emulateMedia({ colorScheme: "dark" });
  await page.waitForTimeout(200);
  ok((await root(page, "scheme")) === "light", "and stays light when the system changes");
  await ctx.close();
}
{
  const { ctx, page } = await fresh({ colorScheme: "light" }, () => localStorage.setItem("quince.theme", "dark"));
  ok((await root(page, "scheme")) === "dark" && (await token(page, "--bg")) === "#151a22", "Dark chosen in Settings outranks a light system");
  await ctx.close();
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
