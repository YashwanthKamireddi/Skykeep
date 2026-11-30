// Search in Drive, as icloud.com's iCloud Drive and Finder have it: a field last in the
// toolbar (Ctrl+F), every file and folder whose name holds the words, each with the folder
// it is in; the folder's rows come back when the field is cleared. A folder found opens; a
// file's menu shows it in its folder, selected.
// node .uiverify/drive-search.mjs [shots-dir]   (ENGINE=webkit for WebKit)
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const shots = process.argv[2];
const b = await engine.launch();
let failures = 0;
const ok = (pass, yes, no) => { console.log(pass ? `PASS ${yes}` : `FAIL ${no}`); if (!pass) failures++; };

for (const scheme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: scheme });
  await ctx.addInitScript(() => { window.__driveItems = true; });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, driveFixture: true });
  const page = await ctx.newPage();
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Drive");
  await page.locator(".drive-rows [data-id]").first().waitFor();

  const field = page.getByRole("searchbox", { name: "Search iCloud Drive" });
  // Ctrl+F, from the folder, goes to the field.
  await page.locator(".drive-rows [data-id]").first().click();
  await page.keyboard.press("Control+f");
  ok(await field.evaluate((el) => el === document.activeElement), `${scheme}: Ctrl+F goes to Drive's search field`, `${scheme}: Ctrl+F left the focus on ${await page.evaluate(() => document.activeElement?.outerHTML.slice(0, 80))}`);

  await page.keyboard.type("semester");
  const results = page.locator(".drive-results [data-id]");
  await results.first().waitFor({ timeout: 5000 }).catch(() => {});
  const rows = await results.allInnerTexts();
  ok(rows.length === 1 && /Semester Plan\.pdf/.test(rows[0]) && /iCloud Drive/.test(rows[0]),
    `${scheme}: it finds the file by its name and says the folder it is in`, `${scheme}: results ${JSON.stringify(rows)}`);
  ok(await page.locator(".drive-results mark.drive-found").first().innerText().catch(() => "") === "Semester",
    `${scheme}: the words found are marked`, `${scheme}: no mark on the found word`);
  ok(await page.locator(".drive > .drive-rows").isHidden(), `${scheme}: the folder's own rows step aside`, `${scheme}: the folder's rows still show under the results`);
  ok(/Results for “semester”/.test(await page.locator(".drive-title").innerText()), `${scheme}: the bar says what is searched`, `${scheme}: the bar says ${JSON.stringify(await page.locator(".drive-title").innerText())}`);
  if (shots) await page.screenshot({ path: `${shots}/drive-search-${engineName}-${scheme}.png` });

  if (scheme === "light") {
    // Show in Enclosing Folder: the search clears, and the file is selected in its folder.
    await results.first().click({ button: "right" });
    await page.getByRole("menuitem", { name: "Show in Enclosing Folder" }).click();
    await page.waitForTimeout(300);
    ok(await field.inputValue() === "", "Show in Enclosing Folder clears the search", "the search stayed");
    const chosen = page.locator('.drive > .drive-rows [data-id="FILE::d"] .drive-row-hit');
    ok(await chosen.getAttribute("aria-pressed").catch(() => null) === "true", "and the file is selected in its folder", "the file is not selected in its folder");

    // A folder found opens on a double-click.
    await field.fill("down");
    await results.first().waitFor({ timeout: 5000 }).catch(() => {});
    await results.first().locator(".drive-row-hit").dblclick();
    await page.waitForTimeout(400);
    const title = await page.locator(".drive-title").innerText();
    ok(/Downloads/.test(title) && await field.inputValue() === "", "a folder found opens on a double-click", `the bar says ${JSON.stringify(title)}`);

    // Nothing found: said so, in Apple's words; Escape gives the folder back.
    await field.fill("zzzz");
    // Waited for by its words: the loading line is an empty-state too, and was read instead.
    await page.locator(".drive-results .empty-state", { hasText: "Nothing matches" }).waitFor({ timeout: 5000 }).catch(() => {});
    ok(/Nothing matches “zzzz”/.test(await page.locator(".drive-results").innerText().catch(() => "")), "nothing found is said plainly", "no word for nothing found");
    await field.press("Escape");
    await page.waitForTimeout(200);
    ok(await page.locator(".drive-results").count() === 0 && await page.locator(".drive > .drive-rows").isVisible(), "Escape clears it and the folder's rows come back", "the results stayed after Escape");
  }
  await ctx.close();
}

// The smallest window Skykeep is made for: the field still fits in the bar, whole and usable.
{
  const ctx = await b.newContext({ viewport: { width: 800, height: 600 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, driveFixture: true });
  const page = await ctx.newPage();
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Drive");
  await page.locator(".drive-rows [data-id]").first().waitFor();
  const box = await page.locator(".drive-search").boundingBox();
  const upload = await page.getByRole("button", { name: "Upload" }).boundingBox();
  ok(Boolean(box && box.x + box.width <= 800 && box.width >= 100 && upload && box.y < upload.y + upload.height),
    "at 800×600 the field fits in the bar, beside Upload", `at 800×600 the field is at ${JSON.stringify(box)}, Upload at ${JSON.stringify(upload)}`);
  if (shots) await page.screenshot({ path: `${shots}/drive-search-${engineName}-narrow.png` });
  await ctx.close();
}

await b.close();
process.exitCode = failures === 0 ? 0 : 1;
