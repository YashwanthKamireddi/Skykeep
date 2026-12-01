/**
 * The look chosen in Settings beyond light and dark: the accent colour (Skykeep's own, or the
 * desktop's) and Pure Black. Remembered on this computer, applied before the first paint like
 * the appearance (theme.ts), and followed in every window.
 *
 * The desktop's accent comes from the app (appearance.rs): the Linux Settings portal, where
 * Kestrel, GNOME 47+, Plasma 6 and COSMIC publish theirs, or Windows' own. Its shades are
 * worked out by palette.ts, so text in it stays readable however light or dark it is. Notes
 * keeps its amber and Calendar its red unless the accent is asked for there too: each app's
 * colour is how it is told apart.
 */
import { accentShades, type Rgb } from "./palette.ts";
import { onWindows } from "./platform.ts";

export type AccentChoice = "skykeep" | "desktop";
const ACCENT_KEY = "skykeep.accent";
const EVERYWHERE_KEY = "skykeep.accentEverywhere";
const BLACK_KEY = "skykeep.black";
const KEYS = new Set([ACCENT_KEY, EVERYWHERE_KEY, BLACK_KEY]);

const read = (key: string) => {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
};
const write = (key: string, value: string | null) => {
  try {
    if (value === null) window.localStorage.removeItem(key);
    else window.localStorage.setItem(key, value);
  } catch {
    // Applies for now; Skykeep's own look on the next launch.
  }
};

export const storedAccent = (): AccentChoice => (read(ACCENT_KEY) === "desktop" ? "desktop" : "skykeep");
export const storedEverywhere = (): boolean => read(EVERYWHERE_KEY) === "1";
export const storedBlack = (): boolean => read(BLACK_KEY) === "1";

let desktop: Rgb | null = null;
const heard = new Set<() => void>();

/** The desktop's accent as last heard, or null when it sets none (or isn't asked yet). */
export const desktopAccent = (): Rgb | null => desktop;

/** Told whenever the desktop's accent is heard afresh; answers a function to stop. */
export function onDesktopAccent(fn: () => void): () => void {
  heard.add(fn);
  return () => heard.delete(fn);
}

/**
 * The accent's rules, for every appearance at once: light, dark and Pure Black, each with and
 * without Increase Contrast (7:1 rather than 4.5:1). Weighty enough to win over tokens.css's
 * per-app colours and a11y.css's contrast blue; Notes and Calendar are left out unless asked.
 */
export function accentRules(seed: Rgb, everywhere: boolean): string {
  const apps = everywhere ? "" : ':not([data-app="notes"]):not([data-app="calendar"])';
  const out: string[] = [];
  for (const [scheme, black] of [["light", null], ["dark", false], ["dark", true]] as const) {
    for (const more of [false, true]) {
      const s = accentShades(seed, scheme, { black: black === true, more });
      const sel =
        `:root:root:root:root[data-scheme="${scheme}"]${apps}` +
        (black === null ? "" : black ? "[data-black]" : ":not([data-black])") +
        (more ? '[data-contrast="more"]' : ':not([data-contrast="more"])');
      out.push(
        `${sel} { --accent: ${s.accent}; --accent-strong: ${s.strong}; --accent-deep: ${s.deep}; ` +
          `--accent-fill: ${s.deep}; --on-accent: ${s.on}; --on-accent-2: ${s.on2}; }`,
      );
    }
  }
  return out.join("\n");
}

/** The look chosen, drawn: Pure Black marked on the root, the accent's rules in one sheet. */
export function applyLook() {
  const root = document.documentElement;
  if (storedBlack()) root.dataset.black = "";
  else delete root.dataset.black;
  let sheet = document.getElementById("sk-accent") as HTMLStyleElement | null;
  if (!sheet) {
    sheet = document.createElement("style");
    sheet.id = "sk-accent";
    document.head.appendChild(sheet);
  }
  const seed = storedAccent() === "desktop" ? desktop : null;
  const css = seed ? accentRules(seed, storedEverywhere()) : "";
  // Written only when it changed: a new sheet restyles the whole window.
  if (sheet.textContent !== css) sheet.textContent = css;
}

export function setAccent(choice: AccentChoice) {
  write(ACCENT_KEY, choice === "desktop" ? "desktop" : null);
  applyLook();
}
export function setEverywhere(on: boolean) {
  write(EVERYWHERE_KEY, on ? "1" : null);
  applyLook();
}
export function setBlack(on: boolean) {
  write(BLACK_KEY, on ? "1" : null);
  applyLook();
}

const heardAccent = (value: unknown) => {
  const ok =
    Array.isArray(value) && value.length === 3 && value.every((c) => Number.isInteger(c) && c >= 0 && c <= 255);
  const next = ok ? (value as unknown as Rgb) : null;
  if (next?.join() === desktop?.join() && (next === null) === (desktop === null)) return;
  desktop = next;
  applyLook();
  for (const fn of heard) fn();
};


/**
 * Every window follows: a choice made in Settings (another window's storage), the desktop's
 * accent as the app reads it, and as it changes (Linux says so; Windows is asked again
 * whenever a window is focused, its own change signal being unreliable).
 */
export function followLook() {
  window.addEventListener("storage", (e) => {
    if (e.key === null || KEYS.has(e.key)) applyLook();
  });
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
