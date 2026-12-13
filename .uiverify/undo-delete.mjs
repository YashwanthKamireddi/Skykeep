// Undo a delete, as Edit ▸ Undo does in Finder, Photos and Contacts on the Mac: the toast that
// says what went carries Undo, and Ctrl+Z does the same after it, unless a field being typed
// in keeps the key for its own undo.
//   Drive: put back from Recently Deleted, with the etag Recently Deleted holds; a refusal
//          says so and points there.
//   Photos: the delete flag taken off at once, the photo back in its place in the grid; a photo
//          removed from an album put back where it was; a deleted album restored, the same one.
//   Contacts: the card made again (a new id, selected), back in its list once Apple has the
//          card, its addresses with it.
import { engine } from "./engine.mjs";
import { SERVICES, autoConfirm, installStub, openScreen } from "./stub.mjs";
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const toastWith = (page, text) => page.locator(".toast-host [role=group]", { hasText: text });
const undoBy = async (page, how, text) => {
  if (how === "toast") await toastWith(page, text).locator(".toast-action", { hasText: "Undo" }).click();
  else await page.keyboard.press("Control+z");
};

async function fresh(opts, setup) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, ...opts });
  await ctx.addInitScript(autoConfirm);
  if (setup) await ctx.addInitScript(setup);
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  return { ctx, page };
}

// ---- Drive ----
for (const how of ["toast", "key"]) {
  const { ctx, page } = await fresh({ driveFixture: true }, () => {
    const f = (id, name) => ({ drivewsid: `FILE::${id}`, parentId: null, name, extension: "pdf", kind: "FILE",
      size: 1000, childCount: null, createdAt: 1787000000, modifiedAt: 1788000000, etag: `live-${id}` });
    window.__driveIn = { "FOLDER::com.apple.CloudDocs::root": [f("x", "Report"), f("y", "Lease")] };
  });
  await openScreen(page, "Drive");
  const row = (name) => page.locator(".drive-rows .drive-name", { hasText: name });
  await row("Report").click();
  await page.keyboard.press("Delete");
  await page.waitForTimeout(200);
  ok((await row("Report").count()) === 0 && (await toastWith(page, "Moved “Report.pdf” to Recently Deleted").count()) === 1,
    `drive (${how}): the file leaves, and a toast says where it went, with Undo`);
  if (how === "key") {
    // The search field's own undo keeps the key while it is being typed in.
    await page.getByRole("textbox", { name: "Search iCloud Drive" }).or(page.locator(".drive-bar input")).first().focus();
    await page.keyboard.press("Control+z");
    await page.waitForTimeout(300);
    ok(!(await page.evaluate(() => window.__trashBatches?.length)), "drive (key): Ctrl+Z in the search field is the field's, not Undo");
    await page.locator(".drive-rows").click({ position: { x: 5, y: 300 } }).catch(() => {});
    await page.evaluate(() => document.activeElement?.blur());
  }
  await undoBy(page, how, "Recently Deleted");
  await row("Report").waitFor({ timeout: 3000 }).catch(() => {});
  const batch = await page.evaluate(() => window.__trashBatches?.at(-1));
  ok(batch?.recover === true && batch.ids.join() === "FILE::x" && batch.etags.join() === "trash-FILE::x",
    `drive (${how}): put back from Recently Deleted with the etag it has there  ${JSON.stringify(batch)}`);
  ok((await row("Report").count()) === 1, `drive (${how}): the file is back in its folder`);
  ok((await toastWith(page, "Moved “Report.pdf”").count()) === 0, `drive (${how}): the toast goes once it is undone`);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(300);
  ok((await page.evaluate(() => window.__trashBatches.length)) === 1, `drive (${how}): undone once, Ctrl+Z again does nothing more`);
  await ctx.close();
}
{
  // Apple will not put it back: it leaves the folder again, and the person is told where it is.
  const { ctx, page } = await fresh({ driveFixture: true }, () => {
    window.__driveIn = { "FOLDER::com.apple.CloudDocs::root": [{ drivewsid: "FILE::x", parentId: null, name: "Report", extension: "pdf",
      kind: "FILE", size: 1000, childCount: null, createdAt: 1787000000, modifiedAt: 1788000000, etag: "live" }] };
    window.__putBackFail = "Apple turned it down.";
  });
  await openScreen(page, "Drive");
  const row = () => page.locator(".drive-rows .drive-name", { hasText: "Report" });
  await row().click();
  await page.keyboard.press("Delete");
  await page.waitForTimeout(200);
  await page.keyboard.press("Control+z");
  const alert = page.locator('[role="alert"]', { hasText: "still in Recently Deleted" });
  await alert.waitFor({ timeout: 3000 }).catch(() => {});
  ok((await alert.count()) === 1 && (await row().count()) === 0, "drive: a put-back Apple refuses says so, points to Recently Deleted, and the file stays out");
  await ctx.close();
}

// ---- Photos ----
for (const how of ["toast", "key"]) {
  const { ctx, page } = await fresh({});
  await openScreen(page, "Photos");
  await page.locator(".px-tile").first().waitFor();
  const order = () => page.locator(".px-tile[data-id]").evaluateAll((ts) => ts.map((t) => t.dataset.id));
  const before = await order();
  const victim = before[1];
  await page.locator(`.px-tile[data-id="${victim}"]`).click();
  await page.keyboard.press("Delete");
  await page.waitForTimeout(250);
  ok(!(await order()).includes(victim) && (await toastWith(page, "Deleted 1 item").count()) === 1, `photos (${how}): the photo leaves, a toast says so, with Undo`);
  await undoBy(page, how, "Deleted 1 item");
  // At once: before Apple's answer, the photo is back where it stood.
  await page.waitForTimeout(60);
  ok(JSON.stringify(await order()) === JSON.stringify(before), `photos (${how}): back at once, in its place`);
  const flag = await page.evaluate(() => window.__flags?.at(-1));
  ok(flag?.id === victim && flag.flag === "deleted" && flag.on === false, `photos (${how}): the delete flag taken off  ${JSON.stringify(flag)}`);
  await ctx.close();
}
{
  // In the viewer: Ctrl+Z brings the photo back and shows it again.
  const { ctx, page } = await fresh({});
  await openScreen(page, "Photos");
  await page.locator(".px-tile").first().waitFor();
  const ids = await page.locator(".px-tile[data-id]").evaluateAll((ts) => ts.map((t) => t.dataset.id));
  const victim = ids[2];
  await page.locator(`.px-tile[data-id="${victim}"]`).dblclick();
  await page.locator(".px-viewer").waitFor();
  await page.keyboard.press("Delete");
  await page.waitForTimeout(400);
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(400);
  const shown = await page.locator(".px-viewer").getAttribute("aria-label").catch(() => null);
  const name = await page.evaluate((id) => window.__photos.find((p) => p.id === id).filename, victim);
  ok(shown === name, `photos: Ctrl+Z in the viewer brings the photo back and shows it  ${shown}`);
  await ctx.close();
}

{
  // Remove from Album and Delete Album, as Edit ▸ Undo in Photos: back in the album where each
  // was, and the same album back (not a new one) with its photos.
  const { ctx, page } = await fresh({});
  await openScreen(page, "Photos");
  const albumRow = (name) => page.locator(".px-albums .px-source", { hasText: name });
  await albumRow("Trips").click();
  await page.locator(".px-tile").first().waitFor();
  const order = () => page.locator(".px-tile[data-id]").evaluateAll((ts) => ts.map((t) => t.dataset.id));
  const before = await order();
  await page.locator(`.px-tile[data-id="${before[0]}"]`).click({ button: "right" });
  await page.locator(".row-menu").getByText("Remove from Album").click();
  await page.waitForTimeout(300);
  ok((await order()).length === before.length - 1 && (await toastWith(page, "Removed 1 item from “Trips”").count()) === 1, "photos album: Remove leaves a toast with Undo");
  await undoBy(page, "key", "Removed");
  await page.waitForTimeout(400);
  const back = await page.evaluate(() => window.__albumCalls.filter((c) => c.cmd === "photos_album_put_back").at(-1)?.args);
  ok(back?.album === "AL1" && back.items.length === 1 && back.items[0][0] === before[0] && back.items[0][1] === 1024, `photos album: put back where it was  ${JSON.stringify(back)}`);
  ok(JSON.stringify(await order()) === JSON.stringify(before), "photos album: back in its place in the album");

  await albumRow("Trips").click({ button: "right" });
  await page.locator(".row-menu").getByText("Delete Album").click();
  await page.waitForTimeout(300);
  ok((await albumRow("Trips").count()) === 0 && (await toastWith(page, "Deleted “Trips”").count()) === 1, "photos album: Delete Album leaves a toast with Undo");
  await undoBy(page, "toast", "Deleted “Trips”");
  await page.waitForTimeout(400);
  const restored = await page.evaluate(() => window.__albumCalls.filter((c) => c.cmd === "photos_album_restore").at(-1)?.args);
  ok(restored?.deleted?.[0]?.album?.id === "AL1" && restored.deleted[0].items.length === 2, `photos album: the same album restored, with its photos  ${JSON.stringify(restored)}`);
  ok((await albumRow("Trips").count()) === 1, "photos album: back in the sidebar");
  await ctx.close();
}

// ---- Notes ----
// To Recently Deleted, as Delete does; Undo moves it back to its folder and opens it again.
for (const how of ["toast", "key"]) {
  const { ctx, page } = await fresh({ notesFixture: true }, () => { window.__trashOnDelete = true; });
  await openScreen(page, "Notes");
  const row = page.locator('.note-row[data-guid="n1"]');
  await row.click();
  await page.locator('.note-bar-actions button[aria-label="Delete"]').click();
  await page.waitForTimeout(300);
  ok((await row.count()) === 0 && (await toastWith(page, "Moved “Curtains” to Recently Deleted").count()) === 1,
    `notes (${how}): the note leaves, and a toast says where it went, with Undo`);
  if (how === "key") await page.locator(".note-row").first().focus();
  await undoBy(page, how, "Recently Deleted");
  await row.waitFor({ timeout: 3000 }).catch(() => {});
  const move = await page.evaluate(() => window.__noteMoves?.at(-1));
  ok(move?.guid === "n1" && move.folderGuid === "f1", `notes (${how}): moved back to the folder it was deleted from  ${JSON.stringify(move)}`);
  ok((await row.count()) === 1 && (await row.getAttribute("aria-selected")) === "true", `notes (${how}): back in the list, and open again`);
  await page.locator(".note-row").first().focus();
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(300);
  ok((await page.evaluate(() => window.__noteMoves.length)) === 1, `notes (${how}): undone once, Ctrl+Z again does nothing more`);
  await ctx.close();
}

// ---- Contacts ----
const contactsSetup = () => {
  window.__contactsLive = true;
  // My Card is someone not deleted here: My Card itself is never offered back (below).
  window.__me = "c4";
  // Zoya's card holds her addresses' lines; the parts are the stub's own (Berlin, Bengaluru).
  window.__contactList[0].methods.push({ kind: "address", label: "HOME", value: "Hauptstraße 5\nBerlin" });
};
for (const how of ["toast", "key"]) {
  const { ctx, page } = await fresh({ contactsFixture: true }, contactsSetup);
  await openScreen(page, "Contacts");
  const row = (name) => page.locator(".contact-row", { hasText: name });
  await row("Amma").click();
  await page.keyboard.press("Delete");
  await page.waitForTimeout(250);
  ok((await row("Amma").count()) === 0 && (await toastWith(page, "Deleted Amma").count()) === 1, `contacts (${how}): the card leaves, a toast says so, with Undo`);
  const next = await page.evaluate(() => `C-new-${(window.__contactSaves?.length ?? 0) + 1}`);
  // Apple does not have the card yet: it is put in its list only once it has.
  await page.evaluate((guid) => { window.__outbox = { waiting: [{ service: "contacts", record: guid, kind: "save" }], refused: [] }; }, next);
  await undoBy(page, how, "Deleted Amma");
  await page.waitForTimeout(150);
  const save = await page.evaluate(() => window.__contactSaves?.at(-1));
  ok(save?.contact.guid === "" && save.contact.firstName === "Amma" && save.base === null, `contacts (${how}): the card is made again`);
  ok((await row("Amma").count()) === 1, `contacts (${how}): back in the list at once`);
  await page.waitForTimeout(400);
  const selected = await page.locator('.contact-row[aria-selected="true"]').getAttribute("data-guid");
  ok(selected === next, `contacts (${how}): the card that came back is selected, under its new id  ${selected}`);
  ok(!(await page.evaluate(() => window.__listWrites?.length)), `contacts (${how}): not put in its list before Apple has the card`);
  await page.evaluate(() => { window.__outbox = { waiting: [], refused: [] }; window.__emit("quince://outbox-changed", { services: ["contacts"] }); });
  await page.waitForTimeout(300);
  const write = await page.evaluate(() => window.__listWrites?.at(-1));
  ok(write?.guid === "L1" && JSON.stringify(write.add) === JSON.stringify([next]), `contacts (${how}): back in Family once Apple has it  ${JSON.stringify(write)}`);
  await ctx.close();
}
{
  // Several at once, and a card with addresses: all come back, the addresses part by part.
  const { ctx, page } = await fresh({ contactsFixture: true }, contactsSetup);
  await openScreen(page, "Contacts");
  const row = (name) => page.locator(".contact-row", { hasText: name });
  await row("Zoya").click();
  await row("Northfield").click({ modifiers: ["Control"] });
  await page.keyboard.press("Delete");
  await page.waitForTimeout(300);
  ok((await row("Zoya").count()) === 0 && (await toastWith(page, "Deleted 2 contacts").count()) === 1, "contacts: two deleted, said as two");
  await page.keyboard.press("Control+z");
  await page.waitForTimeout(700);
  ok((await row("Zoya").count()) === 1 && (await row("Northfield").count()) === 1, "contacts: Ctrl+Z brings both back");
  const edits = await page.evaluate(() => window.__addressEdits ?? []);
  const zoya = await page.evaluate(() => window.__contactList.find((c) => c.firstName === "Zoya")?.guid);
  ok(edits.length === 1 && edits[0].guid === zoya && edits[0].edits.map((e) => e.op + ":" + e.address.city).join() === "add:Berlin,add:Bengaluru",
    `contacts: her addresses go back on the new card, part by part  ${JSON.stringify(edits.map((e) => e.guid))}`);
  await ctx.close();
}

{
  // My Card, and a card with a picture, are not offered back: undone, each would come back short
  // (Apple alone keeps the whole picture, and assigns My Card). The confirmation is all there is.
  const { ctx, page } = await fresh({ contactsFixture: true }, () => {
    window.__contactsLive = true;
    window.__me = "c1";
    window.__contactList[1].photoUrl = "photo/c2";
  });
  await openScreen(page, "Contacts");
  const row = (name) => page.locator(".contact-row", { hasText: name });
  for (const name of ["Zoya", "Amma"]) {
    await row(name).click();
    await page.keyboard.press("Delete");
    await page.waitForTimeout(300);
    ok((await row(name).count()) === 0 && (await toastWith(page, `Deleted ${name}`).count()) === 0, `contacts: ${name === "Zoya" ? "My Card" : "a card with a picture"} goes with no Undo offered`);
    await page.keyboard.press("Control+z");
    await page.waitForTimeout(400);
    ok((await row(name).count()) === 0 && !(await page.evaluate(() => (window.__contactSaves ?? []).length)), `contacts: and Ctrl+Z makes no half copy of it`);
  }
  await ctx.close();
}

await b.close();
process.exitCode = failures ? 1 : 0;
