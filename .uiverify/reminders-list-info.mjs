// List Details: Apple's twelve colours; choosing one shows at once and is sent as its
// CloudKit name.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
// Each list its own reminders, so Sort By's order is the open list's alone.
await ctx.addInitScript(() => { window.__filterLists = true; });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Reminders");
await page.waitForTimeout(300);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
// The name never runs under the ⋯ that appears over it.
await page.locator(".rx-list", { hasText: "Daily" }).hover();
const clash = await page.evaluate(() => {
  const row = [...document.querySelectorAll(".rx-list-row")].find((r) => r.textContent.includes("Daily"));
  const name = row.querySelector(".rx-list-name").getBoundingClientRect();
  const more = row.querySelector(".rx-list-more").getBoundingClientRect();
  return name.right - parseFloat(getComputedStyle(row.querySelector(".rx-list-name")).paddingRight) > more.left;
});
ok(!clash, "a pointed-at list's name stops short of its ⋯");
await page.locator(".rx-list", { hasText: "Daily" }).hover();
// One ⋯ on the row, not three buttons over its name.
ok((await page.locator(".rx-list-row", { hasText: "Daily" }).getByRole("button").count()) === 2, "a list row has its name and one ⋯, nothing more");
await page.getByRole("button", { name: "Actions for Daily" }).click();
await page.getByRole("menuitem", { name: "List Details" }).click();
await page.waitForTimeout(200);
ok((await page.getByRole("radiogroup", { name: "Colour" }).getByRole("radio").count()) === 12, "Apple’s twelve colours are offered");
await page.getByRole("radio", { name: "purple" }).click();
await page.getByRole("button", { name: "Done" }).click();
await page.waitForTimeout(150);
const dot = await page.locator(".rx-list", { hasText: "Daily" }).evaluate((el) => el.outerHTML.toLowerCase().includes("c077db") || el.outerHTML.includes("192, 119, 219"));
ok(dot, "the list takes the colour at once");
await page.waitForTimeout(300);
const sent = await page.evaluate(() => window.__listColours);
ok(JSON.stringify(sent) === JSON.stringify([["l1", "purple"]]), `sent by its CloudKit name  ${JSON.stringify(sent)}`);

// Sort By, as on the Mac and the iPhone: Manual and the four keys, the chosen one's two
// directions under them; a choice orders the list at once and goes to iCloud under the name
// Apple keeps on the list; refused, the list's order is put back and the reason said.
await page.locator(".rx-list", { hasText: "Daily" }).click();
await page.waitForTimeout(200);
// The reminders still to do, in the order shown (what is done stays after them).
const guids = () => page.$$eval(".rx-rows .rx-row", (rows) => rows.map((r) => r.dataset.guid).filter((g) => g !== "r4"));
const before = await guids();
await page.getByRole("button", { name: "Sort By" }).click();
const items = await page.locator(".row-menu [role^=menuitem]").allTextContents();
ok(["Manual", "Due Date", "Creation Date", "Priority", "Title"].every((w) => items.some((i) => i.includes(w))), `Sort By offers Apple's five orders  ${JSON.stringify(items)}`);
ok((await page.locator('.row-menu [aria-checked="true"]', { hasText: /Manual$/ }).count()) === 1, "a list never sorted is Manual");
await page.locator(".row-menu [role^=menuitem]", { hasText: /Title$/ }).click();
await page.waitForTimeout(250);
const titled = await guids();
ok(JSON.stringify(titled) === JSON.stringify(["r2", "r1"]), `Title orders the list at once  ${JSON.stringify(before)} → ${JSON.stringify(titled)}`);
ok(JSON.stringify(await page.evaluate(() => window.__listSorts)) === JSON.stringify([["l1", "title_asc"]]), "sent as the list's own SortingStyle, title_asc");
await page.getByRole("button", { name: "Sort By" }).click();
const directions = await page.locator(".row-menu [role^=menuitem]").allTextContents();
ok(directions.some((d) => d.includes("Ascending")) && directions.some((d) => d.includes("Descending")), `the chosen key offers its two directions  ${JSON.stringify(directions)}`);
await page.locator(".row-menu [role^=menuitem]", { hasText: "Descending" }).click();
await page.waitForTimeout(250);
ok(JSON.stringify(await guids()) === JSON.stringify(["r1", "r2"]), "Descending turns it round");
// The list's own ⋯ in the sidebar offers the same, with the choice marked.
await page.locator(".rx-list", { hasText: "Daily" }).hover();
await page.getByRole("button", { name: "Actions for Daily" }).click();
await page.locator(".row-menu [role^=menuitem]", { hasText: "Sort By" }).hover();
await page.waitForTimeout(200);
ok((await page.locator('.row-menu [aria-checked="true"]', { hasText: /Title$/ }).count()) === 1, "the sidebar's Sort By marks Title");
await page.keyboard.press("Escape");
await page.keyboard.press("Escape");
// Refused: put back.
await page.evaluate(() => { window.__sortRefused = true; });
await page.getByRole("button", { name: "Sort By" }).click();
await page.locator(".row-menu [role^=menuitem]", { hasText: "Manual" }).click();
await page.waitForTimeout(300);
await page.getByRole("button", { name: "Sort By" }).click();
ok((await page.locator('.row-menu [aria-checked="true"]', { hasText: /Title$/ }).count()) === 1, "a refused choice is put back");
ok((await page.locator(".toast-host").textContent()).includes("didn’t take"), "and the reason is said");
await page.keyboard.press("Escape");
await b.close();
process.exitCode = failures ? 1 : 0;
