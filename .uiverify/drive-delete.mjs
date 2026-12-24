// Deleting in Drive: to Recently Deleted at once and back with the reason if Apple refuses; a
// folder changed on another device is asked about first; Recently Deleted recovers, and
// Delete Now asks.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

// Drive delete, as Finder: no question (it goes to Recently Deleted), gone at once though
// Apple takes 1.5 s, and back with the reason if Apple refuses.
async function drive_delete() {
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
for (const refuse of [false, true]) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, driveFixture: true });
  await ctx.addInitScript((refuse) => {
    const wrap = () => {
      const t = window.__TAURI_INTERNALS__;
      if (!t || t.__slow) return;
      const inner = t.invoke;
      t.invoke = async (cmd, args) => {
        if (cmd === "drive_delete") {
          await new Promise((r) => setTimeout(r, 1500));
          if (refuse) throw "iCloud didn't accept that change, so nothing was saved.";
        }
        return inner(cmd, args);
      };
      t.__slow = true;
    };
    wrap(); document.addEventListener("DOMContentLoaded", wrap);
  }, refuse);
  const page = await ctx.newPage();
  let asked = false;
  page.on("dialog", (d) => { asked = true; d.accept(); });
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Drive");
  await page.waitForTimeout(300);
  await page.getByRole("button", { name: "Actions for Semester Plan.pdf" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await page.waitForTimeout(150);
  const row = () => page.locator(".drive-rows .drive-name", { hasText: "Semester Plan" }).count();
  if (!refuse) {
    ok(!asked, "Delete asks nothing: it goes to Recently Deleted");
    ok((await row()) === 0, "the file leaves at once");
  } else {
    await page.waitForTimeout(1700);
    ok((await row()) === 1 && (await page.locator('[role="alert"]').count()) === 1, "a refused delete brings the file back, with the reason");
  }
  await ctx.close();
}
await b.close();
return failures;
}

// Drive delete of a folder that changed on another device since it was shown: not deleted
// silently — asked, with what the folder holds now and what was added; kept on Cancel; on
// "Delete Anyway" deleted as the version just shown. An unchanged folder asks nothing.
async function drive_delete_changed() {
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

async function open(changed) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, driveFixture: true });
  if (changed) await ctx.addInitScript(() => {
    window.__driveChanged = { "FOLDER::a": { items: 12, added: 3, changed: 0, gone: 0, etag: "w9" } };
  });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); process.exitCode = 1; });
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Drive");
  await page.waitForTimeout(300);
  return { ctx, page };
}
const del = async (page) => {
  await page.getByRole("button", { name: "Actions for Downloads" }).click();
  await page.getByRole("menuitem", { name: "Delete" }).click();
  await page.waitForTimeout(250);
};
const row = (page) => page.locator(".drive-rows .drive-name", { hasText: "Downloads" }).count();
const sheet = (page) => page.getByRole("alertdialog").or(page.getByRole("dialog"));

{
  const { ctx, page } = await open(false);
  await del(page);
  ok((await sheet(page).count()) === 0, "an unchanged folder is deleted with no question");
  ok((await page.evaluate(() => window.__driveDeleted ?? [])).includes("FOLDER::a"), "and it is deleted");
  await ctx.close();
}
{
  const { ctx, page } = await open(true);
  await del(page);
  const text = (await sheet(page).count()) ? await sheet(page).first().innerText() : "";
  ok(/now has 12 items, with 3 items added since it was shown here/.test(text), `a changed folder is asked about as it now stands  ${JSON.stringify(text)}`);
  ok(!(await page.evaluate(() => window.__driveDeleted ?? [])).includes("FOLDER::a"), "nothing deleted before the answer");
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.waitForTimeout(250);
  ok((await row(page)) === 1, "Cancel keeps it, back in its place");
  ok(!(await page.locator(".drive-error, [role=alert]").filter({ hasText: /kept/ }).count()), "and says no error for it");

  await del(page);
  await page.getByRole("button", { name: "Delete Anyway" }).click();
  await page.waitForTimeout(300);
  ok((await page.evaluate(() => window.__driveDeleted ?? [])).includes("FOLDER::a"), "Delete Anyway deletes the version just shown");
  ok((await row(page)) === 0, "and it leaves");
  await ctx.close();
}
await b.close();
return failures;
}

// Drive's Recently Deleted: listed, Recover and Delete Now each leave the list at once,
// Delete Now asks first and does nothing if declined.
async function drive_trash() {
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, driveFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Drive");
await page.waitForTimeout(300);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

await page.getByRole("button", { name: "Recently Deleted" }).click();
await page.waitForTimeout(300);
const names = () => page.locator(".drive-rows .drive-name").allInnerTexts();
ok(JSON.stringify(await names()) === JSON.stringify(["Old notes.pdf", "Wallpaper.jpg"]), `Recently Deleted lists what was deleted  ${JSON.stringify(await names())}`);

const notes = await page.locator("li", { hasText: "Old notes" }).innerText();
ok(/21 days/.test(notes) && /From Downloads/.test(notes), `each shows its time left and where it came from  [${notes.replace(/\s+/g, " ")}]`);
ok((await page.locator("li", { hasText: "Wallpaper" }).locator(".is-soon").count()) === 1, "and one nearly gone is marked so");
await page.locator("li", { hasText: "Old notes" }).getByRole("button", { name: "Recover" }).click();
await page.waitForTimeout(100);
ok(!(await names()).includes("Old notes.pdf"), "Recover takes it off the list at once");

await page.locator("li", { hasText: "Wallpaper" }).getByRole("button", { name: "Delete Now" }).click();
await page.locator(".confirm").getByRole("button", { name: "Cancel" }).click();
await page.waitForTimeout(200);
ok((await names()).includes("Wallpaper.jpg"), "declining Delete Now keeps it");
await page.locator("li", { hasText: "Wallpaper" }).getByRole("button", { name: "Delete Now" }).click();
await page.locator(".confirm .confirm-answer").click();
await page.waitForTimeout(200);
const calls = await page.evaluate(() => window.__trashCalls);
ok(JSON.stringify(calls) === JSON.stringify([["drive_put_back", "FILE::t1"], ["drive_delete_forever", "FILE::t2"]]),
  `each went to Apple once, as asked  ${JSON.stringify(calls)}`);
ok((await page.locator(".empty-state-title", { hasText: "No Items" }).count()) === 1, "and an empty Recently Deleted says so");
await b.close();
return failures;
}

let failed = 0;
for (const part of [drive_delete, drive_delete_changed, drive_trash]) failed += await part();
if (failed) process.exitCode = 1;
