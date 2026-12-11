// A divider line in a note (Edit > Insert Divider Line on a Mac: an inline attachment, as
// note_media.rs reads one) is drawn as a rule across the note, in the editor and in a note
// shown read-only alike — not a chip with words in it. A line of dashes typed as words stays
// words: seen, and editable as any other line.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
for (const theme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: theme });
  await ctx.addInitScript(() => { window.__dividerNote = true; });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, notesFixture: true });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Notes");
  await page.locator(".note-row").first().waitFor();

  for (const [title, where, root] of [["Plan", "editor", ".note-rich"], ["Plan (shared)", "read-only view", ".note-read"]]) {
    await page.locator(".note-row", { has: page.locator(".note-row-name", { hasText: new RegExp(`^${title.replace(/[()]/g, "\\$&")}$`) }) }).click();
    const divider = page.locator(`${root} .nf-attachment.is-divider`);
    await divider.first().waitFor({ timeout: 5000 }).catch(() => {});
    ok((await divider.count()) === 1, `${theme} ${where}: the divider attachment is drawn as a divider`);
    const look = await divider.first().evaluate((el, r) => {
      const hr = el.querySelector("hr");
      const box = el.getBoundingClientRect();
      const text = el.closest(r).getBoundingClientRect();
      const cs = hr ? getComputedStyle(hr) : null;
      return {
        hr: !!hr,
        words: el.textContent,
        bg: getComputedStyle(el).backgroundColor,
        line: cs ? cs.borderTopWidth : null,
        lineStyle: cs ? cs.borderTopStyle : null,
        wide: box.width / text.width,
        // Its line against the line of words above it.
        tall: el.closest("p").getBoundingClientRect().height / el.closest("p").previousElementSibling.getBoundingClientRect().height,
      };
    }, root).catch(() => null);
    ok(look?.hr && look.words === "" && look.bg === "rgba(0, 0, 0, 0)", `${theme} ${where}: a rule, with no words and no chip behind it  ${JSON.stringify(look)}`);
    ok(look && look.lineStyle === "solid" && parseFloat(look.line) > 0 && look.wide > 0.9, `${theme} ${where}: one line across the note`);
    ok(look && look.tall > 0.9 && look.tall < 1.1, `${theme} ${where}: standing in one line of the note, as tall as a line of words  ${look?.tall}`);
    // The dashes typed as words: drawn as words, nothing over or instead of them.
    const typed = await page.evaluate((r) => {
      const p = [...document.querySelectorAll(`${r} p`)].find((el) => el.textContent.trim() === "---");
      if (!p) return null;
      const cs = getComputedStyle(p);
      return { color: cs.color, bg: cs.backgroundImage, cls: p.className };
    }, root);
    ok(typed && typed.color !== "rgba(0, 0, 0, 0)" && typed.bg === "none" && !/rule/.test(typed.cls),
      `${theme} ${where}: a typed --- line stays seen as its words  ${JSON.stringify(typed)}`);
  }

  // In the editor the typed dashes are text like any other: a key typed after them lands.
  await page.locator(".note-row", { has: page.locator(".note-row-name", { hasText: /^Plan$/ }) }).click();
  const dashes = page.locator(".note-rich p", { hasText: /^---$/ });
  await dashes.waitFor();
  await dashes.click();
  await page.keyboard.press("End");
  await page.keyboard.type("x");
  ok(await page.locator(".note-rich p", { hasText: /^---x$/ }).count() === 1, `${theme}: the typed dashes take typing as words`);
  ok(errors.length === 0, `${theme}: no page errors  ${errors.join(" | ")}`);
  await ctx.close();
}
await b.close();
process.exitCode = failures ? 1 : 0;
