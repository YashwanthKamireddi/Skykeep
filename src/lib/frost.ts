/**
 * A frosted window, as the theme in use asks and Settings allows (docs/theming.md). The app
 * makes a window see-through only when it is made (frost.rs), so the choice is said to it as it
 * changes and takes effect at the next start; this window, if made see-through, paints its tint
 * (themes.ts, --window-tint) only while nothing asks for solid: Pure Black and Increase Contrast
 * by their selectors, Reduce Transparency and forced colours (Windows High Contrast) here.
 */
import { onThemes, storedThemeFile, themeDrawn, wantsFrost } from "./themes.ts";

const KEY = "skykeep.frost";
export type FrostChoice = "auto" | "off";
export const storedFrost = (): FrostChoice => {
  try {
    return window.localStorage.getItem(KEY) === "off" ? "off" : "auto";
  } catch {
    return "auto";
  }
};

export interface FrostState {
  /** This run's windows are see-through. */
  now: boolean;
  /** The desktop can show see-through windows at all. */
  possible: boolean;
  /** Frosted is asked for, for the next start. */
  chosen: boolean;
}

let state: FrostState | null = null;
const heard = new Set<() => void>();
export const frostState = () => state;
export function onFrost(fn: () => void): () => void {
  heard.add(fn);
  return () => heard.delete(fn);
}

/** Whether frosted is wanted now: the theme in use asks for it and Settings doesn't say Off. */
export function frostWanted(): boolean {
  const file = storedThemeFile();
  return storedFrost() === "auto" && file !== null && wantsFrost(themeDrawn(file));
}

const solidAsked = () =>
  window.matchMedia?.("(prefers-reduced-transparency: reduce)").matches === true ||
  window.matchMedia?.("(forced-colors: active)").matches === true;

/** The root marked frosted, or not, as things stand; and the choice said to the app. */
async function settle() {
  const wanted = frostWanted();
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    state ??= await invoke<FrostState>("frost_state");
    if (state && state.chosen !== wanted) state = await invoke<FrostState>("frost_choose", { frosted: wanted });
  } catch {
    /* outside the app: never frosted */
  }
  const root = document.documentElement;
  if (state?.now && wanted && !solidAsked()) root.dataset.frost = "";
  else delete root.dataset.frost;
  for (const fn of heard) fn();
}

export function setFrost(choice: FrostChoice) {
  try {
    if (choice === "off") window.localStorage.setItem(KEY, "off");
    else window.localStorage.removeItem(KEY);
  } catch {
    /* for now only */
  }
  void settle();
}

/** Restarted, so the windows are made as now asked. */
export const restartForFrost = () =>
  void import("@tauri-apps/api/core").then(({ invoke }) => invoke("frost_restart")).catch(() => {});

/** Every window: settled at start, and again whenever the theme, the setting or the system changes. */
export function followFrost() {
  void settle();
  onThemes(() => void settle());
  window.addEventListener("storage", (e) => {
    if (e.key === null || e.key === KEY || e.key === "skykeep.theme") void settle();
  });
  window.matchMedia?.("(prefers-reduced-transparency: reduce)").addEventListener?.("change", () => void settle());
  window.matchMedia?.("(forced-colors: active)").addEventListener?.("change", () => void settle());
}
