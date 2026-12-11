// List Details: Apple's list icons. Each is named for a screen reader; one picked shows on
// the list at once and is sent under Apple's own name (`shopping1`), the plain list as null
// (written `default`); refused, the list's icon is put back and the reason said. The grid is
// one Tab stop, arrows moving the choice, as a radio group's are.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
// GYM already carries an icon, as the phone set it; Life Goals Apple's `default`. Set before the
// stub, which reads it as it starts.
await ctx.addInitScript(() => { window.__listEmblems = { l2: "fitness", l3: "default" }; });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, remindersFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Reminders");
await page.locator(".rx-list", { hasText: "Daily" }).waitFor();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

const details = async (name) => {
  await page.locator(".rx-list", { hasText: name }).hover();
  await page.getByRole("button", { name: `Actions for ${name}` }).click();
  await page.getByRole("menuitem", { name: "List Details" }).click();
  await page.locator(".rx-info").waitFor();
};
const icons = () => page.getByRole("radiogroup", { name: "List Icon" });
const checked = () => icons().locator('[role="radio"][aria-checked="true"]').getAttribute("aria-label");
// The glyph a list's row draws, by lucide's class for it.
const rowGlyph = (name) => page.locator(".rx-list", { hasText: name }).first().evaluate((el) =>
  [...el.querySelectorAll("svg")].map((s) => s.getAttribute("class") ?? "").find((c) => c.includes("lucide-")) ?? "");

await details("Daily");
const names = await icons().getByRole("radio").evaluateAll((els) => els.map((e) => e.getAttribute("aria-label")));
// The plain list and every one of Apple’s 70 named icons (docs/icloud-web/reminders.md).
ok(names.length === 71, `the plain list and Apple’s 70 icons are offered  (${names.length})`);
ok(names.includes("Shopping 1") && names.includes("Fitness") && names.includes("Symbol 7"), `each named by its family and number  ${names.slice(0, 4).join(", ")}…`);
ok(!names.some((n) => /^[a-z]+\d*$/.test(n ?? "")), "no raw CloudKit names read out");
ok(new Set(names).size === names.length, "no two share a name");
ok((await checked()) === "Bulleted List", `a list with no icon has the plain one chosen  (${await checked()})`);
const tabStops = await icons().locator('[role="radio"][tabindex="0"]').count();
ok(tabStops === 1, `the grid is one Tab stop  (${tabStops})`);

await icons().getByRole("radio", { name: "Shopping 1" }).click();
ok(await page.locator(".rx-info-mark svg.lucide-shopping-basket").count() === 1, "the sheet's mark shows the picked icon");
// Arrows move the choice, focus with it.
await page.keyboard.press("ArrowRight");
ok((await checked()) === "Shopping 2", `→ chooses the next icon  (${await checked()})`);
ok(await page.evaluate(() => document.activeElement?.getAttribute("aria-label")) === "Shopping 2", "and the focus goes with it");
await page.keyboard.press("ArrowLeft");
ok((await checked()) === "Shopping 1", "← back");
// Apple's answer held back: the list shows the icon before it comes.
await page.evaluate(() => { window.__emblemHold = true; });
await page.getByRole("button", { name: "Done" }).click();
await page.locator(".rx-info").waitFor({ state: "detached" });
await page.waitForFunction(() => (window.__listEmblemWrites ?? []).length === 1 && window.__emblemRelease);
ok((await rowGlyph("Daily")).includes("lucide-shopping-basket"), `the list takes the icon at once  (${await rowGlyph("Daily")})`);
await page.evaluate(() => { window.__emblemHold = false; window.__emblemRelease(); });
ok(JSON.stringify(await page.evaluate(() => window.__listEmblemWrites)) === JSON.stringify([["l1", "shopping1"]]), "sent under Apple's name, shopping1");

// Open again: the icon it has is the one chosen. Nothing changed, nothing sent.
await details("Daily");
ok((await checked()) === "Shopping 1", `the list's icon is the chosen one  (${await checked()})`);
await page.getByRole("button", { name: "Done" }).click();
await page.locator(".rx-info").waitFor({ state: "detached" });
ok((await page.evaluate(() => window.__listEmblemWrites.length)) === 1, "Done with no change sends nothing");

// The plain list again: sent as null, which the app writes as Apple's `default`.
await details("Daily");
await icons().getByRole("radio", { name: "Bulleted List" }).click();
await page.getByRole("button", { name: "Done" }).click();
await page.waitForFunction(() => window.__listEmblemWrites.length === 2);
ok(JSON.stringify((await page.evaluate(() => window.__listEmblemWrites))[1]) === JSON.stringify(["l1", null]), "the plain list is sent as no icon");
ok((await rowGlyph("Daily")).includes("lucide-list"), `and the row shows the plain list  (${await rowGlyph("Daily")})`);

// An icon set on the phone is the chosen one; Apple's `default` is the plain list.
await details("GYM");
ok((await checked()) === "Fitness", `GYM's own icon is chosen  (${await checked()})`);
await page.keyboard.press("Escape");
await page.locator(".rx-info").waitFor({ state: "detached" });
await details("Life Goals");
ok((await checked()) === "Bulleted List", `Apple's default reads as the plain list  (${await checked()})`);
await page.keyboard.press("Escape");
await page.locator(".rx-info").waitFor({ state: "detached" });

// Refused: the list's icon is put back, and the reason said.
await page.evaluate(() => { window.__emblemRefused = true; window.__emblemHold = true; });
const was = await rowGlyph("GYM");
await details("GYM");
await icons().getByRole("radio", { name: "Pets 2" }).click();
await page.getByRole("button", { name: "Done" }).click();
await page.waitForFunction(() => window.__listEmblemWrites.length === 3 && window.__emblemRelease);
const shown = await rowGlyph("GYM");
ok(shown.includes("lucide-rabbit"), `shown at once while Apple answers  (${shown})`);
await page.evaluate(() => { window.__emblemHold = false; window.__emblemRelease(); });
await page.locator(".toast-host", { hasText: "didn’t take" }).waitFor();
await page.waitForFunction(() => {
  const row = [...document.querySelectorAll(".rx-list")].find((r) => r.textContent.includes("GYM"));
  return !!row?.querySelector("svg.lucide-dumbbell");
});
ok((await rowGlyph("GYM")) === was, `a refused icon is put back  (${shown} → ${await rowGlyph("GYM")})`);
ok((await page.locator(".toast-host").textContent()).includes("didn’t take"), "and the reason is said");
await b.close();
process.exitCode = failures ? 1 : 0;
