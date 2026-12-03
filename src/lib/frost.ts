/**
 * A frosted window, as the theme in use asks (docs/theming.md). The app makes a window
 * see-through only when it is made (frost.rs), so the theme's ask is said to it as it changes
 * and windows opened from then on follow; this window, if made see-through, paints its tint
 * (themes.ts, --window-tint) only while nothing asks for solid: Pure Black and Increase Contrast
 * by their selectors, Reduce Transparency and forced colours (Windows High Contrast) here.
 */
import { onThemes, storedThemeFile, themeDrawn, themesRead, wantsFrost } from "./themes.ts";

export interface FrostState {
  /** This window is see-through. */
  now: boolean;
  /** The desktop can show see-through windows at all. */
  possible: boolean;
  /** Frosted is asked for, for the windows made from now on. */
  chosen: boolean;
}

let state: FrostState | null = null;
const heard = new Set<() => void>();
export const frostState = () => state;
export function onFrost(fn: () => void): () => void {
  heard.add(fn);
  return () => heard.delete(fn);
}

/** Whether frosted is wanted now: the theme in use asks for it. */
export function frostWanted(): boolean {
  const file = storedThemeFile();
  return file !== null && wantsFrost(themeDrawn(file));
}

/** Whether the theme in use frosts the appearance shown now: one without colours for it leaves it solid (themes.ts, frostOf). */
function frostsThisScheme(): boolean {
  const file = storedThemeFile();
  const theme = file === null ? null : themeDrawn(file);
  const scheme = document.documentElement.dataset.scheme === "light" ? "light" : "dark";
  return wantsFrost(theme) && Boolean(theme?.[scheme]);
}

const solidAsked = () =>
  window.matchMedia?.("(prefers-reduced-transparency: reduce)").matches === true ||
  window.matchMedia?.("(forced-colors: active)").matches === true;

/**
 * The root marked frosted, or not, as things stand; and the theme's ask said to the app. Never
 * before the chosen theme has been read: said then, "not frosted" reached the app before the
 * theme did, and the next window was made solid. One at a time, so an older answer never lands
 * after a newer one.
 */
let settling: Promise<void> = Promise.resolve();
function settle(): Promise<void> {
  settling = settling.then(settleNow, settleNow);
  return settling;
}
async function settleNow() {
  const known = storedThemeFile() === null || themesRead();
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    state ??= await invoke<FrostState>("frost_state");
    const wanted = frostWanted();
    if (known && state && state.chosen !== wanted) state = await invoke<FrostState>("frost_choose", { frosted: wanted });
  } catch {
    /* outside the app: never frosted */
  }
  mark();
}

/**
 * The root marked frosted, or not, now, in the same task as whatever changed the theme: the
 * theme's colours and this mark go together, so no frame is drawn with one and not the other.
 * Marked after the app had answered, a theme let go of left the page clear (still "frosted",
 * the window carrying the tint) with no tint left to carry: for a few frames nothing painted
 * the window, and GTK's own light grey flashed through it.
 */
function mark() {
  // Not yet told whether this window was made see-through: left as the first paint drew it
  // until the app answers (settle), rather than solid for a moment and then frosted.
  if (state === null) return;
  const known = storedThemeFile() === null || themesRead();
  // Until the theme is read, a see-through window keeps the frost the theme's cached look drew.
  const wanted = known ? frostsThisScheme() : state.chosen === true;
  const root = document.documentElement;
  if (state.now && wanted && !solidAsked()) {
    root.dataset.frost = "";
  } else {
    delete root.dataset.frost;
    // Solid: the page paints its own colour at once, whatever the window has been told yet.
    delete root.dataset.nativeTint;
  }
  for (const fn of heard) fn();
}

/** Marked now, and the app told after. */
function follow() {
  mark();
  void settle();
}

/** Every window: settled at start, and again whenever the theme or the system changes. */
export function followFrost() {
  void settle();
  onThemes(follow);
  window.addEventListener("storage", (e) => {
    if (e.key === null || e.key === "skykeep.theme") follow();
  });
  window.matchMedia?.("(prefers-reduced-transparency: reduce)").addEventListener?.("change", follow);
  // Light and Dark switched: a theme may frost one and not the other.
  new MutationObserver(follow).observe(document.documentElement, { attributes: true, attributeFilter: ["data-scheme"] });
  window.matchMedia?.("(forced-colors: active)").addEventListener?.("change", follow);
}
