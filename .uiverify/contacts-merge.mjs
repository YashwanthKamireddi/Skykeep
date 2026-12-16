// Merging contacts loses nothing: duplicates found as the iPhone finds them, or cards chosen
// and merged, each with Undo until iCloud has it.
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

// Duplicate cards, as the iPhone finds them: a quiet "Duplicates Found" at the top of the
// list, each person with what their cards share, one press to merge — nothing lost — and
// Undo until iCloud has it.
async function contacts_merge() {
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1280, height: 820 } });
await ctx.addInitScript(() => {
  window.__contactsExtra = [
    { guid: "c5", firstName: "Zoya", lastName: null, company: null, isCompany: false, birthday: null,
      notes: "Prefers WhatsApp", etag: null,
      methods: [{ kind: "phone", label: null, value: "090000 00001" }, { kind: "email", label: "WORK", value: "zoya@studio.example" }] },
    { guid: "c6", firstName: "Ravi", lastName: "Nair", company: null, isCompany: false, birthday: null, notes: null, etag: null,
      methods: [{ kind: "email", label: "HOME", value: "ravi@example.com" }] },
    { guid: "c7", firstName: "Ravi", lastName: "Nair", company: null, isCompany: false, birthday: null, notes: null, etag: null,
      methods: [{ kind: "phone", label: "MOBILE", value: "+91 98000 00007" }] },
  ];
});
await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, contactsFixture: true });
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await openScreen(page, "Contacts");
await page.waitForTimeout(400);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const rows = () => page.locator(".contact-row").count();

const banner = page.locator(".dupes-banner");
ok((await banner.innerText()).replace(/\s+/g, " ").includes("Duplicates Found 2 people have more than one card"), `the list says so, quietly  ${await banner.innerText()}`);
ok((await rows()) === 7, "every card is in the list until merged");
await banner.click();
await page.waitForTimeout(200);
const view = (await page.locator(".dupes").innerText()).replace(/\s+/g, " ");
ok(/Zoya Ahuja 2 cards\. Same phone number\./.test(view), `Zoya's cards share a number  ${view.slice(0, 220)}`);
ok(/Ravi Nair 2 cards\. Same name\./.test(view), "Ravi's cards share a name");
ok(view.includes("Merge All"), "and all of them can be merged at once");

await page.getByRole("button", { name: "Merge Zoya Ahuja" }).click();
await page.waitForTimeout(300);
ok(JSON.stringify(await page.evaluate(() => window.__merges?.at(-1))) === JSON.stringify({ guids: ["c1", "c5"] }), "the merge names both cards");
ok((await rows()) === 6, "one card where there were two, at once");
const toastText = await page.locator(".toast").last().innerText();
ok(/Merged 2 cards into one for Zoya Ahuja\./.test(toastText) && /Undo/.test(toastText), `said, with Undo  ${toastText}`);
ok((await page.locator(".dupes-group").count()) === 1, "the view goes on with the people left");

await page.locator(".toast").getByRole("button", { name: "Undo" }).click();
await page.waitForTimeout(300);
ok(JSON.stringify(await page.evaluate(() => window.__mergeUndos?.at(-1))) === JSON.stringify({ kept: "c1" }), "Undo takes the merge back");
ok((await rows()) === 7, "and both cards are back");
ok((await page.locator(".dupes-group").count()) === 2, "found again as duplicates");

await page.getByRole("button", { name: "Merge All" }).click();
await page.waitForTimeout(400);
ok((await rows()) === 5, "Merge All makes each person one card");
ok((await page.locator(".dupes-banner").count()) === 0, "and the list stops saying so");
const card = (await page.locator(".contact-detail").innerText()).replace(/\s+/g, " ");
ok(/zoya@studio\.example/.test(card) && /Prefers WhatsApp/.test(card), `the kept card holds what the other had  ${card.slice(0, 160)}`);

// Once iCloud has it, it stays merged, and the window says so.
await page.evaluate(() => { window.__mergeSent = true; });
await page.locator(".toast").getByRole("button", { name: "Undo" }).click();
await page.waitForTimeout(300);
ok(/iCloud already has this merge/.test(await page.locator(".toast").last().innerText()), "an Undo too late says why");
await page.screenshot({ path: process.env.SHOT ?? "/dev/null" }).catch(() => {});
await b.close();
return failures;
}

// Card › Merge Selected Cards, as Contacts on the Mac: two cards chosen become one, as
// Duplicates merges them, with Undo; the card they became is the one shown after.
async function contacts_merge_selected() {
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
return failures;
}

let failed = 0;
for (const part of [contacts_merge, contacts_merge_selected]) failed += await part();
if (failed) process.exitCode = 1;
