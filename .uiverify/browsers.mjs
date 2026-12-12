// One Chromium and one WebKit for a whole run of suites (scripts/check.sh). Each suite then
// connects to its engine's browser (engine.mjs, PW_WS_CHROMIUM / PW_WS_WEBKIT) instead of
// launching its own: a suite still gets fresh contexts of its own, and closing its browser only
// lets go of what it made, so no suite sees another's pages or storage.
//   node .uiverify/browsers.mjs <file>   writes `export PW_WS_…=…` lines to <file>, then waits
import { chromium, webkit } from "playwright";
import { writeFileSync, renameSync } from "node:fs";

const out = process.argv[2];
if (!out) throw new Error("usage: node .uiverify/browsers.mjs <file>");
const servers = [await chromium.launchServer(), await webkit.launchServer()];
const [c, w] = servers.map((s) => s.wsEndpoint());
// Written whole, then moved into place, so a reader never sees half of it.
writeFileSync(`${out}.part`, `export PW_WS_CHROMIUM=${c}\nexport PW_WS_WEBKIT=${w}\n`);
renameSync(`${out}.part`, out);
const stop = async () => { await Promise.all(servers.map((s) => s.close())); process.exit(0); };
process.on("SIGTERM", stop);
process.on("SIGINT", stop);
setInterval(() => {}, 1 << 30);
