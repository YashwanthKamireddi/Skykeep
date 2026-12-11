// Every word of Calendar's event popover and Contacts' card in the reader's language. German and
// French readers met English row names ("starts", "time zone", "repeat", "birthday", "address")
// beside translated values, and French repeats said "le 2 日", Chinese ones "第 2 日 个星期二":
// a day's Chinese 日 where French has none and where Chinese counts a week, not a day.
//
//   URL=http://localhost:4173 node .uiverify/translated-rows.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/translated-rows.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };
const ENGLISH = /^(all-day|starts|ends|time zone|calendar|alert|2nd alert|repeat|birthday|address|copied)$/;

async function open(locale) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 860 }, locale });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true, contactsFixture: true });
  await ctx.addInitScript(() => {
    const internals = window.__TAURI_INTERNALS__;
    const invoke = internals.invoke;
    internals.invoke = async (cmd, args) => {
      const answer = await invoke(cmd, args);
      if (cmd === "contacts_list" && Array.isArray(answer)) return answer.map((c) => (c.guid === "c1" ? { ...c, birthday: "1990-03-17" } : c));
      return answer;
    };
  });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  return { ctx, page };
}

const REPEATS = {
  "de-DE": { position: "2. Dienstag", days: "1. und 15." },
  "fr-FR": { position: "2e mardi", days: "1er et 15" },
  "zh-CN": { position: "第 2 个星期二", days: "1 日和15 日" },
};

for (const locale of ["de-DE", "fr-FR", "zh-CN"]) {
  const { ctx, page } = await open(locale);
  await openScreen(page, "Calendar");
  await page.keyboard.press("Control+2");
  await page.waitForTimeout(400);
  const allDay = (await page.locator(".cx-allday-label").innerText()).trim();
  ok(!ENGLISH.test(allDay), `${locale}: the week's all-day row is named in the language  [${allDay}]`);

  await page.locator(".cx-block", { hasText: "Dentist" }).first().click();
  await page.locator(".cx-popover").waitFor();
  const rows = await page.locator(".cx-popover .cx-pop-row > span:first-child").allInnerTexts();
  const english = rows.map((r) => r.trim()).filter((r) => ENGLISH.test(r));
  ok(rows.length >= 6 && english.length === 0, `${locale}: every row of the event is named in the language  [${rows.join(" | ")}]`);
  ok((await page.locator(".cx-popover .cx-zone").getAttribute("aria-label"))?.startsWith("Time zone") === false, `${locale}: the time zone button is read out in the language`);
  await page.keyboard.press("Escape");

  // A repeat by a weekday's place in the month, and by days of the month, in words.
  for (const [repeat, words] of [
    [{ freq: "monthly", interval: 1, count: null, position: "2nd", weekDays: ["TU"] }, REPEATS[locale].position],
    [{ freq: "monthly", interval: 1, count: null, monthDays: [1, 15] }, REPEATS[locale].days],
  ]) {
    await page.keyboard.press("Escape");
    await page.evaluate((r) => { window.__repeat = r; }, repeat);
    await page.locator(".cx-block", { hasText: "Weekly" }).first().click();
    await page.locator(".cx-popover").waitFor();
    await page.waitForTimeout(300);
    const text = await page.locator(".cx-popover").innerText();
    ok(text.includes(words), `${locale}: a monthly repeat says "${words}"  [${text.split("\n").find((l) => l.includes(repeat.monthDays ? "15" : "2")) ?? ""}]`);
    // Every row's name, the custom repeat's too, inside its column: German's "Wiederholen"
    // ran into the value beside it.
    const spill = await page.locator(".cx-popover .cx-pop-row > span:first-child").evaluateAll((els) =>
      els.filter((el) => el.getClientRects().length && el.scrollWidth > el.clientWidth + 1).map((el) => el.textContent));
    ok(spill.length === 0, `${locale}: every row's name fits its column  [${spill.join(" | ")}]`);
    // And in DejaVu Sans, Ubuntu's own sans and wider than most: French ran past a fixed 64 px
    // column there ("calendrier", "fréquence") while it fitted on other machines' fonts.
    const wide = await page.addStyleTag({ content: '.cx-popover, .cx-popover * { font-family: "DejaVu Sans", sans-serif !important; }' });
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    const wideSpill = await page.locator(".cx-popover .cx-pop-row > span:first-child").evaluateAll((els) =>
      els.filter((el) => el.getClientRects().length && el.scrollWidth > el.clientWidth + 1).map((el) => el.textContent));
    ok(wideSpill.length === 0, `${locale}: and in Ubuntu's DejaVu Sans  [${wideSpill.join(" | ")}]`);
    await wide.evaluate((el) => el.remove());
  }
  await page.keyboard.press("Escape");

  // A month's day, as a screen reader hears it: "…, 4 items" was English.
  await page.keyboard.press("Control+3");
  await page.waitForTimeout(400);
  const today = (await page.locator('.cx-day-hit[aria-current="date"]').getAttribute("aria-label")) ?? "";
  ok(/\d+\s*\D+$/.test(today) && !/\bitems?\b/.test(today), `${locale}: today, with its events, is read out in the language  [${today}]`);

  await openScreen(page, "Contacts");
  await page.locator(".contact-row").first().click();
  await page.waitForTimeout(300);
  const terms = await page.locator(".contact-detail dt").allInnerTexts();
  const cardEnglish = terms.map((s) => s.replace(/\s+/g, " ").trim()).filter((s) => ENGLISH.test(s) || /\bcopied\b/.test(s));
  ok(terms.length > 0 && cardEnglish.length === 0, `${locale}: the card's labels are in the language  [${terms.map((s) => s.trim()).join(" | ")}]`);
  await page.locator(".contact-detail").getByRole("button").filter({ hasText: /^(Bearbeiten|Modifier|编辑)$/ }).first().click();
  await page.waitForTimeout(300);
  const kinds = await page.locator(".contact-address-kind, .contact-kind-fixed").allInnerTexts();
  ok(kinds.length > 0 && kinds.every((k) => !ENGLISH.test(k.trim())), `${locale}: editing, address and birthday are named in the language  [${kinds.join(" | ")}]`);

  // The photo viewer's place among them ("2 of 5" was English in every language).
  await openScreen(page, "Photos");
  await page.locator(".px-tile").nth(1).dblclick();
  await page.locator(".px-viewer-place").waitFor();
  const place = (await page.locator(".px-viewer-place").innerText()).trim();
  ok(!/\bof\b/.test(place) && /\d/.test(place), `${locale}: the viewer says where the photo is in the language  [${place}]`);
  await ctx.close();
}

await b.close();
console.log(failures ? `\nFAIL ${failures}` : "\nPASS translated-rows");
process.exitCode = failures ? 1 : 0;
