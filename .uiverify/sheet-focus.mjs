// A sheet opened from the keyboard with nothing in it asking for the focus takes the focus
// itself (lib/focus.ts useModalFocus), so Tab and a screen reader start inside it. The engine
// then drew its own focus ring round the whole sheet: a stray white or blue frame round Quick
// Look (Space on a Drive row) and Get Info. The sheet is not a control and
// has no ring; Tab moves on to its controls, which ring as every control does.
//
//   URL=http://localhost:4173 node .uiverify/sheet-focus.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/sheet-focus.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

const ring = (page) => page.evaluate(() => {
  const el = document.activeElement;
  const s = getComputedStyle(el);
  return { sheet: !!el.closest('[aria-modal="true"]') && el.matches('[aria-modal="true"], .modal-sheet'), outline: s.outlineStyle === "none" ? "none" : `${s.outlineStyle} ${s.outlineWidth}` };
});

for (const scheme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1100, height: 760 }, colorScheme: scheme });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, driveFixture: true });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Drive");
  await page.locator(".drive-row", { hasText: "Semester Plan" }).click();
  await page.keyboard.press("Space");
  await page.locator(".drive-peek").waitFor();
  let r = await ring(page);
  ok(r.sheet && r.outline === "none", `${scheme}: Quick Look has the focus, with no ring round the whole sheet  ${JSON.stringify(r)}`);
  await page.keyboard.press("Tab");
  r = await page.evaluate(() => { const el = document.activeElement; const s = getComputedStyle(el); return { tag: el.tagName, inside: !!el.closest(".drive-peek"), outline: s.outlineStyle, shadow: s.boxShadow !== "none" }; });
  ok(r.tag === "BUTTON" && r.inside && (r.outline !== "none" || r.shadow), `${scheme}: Tab moves to its first button, which rings  ${JSON.stringify(r)}`);
  await page.keyboard.press("Escape");

  // Get Info, chosen from the row's menu with the keys.
  await page.locator(".drive-row", { hasText: "Semester Plan" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Get Info" }).press("Enter");
  await page.locator(".info-sheet").waitFor();
  r = await ring(page);
  ok(r.sheet ? r.outline === "none" : r.outline !== "none", `${scheme}: Get Info: no ring round the sheet, and its focused control keeps its own  ${JSON.stringify(r)}`);
  await ctx.close();
}

await b.close();
console.log(failures ? `\nFAIL ${failures}` : "\nPASS sheet-focus");
process.exitCode = failures ? 1 : 0;
