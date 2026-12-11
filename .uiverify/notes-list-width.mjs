// The list of notes, widened or narrowed at its edge as on the Mac: dragged, or with the arrow
// keys on the edge; kept between 220 and 420 px; the same width when Notes opens again; and no
// edge on a narrow window, where the list and the note take turns.
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };
const ctx = await b.newContext({ viewport: { width: 1300, height: 760 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
const page = await ctx.newPage();
page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
const open = async () => {
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.waitForSelector(".note-row");
  await page.waitForTimeout(400);
};
const listW = () => page.evaluate(() => Math.round(document.querySelector(".notes-list").getBoundingClientRect().width));
await open();
const edge = page.getByRole("separator", { name: "Resize notes list" });
ok(await edge.count() === 1, "the list's edge can be taken");
const start = await listW();
const box = await edge.boundingBox();
await page.mouse.move(box.x + box.width / 2, box.y + 200);
await page.mouse.down();
await page.mouse.move(box.x + box.width / 2 + 60, box.y + 200, { steps: 6 });
await page.mouse.up();
await page.waitForTimeout(150);
const dragged = await listW();
ok(Math.abs(dragged - (start + 60)) <= 4, `dragged 60 px wider (${start} → ${dragged})`);
await page.mouse.move(box.x + box.width / 2 + 60, box.y + 200);
await page.mouse.down();
await page.mouse.move(box.x + 900, box.y + 200, { steps: 6 });
await page.mouse.up();
ok(await listW() <= 421, `never wider than 420 px (${await listW()})`);
await edge.focus();
await page.keyboard.press("Home");
ok(Math.abs(await listW() - 220) <= 1, `Home: the narrowest, 220 px (${await listW()})`);
await page.keyboard.press("ArrowRight");
ok(Math.abs(await listW() - 230) <= 1, `an arrow moves it 10 px (${await listW()})`);
await open();
ok(Math.abs(await listW() - 230) <= 1, `the same width when Notes opens again (${await listW()})`);
await page.setViewportSize({ width: 900, height: 700 });
await page.waitForTimeout(200);
ok(!(await page.getByRole("separator", { name: "Resize notes list" }).isVisible()), "no edge on a narrow window");
await b.close();
process.exitCode = failures ? 1 : 0;
