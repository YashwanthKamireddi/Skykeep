// Event and reminder text in a calendar's colour reads at 4.5:1 or better for every iCloud
// calendar colour, in light and dark, on the window and on a sheet: the colours the engine
// actually draws, from the real stylesheet. 58% of the colour with black left a yellow
// calendar's events at 3.5:1 in light.
//
//   URL=http://localhost:4173 node .uiverify/calendar-event-contrast.mjs
//   URL=http://localhost:4173 ENGINE=webkit node .uiverify/calendar-event-contrast.mjs
import { engine, engineName } from "./engine.mjs";
import { SERVICES, installStub, openScreen } from "./stub.mjs";

const BASE = process.env.URL ?? process.env.BASE ?? "http://localhost:4173";
const COLOURS = ["#ff2968", "#ff9500", "#ffcc00", "#63da38", "#1badf8", "#cc73e1", "#a2845e", "#2f9bff", "#ff3b30", "#34c759", "#5856d6", "#af52de"];
const b = await engine.launch();
let failures = 0;
const ok = (pass, m) => { console.log(`${pass ? "PASS" : "FAIL"} ${engineName} ${m}`); if (!pass) failures++; };

for (const scheme of ["light", "dark"]) {
  const ctx = await b.newContext({ viewport: { width: 1200, height: 800 }, colorScheme: scheme });
  await ctx.addInitScript(installStub, { screen: "library", services: SERVICES, twoFactor: null, calendarFixture: true });
  const page = await ctx.newPage();
  await page.goto(BASE, { waitUntil: "networkidle" });
  await openScreen(page, "Calendar");
  await page.waitForTimeout(500);
  const worst = await page.evaluate((colours) => {
    const parse = (c) => {
      const m = c.match(/[\d.]+/g).map(Number);
      // color(srgb r g b / a) is 0-1; rgb()/rgba() is 0-255.
      if (c.startsWith("color(")) return [m[0] * 255, m[1] * 255, m[2] * 255, m[3] ?? 1];
      return [m[0], m[1], m[2], m[3] ?? 1];
    };
    const over = (top, bottom) => top.slice(0, 3).map((v, i) => v * top[3] + bottom[i] * (1 - top[3]));
    const lin = (v) => { const s = v / 255; return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4; };
    const lum = ([r, g, b]) => 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m); return (x + 0.05) / (y + 0.05); };
    const root = getComputedStyle(document.documentElement);
    const surfaces = { window: root.getPropertyValue("--bg").trim(), sheet: root.getPropertyValue("--sheet").trim() };
    const host = document.querySelector(".cx, .calendar, main") ?? document.body;
    const out = [];
    for (const [where, surface] of Object.entries(surfaces)) {
      const probe = document.createElement("div");
      probe.style.background = surface;
      probe.style.position = "relative";
      host.appendChild(probe);
      const base = parse(getComputedStyle(probe).backgroundColor);
      for (const cal of colours) {
        for (const kind of ["cx-bar-event", "cx-block", "cx-reminder"]) {
          const el = document.createElement(kind === "cx-reminder" ? "span" : "button");
          el.className = kind;
          el.style.setProperty("--cal", cal);
          el.textContent = "Dentist";
          probe.appendChild(el);
          const cs = getComputedStyle(el);
          const bg = cs.backgroundColor === "rgba(0, 0, 0, 0)" ? base : over(parse(cs.backgroundColor), base);
          out.push({ where, cal, kind, r: ratio(over(parse(cs.color), bg), bg) });
          el.remove();
        }
      }
      probe.remove();
    }
    return out.sort((a, b) => a.r - b.r).slice(0, 3);
  }, COLOURS);
  const low = worst[0];
  ok(low.r >= 4.5, `${scheme}: every calendar colour's event and reminder text reads at 4.5:1 or better (lowest ${low.r.toFixed(2)}: ${low.kind} in ${low.cal} on the ${low.where})`);
  await ctx.close();
}
await b.close();
console.log(failures ? `${failures} failed` : "all passed");
process.exit(failures ? 1 : 0);
