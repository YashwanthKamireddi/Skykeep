//! What a window asks of its own frame.

use crate::state::UiResult;
use crate::tray::{await_tray, tray_reachable};
use crate::windows::{show_window, LAUNCHED_AS_APP, MAIN_ASKED};
use crate::{apps, first_show, login, rollback, timing};
use std::sync::atomic::Ordering;

/// The window's own colour, set to what the page paints at its edges (see src/lib/tint.ts):
/// what shows for the frames a resize runs ahead of the page.
#[tauri::command]
pub(crate) fn window_tint(window: tauri::WebviewWindow, rgb: [u8; 3]) -> UiResult<()> {
    let [r, g, b] = rgb;
    window
        .set_background_color(Some(tauri::window::Color(r, g, b, 255)))
        .map_err(|e| e.to_string())
}

/// The window full screen, or back, as the photo viewer's button asks (icloud.com's); answers
/// whether it now is.
#[tauri::command]
pub(crate) fn window_fullscreen(window: tauri::WebviewWindow, on: bool) -> UiResult<bool> {
    window.set_fullscreen(on).map_err(|e| e.to_string())?;
    window.is_fullscreen().map_err(|e| e.to_string())
}

/// The window, shown once its first frame is drawn. It is made hidden, so a launch never shows
/// an empty or half-drawn window that then flickers into the app: the page says when it has
/// painted, and the window appears whole. Shown anyway after a few seconds, so a page that
/// never says so still leaves a window to use.
#[tauri::command]
pub(crate) fn window_ready(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    needs_you: Option<bool>,
) {
    timing::mark(format_args!("window_ready {}", window.label()));
    // A page drew: the first part of a start coming up (rollback.rs).
    rollback::page_drew();
    // An app's own window (Notes, Reminders…): shown once it has drawn.
    // Only while its first show is still owed: a window closed since, or a page loaded again,
    // is never brought back by it (first_show).
    if !first_show::take(window.label()) {
        return;
    }
    if window.label() != "main" {
        apps::show(&window);
        return;
    }
    // Opened as one app from its launcher entry: the whole-library window stays put away —
    // unless it was asked for since, and made for that (show_window).
    if LAUNCHED_AS_APP.load(Ordering::SeqCst) && !MAIN_ASKED.load(Ordering::SeqCst) {
        return;
    }
    // Started at login, with nothing for the person to do and Start in Tray on: everything
    // runs, the window waits in the tray.
    // Never without the tray to come back from: one not there yet is waited for, hidden.
    // Asked in this order: started any other way the answer is Show, and the tray's question —
    // a call on the session bus — was asked on the main thread just before every launch's show.
    let first = login::first_window(
        needs_you.unwrap_or(true),
        || login::start_in_tray(&app),
        || tray_reachable(&app),
    );
    match first {
        login::FirstWindow::Show => {
            show_window(&app);
        }
        // Its page has done what a launch needs of it (the session taken up again): put away,
        // as a closed window is — opened from the tray soon, it is there at once; otherwise
        // its web view is given back and the engine runs on behind the tray (#11).
        login::FirstWindow::Hide => apps::put_away(&window.as_ref().window()),
        login::FirstWindow::HideUntilTray => {
            apps::put_away(&window.as_ref().window());
            await_tray(&app);
        }
    }
}
