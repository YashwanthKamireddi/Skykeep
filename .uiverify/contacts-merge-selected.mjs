// Card › Merge Selected Cards, as Contacts on the Mac: two cards chosen become one, as
// Duplicates merges them, with Undo; the card they became is the one shown after.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, contactsFixture: true });
const page = await ctx.newPage();
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Contacts");
await page.waitForTimeout(400);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const rows = () => page.locator(".contact-row").count();
const before = await rows();

await page.locator(".contact-row", { hasText: "Zoya Ahuja" }).click();
const merge = page.getByRole("button", { name: "Merge Selected Cards" });
ok(await merge.count() === 0, "one card chosen: nothing to merge");
await page.locator(".contact-row", { hasText: "Northfield" }).click({ modifiers: ["Control"] });
ok(await merge.count() === 1, "two chosen: Merge Selected Cards is offered");
await merge.click();
await page.waitForTimeout(300);
const sent = await page.evaluate(() => window.__merges?.at(-1));
ok(sent?.guids?.length === 2, `the merge names both cards  ${JSON.stringify(sent)}`);
ok((await rows()) === before - 1, "one card where there were two, at once");
ok(await page.locator(".contact-many").count() === 0 && await page.locator(".contact-detail").count() === 1, "the card they became is shown, not the selection");
const toastText = await page.locator(".toast").last().innerText();
ok(/Undo/.test(toastText), `said, with Undo  ${toastText}`);
await page.locator(".toast").getByRole("button", { name: "Undo" }).click();
await page.waitForTimeout(300);
ok((await rows()) === before, "Undo brings both back");
ok(errors.length === 0, `no page errors  ${errors.join(" | ")}`);
await b.close();
process.exitCode = failures ? 1 : 0;
