/**
 * How large everything is drawn: the window's page zoom, as a browser's Zoom In, Zoom Out and
 * Actual Size (Ctrl + / Ctrl − / Ctrl 0, or Settings › General). Remembered on this computer,
 * applied before a window is first shown, and followed by every window as it changes.
 *
 * The page is zoomed by the engine (WebKit's or WebView2's own page zoom), not by CSS `zoom`:
 * the page keeps one coordinate space, so dragging, the photo lens and hit-testing stay exact.
 */
import { invoke } from "@tauri-apps/api/core";

const KEY = "skykeep.zoom";

/** The sizes stepped through, as browsers step them. */
export const ZOOM_STEPS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2] as const;

export function storedZoom(): number {
  try {
    const z = Number(window.localStorage.getItem(KEY));
    return ZOOM_STEPS.includes(z as (typeof ZOOM_STEPS)[number]) ? z : 1;
  } catch {
    return 1;
  }
}

/** This window drawn at `zoom`. */
export function applyZoom(zoom: number = storedZoom()) {
  void invoke("window_zoom", { scale: zoom }).catch(() => {});
}

const listeners = new Set<(zoom: number) => void>();

/** Told when this window's zoom changes, here or in another window. */
export function onZoom(f: (zoom: number) => void): () => void {
  listeners.add(f);
  return () => listeners.delete(f);
}

export function setZoom(zoom: number) {
  try {
    if (zoom === 1) window.localStorage.removeItem(KEY);
    else window.localStorage.setItem(KEY, String(zoom));
  } catch {
    // This window only, until it closes.
  }
  applyZoom(zoom);
  listeners.forEach((f) => f(zoom));
}

/** One step larger (1), smaller (-1), or back to actual size (0). */
export function stepZoom(direction: 1 | -1 | 0) {
  const now = storedZoom();
  if (direction === 0) return setZoom(1);
  const at = ZOOM_STEPS.indexOf(now as (typeof ZOOM_STEPS)[number]);
  const next = ZOOM_STEPS[Math.min(ZOOM_STEPS.length - 1, Math.max(0, at + direction))];
  if (next !== now) setZoom(next);
}

/**
 * The keys, and a zoom chosen in another window followed. A screen that has the keys for its
 * own zoom (Photos' grid and viewer, as in Apple's Photos) takes them first and says so
 * (`preventDefault`); only keys nothing took zoom the window.
 */
export function followZoom() {
  window.addEventListener("storage", (e) => {
    if (e.key !== KEY && e.key !== null) return;
    const zoom = storedZoom();
    applyZoom(zoom);
    listeners.forEach((f) => f(zoom));
  });
  window.addEventListener("keydown", (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    const direction = e.key === "=" || e.key === "+" ? 1 : e.key === "-" || e.key === "_" ? -1 : e.key === "0" ? 0 : null;
    if (direction === null) return;
    // After every other listener has had the key: what one of them took is theirs. A task, not
    // a microtask: microtasks run as each listener returns, before the screens' own had it.
    setTimeout(() => {
      if (!e.defaultPrevented) stepZoom(direction);
    }, 0);
  });
}
