// A theme's design keys (docs/theming.md, Design; lib/themeDesign.ts): shape and states, as data.
//   - With no theme, and with a theme of colours only, every screen is what main draws: the same
//     pixels and the same computed style on every element (MAIN_URL, a preview of main's build).
//   - Each key, alone, changes only the parts and properties it names, on every screen.
//   - Hover and press take the theme's strengths; every text on what the keys draw still reads.
//   - Three themes written as different desktops would write them (Kestrel, libadwaita, Breeze)
//     drawn in Light and Dark: SHOTS=<folder> saves Settings, Notes, Reminders and Photos.
//
//   URL=http://localhost:4173 MAIN_URL=http://localhost:4174 node .uiverify/theme-design.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/theme-design.mjs
//   SHOTS=~/.cache/skykeep-design-keys      screenshots of the three themes into that folder
//   PARTS=parity,keys,themes                only those parts
import fs from "node:fs";
import path from "node:path";
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openPane, openScreen, openSettings } from "./stub.mjs";
import { DESIGN_THEMES } from "./design-themes.mjs";
import { contrast } from "../src/lib/palette.ts";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const MAIN = process.env.MAIN_URL ?? null;
const SHOTS = process.env.SHOTS ? path.resolve(process.env.SHOTS.replace(/^~/, process.env.HOME)) : null;
if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });
const PARTS = process.env.PARTS?.split(",") ?? ["parity", "keys", "themes"];
const PICS = "http://pics.test";
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

// Every screen, and what is done to reach the state shown.
const view = (name) => async (p) => { await p.getByRole("button", { name, exact: true }).click(); await p.waitForTimeout(500); };
const ALL_SCENES = [
  ...["Home", "Backup", "This Computer", "Notifications", "General", "Privacy", "Software Update"].map((pane) => ({
    name: `settings-${pane.toLowerCase().replace(/ /g, "-")}`, app: "Settings", pane,
  })),
  { name: "notes", app: "Notes" },
  { name: "reminders", app: "Reminders" },
  { name: "calendar-week", app: "Calendar", act: view("Week") },
  { name: "calendar-month", app: "Calendar", act: view("Month") },
  { name: "calendar-popover", app: "Calendar", act: async (p) => { await view("Week")(p); await p.locator(".cx-block").first().click(); await p.locator(".cx-popover").first().waitFor(); await p.waitForTimeout(300); } },
  { name: "contacts", app: "Contacts" },
  { name: "drive", app: "Drive" },
  { name: "photos", app: "Photos" },
  { name: "photos-years", app: "Photos", act: view("Years") },
  { name: "photos-menu", app: "Photos", act: async (p) => { await p.getByRole("button", { name: "Sort" }).click(); await p.waitForTimeout(300); } },
];
const SCENES = process.env.SCENES ? ALL_SCENES.filter((s) => process.env.SCENES.split(",").includes(s.name)) : ALL_SCENES;

/** A window as the suite's own library fills it, at a fixed moment, in an appearance and a theme. */
async function open(b, url, { scheme, theme = null, contrast: more = false, width = 1200, height = 800 }) {
  const ctx = await b.newContext({ viewport: { width, height }, colorScheme: scheme });
  await ctx.clock.setFixedTime(new Date("2026-12-02T13:10:00"));
  await ctx.addInitScript(([t, pics, c]) => {
    window.__picBase = pics;
    if (c) window.__contrast = true;
    window.__themes = t ? [{ file: "t", text: JSON.stringify(t) }] : [];
    if (t) {
      localStorage.setItem("skykeep.theme", "t");
      if (t.window) window.__frost = { now: true, possible: true, chosen: true };
    }
    const P = (i, at) => ({ id: `q${i}`, master: `mq${i}`, takenAt: at, addedAt: at, kind: "image", width: 4032, height: 3024, duration: null,
      filename: `IMG_${i}.JPG`, size: 2400000, uti: "public.jpeg", favorite: false, hidden: false, deleted: false, deletedAt: null, subtype: 0, changeTag: null });
    window.__photos = Array.from({ length: 120 }, (_, i) => P(i, 1792600000 - i * 400000));
    const words = ["Garden plan", "Trip to the coast", "Recipes", "Book list"];
    window.__notesExtra = Array.from({ length: 30 }, (_, i) => ({ guid: `x${i}`, folderGuid: "f1", title: `${words[i % 4]} ${i}`, snippet: "A few lines about it.",
      body: `${words[i % 4]} ${i}\nA few lines about it.`, locked: false, editable: true, pinned: false, createdAt: null, modifiedAt: 1788400000 - i * 86400, etag: null }));
  }, [theme, PICS, more]);
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null,
    notesFixture: true, calendarFixture: true, contactsFixture: true, driveFixture: true, remindersFixture: true });
  const HUES = [[220, 80, 60], [40, 150, 220], [240, 200, 60], [60, 180, 120], [160, 90, 200]];
  await ctx.route(`${PICS}/**`, async (route) => {
    const n = Number(/q(\d+)/.exec(decodeURIComponent(route.request().url()))?.[1] ?? 0);
    await route.fulfill({ contentType: "image/svg+xml", body: `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><rect width="400" height="300" fill="rgb(${HUES[n % 5].join(",")})"/><circle cx="200" cy="150" r="90" fill="white" opacity="0.5"/></svg>` });
  });
  const page = await ctx.newPage();
  page.on("pageerror", (e) => ok(false, `page error: ${e.message}`));
  await page.goto(url, { waitUntil: "networkidle" });
  await settings(page);
  await page.waitForTimeout(theme ? 2400 : 300);
  return { ctx, page };
}
const settings = async (p) => {
  for (let i = 0; ; i++) {
    try {
      return await openSettings(p);
    } catch (e) {
      if (i === 2) throw e;
    }
  }
};
async function goTo(p, scene) {
  await settings(p);
  if (scene.app === "Settings") await openPane(p, scene.pane);
  else await openScreen(p, scene.app);
  await p.waitForTimeout(700);
  if (scene.act) await scene.act(p);
  await p.waitForTimeout(200);
}

// The computed style of every element and its ::before and ::after, as the page draws it now.
const PROPS = [
  "border-top-left-radius", "border-top-right-radius", "border-bottom-left-radius", "border-bottom-right-radius",
  "background-color", "background-image", "background-size", "background-position",
  "border-top-color", "border-right-color", "border-bottom-color", "border-left-color",
  "border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
  "box-shadow", "color", "font-size", "font-weight", "font-family", "letter-spacing", "line-height",
  "margin-top", "margin-right", "margin-bottom", "margin-left",
  "padding-top", "padding-right", "padding-bottom", "padding-left", "opacity", "outline-style", "outline-color", "translate",
];
/**
 * Kept in the page (window.__snap) so a later one can be compared element by element. Each entry
 * says whether its element is drawn at all: one in a subtree that isn't (Settings' other panes,
 * display: none) keeps, in WebKit, the computed style it had when last drawn until it is drawn
 * again, so after a theme was taken away a hidden pane's switch still read in the theme's colours
 * (right the moment the pane is shown). What isn't drawn is not compared.
 */
const snapshot = (p, slot) => p.evaluate(([props, slot]) => {
  const out = [];
  const els = [...document.querySelectorAll("body *")];
  for (const el of els) {
    const drawn = el.getClientRects().length > 0;
    for (const pseudo of [null, "::before", "::after"]) {
      const cs = getComputedStyle(el, pseudo);
      if (pseudo && (cs.content === "none" || cs.content === "normal")) continue;
      const r = pseudo ? null : el.getBoundingClientRect();
      const v = {};
      for (const k of props) v[k] = cs.getPropertyValue(k);
      if (r) v.rect = [r.x, r.y, r.width, r.height].map((n) => Math.round(n * 100) / 100).join(",");
      out.push({ el, pseudo, v, drawn });
    }
  }
  (window.__snap ??= {})[slot] = out;
  return out.map((s) => [`${s.el.tagName.toLowerCase()}${typeof s.el.className === "string" && s.el.className ? "." + s.el.className.trim().split(/\s+/).join(".") : ""}${s.pseudo ?? ""}`, s.v]);
}, [PROPS, slot]);

/** What differs between two snapshots taken in the page: each element, property, from and to. */
const differ = (p, a, b, opts) => p.evaluate(([a, b, { props, only, not, geometry, moved = [] }]) => {
  const A = window.__snap[a];
  const B = window.__snap[b];
  if (A.length !== B.length) return { count: -1, out: [`the page changed shape: ${A.length} → ${B.length} entries`] };
  const want = props ? new RegExp(props) : null;
  const changed = [];
  const stray = [];
  let textMoved = 0;
  for (let i = 0; i < A.length; i++) {
    const { el, pseudo, v } = A[i];
    if (!A[i].drawn || !B[i].drawn) continue;
    for (const k of Object.keys(v)) {
      if (k === "rect" && !geometry) continue;
      if (v[k] === B[i].v[k]) continue;
      // An edge of no width is not drawn: its colour (the text's, by default) is nothing seen.
      const side = /^border-(\w+)-color$/.exec(k)?.[1];
      if (side && v[`border-${side}-width`] === "0px" && B[i].v[`border-${side}-width`] === "0px") continue;
      if (k === "outline-color" && v["outline-style"] === "none" && B[i].v["outline-style"] === "none") continue;
      const name = `${el.tagName.toLowerCase()}${typeof el.className === "string" && el.className ? "." + el.className.trim().split(/\s+/).join(".") : ""}${pseudo ?? ""}`;
      const line = `${name} ${k}: ${v[k]} → ${B[i].v[k]}`;
      // A text colour the readability guard moved so it reads on what the key draws: the guard's
      // own doing (themes.ts resolve), counted apart.
      if (/color$/.test(k) && moved.some(([f, t]) => f === v[k] && t === B[i].v[k])) {
        textMoved++;
        continue;
      }
      changed.push({ el, k, from: v[k], to: B[i].v[k], line });
      const inPart = (!only || el.matches(only)) && (!not || !el.matches(not));
      if (!inPart || (want && !want.test(k))) stray.push(line);
    }
  }
  window.__changed = changed;
  return { count: changed.length, textMoved, out: stray, sample: changed.slice(0, 3).map((c) => c.line) };
}, [a, b, opts]);

/** The text colours as the page draws them now, to tell which the readability guard moved. */
const TEXT_TOKENS = ["--text", "--text-2", "--text-3", "--danger", "--accent-strong"];
const textColours = (p) => p.evaluate((names) => names.map((n) => {
  const i = document.createElement("i");
  i.style.color = `var(${n})`;
  document.body.append(i);
  const c = getComputedStyle(i).color;
  i.remove();
  return c;
}), TEXT_TOKENS);

/** A theme chosen in the page as Settings would choose it, and drawn. */
async function useTheme(p, theme) {
  await p.evaluate((t) => {
    window.__themes = t ? [{ file: "t", text: JSON.stringify(t) }] : [];
    if (t) localStorage.setItem("skykeep.theme", "t");
    else localStorage.removeItem("skykeep.theme");
    window.dispatchEvent(new StorageEvent("storage", { key: "skykeep.theme" }));
  }, theme);
  await p.waitForFunction((on) => (document.documentElement.dataset.themeFile ?? "") === (on ? "t" : ""), Boolean(theme));
  // The new sheet drawn, and anything measured from it (a title's size) settled.
  await p.waitForTimeout(450);
}

// Chromium drawn the same way every time, so two windows of one build give the same pixels: no
// GPU, no LCD text, no partial or threaded raster (each left a few pixels to timing).
const b = await engine.launch(engineName === "chromium" ? { args: ["--disable-gpu", "--disable-lcd-text", "--disable-partial-raster", "--num-raster-threads=1", "--disable-threaded-animation", "--disable-threaded-scrolling", "--force-color-profile=srgb"] } : {});

// ---- (a) No theme, and colours alone: what main draws, element by element and pixel by pixel.
if (PARTS.includes("parity")) {
  if (!MAIN) {
    console.log(`SKIP ${engineName} parity with main: set MAIN_URL to a preview of main's build`);
  } else {
    const COLOURS = { schema: 1, name: "Colours only", dark: { background: "#000000", sheet: "#141414", field: "#272727", separator: "#2e2e2e", text: "#f5f5f5", accent: "#69b2ff" }, light: { background: "#f6f4ef", sheet: "#ffffff", sidebar: "#e9e2d4", text: "#1d1b16", accent: "#2a6fdb" } };
    const LOOKS = {
      "own-light": { scheme: "light" },
      "own-dark": { scheme: "dark" },
      "own-dark-contrast": { scheme: "dark", contrast: true },
      "colours-dark": { scheme: "dark", theme: COLOURS },
      "colours-light": { scheme: "light", theme: COLOURS },
      "colours-frosted": { scheme: "dark", theme: { ...COLOURS, window: { material: "frosted", tint: 0.42 } } },
    };
    for (const [look, opts] of Object.entries(LOOKS)) {
      if (process.env.LOOKS && !process.env.LOOKS.split(",").includes(look)) continue;
      const main = await open(b, MAIN, opts);
      const ours = await open(b, BASE, opts);
      let same = 0;
      for (const scene of SCENES) {
        await goTo(main.page, scene);
        await goTo(ours.page, scene);
        // A screen still arriving (pictures decoding, a list laying out its rows) is looked at
        // again, up to five times, until both are still: what differs then is the change.
        let diffs = [];
        let pixels = "";
        for (let attempt = 0; attempt < 5; attempt++) {
          if (attempt) await Promise.all([main.page.waitForTimeout(600), ours.page.waitForTimeout(600)]);
          await Promise.all([settle(main.page), settle(ours.page)]);
          const [sa, sb] = [await snapshot(main.page, "a"), await snapshot(ours.page, "a")];
          diffs = [];
          if (sa.length !== sb.length) diffs.push(`${sa.length} vs ${sb.length} elements`);
          else for (let i = 0; i < sa.length && diffs.length < 6; i++) {
            for (const k of Object.keys(sa[i][1])) if (sa[i][1][k] !== sb[i][1][k]) diffs.push(`${sa[i][0]} ${k}: ${sa[i][1][k]} → ${sb[i][1][k]}`);
          }
          // The words inside a native <select> are painted by the engine itself, and land a pixel
          // higher or lower from one window to the next with nothing changed (the same build against
          // itself does it): hidden in both pictures. Their style is compared above, as everything is.
          const shot = { animations: "disabled", caret: "hide", style: "select { color: transparent !important; }" };
          const [ma, mb] = [await main.page.screenshot(shot), await ours.page.screenshot(shot)];
          pixels = await pixelDiff(b, ma, mb);
          if (pixels && SHOTS) { fs.writeFileSync(path.join(SHOTS, `parity-${look}-${scene.name}-main.png`), ma); fs.writeFileSync(path.join(SHOTS, `parity-${look}-${scene.name}-branch.png`), mb); }
          if (!diffs.length && !pixels) break;
        }
        if (diffs.length || pixels) ok(false, `${look} ${scene.name}: differs from main${pixels ? ` (${pixels})` : ""}: ${diffs.slice(0, 6).join("; ")}`);
        else same++;
      }
      ok(same === SCENES.length, `${look}: every screen (${same}/${SCENES.length}) is main's, every element's computed style and every pixel`);
      await main.ctx.close();
      await ours.ctx.close();
    }
  }
}

// ---- (b) Each key alone changes only what it names.
if (PARTS.includes("keys")) {
  const SIDEBARS = ".prefs-side, .notes-folders, .contacts-lists, .rx-side, .px-side, .cx-side, .dx-side";
  const ROWS = ".source-row, .sidebar-account, .contact-row, .drive-row, .note-row";
  const SELECTED = ".source-row:is([aria-current=true], [aria-selected=true])";
  const ON = ".switch[aria-checked=true], input:checked + .switch";
  const KEYS = [
    { key: "radius.window", design: { radius: { window: 20 } }, props: "radius", delta: 8, scenes: ["photos-menu", "calendar-popover"] },
    { key: "radius.card", design: { radius: { card: 20 } }, props: "radius", delta: 10, scenes: ["settings-general", "settings-home", "notes", "photos-years"] },
    { key: "radius.row", design: { radius: { row: 12 } }, props: "radius", delta: 5, only: ROWS, scenes: ["settings-general", "notes", "contacts", "drive", "reminders"] },
    { key: "radius.control", design: { radius: { control: 3 } }, props: "radius", delta: -4, not: ROWS, scenes: ["settings-general", "notes", "contacts", "photos"] },
    { key: "pill", design: { pill: false }, props: "radius", only: ".primary, .quiet, .tool, .toolbar-group, .segmented, .segment, .search-field, .toast-action, .picker-button", scenes: ["settings-general", "settings-home", "photos", "notes", "calendar-week"] },
    { key: "sidebar", design: { sidebar: "flush" }, props: "^(margin|padding|border-.*-radius|background-color|box-shadow|border-right|border-bottom)", only: `${SIDEBARS}, :is(${SIDEBARS}) > *`, scenes: ["settings-general", "notes", "reminders", "photos", "contacts", "drive", "calendar-week"] },
    { key: "cards", design: { cards: { style: "filled", fill: 0.1 } }, props: "^(background|border-.*-color)", only: ".settings-group, .home-group-rows, .settings-row, .home-hit", scenes: ["settings-general", "settings-backup"] },
    { key: "states.selected", design: { states: { selected: 0.2 } }, props: "^background-color$", token: "--fill-selected", scenes: ["settings-general", "notes", "reminders", "photos"] },
    { key: "states.selection", design: { states: { selection: "accent" } }, props: "^(background-color|color)$", only: `${SELECTED}, ${SELECTED} *`, scenes: ["settings-general", "notes", "photos"] },
    { key: "segmented (raised)", design: { segmented: { chosen: "raised", track: 0.1, cap: 0.15 } }, props: "^(background-color|box-shadow)$", only: ".segmented, .segment", scenes: ["settings-general", "photos"] },
    { key: "segmented (sunken)", design: { segmented: { chosen: "sunken" } }, props: "^(background-color|box-shadow)$", only: ".segmented, .segment", scenes: ["settings-general"] },
    { key: "switchKnob", design: { switchKnob: "on-accent" }, props: "^background-color$", only: `${ON}, :is(${ON}) *`, scenes: ["settings-general", "settings-notifications"] },
    { key: "type.title", design: { type: { title: 18, titleWeight: 600 } }, props: "^(font-(size|weight)|letter-spacing|line-height)$", only: ".pane-title h1, .prefs-title", scenes: ["settings-general", "notes", "reminders"] },
    { key: "type.rowWeight", design: { type: { rowWeight: 600 } }, props: "^font-weight$", only: ".source-row, .source-row *, .settings-label, .settings-label *", scenes: ["settings-general", "notes"] },
    { key: "headings", design: { headings: "label" }, props: "^(padding-(left|right)|font-size|line-height|color)$", only: ".settings-heading", scenes: ["settings-general"] },
  ];
  const usedScenes = [...new Set(KEYS.flatMap((k) => k.scenes))];
  for (const scheme of ["light", "dark"]) {
    const { ctx, page } = await open(b, BASE, { scheme });
    const changes = new Map(KEYS.map((k) => [k.key, 0]));
    for (const name of usedScenes) {
      await goTo(page, ALL_SCENES.find((s) => s.name === name));
      await snapshot(page, "none");
      for (const k of KEYS.filter((k) => k.scenes.includes(name))) {
        const before = k.token ? await resolved(page, k.token) : null;
        const textBefore = await textColours(page);
        await useTheme(page, { schema: 1, name: k.key, design: k.design });
        await snapshot(page, "key");
        const textAfter = await textColours(page);
        const moved = textBefore.map((c, i) => [c, textAfter[i]]).filter(([f, t]) => f !== t);
        const d = await differ(page, "none", "key", { props: k.props, only: k.only, not: k.not, moved });
        const after = k.token ? await resolved(page, k.token) : null;
        // A shape moved by exactly what the key moved its token by; a fill from the token as it
        // was to the token as the theme makes it.
        const off = await page.evaluate(([delta, before, after]) => window.__changed.filter((c) => {
          if (delta !== null && /radius/.test(c.k)) return Math.abs(parseFloat(c.to) - parseFloat(c.from) - delta) > 0.5 && !/%/.test(c.from);
          if (before !== null) return !(c.from === before && c.to === after);
          return false;
        }).map((c) => c.line), [k.delta ?? null, before, after]);
        ok(d.count >= 0 && d.out.length === 0 && off.length === 0, `${scheme} ${name}: ${k.key} changes only what it names (${d.count} changes${d.textMoved ? `, ${d.textMoved} text colours moved to read on it` : ""}${d.out.length ? `; also: ${d.out.slice(0, 4).join("; ")}` : ""}${off.length ? `; by the wrong amount: ${off.slice(0, 3).join("; ")}` : ""})`);
        changes.set(k.key, changes.get(k.key) + Math.max(0, d.count));
        await useTheme(page, null);
        await snapshot(page, "back");
        const back = await differ(page, "none", "back", { geometry: true });
        ok(back.count === 0, `${scheme} ${name}: ${k.key} taken away, every element is Skykeep's own again${back.count ? `: ${back.sample.join("; ")}` : ""}`);
      }
    }
    for (const [key, n] of changes) ok(n > 0, `${scheme}: ${key} changes something (${n})`);

    // Hover and press: a sidebar row under the pointer, and held down, takes the theme's strength.
    await goTo(page, ALL_SCENES.find((s) => s.name === "notes"));
    await useTheme(page, { schema: 1, name: "states", design: { states: { hover: 0.09, press: 0.2 } } });
    const row = page.locator(".notes-folders .source-row:not([aria-current=true])").first();
    await row.hover();
    await page.waitForTimeout(250);
    const hover = await row.evaluate((el) => getComputedStyle(el).backgroundColor);
    const wantHover = await probe(page, "color-mix(in srgb, var(--text) 9%, transparent)");
    ok(hover === wantHover, `${scheme}: a row under the pointer takes the theme's hover (${hover} = ${wantHover})`);
    await useTheme(page, null);
    await ctx.close();
  }
}

/** Fonts loaded, every picture decoded, two frames drawn. */
async function settle(p) {
  await p.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all([...document.images].map((i) => (i.complete ? null : i.decode().catch(() => null))));
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
  // Photos' thumbnails arrive one by one as the grid asks for them (WebKit is the slower): every
  // one on screen in, before two windows are compared.
  await p.waitForFunction(() => [...document.querySelectorAll(".px-pic")].every((e) => getComputedStyle(e).backgroundImage !== "none"), null, { timeout: 8000 }).catch(() => {});
  await p.waitForTimeout(250);
}

/** How two screenshots differ: "" when every pixel is the same, else how many and where. */
async function pixelDiff(browser, a, b) {
  if (Buffer.compare(a, b) === 0) return "";
  browser.differPage ??= await browser.newPage();
  return browser.differPage.evaluate(async ([a, b]) => {
    const load = async (s) => { const i = new Image(); i.src = `data:image/png;base64,${s}`; await i.decode(); return i; };
    const [ia, ib] = [await load(a), await load(b)];
    if (ia.width !== ib.width || ia.height !== ib.height) return `sizes ${ia.width}×${ia.height} vs ${ib.width}×${ib.height}`;
    const data = (img) => { const c = document.createElement("canvas"); c.width = img.width; c.height = img.height; const x = c.getContext("2d"); x.drawImage(img, 0, 0); return x.getImageData(0, 0, c.width, c.height).data; };
    const [da, db] = [data(ia), data(ib)];
    let n = 0, most = 0, x0 = 1e9, y0 = 1e9, x1 = -1, y1 = -1;
    for (let i = 0; i < da.length; i += 4) {
      if (da[i] === db[i] && da[i + 1] === db[i + 1] && da[i + 2] === db[i + 2] && da[i + 3] === db[i + 3]) continue;
      n++;
      most = Math.max(most, ...[0, 1, 2, 3].map((k) => Math.abs(da[i + k] - db[i + k])));
      const p = i / 4, x = p % ia.width, y = Math.floor(p / ia.width);
      x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y);
    }
    return n ? `${n} pixels differ in ${x0},${y0}–${x1},${y1}, by up to ${most}/255` : "";
  }, [a.toString("base64"), b.toString("base64")]);
}

/** A custom property as the page resolves it on a probe's background. */
async function resolved(p, token) {
  return probe(p, `var(${token})`);
}
function probe(p, value) {
  return p.evaluate((v) => {
    const i = document.createElement("i");
    i.style.background = v;
    document.body.append(i);
    const c = getComputedStyle(i).backgroundColor;
    i.remove();
    return c;
  }, value);
}

// ---- (c) Three desktops' themes, in Light and Dark: screenshots, and every text on what they draw reads.
if (PARTS.includes("themes")) {
  const SHOWN = ["settings-general", "settings-home", "notes", "reminders", "photos"];
  for (const [name, theme] of Object.entries(DESIGN_THEMES)) {
    for (const scheme of ["light", "dark"]) {
      const { ctx, page } = await open(b, BASE, { scheme, theme, width: 1100, height: 900 });
      const d = theme.design;
      const attrs = await page.evaluate(() => ({ ...document.documentElement.dataset }));
      ok((attrs.sidebar ?? "inset") === d.sidebar && (attrs.cards ?? "outlined") === d.cards.style && (attrs.selection ?? "neutral") === d.states.selection && (attrs.headings ?? "heading") === d.headings,
        `${name} ${scheme}: the root carries the theme's marks (${["sidebar", "cards", "selection", "headings"].map((k) => attrs[k] ?? "-").join(", ")})`);
      for (const sceneName of SHOWN) {
        const scene = ALL_SCENES.find((s) => s.name === sceneName);
        await goTo(page, scene);
        if (SHOTS) await page.screenshot({ path: path.join(SHOTS, `${name}-${scheme}-${sceneName}-${engineName}.png`) });
        // Every word on what the keys draw: a card's rows, a sidebar's rows (the chosen one too),
        // a segmented control's segments, a section's label, against what is under it.
        const texts = await page.evaluate(() => {
          const parse = (s) => {
            const m = /rgba?\(([^)]*)\)/.exec(s) ?? /color\(srgb ([^)]*)\)/.exec(s);
            if (!m) return [[0, 0, 0], 0];
            const v = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
            const rgb = s.startsWith("color(") ? v.slice(0, 3).map((x) => x * 255) : v.slice(0, 3);
            return [rgb, v.length === 4 ? v[3] : 1];
          };
          const under = (el) => {
            const layers = [];
            for (let e = el; e; e = e.parentElement) {
              const [c, a] = parse(getComputedStyle(e).backgroundColor);
              if (a > 0) layers.push([c, a]);
              if (a >= 1) break;
            }
            let base = parse(getComputedStyle(document.documentElement).backgroundColor);
            let rgb = base[1] > 0 ? base[0] : [255, 255, 255];
            for (const [c, a] of layers.reverse()) rgb = rgb.map((x, i) => a * c[i] + (1 - a) * x);
            return rgb;
          };
          const sel = ".settings-label, .settings-hint, .settings-value, .settings-heading, .source-name, .source-row .count, .segment, .note-row-title, .prefs-title, .pane-title h1";
          return [...document.querySelectorAll(sel)].filter((el) => el.getClientRects().length && el.textContent.trim()).map((el) => {
            const [c, a] = parse(getComputedStyle(el).color);
            return [el.className || el.tagName, c, a, under(el), el.textContent.trim().slice(0, 24)];
          });
        });
        const low = texts.filter(([, c, a, bg]) => a >= 0.99 && contrast(c, bg) < 4.5 - 0.01).map(([cls, c, , bg, t]) => `${cls} “${t}” ${contrast(c, bg).toFixed(2)}`);
        ok(texts.length > 0 && low.length === 0, `${name} ${scheme} ${sceneName}: every text on the keys' surfaces reads at 4.5:1 or better (${texts.length} checked${low.length ? `; under: ${low.slice(0, 4).join("; ")}` : ""})`);
      }
      // What each key asked for is what is drawn.
      await goTo(page, ALL_SCENES.find((s) => s.name === "settings-general"));
      const look = await page.evaluate(() => {
        const cs = (s) => (document.querySelector(s) ? getComputedStyle(document.querySelector(s)) : null);
        return {
          card: cs(".prefs-pane .settings-group")?.borderTopLeftRadius,
          row: cs(".prefs-side .source-row")?.borderTopLeftRadius,
          seg: cs(".prefs-pane .segmented")?.borderTopLeftRadius,
          side: cs(".prefs-side")?.borderTopLeftRadius,
          weight: cs(".prefs-side .source-row")?.fontWeight,
        };
      });
      ok(look.card === `${d.radius.card}px` && look.row === `${d.radius.row}px` && look.side === "0px" && look.weight === String(d.type.rowWeight) && (d.pill ? parseFloat(look.seg) > 100 : look.seg === `${d.radius.control + 2}px`),
        `${name} ${scheme}: Settings draws the theme's corners and weights (${JSON.stringify(look)})`);
      await ctx.close();
    }
  }
}

await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
