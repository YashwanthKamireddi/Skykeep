/**
 * The window's appearance: the system's, or one chosen in Settings. Remembered on this
 * computer; applied before the first paint so the window never opens in the wrong one.
 */
export type Theme = "auto" | "light" | "dark";
const KEY = "quince.theme";

export function storedTheme(): Theme {
  try {
    const t = window.localStorage.getItem(KEY);
    return t === "light" || t === "dark" ? t : "auto";
  } catch {
    return "auto";
  }
}

/** The system's own appearance, as the engine reports it. */
const systemDark = () => window.matchMedia?.("(prefers-color-scheme: dark)");

/**
 * `data-theme` is the choice ("light", "dark", or absent for Automatic); `data-scheme` is
 * what is drawn, always "light" or "dark", and the only thing the stylesheets read: each
 * appearance's colours are written once, under it, rather than once for the system's
 * appearance and again for the one chosen in Settings.
 */
export function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "auto") delete root.dataset.theme;
  else root.dataset.theme = theme;
  root.dataset.scheme = theme === "auto" ? (systemDark()?.matches ? "dark" : "light") : theme;
}

export function setTheme(theme: Theme) {
  try {
    window.localStorage.setItem(KEY, theme);
  } catch {
    // Applies for now; the system's appearance on the next launch.
  }
  applyTheme(theme);
  dressWindows(theme);
}

/**
 * The windows' own title bars and frames in the same appearance: `data-theme` darkens only the
 * page, and Dark chosen on a light desktop kept a light system title bar over it. The app sets
 * every window's, and each made later (appearance.rs); each page says it once as it starts.
 */
export function dressWindows(theme: Theme = storedTheme()) {
  void import("@tauri-apps/api/core")
    .then(({ invoke }) => invoke("window_theme", { theme }))
    .catch(() => {});
}

/**
 * The appearance chosen in another window: Settings lives in the library window, and each
 * app's own window (and one put away, hidden, to be shown again) kept the old appearance until
 * it was opened afresh. They share this computer's storage, which says when it changes.
 */
export function followTheme() {
  window.addEventListener("storage", (e) => {
    if (e.key === KEY || e.key === null) applyTheme(storedTheme());
  });
  // Automatic follows the system's appearance as it changes.
  systemDark()?.addEventListener?.("change", () => applyTheme(storedTheme()));
}

/**
 * The desktop's Increase Contrast, marked on the root as `data-contrast="more"`, the only
 * switch a11y.css reads. Two places say it: the engine (`prefers-contrast: more`, which
 * WebView2 maps from Windows) and, on Linux, where WebKitGTK maps nothing, the Settings
 * portal that appearance.rs reads. Either one is enough; both are followed as they change.
 */
export function followContrast() {
  const engine = window.matchMedia?.("(prefers-contrast: more)");
  let desktop = false;
  const mark = () => {
    if (desktop || engine?.matches) document.documentElement.dataset.contrast = "more";
    else delete document.documentElement.dataset.contrast;
  };
  mark();
  engine?.addEventListener?.("change", mark);
  const fromDesktop = (more: unknown) => {
    desktop = more === true;
    mark();
  };
  void import("@tauri-apps/api/core")
    .then(({ invoke }) => invoke<boolean>("system_contrast"))
    .then(fromDesktop, () => {});
  void import("@tauri-apps/api/event")
    .then(({ listen }) => listen<boolean>("quince://contrast", (e) => fromDesktop(e.payload)))
    .catch(() => {});
}
