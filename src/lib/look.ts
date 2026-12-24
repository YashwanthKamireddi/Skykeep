/**
 * The desktop's accent colour, taken by itself whenever the desktop has one, as a Mac app takes
 * the system's. Applied before the first paint like the appearance (theme.ts), and followed in
 * every window.
 *
 * The accent comes from the app (appearance.rs): the Linux Settings portal, where GNOME 47+,
 * Plasma 6 and COSMIC publish theirs, or Windows' own. Its shades are worked out by palette.ts,
 * so text in it stays readable however light or dark it is. Notes keeps its amber and Calendar
 * its red: each app's colour is how it is told apart.
 */
import { accentShades, type Rgb } from "./palette.ts";
import { onWindows } from "./platform.ts";

// Theme files and Pure Black were taken out: what they left in storage is cleared.
for (const key of ["skykeep.black", "skykeep.theme"]) {
  try {
    window.localStorage.removeItem(key);
  } catch {
    // Storage refused: nothing reads these keys any more.
  }
}

/** The desktop's accent as last heard, or null when it sets none (or isn't asked yet). */
let desktop: Rgb | null = null;

/**
 * The accent's rules, for both appearances, each with and without Increase Contrast (7:1 rather
 * than 4.5:1). Weighty enough to win over tokens.css's per-app colours and a11y.css's contrast
 * blue; Notes and Calendar keep their own colours, as Apple's apps do.
 */
function accentRules(seed: Rgb): string {
  const apps = ':not([data-app="notes"]):not([data-app="calendar"])';
  const out: string[] = [];
  for (const scheme of ["light", "dark"] as const) {
    for (const more of [false, true]) {
      const s = accentShades(seed, scheme, { more });
      const sel =
        `:root:root:root:root[data-scheme="${scheme}"]${apps}` +
        (more ? '[data-contrast="more"]' : ':not([data-contrast="more"])');
      out.push(
        `${sel} { --accent: ${s.accent}; --accent-strong: ${s.strong}; --accent-deep: ${s.deep}; ` +
          `--accent-fill: ${s.deep}; --on-accent: ${s.on}; --on-accent-2: ${s.on2}; }`,
      );
    }
  }
  return out.join("\n");
}

/**
 * The look drawn: which way the window runs marked on the root (`data-ground`, what tokens.css
 * and a11y.css key their light and dark colours on), and the accent's rules in one sheet.
 */
export function applyLook() {
  const root = document.documentElement;
  const ground = root.dataset.scheme === "light" ? "light" : "dark";
  if (root.dataset.ground !== ground) root.dataset.ground = ground;
  let sheet = document.getElementById("sk-accent") as HTMLStyleElement | null;
  if (!sheet) {
    sheet = document.createElement("style");
    sheet.id = "sk-accent";
    document.head.appendChild(sheet);
  }
  const css = desktop ? accentRules(desktop) : "";
  // Written only when it changed: a new sheet restyles the whole window.
  if (sheet.textContent !== css) sheet.textContent = css;
}

const heardAccent = (value: unknown) => {
  const ok =
    Array.isArray(value) && value.length === 3 && value.every((c) => Number.isInteger(c) && c >= 0 && c <= 255);
  const next = ok ? (value as unknown as Rgb) : null;
  if (next?.join() === desktop?.join() && (next === null) === (desktop === null)) return;
  desktop = next;
  applyLook();
};


/**
 * Every window follows the desktop's accent as the app reads it, and as it changes (Linux says
 * so; Windows is asked again whenever a window is focused, its own change signal being
 * unreliable).
 */
export function followLook() {
  // Light and Dark switched: the window's lightness follows in the same task, before the next
  // frame.
  new MutationObserver(applyLook).observe(document.documentElement, { attributes: true, attributeFilter: ["data-scheme"] });
  applyLook();
  const ask = () =>
    void import("@tauri-apps/api/core")
      .then(({ invoke }) => invoke<[number, number, number] | null>("system_accent"))
      .then(heardAccent, () => {});
  ask();
  // Linux says when the accent changes (the portal's signal); Windows' own signal is
  // unreliable, so there it is asked again whenever a window is focused.
  if (onWindows) window.addEventListener("focus", ask);
  void import("@tauri-apps/api/event")
    .then(({ listen }) => listen<[number, number, number] | null>("quince://accent", (e) => heardAccent(e.payload)))
    .catch(() => {});
}
