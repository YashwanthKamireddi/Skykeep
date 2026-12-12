// A frosted window, every screen: everything that sits on the window follows the frost, and
// nothing is painted as a solid slab over a see-through window (docs/theming.md, A frosted window).
//   - The surfaces on the window (every sidebar, Settings' own, Home's tiles) are see-through glass
//     in the theme's colours, every text on them still readable over any wallpaper.
//   - What content scrolls under (Photos' header, Contacts' letters) paints nothing at rest; Photos'
//     header lays a see-through cover only once photos are under it.
//   - The photo viewer shows the photo over the frost, with nothing of the grid or its header behind.
//   - Menus, popovers and sheets keep their own solid material, as without frost.
// In frosted dark (Kestrel's colours), frosted light (Skykeep's own colours) and a frosted light
// theme, each screen at rest and scrolled, over a busy backdrop standing in for the wallpaper.
//
//   URL=http://localhost:4173 node .uiverify/frost-surfaces.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/frost-surfaces.mjs
//   SHOTS=~/.cache/skykeep-frost-audit/after      a screenshot of every screen into that folder
//   LOOKS=default-light,default-dark              only those looks (default-* are Skykeep's own,
//                                                 unfrosted: screenshots for before/after only)
import fs from "node:fs";
import path from "node:path";
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openPane, openScreen, openSettings } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const SHOTS = process.env.SHOTS ? path.resolve(process.env.SHOTS.replace(/^~/, process.env.HOME)) : null;
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
const PICS = "http://pics.test";
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

const frosted = (t) => ({ ...t, window: { material: "frosted", tint: 0.42 } });
// Kestrel's own colours, as it writes them, and the tint its users ask for.
const KESTREL = frosted({ schema: 1, name: "Kestrel", dark: { background: "#000000", sheet: "#141414", field: "#272727", separator: "#2e2e2e", text: "#f5f5f5", accent: "#69b2ff" } });
// A light theme that colours its sidebars itself.
const PAPER = frosted({ schema: 1, name: "Paper", light: { background: "#f6f4ef", sheet: "#ffffff", field: "#ffffff", sidebar: "#e9e2d4", separator: "#dcd8cf", text: "#1d1b16", accent: "#2a6fdb" } });
// A sidebar colour on a window that isn't frosted.
const SIDEBAR = { schema: 1, name: "Sidebar", dark: { background: "#101418", sheet: "#1c2128", sidebar: "#2a3340" } };
const LOOKS = {
  "frost-dark": { scheme: "dark", theme: KESTREL },
  // Kestrel's theme is dark-only: in Light the window is Skykeep's own, solid.
  "frost-light": { scheme: "light", theme: KESTREL },
  "frost-paper": { scheme: "light", theme: PAPER },
  "sidebar-solid": { scheme: "dark", theme: SIDEBAR },
  "default-light": { scheme: "light", theme: null },
  "default-dark": { scheme: "dark", theme: null },
};
const only = process.env.LOOKS?.split(",");

// Every screen, and what is done to reach the state shown.
const view = (name) => async (p) => { await p.getByRole("button", { name, exact: true }).click(); await p.waitForTimeout(500); };
const scroll = (sel, by = 320) => async (p) => {
  await p.locator(sel).first().evaluate((el, y) => { el.scrollTop = y; el.dispatchEvent(new Event("scroll")); }, by);
  await p.waitForTimeout(600);
};
const SCENES = [
  ...["Home", "Backup", "This Computer", "Notifications", "Connections", "General", "Privacy", "Software Update"].map((pane) => ({
    name: `settings-${pane.toLowerCase().replace(/ /g, "-")}`, app: "Settings", pane,
  })),
  { name: "settings-general-scrolled", app: "Settings", pane: "General", act: scroll(".prefs-main", 400) },
  { name: "notes", app: "Notes" },
  { name: "notes-scrolled", app: "Notes", act: scroll(".note-rows") },
  { name: "reminders", app: "Reminders" },
  { name: "calendar-month", app: "Calendar", act: view("Month") },
  { name: "calendar-week", app: "Calendar", act: view("Week") },
  { name: "calendar-day", app: "Calendar", act: view("Day") },
  { name: "calendar-year", app: "Calendar", act: view("Year") },
  { name: "calendar-popover", app: "Calendar", act: async (p) => { await view("Week")(p); await p.locator(".cx-block").first().click(); await p.locator(".cx-popover").first().waitFor(); await p.waitForTimeout(300); }, floating: ".cx-popover" },
  { name: "contacts", app: "Contacts" },
  { name: "contacts-scrolled", app: "Contacts", act: scroll(".contact-rows", 260) },
  { name: "drive-list", app: "Drive" },
  { name: "drive-list-scrolled", app: "Drive", act: scroll(".drive-rows", 300) },
  { name: "drive-grid", app: "Drive", act: async (p) => { await p.getByRole("button", { name: /View as/ }).click(); await p.getByRole("option", { name: "Grid" }).click(); await p.waitForTimeout(400); } },
  // The library opens on its newest photos, at the foot, with photos under the header.
  { name: "photos", app: "Photos" },
  { name: "photos-top", app: "Photos", act: scroll(".px-scroll", 0) },
  { name: "photos-years", app: "Photos", act: view("Years") },
  { name: "photos-months-scrolled", app: "Photos", act: async (p) => { await view("Months")(p); await scroll(".px-periods", 300)(p); } },
  { name: "photos-viewer", app: "Photos", act: async (p) => { await view("All Photos")(p); await p.locator(".px-tile >> visible=true").first().dblclick(); await p.locator(".px-viewer").waitFor(); await p.waitForTimeout(500); } },
  { name: "photos-menu", app: "Photos", act: async (p) => { await p.getByRole("button", { name: "Sort" }).click(); await p.waitForTimeout(300); }, floating: "[role=menu], .row-menu, .picker-menu" },
];

/**
 * What is painted over the window in the screen as it stands: every box and ::before/::after at
 * least 120 × 24 px, outside the floating surfaces and the content (pictures, events, fields,
 * selected rows), whose paint is solid to the eye: an alpha over 0.95 (the sidebars were 0.96
 * before frost reached them), or over the scrim where a theme's text needs more than that.
 */
const slabs = (p, most) => p.evaluate((limit) => {
  const FLOATING = ".modal-sheet, .modal-veil, .popover, .row-menu, .picker-menu, [role=menu], .cx-popover, .cx-zones, .format-panel, .upload-menu, .upload-tray, .px-info, .px-jump, .toast, .side-peek :is(.cx-side, .dx-side)";
  const CONTENT = "img, video, canvas, input, textarea, select, .search-field, .field, .px-tile, .px-ph, .px-stage, .px-pan, .px-strip, .cx-block, .cx-bar-event, .avatar, [aria-selected=true], [aria-current=true], [aria-pressed=true], .is-selected";
  // A gradient that only draws lines (Calendar's hour lines) is not a surface: each of its stops
  // within 2px of its start.
  const lines = (s) => {
    const stops = [...s.matchAll(/(?:rgba?|color)\([^)]*\)\s*([\d.]+(?:px|%))?/g)];
    return stops.length > 0 && stops.every((m) => m[1]?.endsWith("px") && parseFloat(m[1]) <= 2);
  };
  const alphas = (s) => [...s.matchAll(/rgba?\(([^)]*)\)|color\(srgb ([^)]*)\)/g)].map((m) => {
    if (m[1] !== undefined) { const v = m[1].split(/[\s,/]+/).filter(Boolean); return v.length === 4 ? Number(v[3]) : 1; }
    const a = m[2].split("/")[1]; return a === undefined ? 1 : Number(a);
  });
  const out = [];
  for (const el of document.querySelectorAll("body *")) {
    if (el.closest(FLOATING) || el.closest(CONTENT)) continue;
    const r = el.getBoundingClientRect();
    if (r.bottom <= 0 || r.top >= innerHeight || r.right <= 0 || r.left >= innerWidth) continue;
    for (const pseudo of [null, "::before", "::after"]) {
      const cs = getComputedStyle(el, pseudo);
      if (pseudo && (cs.content === "none" || cs.content === "normal")) continue;
      if (cs.display === "none" || cs.visibility === "hidden" || Number(cs.opacity) === 0) continue;
      if (getComputedStyle(el).visibility === "hidden") continue;
      const w = pseudo ? parseFloat(cs.width) || 0 : r.width;
      const h = pseudo ? parseFloat(cs.height) || 0 : r.height;
      if (w < 120 || h < 24) continue;
      const paint = [...alphas(cs.backgroundColor), ...(cs.backgroundImage === "none" || lines(cs.backgroundImage) ? [] : alphas(cs.backgroundImage))];
      const most = Math.max(0, ...paint);
      if (most > limit) out.push(`${el.tagName.toLowerCase()}${el.className && typeof el.className === "string" ? "." + el.className.trim().split(/\s+/).join(".") : ""}${pseudo ?? ""} ${Math.round(w)}×${Math.round(h)} α${most}`);
    }
  }
  return [...new Set(out)];
}, most);

/** A colour as the page computes it, its alpha apart: "rgba(0, 0, 0, 0.4)" → [[0,0,0], 0.4]. */
const parse = (s) => {
  const m = /rgba?\(([^)]*)\)/.exec(s);
  if (!m) return [[0, 0, 0], 0];
  const v = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
  return [v.slice(0, 3), v.length === 4 ? v[3] : 1];
};
const style = (p, sel, prop, pseudo = null) => p.locator(sel).first().evaluate((el, [pr, ps]) => getComputedStyle(el, ps)[pr], [prop, pseudo]);
/** Skykeep's own window, given the time a busy machine takes to draw it (stub.mjs waits 10 s). */
const settings = async (p) => {
  for (let i = 0; ; i++) {
    try {
      return await openSettings(p);
    } catch (e) {
      if (i === 2) throw e;
    }
  }
};
const token = (p, n) =>p.evaluate((name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim(), n);

const b = await engine.launch();
for (const [look, { scheme, theme }] of Object.entries(LOOKS)) {
  if (only && !only.includes(look)) continue;
  // Frosted where the theme has colours for this appearance: a dark-only theme (Kestrel's)
  // leaves Light as Skykeep's own, solid.
  const frost = theme?.window?.material === "frosted" && Boolean(theme[scheme]);
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: scheme });
  // One moment for every run, so screenshots before and after a change differ only by the change.
  await ctx.clock.setFixedTime(new Date("2026-12-02T13:10:00"));
  // The suite's own library, before the stub reads it: names under many letters, long lists, a
  // year of photos drawn in colour.
  await ctx.addInitScript(([t, pics]) => {
    window.__picBase = pics;
    if (t) {
      window.__themes = [{ file: "frost", text: JSON.stringify(t) }];
      window.__frost = { now: Boolean(t.window), possible: true, chosen: Boolean(t.window) };
      localStorage.setItem("skykeep.theme", "frost");
    }
    const P = (i, at) => ({ id: `q${i}`, master: `mq${i}`, takenAt: at, addedAt: at, kind: "image", width: 4032, height: 3024, duration: null,
      filename: `IMG_${i}.JPG`, size: 2400000, uti: "public.jpeg", favorite: false, hidden: false, deleted: false, deletedAt: null, subtype: 0, changeTag: null });
    window.__photos = Array.from({ length: 300 }, (_, i) => P(i, 1792600000 - i * 400000));
    const first = ["Aarav", "Bea", "Chen", "Dana", "Eli", "Farah", "Gita", "Hugo", "Ines", "Jon", "Kiri", "Lena", "Milo", "Nia", "Omar", "Pia"];
    window.__contactsExtra = first.flatMap((f, i) => [0, 1, 2].map((k) => ({ guid: `e${i}${k}`, firstName: `${f}${k || ""}`,
      lastName: `${String.fromCharCode(65 + i)}${"abc"[k]}son`, company: null, isCompany: false, birthday: null, notes: null, etag: null, methods: [] })));
    // Connections: two apps and a line of their activity, so the pane draws its groups.
    window.__connections = [{ id: "c1", name: "Claude", createdAt: 1796000000, lastUsedAt: 1796190000, access: [["notes", "add"]] }, { id: "c2", name: "Cursor", createdAt: 1796000000 }];
    window.__activity = [{ id: 1, clientId: "c1", at: 1796190000, service: "notes", tool: "notes_search", what: "read", sentence: "read 3 notes", items: "[]", count: 3,
      words: { key: "read", noun: "note", count: 3 } }];
    const words = ["Garden plan", "Trip to the coast", "Recipes", "Book list"];
    window.__notesExtra = Array.from({ length: 60 }, (_, i) => ({ guid: `x${i}`, folderGuid: "f1", title: `${words[i % 4]} ${i}`, snippet: "A few lines about it.",
      body: `${words[i % 4]} ${i}\nA few lines about it.`, locked: false, editable: true, pinned: false, createdAt: null, modifiedAt: 1788400000 - i * 86400, etag: null }));
    window.__driveExtra = Array.from({ length: 60 }, (_, i) => ({ drivewsid: `FILE::x${i}`, parentId: null, name: `${words[i % 4]} ${i}`,
      extension: ["pdf", "pages", "png", "txt"][i % 4], kind: "FILE", size: 20000 + i * 911, childCount: null, createdAt: 1787000000, modifiedAt: 1788000000 - i * 600, etag: null }));
    // The wallpaper: bright stripes and blobs behind the page, where the desktop is behind a
    // see-through window. Unblurred, the hardest case; seen only through a frosted window.
    const wall = document.createElement("style");
    wall.textContent = "html { background: radial-gradient(circle at 20% 30%, #ff3b6b 0 12%, transparent 30%), radial-gradient(circle at 80% 20%, #ffd400 0 10%, transparent 28%), radial-gradient(circle at 60% 80%, #00e0a0 0 14%, transparent 32%), repeating-linear-gradient(45deg, #3050ff 0 40px, #ff8c00 40px 80px, #f0f0f0 80px 120px); }";
    document.addEventListener("DOMContentLoaded", () => document.head.appendChild(wall));
  }, [theme, PICS]);
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null,
    notesFixture: true, calendarFixture: true, contactsFixture: true, driveFixture: true, remindersFixture: true });
  const HUES = [[220, 80, 60], [40, 150, 220], [240, 200, 60], [60, 180, 120], [160, 90, 200]];
  await ctx.route(`${PICS}/**`, async (route) => {
    const n = Number(/q(\d+)/.exec(decodeURIComponent(route.request().url()))?.[1] ?? 0);
    await route.fulfill({ contentType: "image/svg+xml", body: `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><rect width="400" height="300" fill="rgb(${HUES[n % 5].join(",")})"/><circle cx="200" cy="150" r="90" fill="white" opacity="0.5"/></svg>` });
  });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `${look}: page error: ${e.message}`));
  await page.goto(BASE, { waitUntil: "networkidle" });
  await settings(page);
  await page.waitForTimeout(theme ? 2400 : 300);
  const isFrost = await page.evaluate(() => document.documentElement.hasAttribute("data-frost"));
  ok(isFrost === frost, `${look}: the window is ${frost ? "frosted" : "solid"}`);

  for (const scene of SCENES) {
    const p = page;
    if (scene.app === "Settings") {
      await settings(p);
      await openPane(p, scene.pane);
    } else {
      // Each app afresh, as it opens.
      await settings(p);
      await openScreen(p, scene.app);
    }
    await p.waitForTimeout(700);
    if (scene.act) await scene.act(p);
    if (SHOTS) await p.screenshot({ path: path.join(SHOTS, `${look}-${scene.name}-${engineName}.png`) });
    const where = `${look} ${scene.name}`;
    if (scene.floating) {
      // A menu or popover over a frosted window keeps the material it has without frost.
      const bg = await style(p, scene.floating, "backgroundColor");
      ok(parse(bg)[1] >= 0.9, `${where}: the floating surface keeps its own solid material (${bg})`);
    }
    const sides = ".prefs-side, .notes-folders, .contacts-lists, .rx-side, .px-side, .cx-side, .dx-side";
    const own = theme?.[scheme]?.sidebar;
    if (own && (await p.locator(sides).count())) {
      // A theme's own sidebar colour, in every app's sidebar, frosted or not.
      const [c, a] = parse(await style(p, sides, "backgroundColor"));
      const want = [1, 3, 5].map((i) => parseInt(own.slice(i, i + 2), 16));
      ok(c.every((v, i) => Math.abs(v - want[i]) <= 1) && a < 1, `${where}: the sidebar wears the theme's own colour ${own} (${c.join(", ")} α${a})`);
    }
    if (!frost) {
      if (!theme && (scene.name === "settings-home" || scene.name === "notes")) {
        // Unfrosted, the two roles are the paint they always were.
        ok((await token(p, "--plate")) !== "" && (await token(p, "--cover")) !== "", `${where}: --plate and --cover are defined`);
        const [side, frostPaint] = await p.evaluate(() => {
          const el = document.querySelector(".prefs-side, .notes-folders");
          const probe = document.createElement("i");
          probe.style.background = "var(--veil-frost)";
          document.body.append(probe);
          const v = getComputedStyle(probe).backgroundColor;
          probe.remove();
          return [getComputedStyle(el).backgroundColor, v];
        });
        ok(side === frostPaint, `${where}: the sidebar is drawn as before, unfrosted (${side})`);
      }
      continue;
    }

    // Nothing on the window is a solid slab.
    const scrim = parse(await token(p, "--scrim"))[1];
    const found = await slabs(p, Math.max(0.95, scrim) + 0.0005);
    ok(found.length === 0, `${where}: nothing on the window is painted solid${found.length ? `: ${found.join("; ")}` : ""}`);

    // The glass on the window: the theme's tint exactly as it sets it (0.42, Kestrel's, the glass
    // of its bar, kitty and Zed beside it), and the sidebars' glass see-through on it.
    const tint = parse(await p.evaluate(() => getComputedStyle(document.body).backgroundColor));
    ok(Math.abs(tint[1] - 0.42) < 0.005, `${where}: the window wears the theme's tint as set (α${tint[1]})`);
    if (await p.locator(sides).count()) {
      const plate = parse(await style(p, sides, "backgroundColor"));
      ok(plate[1] > 0 && plate[1] <= 0.6, `${where}: the sidebar is see-through glass (α${plate[1]})`);
    }

    if (scene.name === "contacts" || scene.name === "contacts-scrolled") {
      const [pos, bg] = [await style(p, ".contact-letter", "position"), await style(p, ".contact-letter", "backgroundColor")];
      ok(pos === "static" && parse(bg)[1] === 0, `${where}: the letters scroll with the names on nothing of their own (${pos}, ${bg})`);
    }
    if (scene.name === "photos-top" || scene.name === "photos-years") {
      const shown = await style(p, ".px-bar", "visibility", "::before");
      ok(shown === "hidden", `${where}: at rest, with nothing under it, the header lays nothing over the window (${shown})`);
    }
    if (scene.name === "photos" || scene.name === "photos-months-scrolled") {
      const [shown, image] = [await style(p, ".px-bar", "visibility", "::before"), await style(p, ".px-bar", "backgroundImage", "::before")];
      const top = parse(image)[1];
      const cover = parse(await token(p, "--cover"))[1];
      // Alphas in a gradient are kept to 1/255.
      ok(shown === "visible" && Math.abs(top - scrim) < 0.005 && top >= cover - 0.005 && top < 1, `${where}: with photos under it, the header lays the window's colour over them, see-through, no thinner than its words need (α${top}, cover α${cover})`);
    }
    if (scene.name === "photos-viewer") {
      const [backdrop, bar] = [await style(p, ".px-backdrop", "backgroundColor"), await style(p, ".px-bar", "visibility")];
      ok(parse(backdrop)[1] === 0 && bar === "hidden", `${where}: the photo sits on the window's frost, the grid's header gone from behind it (${backdrop}, ${bar})`);
    }
    if (scene.name === "calendar-week" || scene.name === "calendar-day") {
      const label = await style(p, ".cx-now-label", "backgroundColor");
      ok(parse(label)[1] === 0, `${where}: the time now has no chip of its own (${label})`);
      const backed = await p.evaluate(() => [...document.querySelectorAll(".cx-reminder:not(.is-over-now)")].map((r) => getComputedStyle(r).backgroundColor));
      ok(backed.length > 0 && backed.every((c) => /rgba\(0, 0, 0, 0\)|transparent/.test(c)), `${where}: a reminder away from the line for now has no backing (${[...new Set(backed)].join(", ")})`);
    }
  }
  await ctx.close();
}
await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
