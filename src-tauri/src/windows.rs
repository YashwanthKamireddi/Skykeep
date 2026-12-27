//! The main window: made, shown, and put back where it was left.

use crate::{appearance, crash, first_show, login, startup_guard, timing};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::Manager;

/// Whether this session runs under a tiling Wayland compositor, which manages windows itself.
pub(crate) fn tiling_compositor() -> bool {
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    if set("HYPRLAND_INSTANCE_SIGNATURE") || set("SWAYSOCK") || set("NIRI_SOCKET") {
        return true;
    }
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| {
        d.split(':').any(|name| {
            [
                "hyprland", "sway", "niri", "river", "i3", "qtile", "dwl", "wayfire",
            ]
            .contains(&name.to_ascii_lowercase().as_str())
        })
    })
}

/// Started from one app's launcher entry (`--app notes`): that app's window is what shows.
pub(crate) static LAUNCHED_AS_APP: AtomicBool = AtomicBool::new(false);

/// Where each window is, written down for the next run: on the main thread, as restoring is
/// (#83), and for the same reason (tauri-apps/plugins-workspace#3594). `save_window_state` holds
/// the plugin's cache lock while it asks each window for its size, place and maximised state;
/// from another thread each of those asks waits for the main thread, and a main thread in the
/// middle of a resize or move is in the plugin's own handler waiting for that same lock: a Quit,
/// a signal or an update's restart (all off the main thread) during a resize could hang for
/// good. On the main thread the asks are answered directly; called there already, it runs at
/// once (Tauri runs a main-thread task inline when it is asked from the main thread). Waited for
/// a short while only: a main thread that never gets to it costs the places, never the quit.
pub(crate) fn save_window_places(app: &tauri::AppHandle) {
    let (done, saved) = std::sync::mpsc::sync_channel(1);
    let a = app.clone();
    let queued = app.run_on_main_thread(move || {
        use tauri_plugin_window_state::AppHandleExt;
        if let Err(e) = a.save_window_state(window_state_kept()) {
            quiet!("where the windows were could not be kept: {e}");
        }
        done.send(()).ok();
    });
    if queued.is_ok() && saved.recv_timeout(Duration::from_secs(2)).is_err() {
        quiet!("where the windows were was not kept in time");
    }
}

/// A window put back at the size and place it was left, once made: outside Tauri's window-ready
/// hook, where the window-state plugin would do it and freeze the app (#62, see the plugin's
/// set-up in `main`). The plugin's own resize handler stands aside while it restores.
///
/// Always on the main thread (#83). `restore_state` holds the plugin's cache lock while it asks
/// for the monitors and sets the size; from another thread each of those waits for the main
/// thread, and the main thread can be in the plugin's own window-ready hook waiting for that
/// same lock: an app opened from its tile (app_open, a worker thread) froze Skykeep for good on
/// Windows in 0.1.27. On the main thread those calls are made directly, with nothing to wait on.
pub(crate) fn restore_window_state(window: &tauri::WebviewWindow) {
    let w = window.clone();
    let queued = window.run_on_main_thread(move || {
        use tauri_plugin_window_state::WindowExt;
        if let Err(e) = w.restore_state(window_state_kept()) {
            quiet!("a window's size and place could not be put back: {e}");
        }
    });
    if let Err(e) = queued {
        quiet!("a window's size and place could not be put back: {e}");
    }
}

/// What is kept of a window between runs: its size, place and maximised state — never whether
/// it shows.
pub(crate) fn window_state_kept() -> tauri_plugin_window_state::StateFlags {
    window_state_kept_on(tiling_compositor())
}

/// [`window_state_kept`] for a session that tiles its windows or one that floats them.
///
/// Never the title bar: Skykeep takes it off under a tiling compositor (`make_main`, apps.rs)
/// and the plugin kept that as the window's own. Opened in a GNOME or Plasma session on the
/// same account after a Hyprland one, every window came back with no title bar, so it could
/// not be moved or closed with the mouse; and maximised, as Hyprland reports every tiled
/// window. Under a tiling compositor nothing is kept or put back: the compositor places and
/// sizes every window itself, so what it reports is not the person's choice, and what a
/// floating session left stays for the next one.
fn window_state_kept_on(tiling: bool) -> tauri_plugin_window_state::StateFlags {
    use tauri_plugin_window_state::StateFlags;
    if tiling {
        return StateFlags::empty();
    }
    StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED | StateFlags::FULLSCREEN
}

pub(crate) fn show_when_ready(app: &tauri::AppHandle) {
    // Started at login: the window is the first window_ready's to show, or not. Started as one
    // app: that app's window shows instead.
    if login::background() || login::search_only() || LAUNCHED_AS_APP.load(Ordering::SeqCst) {
        return;
    }
    if let Some(w) = app.get_webview_window("main") {
        first_show::fallback(&w);
    }
}

/// The whole-library window was asked for after a launch as one app, which does not make it.
pub(crate) static MAIN_ASKED: AtomicBool = AtomicBool::new(false);

/// The whole-library window, made hidden (tauri.conf.json's "main"; shown by its window_ready
/// once drawn). Not made at startup by Tauri: a launch as one app (`--app notes`) built it
/// anyway, a second web view loading the whole library, resuming the session and starting a
/// refresh behind the one window asked for — contending with it for every step of its launch.
pub(crate) fn make_main(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(window) = app.get_webview_window("main") {
        return Some(window);
    }
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")?
        .clone();
    let window = match tauri::WebviewWindowBuilder::from_config(app, &config)
        .and_then(tauri::WebviewWindowBuilder::build)
    {
        Ok(window) => window,
        Err(e) => {
            quiet!("the window could not be made: {e}");
            startup_guard::no_window(&e);
            return None;
        }
    };
    timing::mark("main made");
    first_show::owe(&window);
    restore_window_state(&window);
    // Made again after it was let go: its title bar in the appearance chosen (appearance.rs).
    appearance::dress(&window);
    // A tiling compositor places, sizes and closes windows itself; a title bar with minimise
    // and maximise there only takes room and does nothing it does not. On a desktop that
    // floats windows — GNOME, KDE — it is how a window is moved, so it stays.
    if tiling_compositor() {
        window.set_decorations(false).ok();
    }
    Some(window)
}

/// Bring the window back, wherever it went; made first if this launch had not made it. Answers
/// whether it had to be made — its page is then still loading, not yet listening.
pub(crate) fn show_window(app: &tauri::AppHandle) -> bool {
    login::shown();
    if let Some(window) = app.get_webview_window("main") {
        timing::mark("main shown");
        crash::started();
        // Asked for: shown now, and what its page decides once drawn no longer applies.
        first_show::settle("main");
        window.show().ok();
        window.unminimize().ok();
        window.set_focus().ok();
        return false;
    }
    MAIN_ASKED.store(true, Ordering::SeqCst);
    let Some(window) = make_main(app) else {
        return false;
    };
    // Shown by its window_ready once drawn; shown anyway if that never comes, unless closed.
    first_show::fallback(&window);
    true
}

#[cfg(test)]
mod tests {

    /// A window's title bar is never carried from one session to the next: taken off under
    /// Hyprland, it stayed off in GNOME and Plasma. Under a tiling compositor nothing it sizes
    /// or places is kept; on a floating desktop the size, place and maximised state are.
    #[test]
    fn a_window_keeps_no_title_bar_and_no_tiled_layout() {
        use tauri_plugin_window_state::StateFlags;
        let floating = super::window_state_kept_on(false);
        assert!(!floating.contains(StateFlags::DECORATIONS), "{floating:?}");
        assert!(!floating.contains(StateFlags::VISIBLE), "{floating:?}");
        assert!(
            floating.contains(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED),
            "{floating:?}"
        );
        assert!(super::window_state_kept_on(true).is_empty());
    }
}
