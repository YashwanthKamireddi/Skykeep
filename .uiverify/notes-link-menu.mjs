// A link's own menu, as Notes on the Mac has it on a right-click: Open Link, Copy Link, Edit
// Link, Remove Link — each acting on the link clicked, not another in the note.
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

// Two links in the note, made as a person makes them (Ctrl+K on a selected line).
const link = async (line, address) => {
  const p = page.locator(".note-rich .nf-p", { hasText: line }).first();
  await p.click();
  await page.keyboard.press("End");
  await page.keyboard.press("Shift+Home");
  await page.keyboard.press("Control+k");
  await page.keyboard.type(address);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(150);
  return p;
};
const fan = await link(/^Fan/, "example.com");
const other = page.locator(".note-rich .nf-p").filter({ hasNotText: /^Fan/ }).filter({ hasText: /\w{3,}/ }).nth(1);
const otherText = (await other.innerText()).trim();
await link(otherText, "example.org");
ok(await page.locator('.note-rich a[href="https://example.org/"]').count() === 1, `a second link, on "${otherText}"`);

await fan.locator("a").click({ button: "right" });
const items = await page.locator('[role="menu"] [role="menuitem"]').allInnerTexts();
ok(JSON.stringify(items.map((s) => s.trim())) === JSON.stringify(["Open Link", "Copy Link", "Edit Link", "Remove Link"]), `Open, Copy, Edit and Remove  ${JSON.stringify(items)}`);
await page.getByRole("menuitem", { name: "Remove Link" }).click();
await page.waitForTimeout(150);
ok(await fan.locator("a").count() === 0, "Remove Link takes off the link clicked");
ok(await page.locator('.note-rich a[href="https://example.org/"]').count() === 1, "and leaves the other one");
ok((await fan.innerText()).startsWith("Fan"), "its words stay");

await page.locator('.note-rich a[href="https://example.org/"]').click({ button: "right" });
await page.getByRole("menuitem", { name: "Edit Link" }).click();
const box = page.getByRole("dialog", { name: "Edit Link" });
ok(await box.isVisible(), "Edit Link opens the box for that link");
await page.keyboard.press("Escape");
await b.close();
process.exitCode = failures ? 1 : 0;
