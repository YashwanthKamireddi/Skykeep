/**
 * The window's own colour, kept the colour of what fills its edges. A window being resized is
 * drawn larger by the system a few frames before the page is drawn at its new size, and what
 * shows in between is the window's colour: left to the toolkit's grey, that was a light band
 * flashing beside the near-black photo viewer — the flicker on every resize.
 *
 * A frosted window (themes.ts, frost.rs) is see-through, and its colour was left clear so the
 * page's own see-through tint was the only one. Every frame of a resize the page had not drawn
 * yet then showed the wallpaper itself, sharp, through an empty window. So there the window
 * carries the tint, alpha and all, and the page paints none of its own over it (tokens.css,
 * data-native-tint): one coat, drawn by the window from the first frame of any size.
 */
import { invoke } from "@tauri-apps/api/core";

let last = "";

/** "rgba(0, 0, 0, 0.796)" or "rgb(21, 26, 34)", as [r, g, b, alpha 0–255]. */
const rgba = (css: string): [number, number, number, number] | null => {
  const m = /rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?/.exec(css);
  return m ? [Number(m[1]), Number(m[2]), Number(m[3]), Math.ceil(Number(m[4] ?? 1) * 255 - 1e-6)] : null;
};

/**
 * Tint the window the colour `el` is painted, or, in a frosted window, the window's see-through
 * tint, whatever `el` is: what fills a frosted window's edges is the tint (the photo viewer's
 * backdrop is clear there).
 */
export function tintFrom(el: Element | null) {
  if (!el) return;
  const root = document.documentElement;
  const frosted = getComputedStyle(root).getPropertyValue("--window-tint").trim();
  const colour = rgba(frosted || getComputedStyle(el).backgroundColor);
  if (!colour) return;
  const [r, g, b, a] = colour;
  const key = frosted ? `${r},${g},${b},${a}` : `${r},${g},${b}`;
  if (key === last) return;
  last = key;
  // Frosted (only ever marked on a window made see-through, frost.ts), the page stops painting
  // the tint as it asks the window to, so the two are never laid one over the other: for a
  // frame the window shows its last colour, never a double coat. The window answers whether it
  // carries it; where it doesn't (outside the app), the page paints it again.
  if (frosted) root.dataset.nativeTint = "";
  invoke<boolean | null>("window_tint", frosted ? { rgb: [r, g, b], alpha: a } : { rgb: [r, g, b] }).then(
    (carried) => {
      if (!(frosted && carried === true)) delete root.dataset.nativeTint;
    },
    () => {
      last = "";
      delete root.dataset.nativeTint;
    },
  );
}

/** The app's own background, at start and whenever the appearance changes. */
export function keepTinted() {
  const now = () => tintFrom(document.body);
  now();
  window.matchMedia?.("(prefers-color-scheme: dark)").addEventListener?.("change", now);
  new MutationObserver(now).observe(document.documentElement, { attributes: true, attributeFilter: ["data-scheme", "data-ground", "data-contrast", "data-black", "data-frost", "data-theme-file", "data-theme-rev", "class", "style"] });
}
