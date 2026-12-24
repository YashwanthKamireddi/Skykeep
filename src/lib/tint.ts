/**
 * The window's own colour, kept the colour of what fills its edges. A window being resized is
 * drawn larger by the system a few frames before the page is drawn at its new size, and what
 * shows in between is the window's colour: left to the toolkit's grey, that was a light band
 * flashing beside the near-black photo viewer — the flicker on every resize.
 */
import { invoke } from "@tauri-apps/api/core";

let last = "";

/** "rgb(21, 26, 34)" (or rgba), as [r, g, b]. */
const rgb = (css: string): [number, number, number] | null => {
  const m = /rgba?\((\d+),\s*(\d+),\s*(\d+)/.exec(css);
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
};

/** Tint the window the colour `el` is painted. */
export function tintFrom(el: Element | null) {
  if (!el) return;
  const colour = rgb(getComputedStyle(el).backgroundColor);
  if (!colour) return;
  const key = colour.join();
  if (key === last) return;
  last = key;
  invoke("window_tint", { rgb: colour }).catch(() => {
    last = "";
  });
}

/** The app's own background, at start and whenever the appearance changes. */
export function keepTinted() {
  const now = () => tintFrom(document.body);
  now();
  window.matchMedia?.("(prefers-color-scheme: dark)").addEventListener?.("change", now);
  new MutationObserver(now).observe(document.documentElement, { attributes: true, attributeFilter: ["data-scheme", "data-ground", "data-contrast", "class", "style"] });
}
