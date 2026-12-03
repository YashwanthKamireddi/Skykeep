//! Frosted windows: a theme that asks for one (docs/theming.md, `"window": { "material":
//! "frosted" }`) gets windows the compositor can see through and blur the wallpaper behind,
//! as Kestrel blurs Discord's and Spotify's.
//!
//! A window is made see-through or not when it is made; it can't change after (GTK picks its
//! visual then, and Tauri has no way to switch it). So the theme's ask is kept here and read as
//! each window is made: a window opened after the theme changes follows it, with nothing to turn
//! on and no restart. Once made, a see-through window can still be drawn solid at any moment by
//! the page (Pure Black, Increase Contrast, Reduce Transparency, a theme without frost), so
//! nothing ever waits to become readable.
//!
//! Where it's made see-through:
//! - Linux on Wayland. Every Wayland compositor composites, so a see-through window shows what
//!   is behind it; Hyprland, KDE and others blur it, and where none does the page's tint is
//!   strong enough for text to read over anything anyway (themes.ts, the floor).
//! - Not on X11: without a compositor a see-through window shows black or garbage, and there is
//!   no standard way to know whether one runs.
//! - Not with WebKit's GPU hand-off turned off (`QUINCE_DMABUF=0`), under which see-through
//!   windows are reported to draw blank.
//! - Not on Windows yet: there it will be Mica, a material of the system's, to come once it is
//!   tried on real Windows.

use std::collections::HashSet;
use std::sync::Mutex;

/// The windows made see-through, by label: each decided as it was made.
static MADE: Mutex<Option<HashSet<String>>> = Mutex::new(None);

const FILE: &str = "window-material";

/// Whether this kind of desktop can show a see-through window properly.
fn possible() -> bool {
    #[cfg(target_os = "linux")]
    {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
            && std::env::var("GDK_BACKEND").map_or(true, |b| b.contains("wayland"));
        let gpu_hand_off_off =
            std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_ok_and(|v| v != "0");
        wayland && !gpu_hand_off_off
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn chosen_file(app: &tauri::AppHandle) -> std::path::PathBuf {
    crate::state_dir(app).join(FILE)
}

/// Whether the theme in use asks for frosted (the page says it whenever the theme changes).
fn chosen(app: &tauri::AppHandle) -> bool {
    std::fs::read_to_string(chosen_file(app)).is_ok_and(|s| s.trim() == "frosted")
}

/// Whether the window about to be made as `label` is see-through: decided now, and kept for
/// the window's own questions (`is`, `frost_state`).
pub fn make(app: &tauri::AppHandle, label: &str) -> bool {
    let on = chosen(app) && possible();
    let mut made = MADE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let made = made.get_or_insert_with(HashSet::new);
    if on {
        made.insert(label.to_string());
    } else {
        made.remove(label);
    }
    on
}

/// Whether the window `label` was made see-through.
pub fn is(label: &str) -> bool {
    MADE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .is_some_and(|m| m.contains(label))
}

/// What the page needs to know: whether its own window is see-through, whether the desktop can
/// do it at all, and whether frosted is asked for.
#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub now: bool,
    pub possible: bool,
    pub chosen: bool,
}

#[tauri::command]
pub fn frost_state(app: tauri::AppHandle, window: tauri::WebviewWindow) -> State {
    State {
        now: is(window.label()),
        possible: possible(),
        chosen: chosen(&app),
    }
}

/// Frosted asked for, or not, for the windows made from now on: kept beside the library.
#[tauri::command]
pub fn frost_choose(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    frosted: bool,
) -> Result<State, String> {
    let path = chosen_file(&app);
    if frosted {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, "frosted").map_err(|e| e.to_string())?;
    } else if path.exists() {
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    }
    Ok(frost_state(app, window))
}

#[cfg(test)]
mod tests {
    /// Off X11 and with the GPU hand-off on, a Wayland session can show see-through windows;
    /// X11, and the hand-off turned off, can't.
    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_wayland_session_with_the_gpu_hand_off_is_frosted() {
        // The test runs in one process: set, check, restore.
        let keep = |k: &str| std::env::var_os(k);
        let (w, g, d) = (
            keep("WAYLAND_DISPLAY"),
            keep("GDK_BACKEND"),
            keep("WEBKIT_DISABLE_DMABUF_RENDERER"),
        );
        let put = |k: &str, v: Option<&str>| match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        };
        put("WAYLAND_DISPLAY", Some("wayland-1"));
        put("GDK_BACKEND", None);
        put("WEBKIT_DISABLE_DMABUF_RENDERER", None);
        assert!(super::possible());
        put("GDK_BACKEND", Some("x11"));
        assert!(!super::possible(), "GTK told to use X11");
        put("GDK_BACKEND", None);
        put("WEBKIT_DISABLE_DMABUF_RENDERER", Some("1"));
        assert!(!super::possible(), "the GPU hand-off turned off");
        put("WEBKIT_DISABLE_DMABUF_RENDERER", None);
        put("WAYLAND_DISPLAY", None);
        assert!(!super::possible(), "X11");
        let back = |k: &str, v: Option<std::ffi::OsString>| match v {
            Some(v) => std::env::set_var(k, v),
            None => std::env::remove_var(k),
        };
        back("WAYLAND_DISPLAY", w);
        back("GDK_BACKEND", g);
        back("WEBKIT_DISABLE_DMABUF_RENDERER", d);
    }
}
