// Settings › Backup and Export › Back Up iCloud (photos, and iCloud Drive unless left out): off until a folder is chosen; once on, it says
// how far it is and where, with Change Folder and the switch to turn it off. "Include the Hidden
// album" shows always, and switching it on while locked asks for the unlock right there.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openSettings, openPane } from "./stub.mjs";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const shots = process.env.SHOTS;
for (const scheme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1180, height: 820 }, colorScheme: scheme });
  await ctx.addInitScript(() => { window.__pick = "/media/yash/Backup Drive"; });
  await ctx.addInitScript(() => { window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} }; });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openSettings(page);
  await page.waitForSelector(".settings");
  await openPane(page, "Backup");
  const section = page.locator("#pane-backup");
  const row = page.getByRole("group", { name: "Backup", exact: true });
  await row.scrollIntoViewIfNeeded();
  await page.waitForTimeout(200);
  ok(await section.getByRole("group", { name: "Backup", exact: true }).isVisible() && await section.getByRole("group", { name: "Export a Copy" }).getByRole("button", { name: "Export" }).isVisible(), `${scheme}: Backup has its own card, Export a Copy in it`);
  // Off, the Backup line is its name and Choose Folder: no line explaining what a backup is (#749).
  // Photos still says what there is to keep, a live count.
  const offHint = (await row.locator(".settings-row-line .settings-hint").first().innerText()).trim();
  ok(offHint === "" && await row.getByRole("button", { name: "Choose Folder", exact: true }).isVisible() && !(await row.innerText()).includes("Originals"),
    `${scheme}: off, no line explaining it, only Choose Folder`);
  ok(/\d+ photos · /.test(await row.getByRole("group", { name: "Photos in the backup" }).innerText()), `${scheme}: off, Photos still counts what there is to keep`);
  const drive = row.getByRole("switch", { name: "Include iCloud Drive" });
  ok((await drive.getAttribute("aria-checked")) === "true", `${scheme}: iCloud Drive is in by default`);
  const hidden = row.getByRole("switch", { name: "Include the Hidden album" });
  ok(await hidden.isVisible(), `${scheme}: the Hidden option shows before a folder is chosen`);
  if (shots) await section.screenshot({ path: `${shots}/backup-off-${scheme}.png` });

  // Hidden while locked: the unlock sheet, then included.
  await hidden.click();
  const sheet = page.locator(".px-unlock");
  ok(await sheet.isVisible(), `${scheme}: switching Hidden on while locked asks to unlock it`);
  await sheet.locator("input").fill("right");
  await sheet.locator("input").press("Enter");
  await page.waitForTimeout(250);
  ok((await hidden.getAttribute("aria-checked")) === "true", `${scheme}: unlocked, Hidden is included`);

  await row.getByRole("button", { name: "Choose Folder" }).click();
  await page.waitForTimeout(150);
  const args = await page.evaluate(() => window.__backupArgs);
  ok(args?.folder === "/media/yash/Backup Drive" && args.hidden === true && args.drive === true, `${scheme}: the chosen folder is set, with Hidden and iCloud Drive`);
  const text = await row.innerText();
  ok(text.includes("812 of 2,140"), `${scheme}: Photos says how far it is`);
  ok(text.includes("1,203 of 4,120 files"), `${scheme}: iCloud Drive says how far it is`);
  ok(await row.getByRole("progressbar", { name: "Photos backup progress" }).isVisible(), `${scheme}: a bar for Photos while it copies`);
  ok(await row.getByRole("progressbar", { name: "iCloud Drive backup progress" }).isVisible(), `${scheme}: and one for iCloud Drive`);
  ok(text.includes("In Backup Drive"), `${scheme}: it says where`);
  ok(!text.includes("albums as folders"), `${scheme}: no album note while albums are folders`);
  await row.getByRole("button", { name: "Show in Folder" }).click();
  await page.waitForTimeout(100);
  ok((await page.evaluate(() => window.__backupRevealed)) === 1, `${scheme}: Show in Folder opens it`);
  if (shots) await section.screenshot({ path: `${shots}/backup-on-${scheme}.png` });
  // Shared Albums: off until asked for (other people's photos), then how far, as shared.
  const shared = row.getByRole("switch", { name: "Include Shared Albums" });
  const sharedRow = shared.locator("xpath=..");
  const offText = await sharedRow.innerText();
  // Off, the option is its name and switch: no line explaining how they'd be kept (#749); a second
  // line comes only once they're in (below).
  ok((await shared.getAttribute("aria-checked")) === "false" && offText.trim() === "Include Shared Albums", `${scheme}: Shared Albums are left out until asked for, with no line explaining them`);
  // An option of Photos, beside the Hidden album: before iCloud Drive, indented as Hidden is.
  const order = await row.evaluate((card) => {
    const at = (el) => [...card.querySelectorAll("*")].indexOf(el);
    const sw = (name) => card.querySelector(`[role=switch][aria-label="${name}"]`);
    return [at(sw("Include the Hidden album")), at(sw("Include Shared Albums")), at(sw("Include iCloud Drive"))];
  });
  ok(order[0] < order[1] && order[1] < order[2], `${scheme}: Shared Albums sit under Photos, after the Hidden album, before iCloud Drive`);
  const indent = await row.evaluate((card) => ["Include the Hidden album", "Include Shared Albums"].map((n) => card.querySelector(`[role=switch][aria-label="${n}"]`).parentElement.getBoundingClientRect().left));
  ok(Math.abs(indent[0] - indent[1]) < 1, `${scheme}: indented alike`);
  await shared.click();
  await page.waitForTimeout(150);
  ok((await shared.getAttribute("aria-checked")) === "true" && (await sharedRow.innerText()).includes("120 of 318 photos, at the size they were shared"), `${scheme}: included, it says how far, at the size shared`);
  // A drive with no hard links: albums can't be folders, and Photos says why.
  await page.evaluate(() => { window.__backup.albumsNote = "This backup drive can't keep albums as folders (it has no hard links, as FAT32 and exFAT don't), so photos are kept by date only."; });
  await drive.click();
  await page.waitForTimeout(150);
  ok((await row.getByRole("group", { name: "Photos in the backup" }).innerText()).includes("can't keep albums as folders"), `${scheme}: a drive with no hard links says albums are kept by date only`);
  ok((await page.evaluate(() => window.__backupArgs.drive)) === false && (await drive.getAttribute("aria-checked")) === "false", `${scheme}: iCloud Drive can be left out`);
  await row.getByRole("switch", { name: "Back Up iCloud" }).click();
  await page.waitForTimeout(150);
  ok((await page.evaluate(() => window.__backupArgs.folder)) === null, `${scheme}: the switch turns it off`);
  const sharedAfter = await row.getByRole("switch", { name: "Include Shared Albums" }).locator("xpath=..").innerText();
  ok(sharedAfter.includes("Included, each photo at the size it was shared") && !sharedAfter.includes("of 318"), `${scheme}: backup off, Shared Albums say they're included, with no copying shown`);
  await ctx.close();
}
await b.close();
console.log(failures ? `${failures} FAILED` : "all passed");
process.exit(failures ? 1 : 0);
