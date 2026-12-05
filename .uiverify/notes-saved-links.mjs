// A web page saved into a note on a phone (#519) is a card with its title and site that opens
// the page, as Notes draws one — never a file card whose click says it is no longer in iCloud.
// One whose address is not a web page shows its title and opens nothing.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
for (const theme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: theme });
  await ctx.addInitScript(() => { window.__savedLinkNote = true; });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
  await ctx.route("https://www.example.org/**", (r) => r.fulfill({ status: 200, body: "opened" }));
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); failures++; });
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.waitForTimeout(400);
  await page.locator(".note-row", { hasText: "Reading" }).first().click();
  const card = page.locator(".note-rich a.nf-link");
  await card.first().waitFor({ timeout: 5000 }).catch(() => {});
  ok((await card.count()) === 1, `${theme}: the saved page is a link card`);
  ok((await card.first().getAttribute("href")) === "https://www.example.org/guide", `${theme}: to its address`);
  const words = await card.first().innerText();
  ok(/Rust 2024 edition guide/.test(words) && /example\.org/.test(words) && !/www\./.test(words), `${theme}: with its title and site  ${JSON.stringify(words)}`);
  ok((await page.locator(".note-rich .nf-file").count()) === 0, `${theme}: and nothing is drawn as a file`);
  const look = await card.first().evaluate((el) => { const cs = getComputedStyle(el); return { deco: cs.textDecorationLine, w: el.getBoundingClientRect().width }; });
  ok(look.deco === "none" && look.w > 120 && look.w <= 420, `${theme}: a card, not underlined text  ${JSON.stringify(look)}`);
  const dead = page.locator(".note-rich span.nf-link");
  ok((await dead.count()) === 1 && /A local file/.test(await dead.innerText()), `${theme}: one that is not a web page shows its title, as no link`);
  await dead.click();
  await page.waitForTimeout(200);
  ok((await page.evaluate(() => window.__opened ?? [])).length === 0, `${theme}: and opens nothing`);
  const [nav] = await Promise.all([
    page.waitForEvent("framenavigated", { timeout: 3000 }).catch(() => null),
    card.first().click(),
  ]);
  ok(nav?.url() === "https://www.example.org/guide", `${theme}: a click opens the page  ${nav?.url()}`);
  ok((await page.evaluate(() => window.__opened ?? [])).length === 0, `${theme}: without asking for a file`);
  await ctx.close();
}
await b.close();
process.exitCode = failures ? 1 : 0;
