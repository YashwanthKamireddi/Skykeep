// Add App (components/ConnectionAdd.tsx): which AI app, what it can use, then its setup,
// one button forward each. The name starts as the app's and is the person's once typed. Every
// service starts Off; what each level means is said under it, and where what the app reads goes.
// Connect adds it and sets the levels chosen, then shows the setup once — the JSON for Claude
// Desktop, Cursor and LM Studio, the `claude mcp add` line for Claude Code — with Copy and plain
// numbered steps for that app, and waits for the app's first request to say it is connected.
// Once the setup is up, a stray click outside doesn't throw it away.
//
//   URL=http://localhost:4199 ENGINE=chromium node .uiverify/settings-connections-add.mjs
//   URL=http://localhost:4199 ENGINE=webkit node .uiverify/settings-connections-add.mjs
//   SHOTS=~/.cache/skykeep-screen-shots SCHEME=dark …   screenshots of each step
import fs from "node:fs";
import path from "node:path";
import { engine, engineName } from "./engine.mjs";
import { SERVICES, choices, installStub, openPane, openSettings } from "./stub.mjs";
import { seedConnections } from "./connections-fixture.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const SCHEME = process.env.SCHEME === "dark" ? "dark" : "light";
const SHOTS = process.env.SHOTS ? path.resolve(process.env.SHOTS.replace(/^~/, process.env.HOME)) : null;
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
const b = await engine.launch();
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!p) failures++; };
// After a moment: a sheet fades in (lib/fade, 140 ms), and the shot is of it whole.
const shot = async (page, name) => { if (!SHOTS) return; await page.waitForTimeout(400); await page.screenshot({ path: `${SHOTS}/${name}-${SCHEME}.png` }); };

async function open(seed = { apps: "none" }) {
  const ctx = await b.newContext({ viewport: { width: 1180, height: 820 }, colorScheme: SCHEME });
  await ctx.addInitScript(seedConnections, seed);
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openSettings(page);
  await openPane(page, "Connections");
  return { ctx, page };
}
const sheet = (page) => page.getByRole("dialog");
const calls = (page, cmd) => page.evaluate((c) => (window.__connCalls ?? []).filter(([x]) => x === c).map(([, a]) => a), cmd);
const checked = (page) => sheet(page).locator('[role="radio"][aria-checked="true"]').innerText();
const nameField = (page) => sheet(page).getByLabel("Name", { exact: true });

// Cursor, with Notes: every step, and its setup.
{
  const { ctx, page } = await open();
  await page.locator("#pane-connections .connect-actions").getByRole("button", { name: "Add App…" }).click();
  await sheet(page).getByRole("heading", { name: "Connect an AI App" }).waitFor();
  const names = await sheet(page).getByRole("radio").allInnerTexts();
  ok(names.length === 8 && names[7].startsWith("Another App"), "eight choices: seven AI apps by name, and another app");
  const known = names.slice(0, 7);
  ok(JSON.stringify(known) === JSON.stringify([...known].sort((x, y) => x.localeCompare(y))), `in alphabetical order, favouring no maker: ${known.join(", ")}`);
  ok((await sheet(page).locator('[role="radio"][aria-checked="true"]').count()) === 0, "none chosen at first");
  ok(await sheet(page).getByRole("button", { name: "Continue" }).isDisabled(), "and no Continue until one is");
  ok((await nameField(page).count()) === 0, "a known app needs no name typed");
  ok(await page.evaluate(() => document.activeElement?.getAttribute("role") === "radio"), "the list has the focus");
  await shot(page, "add-app");
  // Arrows choose, as in any group of radio buttons.
  await page.keyboard.press("ArrowDown");
  ok((await checked(page)).startsWith("Claude Code"), "the first arrow chooses the first app");
  await sheet(page).getByRole("radio", { name: "Cursor" }).click();
  await sheet(page).getByRole("button", { name: "Continue" }).click();

  // What it can use: every service Off, what a level means said under it.
  await sheet(page).getByRole("heading", { name: "What can Cursor use?" }).waitFor();
  const levels = sheet(page).locator(".picker-value");
  ok((await levels.allInnerTexts()).every((v) => v === "Off") && (await levels.count()) === 6, "six services, every one Off to start");
  ok((await sheet(page).innerText()).includes("What Cursor reads goes to Cursor's servers, under its privacy policy. Skykeep can't see what Cursor does with it."),
    "where what it reads goes, plainly");
  ok((await sheet(page).innerText()).includes("Locked notes and hidden photos are never included."), "locked notes and hidden photos never");
  await sheet(page).getByRole("button", { name: "Drive access" }).click();
  ok((await choices(page)).map((c) => c.replace("✓", "").trim()).join() === "Off,Read Only", "Drive can be read and nothing more");
  await page.keyboard.press("Escape");
  await sheet(page).getByRole("button", { name: "Notes access" }).click();
  await page.getByRole("option", { name: "Read and Add" }).click();
  ok((await sheet(page).innerText()).includes("Can see your notes and add new ones. Can't change or delete."), "a level chosen says what it lets the app do");
  await shot(page, "add-access");
  // Back keeps what was chosen.
  await sheet(page).getByRole("button", { name: "Back" }).click();
  ok((await checked(page)).startsWith("Cursor"), "Back keeps the app");
  await sheet(page).getByRole("button", { name: "Continue" }).click();
  ok((await sheet(page).getByRole("button", { name: "Notes access" }).locator(".picker-value").innerText()) === "Read and Add", "and the levels");
  await sheet(page).getByRole("button", { name: "Connect" }).click();

  // The setup, once: Cursor's steps, the JSON with this connection's key, Copy.
  await sheet(page).getByRole("heading", { name: "Set Up Cursor" }).waitFor();
  const add = (await calls(page, "connections_add"))[0];
  const set = (await calls(page, "connections_set_level"))[0];
  ok(add?.name === "Cursor" && add.kind === "mcp", "Connect adds the app under its own name");
  ok(set?.id === "c1" && set.service === "notes" && set.level === "add", "and sets the levels chosen");
  const code = await sheet(page).locator(".connect-code").innerText();
  ok(code.includes('"mcpServers"') && code.includes('"SKYKEEP_CONNECTION": "skc1_c1_') && code.includes('"args": ["mcp"]'), "the setup Cursor reads, tidy, with this connection's own key");
  ok(code.includes("••••") && !code.includes("0123456789abcdef0123456789abcdef"), "the key masked on screen, so a screenshot gives nothing away");
  const steps = await sheet(page).locator(".connect-steps > li").allInnerTexts();
  // Each app's file where it is on this system: Edge runs these on Windows (windows.yml), where
  // the window says "Windows" and the paths are Windows' own (ConnectionAdd's FILES).
  const win = await page.evaluate(() => /Windows/.test(navigator.userAgent));
  ok(steps.length === 3 && steps[0].includes(win ? "%USERPROFILE%\\.cursor\\mcp.json" : "~/.cursor/mcp.json") && steps[2].includes("restart Cursor"), "Cursor's own steps, numbered");
  ok((await sheet(page).innerText()).includes("Shown only now. It holds this app's own key."), "said: shown only now");
  await sheet(page).getByRole("button", { name: "Copy" }).click();
  await sheet(page).getByRole("button", { name: "Copied" }).waitFor({ timeout: 3000 });
  ok(true, "Copy copies, and says so");
  const copiedText = await page.evaluate(() => navigator.clipboard?.readText?.().catch(() => null) ?? null);
  ok(copiedText === null || copiedText.includes("0123456789abcdef0123456789abcdef"), "what is copied holds the whole key");
  ok((await sheet(page).locator(".connect-wait").innerText()).includes("Waiting for Cursor…"), "waiting for the app's first request");
  await shot(page, "add-setup");
  // A stray click outside keeps the setup: it is shown only once.
  await page.mouse.click(30, 780);
  ok(await sheet(page).isVisible(), "a click outside doesn't throw the setup away");
  // The app's first request: connected.
  await page.evaluate(() => window.__connUse("c1", "notes"));
  await sheet(page).getByText("Cursor is connected.").waitFor({ timeout: 3000 });
  ok(true, "the first request says it is connected");
  await shot(page, "add-connected");
  await sheet(page).getByRole("button", { name: "Done" }).click();
  await sheet(page).waitFor({ state: "detached" });
  const row = page.locator("#pane-connections .connect-row", { hasText: "Cursor" });
  await row.waitFor();
  ok((await row.innerText()).includes("Notes"), "Done: the new app on the list, with what it may use");
  await ctx.close();
}

// Claude Desktop's steps; Claude Code's one line; LM Studio's own words on where reads go.
{
  const { ctx, page } = await open({ apps: "three" });
  await page.locator("#pane-connections .connect-actions").getByRole("button", { name: "Add App…" }).click();
  await sheet(page).getByRole("radio", { name: "Claude Desktop" }).click();
  await sheet(page).getByRole("button", { name: "Continue" }).click();
  ok((await sheet(page).innerText()).includes("What Claude reads goes to Anthropic's servers"), "where reads go names the company, not the app twice");
  await sheet(page).getByRole("button", { name: "Connect" }).click();
  await sheet(page).getByRole("heading", { name: "Set Up Claude" }).waitFor();
  const steps = await sheet(page).locator(".connect-steps > li").allInnerTexts();
  ok(steps[0].includes("In Claude, open Settings › Developer and choose Edit Config.") && steps[2].includes("quit Claude completely"), "Claude Desktop: where to paste, in its own words");
  const win = await page.evaluate(() => /Windows/.test(navigator.userAgent));
  ok((await sheet(page).innerText()).includes(win ? "%APPDATA%\\Claude\\claude_desktop_config.json" : "~/.config/Claude/claude_desktop_config.json"),
    "and the file, should Edit Config be hard to find");
  await page.keyboard.press("Escape");
  await sheet(page).waitFor({ state: "detached" });
  ok((await page.locator("#pane-connections .connect-row", { hasText: "Claude" }).count()) === 2, "closed early, the app stays added (not used yet)");

  await page.locator("#pane-connections .connect-actions").getByRole("button", { name: "Add App…" }).click();
  await sheet(page).getByRole("radio", { name: "Claude Code" }).click();
  await sheet(page).getByRole("button", { name: "Continue" }).click();
  await sheet(page).getByRole("button", { name: "Connect" }).click();
  await sheet(page).getByRole("heading", { name: "Set Up Claude Code" }).waitFor();
  const line = (await sheet(page).locator(".connect-code").innerText()).replace(/^\$ /, "");
  ok(line.startsWith("claude mcp add skykeep --transport stdio --scope user --env SKYKEEP_CONNECTION=skc1_") && line.endsWith(" -- /usr/bin/skykeep mcp"),
    "Claude Code: the one line to run, added for every folder");
  ok((await sheet(page).locator(".connect-steps > li").first().innerText()).includes("Open a terminal. Any folder will do."), "and that any folder will do");
  ok((await sheet(page).locator(".connect-steps > li").last().innerText()).includes("Start Claude Code. Skykeep is there in every folder you use it in."), "then start it anywhere");
  await shot(page, "add-claude-code");
  await sheet(page).getByRole("button", { name: "Done" }).click();

  await page.locator("#pane-connections .connect-actions").getByRole("button", { name: "Add App…" }).click();
  await sheet(page).getByRole("radio", { name: "LM Studio" }).click();
  await sheet(page).getByRole("button", { name: "Continue" }).click();
  ok((await sheet(page).innerText()).includes("LM Studio runs models on this computer, so what it reads stays here unless you use a model hosted elsewhere."),
    "LM Studio: what it reads stays here, unless its model is elsewhere");
  await page.keyboard.press("Escape");
  await ctx.close();
}

// What can't go forward: no name; an add the backend refuses, said in the sheet.
{
  const { ctx, page } = await open();
  await page.locator("#pane-connections .connect-actions").getByRole("button", { name: "Add App…" }).click();
  await sheet(page).getByRole("radio", { name: /Another App/ }).click();
  await nameField(page).fill("   ");
  ok(await sheet(page).getByRole("button", { name: "Continue" }).isDisabled(), "no name, no Continue");
  await nameField(page).fill("Claude");
  await page.evaluate(() => { window.__connAddFails = "Only AI apps can be connected so far."; });
  await sheet(page).getByRole("button", { name: "Continue" }).click();
  await sheet(page).getByRole("button", { name: "Connect" }).click();
  await sheet(page).locator(".connect-problem").waitFor();
  ok((await sheet(page).locator(".connect-problem").innerText()) === "Only AI apps can be connected so far.", "an add the backend refuses says why, in the sheet");
  ok(await sheet(page).getByRole("button", { name: "Connect" }).isEnabled(), "and can be tried again");
  await ctx.close();
}

await b.close();
if (failures) console.log(`${failures} failed`);
process.exitCode = failures ? 1 : 0;
