// A session that lapsed and needs Apple again: nothing is sent to the person's phone until they
// ask, the copy on this computer stays, and the notice says why Apple ended it.
import { engine } from "./engine.mjs";
import { SERVICES, installStub } from "./stub.mjs";

// Coming back to a lapsed session: Quince signs itself back in, and when Apple wants a code
// before trusting this computer again, the code screen is what opens — not the library, which
// could not refresh, and not the sign-in screen, whose password is already kept.
//
// Nothing is sent to the person's phone until they ask: the window may have opened by itself
// (at login), and a code nobody asked for, pushed to their iPhone, is exactly what they should
// never get. The screen says Apple wants a code and offers Send Code.
async function resume() {
const b = await engine.launch();
const ctx = await b.newContext({ viewport: { width: 1040, height: 720 } });
await ctx.addInitScript(() => {
  window.__TAURI_INTERNALS__ = {
    transformCallback: (cb) => cb,
    invoke: async (cmd) => {
      if (cmd === "auth_status") return { hasStoredSession: true, signedIn: false };
      if (cmd === "auth_resume") return "code";
      if (cmd === "auth_two_factor_options") return { trustedDeviceCount: 1, phones: [], tooManyCodesSent: false };
      if (cmd === "auth_request_code") {
        window.__codeRequests = (window.__codeRequests ?? 0) + 1;
        return null;
      }
      if (cmd === "plugin:event|listen") return 0;
      return [];
    },
  };
});
const page = await ctx.newPage();
await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
await page.waitForTimeout(500);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const where = await page.evaluate(() => ({
  code: Boolean(document.querySelector(".code, input[autocomplete='one-time-code']")),
  library: Boolean(document.querySelector(".sidebar")),
  signIn: Boolean(document.querySelector("input[type='password']")),
}));
ok(where.code && !where.library && !where.signIn, `a lapsed session that needs a code opens on the code screen (${JSON.stringify(where)})`);
ok(!(await page.evaluate(() => window.__codeRequests)), "no code is asked for until the person asks");
ok((await page.locator(".lede").innerText()).includes("Apple wants a code before it trusts this computer again."), "the screen says Apple wants a code, not that one was sent");
const send = page.getByRole("button", { name: "Send Code" });
ok(await send.isVisible(), "and offers Send Code");
await send.click();
await page.waitForTimeout(200);
ok((await page.evaluate(() => window.__codeRequests)) === 1, "Send Code asks Apple once");
ok(!(await send.isVisible()), "then the button goes");
ok((await page.locator(".lede").innerText()).includes("Apple sent a code"), "and the screen says where it went");
await b.close();
return failures;
}

// Skykeep signed itself back in and Apple wants a code before it trusts this computer again.
// Nothing reaches the person's phone until they ask: the library stays, readable, with one calm
// line and Sign In; the code is asked for once they press it — never by the launch, the timer
// or a sync behind their back. The same when it lapses while the window is open.
async function code_lapse() {
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };
const LINE = "Sign in again to keep syncing. Your copy on this computer is still here.";

async function open(resume) {
  const ctx = await b.newContext({ viewport: { width: 1180, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: { trustedDeviceCount: 1, phones: [], tooManyCodesSent: false } });
  await ctx.addInitScript((resume) => {
    const inner = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === "auth_status") return { hasStoredSession: true, signedIn: false, libraryReady: true, notKept: false };
      if (cmd === "auth_resume") return resume;
      return inner(cmd, args);
    };
  }, resume);
  const page = await ctx.newPage();
  await page.goto(BASE, { waitUntil: "networkidle" });
  await page.waitForTimeout(500);
  return { ctx, page };
}
const requests = (page) => page.evaluate(() => window.__codeRequests ?? 0);

// At launch.
{
  const { ctx, page } = await open("code");
  ok(await page.locator(".library").isVisible(), "the library opens on what it holds");
  ok(!(await page.locator(".code").count()), "not the code screen by itself");
  ok((await page.locator("body").innerText()).includes(LINE), "one calm line says to sign in again");
  ok((await requests(page)) === 0, "and no code is asked for");
  await page.getByRole("button", { name: "Sign In" }).click();
  await page.locator(".code").waitFor({ timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(200);
  ok(await page.locator(".code").first().isVisible(), "Sign In opens the code screen");
  ok((await requests(page)) === 1, "which asks Apple for the code, once");
  // The way back: the library is still here, so the code screen has Cancel, and the sign-in
  // screen "Use a different Apple Account" opens has Not Now.
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.waitForTimeout(200);
  ok(await page.locator(".library").isVisible(), "Cancel on the code screen goes back to the library");
  ok((await page.locator("body").innerText()).includes(LINE), "where the line to sign in again stays");
  await page.getByRole("button", { name: "Sign In" }).click();
  await page.locator(".code").first().waitFor();
  await page.getByRole("button", { name: "Use a different Apple Account" }).click();
  await page.locator('input[aria-label="Password"]').waitFor();
  await page.getByRole("button", { name: "Not Now" }).click();
  await page.waitForTimeout(200);
  ok(await page.locator(".library").isVisible(), "Not Now on that sign-in screen goes back to the library too");
  await ctx.close();
}

// Signed in with a code here: Open at Login is asked once, as a sheet, and its answer kept.
{
  const { ctx, page } = await open("code");
  await page.evaluate(() => { window.__login = { asked: false }; });
  await page.getByRole("button", { name: "Sign In" }).click();
  await page.locator('[aria-label="Digit 1"]').click();
  await page.keyboard.type("123456");
  const ask = page.getByRole("alertdialog", { name: "Open Skykeep at login, so reminders ring and changes sync?" });
  await ask.waitFor({ timeout: 5000 }).catch(() => {});
  ok(await ask.isVisible(), "after the sign-in, Open at Login is asked once");
  await ask.getByRole("button", { name: "Open at Login" }).click();
  await page.waitForTimeout(200);
  const login = await page.evaluate(() => ({ on: window.__login?.on, asked: window.__login?.asked, answered: window.__loginAnswered }));
  ok(login.on === true && login.asked === true && login.answered === 1, `Open at Login turns it on and the answer is kept  [${JSON.stringify(login)}]`);
  ok(!(await ask.isVisible()), "and the sheet goes");
  await ctx.close();
}

// While the window is open.
{
  const { ctx, page } = await open("library");
  await page.evaluate(() => window.__emit?.("quince://needs-code", null));
  await page.waitForTimeout(300);
  ok(await page.locator(".library").isVisible(), "a lapse while open keeps the library in front");
  ok((await page.locator("body").innerText()).includes(LINE), "with the same line");
  ok((await requests(page)) === 0, "and nothing sent to the phone");
  await ctx.close();
}

await b.close();
if (failures) console.log(`${failures} failed`);
console.log("all passed");
return failures;
}

// The library is ready and the saved session can't be taken up. When Apple simply declines it,
// the notice says "Apple signed you out." When the resume failed with a reason (a locked
// account, say), the notice says that reason instead, and the copy on the computer stays. The
// same for a session that ends while the window is open (quince://needs-signin, with Apple's
// reason when it gave one).
async function lapse_reason() {
const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const LOCKED =
  "Apple has locked this Apple Account for security. Unlock it at iforgot.apple.com, then sign in here again.";
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

async function notice(resumeFails) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  await ctx.addInitScript(({ resumeFails, LOCKED }) => {
    const inner = window.__TAURI_INTERNALS__.invoke;
    window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
      if (cmd === "auth_status") return { hasStoredSession: true, signedIn: false, libraryReady: true, notKept: false };
      if (cmd === "auth_resume") {
        if (resumeFails) throw LOCKED;
        return "signin";
      }
      return inner(cmd, args);
    };
  }, { resumeFails, LOCKED });
  const page = await ctx.newPage();
  await page.goto(BASE, { waitUntil: "networkidle" });
  await page.waitForFunction(() => /still here/.test(document.body.innerText), null, { timeout: 8000 }).catch(() => {});
  const text = await page.evaluate(() => document.body.innerText);
  await ctx.close();
  return text;
}

// The library open, then the session ends behind it: `why` is what the event carries.
async function lapsedWhileOpen(why) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 } });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  await page.goto(BASE, { waitUntil: "networkidle" });
  await page.waitForFunction(() => typeof window.__emit === "function" && window.__listeners?.["quince://needs-signin"]?.length, null, { timeout: 8000 });
  await page.evaluate((why) => window.__emit("quince://needs-signin", why), why);
  await page.waitForFunction(() => /still here/.test(document.body.innerText), null, { timeout: 8000 }).catch(() => {});
  const text = await page.evaluate(() => document.body.innerText);
  await ctx.close();
  return text;
}

const declined = await notice(false);
ok(/Apple signed you out\. Your copy on this computer is still here\./.test(declined), "a declined session says Apple signed you out");
const locked = await notice(true);
ok(locked.includes("Apple has locked this Apple Account for security."), "a locked account says it is locked");
ok(locked.includes("iforgot.apple.com"), "and where to unlock it");
ok(!locked.includes("Apple signed you out"), "and not that Apple signed you out");
ok(locked.includes("Your copy on this computer is still here."), "the copy on this computer is still said to be there");

const endedPlain = await lapsedWhileOpen(null);
ok(/Apple signed you out\. Your copy on this computer is still here\./.test(endedPlain), "a session ended in a running window says Apple signed you out");
const endedLocked = await lapsedWhileOpen(LOCKED);
ok(endedLocked.includes("Apple has locked this Apple Account for security."), "a locked account met in a running window says it is locked");
ok(!endedLocked.includes("Apple signed you out"), "and not that Apple signed you out");
ok(endedLocked.includes("Your copy on this computer is still here."), "the copy on this computer is still said to be there");

await b.close();
if (failures) console.log(`${failures} failed`);
console.log("all passed");
return failures;
}

let failed = 0;
for (const part of [resume, code_lapse, lapse_reason]) failed += await part();
if (failed) process.exitCode = 1;
