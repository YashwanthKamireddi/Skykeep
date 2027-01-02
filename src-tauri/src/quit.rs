//! How Skykeep ends, whichever way it is asked to.

use crate::state::state_dir;
use crate::windows::save_window_places;
use crate::{apps, cpu, crash, first_show, mount, rollback};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::Manager;

/// Quince ended, the one way every exit takes — Quit in the tray, Ctrl-C, a logout's signal,
/// the last window closed: the window gone at once, no more work started ahead, the folders
/// let go of (never waited on past three seconds), then the process ended on the spot.
///
/// Ended through `exit()`, the libraries' own teardown ran while a worker was still decoding a
/// HEIC — libheif unloaded under it, and Quince crashed on the way out (his, 2026-10-20: SIGSEGV
/// in libheif, main thread in exit). Nothing needs that teardown: every change is in the
/// library the moment it is made (SQLite commits as it goes), and what waits to be sent is
/// written down as it waits.
///
/// Each window is asked first to write down what is still being typed, and waited for up to
/// `apps::FLUSH_WITHIN`: a note's last second of typing lived only in its page, and `_exit`
/// ended it unsaved (desktop audit C1). The wait runs on a thread of its own, so this returns
/// at once: called on the main thread, as the tray's menu is on Windows, waiting there would
/// have kept the pages' answers (which come through the main loop) from ever arriving.
pub(crate) fn shutdown(app: &tauri::AppHandle, code: i32) {
    // Quit, by the person or the system: not a start that failed, nor a run that ended without
    // quitting (crash.rs).
    crash::came_up();
    crash::ended();
    let leaving = app.clone();
    let spawned = std::thread::Builder::new()
        .name("quit".into())
        .spawn(move || {
            apps::flush_windows(&leaving, &apps::every_window(&leaving));
            end(&leaving, code)
        });
    if spawned.is_err() {
        end(app, code);
    }
}

/// The process ended now, past any asking: what `shutdown` does once the windows have
/// answered, and what the event loop's own end does, when no window is left to ask.
pub(crate) fn end(app: &tauri::AppHandle, code: i32) -> ! {
    wind_down(app);
    // SAFETY: ends the process at once; nothing after it runs.
    unsafe { libc::_exit(code) }
}

static ENDING: AtomicBool = AtomicBool::new(false);

/// Whether the windows, the tray and the folders have been let go of: nothing takes them up again.
#[cfg(windows)]
pub(crate) fn ending() -> bool {
    ENDING.load(Ordering::SeqCst)
}

/// What ending Skykeep does first, however it ends — Quit, a signal, or an update restarting
/// it: once, however many of them arrive.
pub(crate) fn wind_down(app: &tauri::AppHandle) {
    if !ENDING.swap(true, Ordering::SeqCst) {
        // Ended as Quit ends it: a start of an update on trial is not a failed one (rollback.rs).
        rollback::ended();
        // Where each window was, kept before the quick exit below skips the usual teardown.
        save_window_places(app);
        let _ = quince_record::RECORD.save(&state_dir(app).join("download-record.json"));
        first_show::settle_all();
        for w in app.webview_windows().values() {
            w.hide().ok();
        }
        // The quick exit skips the tray's own removal: on Windows its icon stayed in the
        // notification area, dead, until the pointer passed over it. Hidden now, it is gone.
        // (On Linux the tray is ksni's, which goes with the process's D-Bus connection.)
        #[cfg(not(target_os = "linux"))]
        if let Some(tray) = app.tray_by_id("quince") {
            tray.set_visible(false).ok();
        }
        cpu::stop();
        mount::release_within(Duration::from_secs(3));
    }
}
