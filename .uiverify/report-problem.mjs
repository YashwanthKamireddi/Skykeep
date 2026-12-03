// Settings › Software Update › Report a Problem: the part and a sentence, Record (the sheet
// closes, Settings shows "Recording for a report" with Stop, and the sheet comes back as it was
// left), Review showing every file word for word, then Save and Open GitHub, which saves once and
// says in one line to drag the zip into the issue. Nothing is saved before Review.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openSettings, openPane } from "./stub.mjs";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

const ctx = await b.newContext({ viewport: { width: 1180, height: 820 } });
await ctx.addInitScript(() => { window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} }; });
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
const page = await ctx.newPage();
page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openSettings(page);
await openPane(page, "Software Update");

const open = async () => {
  await page.getByRole("button", { name: "Report a Problem" }).click();
  await page.getByRole("dialog", { name: "Report a Problem" }).waitFor();
  return page.getByRole("dialog");
};

{
  const sheet = await open();
  const review = sheet.getByRole("button", { name: "Review" });
  ok(await review.isDisabled(), "Review waits for the part and a sentence");
  await sheet.getByRole("button", { name: "Part of Skykeep" }).click();
  await page.getByRole("option", { name: "iCloud Drive" }).click();
  await sheet.getByRole("textbox").fill("A folder with spaces won't open");
  ok(await review.isEnabled(), "with both, Review can be pressed");
  ok((await page.evaluate(() => window.__reportPrepared ?? 0)) === 0, "nothing gathered before Review");

  // Record: the sheet makes way, and Settings says it is recording, with Stop.
  await sheet.getByRole("button", { name: "Record" }).click();
  await page.getByRole("dialog").waitFor({ state: "detached" });
  const banner = page.getByRole("status").filter({ hasText: "Recording for a report" });
  await banner.waitFor();
  ok(await banner.isVisible(), "Settings shows the recording");
  ok(/30 minutes left/.test(await banner.innerText()), `the time left is said  [${(await banner.innerText()).replace(/\n/g, " · ")}]`);
  ok((await page.evaluate(() => window.__recording)) === true, "the backend was asked to record");
  // Another pane: the line stays, as long as Settings is open.
  await openPane(page, "General");
  ok(await banner.isVisible(), "the recording line stays on every pane");
  await openPane(page, "Software Update");

  // Back to the sheet: what was written is still there, and it says it is recording.
  const again = await open();
  ok((await again.getByRole("textbox").inputValue()) === "A folder with spaces won't open", "the sentence was kept");
  ok((await again.getByRole("button", { name: "Part of Skykeep" }).innerText()).includes("iCloud Drive"), "the part was kept");
  ok(await again.getByText("Recording for a report").isVisible(), "the sheet says it is recording");

  // Review: each file, word for word, as the backend made it.
  await again.getByRole("button", { name: "Review" }).click();
  await page.getByRole("dialog", { name: "What the report includes" }).waitFor();
  const shown = page.getByRole("dialog");
  const args = await page.evaluate(() => window.__reportArgs);
  ok(args.area === "drive" && args.summary === "A folder with spaces won't open", "the part's key and the sentence are sent");
  const names = await shown.locator(".report-part").allInnerTexts();
  ok(names.join(",") === "report.txt,system.txt,diagnostics.log,crash-1.txt", `every file is listed  [${names}]`);
  ok((await shown.locator("pre").innerText()).includes("What happened: A folder with spaces won't open"), "the report's own file is open first, as it will be saved");
  await shown.getByRole("button", { name: "diagnostics.log" }).click();
  ok((await shown.locator("pre").count()) === 1, "one file is unfolded at a time");
  ok((await shown.locator("pre").innerText()).includes("← 200 p01-drivews.icloud.com"), "the log is shown whole when unfolded");
  ok((await shown.getByRole("button", { name: "diagnostics.log" }).getAttribute("aria-expanded")) === "true", "the unfolded file says so");
  ok((await page.evaluate(() => window.__reportSaved ?? 0)) === 0, "nothing is saved by Review");

  // Save: one zip, and one line on what to do with it.
  await shown.getByRole("button", { name: "Save and Open GitHub" }).click();
  await page.getByRole("dialog", { name: "Report saved" }).waitFor();
  ok((await page.evaluate(() => window.__reportSaved)) === 1, "saved once");
  const said = await page.getByRole("dialog").innerText();
  ok(/Drag Skykeep report 2026-12-03 21\.07\.30\.zip from the Skykeep folder in Downloads into the issue that opened\./.test(said), "one line says to drag the zip into the issue");
  await page.getByRole("dialog").getByRole("button", { name: "Show in Folder" }).click();
  await page.waitForTimeout(100);
  ok((await page.evaluate(() => window.__revealed ?? [])).includes("/home/user/Downloads/Skykeep/Skykeep report 2026-12-03 21.07.30.zip"), "Show in Folder shows the zip");
  await banner.waitFor({ state: "detached" });
  ok(true, "the recording ends with the report saved, and its line goes");
  await page.getByRole("dialog").getByRole("button", { name: "Done" }).click();

  // A new report starts empty; Stop ends a recording without a report.
  const fresh = await open();
  ok((await fresh.getByRole("textbox").inputValue()) === "", "after a saved report the next one starts empty");
  await fresh.getByRole("button", { name: "Record" }).click();
  await banner.waitFor();
  await banner.getByRole("button", { name: "Stop" }).click();
  await banner.waitFor({ state: "detached" });
  ok((await page.evaluate(() => window.__recording)) === false, "Stop asks the backend to stop, and the line goes");
}

// A refusal at Review is said in the sheet, and nothing is saved.
{
  await page.evaluate(() => { window.__reportFails = "The data folder can't be read."; });
  const sheet = await open();
  await sheet.getByRole("button", { name: "Part of Skykeep" }).click();
  await page.getByRole("option", { name: "Notes" }).click();
  await sheet.getByRole("textbox").fill("x");
  await sheet.getByRole("button", { name: "Review" }).click();
  await sheet.getByRole("alert").waitFor();
  ok((await sheet.getByRole("alert").innerText()).includes("The data folder can't be read."), "a refusal is said in the sheet");
}

await ctx.close();
await b.close();
console.log(failures ? `\n${failures} FAILED` : "\nALL PASS");
process.exit(failures ? 1 : 0);
