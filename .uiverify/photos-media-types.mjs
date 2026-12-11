// Photos' Media Types, as on the Mac: Live Photos, Bursts, RAW and Animated each hold their own
// kind of picture, a burst once; and, as Photos says of every Media Type, each is offered only
// when the library holds one (support.apple.com/guide/photos/pht76fbca67a/mac).
import { engine } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";
const b = await engine.launch();
// A small library: a Live Photo, a burst of two (its chosen shot b1), a camera RAW and a
// ProRAW DNG, a GIF; a deleted RAW and a hidden GIF that no view but their own shows.
const library = (withLive) => {
  const P = (id, takenAt, extra = {}) => ({ id, master: `m${id}`, takenAt, addedAt: takenAt, kind: "image",
    width: 4032, height: 3024, duration: null, filename: `IMG_${id}.JPG`, size: 2400000, uti: "public.jpeg",
    favorite: false, hidden: false, deleted: false, deletedAt: null, subtype: 0, changeTag: null, ...extra });
  window.__photos = [
    P("plain", 1792900000),
    P("live", 1792800000, { kind: "live", liveSize: 2000000 }),
    P("b1", 1792700000, { burst: "B", burstPick: true, burstCount: 2 }),
    P("b2", 1792699000, { burst: "B", burstPick: false, burstCount: 2 }),
    P("cr2", 1792600000, { uti: "com.canon.cr2-raw-image", filename: "IMG_cr2.CR2" }),
    P("dng", 1792500000, { uti: "com.adobe.raw-image", filename: "IMG_dng.DNG" }),
    P("gif", 1792400000, { uti: "com.compuserve.gif", filename: "party.gif" }),
    P("gone", 1792300000, { uti: "com.sony.arw-raw-image", deleted: true, deletedAt: 1792950000 }),
    P("tucked", 1792200000, { uti: "com.compuserve.gif", hidden: true }),
  ].filter((p) => withLive || p.kind !== "live");
};
const photosOf = async (withLive) => {
  const ctx = await b.newContext({ viewport: { width: 1280, height: 800 } });
  await ctx.addInitScript(library, withLive);
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => { console.log(`FAIL page error: ${e.message}`); process.exitCode = 1; });
  await page.goto(process.env.URL ?? process.env.BASE ?? "http://localhost:4173", { waitUntil: "networkidle" });
  await openScreen(page, "Photos");
  return page;
};
let page = await photosOf(true);
let failures = 0;
const ok = (p, m) => { console.log(`${p ? "PASS" : "FAIL"} ${m}`); if (!p) failures++; };

const tiles = () => page.locator(".px-tile").evaluateAll((t) => t.map((x) => x.dataset.id).join());
const open = async (name, want) => {
  await page.locator(".px-source", { hasText: new RegExp(`^${name}`) }).click();
  await page.locator(".px-bar h1", { hasText: name }).waitFor();
  await page.waitForFunction((w) => [...document.querySelectorAll(".px-tile")].map((x) => x.dataset.id).join() === w, want, { timeout: 3000 }).catch(() => {});
};
// Each in the sidebar, with how many it holds.
await page.locator(".px-source", { hasText: /^Live Photos/ }).waitFor();
for (const [name, n] of [["Live Photos", 1], ["Bursts", 1], ["RAW", 2], ["Animated", 1]]) {
  const row = page.locator(".px-source", { hasText: new RegExp(`^${name}`) });
  ok((await row.count()) === 1, `${name} is offered`);
  ok((await row.locator(".px-count").innerText().catch(() => "")) === String(n), `${name} counts ${n}  (${await row.locator(".px-count").innerText().catch(() => "none")})`);
}

await open("Live Photos", "live");
ok((await tiles()) === "live", `Live Photos holds the Live Photo  (${await tiles()})`);
await open("Bursts", "b1");
ok((await tiles()) === "b1", `Bursts holds the burst once, as its chosen shot  (${await tiles()})`);
ok((await page.locator('.px-tile[data-id="b1"] .px-burst').innerText()).includes("2"), "marked as a burst of two");
await open("RAW", "dng,cr2");
ok((await tiles()) === "dng,cr2", `RAW holds the camera RAW and the ProRAW DNG, oldest first as everywhere, not the deleted one  (${await tiles()})`);
await open("Animated", "gif");
ok((await tiles()) === "gif", `Animated holds the GIF, not the hidden one  (${await tiles()})`);

// A library with none of a kind: that one is not offered, as Photos leaves it out.
page = await photosOf(false);
await page.locator(".px-source", { hasText: /^Bursts/ }).waitFor();
ok((await page.locator(".px-source", { hasText: /^Live Photos/ }).count()) === 0, "with no Live Photo, Live Photos is not offered");
await b.close();
process.exitCode = failures ? 1 : (process.exitCode ?? 0);
