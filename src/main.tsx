import React from "react";
import ReactDOM from "react-dom/client";
import "./styles/tokens.css";
import "./styles/kit.css";
import "./styles/app.css";
import "./styles/reminders.css";
import "./styles/calendar.css";
import "./styles/notes.css";
import "./styles/photos.css";
import "./styles/a11y.css";
import { applyTheme, dressWindows, followContrast, followTheme, storedTheme } from "./lib/theme";
import { applyLook, followLook } from "./lib/look";
import { applyClicks, followClicks } from "./lib/clicks";
import { followHourCycle } from "./lib/hourCycle";
import { applyThemeFile, followThemeFiles } from "./lib/themes";
import { followFrost } from "./lib/frost";
import { activeLanguage, applyLanguage, followLanguage, loadLanguage, onLanguage } from "./lib/i18n";
import { api } from "./lib/ipc";
import { applyZoom, followZoom, storedZoom } from "./lib/zoom";
import { keepTinted } from "./lib/tint";
import { fadeSheetsIn } from "./lib/fade";
import { followClick } from "./lib/follow";
import { markEngine } from "./lib/engine";
import { slideThumbs } from "./lib/thumb";
import { carryDragsInPage } from "./lib/drag";
import { answerFlushes } from "./lib/flush";
import { keepSheetsOnDrag } from "./lib/veil";

// Before the first paint, so the window opens in the appearance chosen.
markEngine();
applyTheme(storedTheme());
applyLook();
applyClicks();
applyThemeFile();
dressWindows();
followTheme();
followLook();
followClicks();
followHourCycle();
followThemeFiles();
followFrost();
applyLanguage(activeLanguage());
followLanguage();
// The alerts and the tray menu are the backend's to show (crates/quince-desktop/src/words.rs): it is told
// this window's language now and whenever it changes, so they speak it too.
const tellLanguage = () => void api.languageSet(activeLanguage()).catch(() => {});
tellLanguage();
onLanguage(tellLanguage);
// The size chosen, before the window is first shown (it is shown once it has drawn).
if (storedZoom() !== 1) applyZoom();
followZoom();
followContrast();
keepTinted();
fadeSheetsIn();
slideThumbs();
// On Windows a drag inside the window is carried by the mouse (lib/drag.ts).
carryDragsInPage();
// Quit, sign-out and a close with no tray ask every window to save what is typed first.
answerFlushes();

/*
 * Every link goes the one way out: through `followClick` (lib/follow.ts), which checks what
 * kind of address it is before anything happens — the engine never follows a link by itself.
 * A permitted one leaves as a navigation, which the window refuses and hands to the app this
 * computer uses for it (see the "links" plugin in lib.rs). Capturing, so a link whose own
 * handler stops the click from spreading is covered too; a middle click, which would ask for
 * a new window, is refused the same way.
 */
keepSheetsOnDrag();
document.addEventListener("click", (e) => void followClick(e), true);
document.addEventListener("auxclick", (e) => {
  if ((e.target as Element | null)?.closest?.("a[href]")) e.preventDefault();
}, true);

/*
 * A right or middle click on a label never presses what it labels, as on the Mac. WebKit takes
 * the press of any button on a <label> as a click on its control: a right-click on a calendar's
 * name in Calendar's sidebar, meant to open its menu, also unticked the calendar. The label's
 * own activation is the default of that auxclick, so refusing it here, for every label in every
 * app, leaves the menu and stops the toggle. Chromium never activates a label this way.
 */
document.addEventListener("auxclick", (e) => {
  if ((e.target as Element | null)?.closest?.("label")) e.preventDefault();
}, true);

/*
 * The engine's own menu (Back, Forward, Reload, Inspect Element) is not this app's: a reload
 * from it flashed the whole window. Text fields keep their Cut, Copy and Paste; every menu the
 * app draws itself has already taken its right-click.
 */
document.addEventListener("contextmenu", (e) => {
  if (e.defaultPrevented) return;
  const editable = (e.target as HTMLElement | null)?.closest?.("input, textarea, [contenteditable=''], [contenteditable='true'], [contenteditable='plaintext-only']");
  if (!editable) e.preventDefault();
});

// The quick-capture window (`skykeep --new reminder`) is one field, not the library — and the
// library's window never reads its code. Nor does the capture window read the library's:
// imported here outright, App brought Library with it, which fetched Settings and listened for
// reveals in a window that only ever shows one field (desktop audit H9).
const capture = new URLSearchParams(window.location.search).get("capture");
// Drawn once the window's language and its code are both in: English is part of the page,
// another is one small file, read while the window's own code is fetched alongside it. Drawn
// whole, not under Suspense: a fallback shown at the root held the window's first screen back
// 300 ms (lib/later.tsx).
const quick = capture === "reminder" || capture === "note";
// The Reply window (phone_reply.rs): one message from the iPhone, answered.
const replying = new URLSearchParams(window.location.search).get("reply");
const root = () => ReactDOM.createRoot(document.getElementById("root")!);
const language = loadLanguage(activeLanguage());
if (replying) {
  void Promise.all([import("./components/QuickReply"), language]).then(([{ QuickReply }]) => root().render(
    <React.StrictMode>
      <QuickReply initial={replying} />
    </React.StrictMode>
  ));
} else if (quick) {
  void Promise.all([import("./components/QuickCapture"), language]).then(([{ QuickCapture }]) => root().render(
    <React.StrictMode>
      <QuickCapture initial={capture} />
    </React.StrictMode>
  ));
} else {
  void Promise.all([import("./App"), language]).then(([{ default: App }]) => root().render(
    <React.StrictMode>
      <App />
    </React.StrictMode>
  ));
}
