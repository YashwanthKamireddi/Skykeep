//! The Reply window: a message the iPhone showed, answered from here as a Mac answers one. Opened
//! by a Messages notification's Reply button; one small window, floating, its field focused.
//! What is typed goes from the iPhone itself, over the Message Access Profile (quince-phone
//! map.rs), to whoever sent the message — and to no one if that can't be told for sure.

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

/// The window's label: one, reused for each reply.
pub const WINDOW: &str = "reply";
/// Told to an open Reply window: answer this message (its key, hex) instead.
pub const ANSWER: &str = "quince://phone-reply";

/// The Reply window for the message shown under `key`, opened or brought back.
pub fn open(app: &AppHandle, key: u64) {
    let key = format!("{key:x}");
    let app2 = app.clone();
    // Windows are made on the main thread; a notification's press arrives on another.
    let _ = app.run_on_main_thread(move || {
        let app = app2;
        if let Some(w) = app.get_webview_window(WINDOW) {
            app.emit_to(WINDOW, ANSWER, &key).ok();
            if crate::first_show::owing(WINDOW) {
                return;
            }
            w.unminimize().ok();
            w.show().ok();
            w.set_focus().ok();
            return;
        }
        let made = WebviewWindowBuilder::new(
            &app,
            WINDOW,
            WebviewUrl::App(format!("index.html?reply={key}").into()),
        )
        .title("Reply")
        .inner_size(420.0, 236.0)
        // Fixed, so a tiling compositor floats it as it floats a dialog.
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .center()
        .always_on_top(true)
        .skip_taskbar(true)
        .decorations(false)
        // Shown by window_ready, once drawn: never a blank frame.
        .visible(false)
        .build();
        match made {
            Ok(window) => {
                crate::first_show::owe(&window);
                crate::first_show::fallback(&window);
            }
            Err(e) => quiet!("the reply window could not be made: {e}"),
        }
    });
}
