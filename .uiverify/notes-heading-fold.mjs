// Collapse Heading, as Notes has it (support.apple.com, Format notes on Mac): a heading's arrow
// folds away what follows it, up to the next heading of its rank or higher; only the view
// changes — nothing is saved — and the fold is there again when the note is opened again.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
const page = await ctx.newPage();
page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Notes");
await page.locator(".note-row", { hasText: "Curtains" }).first().click();
await page.waitForTimeout(500);

const paras = page.locator(".note-rich .nf-p");
const count = await paras.count();
ok(count >= 3, `a note with lines to fold (${count})`);
// The second line made a Heading, as a person makes one.
await paras.nth(1).click();
await page.keyboard.press("Control+Shift+h");
await page.waitForTimeout(1500);
const saves = await page.evaluate(() => (window.__noteSaves ?? []).length);
// The title folds too (it is the first arrow); the heading made above is the second line's.
const arrow = page.locator(".note-rich .nf-p").nth(1).getByRole("button", { name: "Collapse Heading" });
ok(await arrow.count() === 1, "the heading carries its arrow");
await arrow.click();
await page.waitForTimeout(300);
// Every line after the heading folded away (no heading follows it here), none before it.
const folded = await page.evaluate(() => [...document.querySelectorAll(".note-rich .ProseMirror > *")].map((el) => el.classList.contains("nf-folded-away")));
const hidden = await page.locator(".note-rich .nf-folded-away").count();
ok(!folded[0] && !folded[1] && folded.slice(2).every(Boolean), `what follows the heading is folded away, nothing above it  ${JSON.stringify(folded)}`);
ok(await page.getByRole("button", { name: "Expand Heading" }).count() === 1, "and its arrow now expands it");
await page.waitForTimeout(1500);
ok(await page.evaluate(() => (window.__noteSaves ?? []).length) === saves, "folding saves nothing");

// Another note, then back: still folded.
await page.locator(".note-row").filter({ hasNotText: "Curtains" }).first().click();
await page.waitForTimeout(400);
await page.locator(".note-row", { hasText: "Curtains" }).first().click();
await page.waitForTimeout(500);
ok(await page.locator(".note-rich .nf-folded-away").count() === hidden, "opened again, it is still folded");
await page.getByRole("button", { name: "Expand Heading" }).click();
await page.waitForTimeout(200);
ok(await page.locator(".note-rich .nf-folded-away").count() === 0, "expanded, every line is back");
await b.close();
process.exitCode = failures ? 1 : 0;
