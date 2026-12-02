/**
 * How an item in Drive or Photos is opened: Settings › Open Items (#369).
 *
 * Double-Click is Finder's and Photos' way, and Skykeep's default: a click selects, a
 * double-click opens, and the pointer over an item is the arrow (Apple's HIG and Microsoft's
 * guidelines both keep the hand for links). Single-Click is File Explorer's "Single-click to
 * open an item (point to select)" and Plasma's "Clicking files or folders: Opens them": a click
 * opens, Ctrl- and Shift-clicks still select, and the pointer over an item is the hand, as it
 * is over anything one click follows. Automatic follows the desktop where it has the setting
 * (Windows, Plasma; appearance.rs) and is a double-click elsewhere.
 *
 * Remembered on this computer and followed in every window. The mode is marked on the root
 * (`data-click="single"`) for the stylesheets' pointers, and read by the screens at the moment
 * of a click, so no row draws again when it changes.
 */
import { onWindows } from "./platform.ts";

export type OpenWith = "auto" | "single" | "double";
const KEY = "skykeep.openWith";

const read = () => {
  try {
    return window.localStorage.getItem(KEY);
  } catch {
    return null;
  }
};

export const storedOpenWith = (): OpenWith => {
  const v = read();
  return v === "single" || v === "double" ? v : "auto";
};

/** The desktop's own setting as last heard: one click opens, two do, or it has none (null). */
let system: boolean | null = null;
export const systemSingleClick = (): boolean | null => system;
/** Where the desktop's setting lives, for Settings' hint. */
export const systemName = (): "windows" | "plasma" => (onWindows ? "windows" : "plasma");

/** Whether one click opens an item, as chosen (or as the desktop has it, with Automatic). */
export const singleClick = (): boolean => {
  const chosen = storedOpenWith();
  return chosen === "single" || (chosen === "auto" && system === true);
};

const heard = new Set<() => void>();
/** Told whenever the mode or the desktop's setting changes; answers a function to stop. */
export function onClicks(fn: () => void): () => void {
  heard.add(fn);
  return () => heard.delete(fn);
}

export function applyClicks() {
  const root = document.documentElement;
  if (singleClick()) root.dataset.click = "single";
  else delete root.dataset.click;
  for (const fn of heard) fn();
}

export function setOpenWith(choice: OpenWith) {
  try {
    if (choice === "auto") window.localStorage.removeItem(KEY);
    else window.localStorage.setItem(KEY, choice);
  } catch {
    // Applies in this window for now.
  }
  applyClicks();
}

/**
 * What a click on an item does: "open" it, "select" it, or nothing ("none").
 *
 * In Single-Click a plain click opens; Ctrl (⌘) or Shift with it selects, as in File Explorer
 * and Dolphin. A click with no count (detail 0) is the keyboard's or a screen reader's press of
 * the item's button: it selects, as before, and Return opens. The second click of a habitual
 * double-click lands on what the first opened, or on what opened in its place (a folder's first
 * row, the photo now shown): it does nothing.
 */
export function clickIntent(e: { detail: number; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }): "open" | "select" | "none" {
  if (!singleClick() || e.ctrlKey || e.metaKey || e.shiftKey || e.detail === 0) return "select";
  return e.detail === 1 ? "open" : "none";
}

/** Whether a double-click opens: only in Double-Click (in Single-Click the first click did). */
export const doubleClickOpens = (): boolean => !singleClick();

const heardSystem = (value: unknown) => {
  const next = typeof value === "boolean" ? value : null;
  if (next === system) return;
  system = next;
  applyClicks();
};

/**
 * Every window follows: a choice made in Settings (another window's storage), and the
 * desktop's setting, asked at the start and whenever a window is focused (neither Windows nor
 * Plasma's portal says when it changes).
 */
export function followClicks() {
  window.addEventListener("storage", (e) => {
    if (e.key === null || e.key === KEY) applyClicks();
  });
  const ask = () =>
    void import("@tauri-apps/api/core")
      .then(({ invoke }) => invoke<boolean | null>("system_single_click"))
      .then(heardSystem, () => {});
  ask();
  window.addEventListener("focus", ask);
}
