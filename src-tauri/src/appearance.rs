//! The desktop's Increase Contrast setting and accent colour, for the window to follow.
//!
//! WebKitGTK does not map it to `prefers-contrast` (docs/accessibility.md), so on Linux it is
//! read here from the Settings portal — `org.freedesktop.appearance` `contrast`, which GNOME's
//! High Contrast and KDE's set — and handed to the window, which marks its root with
//! `data-contrast="more"`; the same rules as `prefers-contrast: more` then apply (a11y.css).
//! Followed as it changes: switched on in the desktop's settings, the window firms up at once.
//! Elsewhere the engine's own media query already says it, and this reads as unset.
//!
//! The same portal's `color-scheme` says whether the desktop is dark: GNOME 42+ says it only
//! there, which GTK3 (and so WebKitGTK) never reads, so "Auto" would open light on a dark
//! GNOME and stay so at sunset. It is read for the window's own theme and followed as well.

#[cfg(target_os = "linux")]
use tauri::Emitter;

/// Told to every window when the setting changes: `true` for more contrast.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const CHANGED: &str = "quince://contrast";

/// Told to every window when the desktop's accent colour changes: `[r, g, b]`, or null when
/// the desktop no longer sets one (Linux; on Windows the page asks again when it is focused).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const ACCENT_CHANGED: &str = "quince://accent";

/// The portal's `accent-color`, sRGB from 0 to 1: as 8-bit channels, or `None` for "unset",
/// which the spec says any value outside that range means. Kestrel publishes its wallpaper's
/// colour here; GNOME 47+, Plasma 6 and COSMIC their own.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn accent_rgb(channels: &[f64]) -> Option<[u8; 3]> {
    let [r, g, b] = channels else {
        return None;
    };
    let one =
        |c: f64| (c.is_finite() && (0.0..=1.0).contains(&c)).then(|| (c * 255.0).round() as u8);
    Some([one(*r)?, one(*g)?, one(*b)?])
}

/// The doubles in a portal value: the spec's `(ddd)` structure, the plain array COSMIC's portal
/// sent until October 2026, or either wrapped once more (an old portal's `Read`).
#[cfg(target_os = "linux")]
fn doubles(value: &zbus::zvariant::Value<'_>) -> Vec<f64> {
    use zbus::zvariant::Value;
    match value {
        Value::Value(inner) => doubles(inner),
        Value::Structure(s) => s
            .fields()
            .iter()
            .filter_map(|f| {
                if let Value::F64(d) = f {
                    Some(*d)
                } else {
                    None
                }
            })
            .collect(),
        Value::Array(a) => a
            .iter()
            .filter_map(|f| {
                if let Value::F64(d) = f {
                    Some(*d)
                } else {
                    None
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The desktop's accent colour now, if it sets one.
#[tauri::command]
pub async fn system_accent() -> Option<[u8; 3]> {
    #[cfg(target_os = "linux")]
    {
        use zbus::zvariant::OwnedValue;
        let settings = crate::bus::settings_portal().await?;
        let key = ("org.freedesktop.appearance", "accent-color");
        let value: OwnedValue = match settings.call("ReadOne", &key).await {
            Ok(v) => v,
            Err(_) => settings.call("Read", &key).await.ok()?,
        };
        accent_rgb(&doubles(&value))
    }
    #[cfg(windows)]
    {
        windows_accent()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// Windows' accent colour, as Settings › Personalisation › Colours sets it.
#[cfg(windows)]
fn windows_accent() -> Option<[u8; 3]> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    let c = UISettings::new()
        .ok()?
        .GetColorValue(UIColorType::Accent)
        .ok()?;
    Some([c.R, c.G, c.B])
}

/// Whether one click opens an item on this desktop, for Settings › Open Items › Automatic:
/// File Explorer's Folder Options › "Single-click to open an item (point to select)", or
/// Plasma's "Clicking files or folders: Opens them". `None` where the desktop has no such
/// setting (GNOME, whose Files keeps its own; macOS, where a double-click always opens), and
/// Skykeep's own default, a double-click, applies. Neither desktop says when it changes, so
/// the page asks again whenever a window is focused (clicks.ts).
#[tauri::command]
pub async fn system_single_click() -> Option<bool> {
    #[cfg(windows)]
    {
        Some(windows_single_click())
    }
    #[cfg(target_os = "linux")]
    {
        if !plasma(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()) {
            return None;
        }
        // Plasma's portal hands out kdeglobals as `org.kde.kdeglobals.<group>`. A key left at
        // its default is not written, and the portal answers "not found": a double-click.
        let settings = crate::bus::settings_portal().await?;
        let key = ("org.kde.kdeglobals.KDE", "SingleClick");
        let value: Option<zbus::zvariant::OwnedValue> = match settings.call("ReadOne", &key).await {
            Ok(v) => Some(v),
            Err(_) => settings.call("Read", &key).await.ok(),
        };
        Some(kde_single_click(
            value.as_ref().and_then(|v| text(v)).as_deref(),
        ))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

/// File Explorer's click setting, as the shell itself reads it (SHGetSettings).
#[cfg(windows)]
fn windows_single_click() -> bool {
    use windows::Win32::UI::Shell::{
        SHGetSettings, SHELLFLAGSTATE, SSF_DOUBLECLICKINWEBVIEW, SSF_WIN95CLASSIC,
    };
    let mut state = SHELLFLAGSTATE::default();
    // SAFETY: a valid, writable SHELLFLAGSTATE; the call fills only the flags asked for.
    unsafe { SHGetSettings(&mut state, (SSF_DOUBLECLICKINWEBVIEW | SSF_WIN95CLASSIC).0) };
    explorer_single_click(state._bitfield)
}

/// SHELLFLAGSTATE's bits (shlobj_core.h): `fDoubleClickInWebView` is bit 5 and
/// `fWin95Classic` bit 7. One click opens only with "Double-click to open an item" off and the
/// classic style off: the classic style always takes a double-click.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn explorer_single_click(bits: i32) -> bool {
    const DOUBLE_CLICK_IN_WEB_VIEW: i32 = 1 << 5;
    const WIN95_CLASSIC: i32 = 1 << 7;
    bits & (DOUBLE_CLICK_IN_WEB_VIEW | WIN95_CLASSIC) == 0
}

/// Whether the session is Plasma's, from `XDG_CURRENT_DESKTOP` (a colon-separated list).
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn plasma(desktop: &str) -> bool {
    desktop.split(':').any(|d| d.eq_ignore_ascii_case("KDE"))
}

/// kdeglobals' `[KDE] SingleClick`, as KConfig reads a boolean: true, on, yes or 1, in any
/// case. Unset is Plasma's default since 5.25, a double-click.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn kde_single_click(entry: Option<&str>) -> bool {
    entry.is_some_and(|v| {
        ["true", "on", "yes", "1"]
            .iter()
            .any(|t| v.trim().eq_ignore_ascii_case(t))
    })
}

/// A portal value's text: Plasma sends kdeglobals' entries as strings, an old portal's `Read`
/// wrapped once more.
#[cfg(target_os = "linux")]
fn text(value: &zbus::zvariant::Value<'_>) -> Option<String> {
    use zbus::zvariant::Value;
    match value {
        Value::Value(inner) => text(inner),
        Value::Str(s) => Some(s.as_str().to_owned()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The portal's value: 1 is "higher contrast"; 0, absent or anything else is the default.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn more(value: u32) -> bool {
    value == 1
}

/// Whether the desktop is dark, from the portal's `color-scheme` (1 prefers dark, 2 prefers
/// light) or, with no preference (0) or no portal, from what GTK said.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn dark(color_scheme: Option<u32>, gtk: bool) -> bool {
    match color_scheme {
        Some(1) => true,
        Some(2) => false,
        _ => gtk,
    }
}

/// Whether the desktop asks for more contrast now.
#[tauri::command]
pub async fn system_contrast() -> bool {
    #[cfg(target_os = "linux")]
    {
        if let Some(settings) = crate::bus::settings_portal().await {
            return read(&settings, "contrast").await.is_some_and(more);
        }
    }
    false
}

/// `ReadOne`, or `Read` on a portal older than version 2, which wraps the value once more.
#[cfg(target_os = "linux")]
async fn read(settings: &zbus::Proxy<'static>, key: &str) -> Option<u32> {
    use zbus::zvariant::OwnedValue;
    let key = ("org.freedesktop.appearance", key);
    if let Ok(v) = settings.call::<_, _, OwnedValue>("ReadOne", &key).await {
        return u32::try_from(v).ok();
    }
    let v: OwnedValue = settings.call("Read", &key).await.ok()?;
    let inner = zbus::zvariant::Value::from(v);
    match inner {
        zbus::zvariant::Value::Value(boxed) => u32::try_from(*boxed).ok(),
        other => u32::try_from(other).ok(),
    }
}

/// Follow the settings for as long as the app runs: contrast is told to every window, and a
/// change of `color-scheme` redraws the windows' theme while "Auto" is chosen. GNOME's clock
/// (hour_cycle.rs) comes on the same signal, so the portal is listened to once for both.
pub fn watch(app: tauri::AppHandle) {
    #[cfg(target_os = "linux")]
    tauri::async_runtime::spawn(async move {
        use futures_util::StreamExt;
        use zbus::zvariant::OwnedValue;
        let Some(settings) = crate::bus::settings_portal().await else {
            return;
        };
        let Ok(mut changes) = settings.receive_signal("SettingChanged").await else {
            return;
        };
        // Read only once the change is being listened for, so none made in between is missed.
        crate::hour_cycle::following(&settings).await;
        while let Some(signal) = changes.next().await {
            let Ok((ns, key, value)) = signal.body().deserialize::<(String, String, OwnedValue)>()
            else {
                continue;
            };
            crate::hour_cycle::heard(&app, &ns, &key, &value);
            if ns != "org.freedesktop.appearance" {
                continue;
            }
            if key == "contrast" {
                let on = u32::try_from(value).is_ok_and(more);
                let _ = app.emit(CHANGED, on);
            } else if key == "accent-color" {
                let _ = app.emit(ACCENT_CHANGED, accent_rgb(&doubles(&value)));
            } else if key == "color-scheme" {
                let chosen = CHOSEN
                    .lock()
                    .ok()
                    .and_then(|c| c.as_ref().map(|c| c.0.clone()));
                if chosen.as_deref() == Some("auto") {
                    let system = dark(u32::try_from(value).ok(), gtk_dark(&app).await);
                    apply(&app, "auto", system);
                }
            }
        }
        // No longer listening: GNOME's clock is asked of the portal again each time.
        crate::hour_cycle::stopped();
    });
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// The appearance chosen in Settings, as the window's own title bar and frame are drawn: the
/// page's `data-theme` darkens only the page, so Dark on a light desktop left a light system
/// title bar over a dark window (Windows, GNOME, KDE). "auto" is the system's: on Windows and
/// macOS `None` hands it back to the system; on Linux the theme is GTK's, app-wide, and `None`
/// there means "not dark", so it is put back to what GTK said before the app first changed it.
fn native(chosen: &str, system_dark: bool) -> Option<tauri::Theme> {
    match chosen {
        "dark" => Some(tauri::Theme::Dark),
        "light" => Some(tauri::Theme::Light),
        _ if system_dark => Some(tauri::Theme::Dark),
        _ => None,
    }
}

/// The appearance last chosen this run, as theme.ts says it, and the theme it drew: for a
/// window made after it (`dress`), and for the desktop turning dark or light under "Auto"
/// (`watch`). Unset until a page says it: a window made before then is left to the system, as
/// it would be anyway.
type Chosen = Option<(String, Option<tauri::Theme>)>;
static CHOSEN: std::sync::Mutex<Chosen> = std::sync::Mutex::new(None);

/// Whether GTK preferred dark before the app first set it: read once, on the main thread GTK
/// is touched from, before any window's theme is changed.
#[cfg(target_os = "linux")]
static GTK_DARK: tokio::sync::OnceCell<bool> = tokio::sync::OnceCell::const_new();

/// The desktop's dark, read afresh from the portal each time (it follows the sun on GNOME).
#[cfg(target_os = "linux")]
async fn system_dark(app: &tauri::AppHandle) -> bool {
    let color_scheme = match crate::bus::settings_portal().await {
        Some(settings) => read(&settings, "color-scheme").await,
        None => None,
    };
    dark(color_scheme, gtk_dark(app).await)
}

#[cfg(target_os = "linux")]
async fn gtk_dark(app: &tauri::AppHandle) -> bool {
    *GTK_DARK
        .get_or_init(|| async {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let asked = app.run_on_main_thread(move || {
                use gtk::prelude::GtkSettingsExt;
                let dark = gtk::Settings::default()
                    .is_some_and(|s| s.is_gtk_application_prefer_dark_theme());
                let _ = tx.send(dark);
            });
            if asked.is_err() {
                return false;
            }
            rx.await.unwrap_or(false)
        })
        .await
}

/// The calling window drawn at `scale` (zoom.ts): the engine's own page zoom, so the page keeps
/// one coordinate space. Each window says its own as it starts and when the size changes.
/// Only the sizes zoom.ts steps through are taken: a page can't make a window unreadable.
#[tauri::command]
pub fn window_zoom(window: tauri::WebviewWindow, scale: f64) -> Result<(), String> {
    if !zoom_allowed(scale) {
        return Err(format!("{scale} isn't a zoom Skykeep uses"));
    }
    window.set_zoom(scale).map_err(|e| e.to_string())
}

/// From half size to double, as Settings and the keys step it.
fn zoom_allowed(scale: f64) -> bool {
    scale.is_finite() && (0.5..=2.0).contains(&scale)
}

/// Every window, now and made later, drawn in the appearance chosen: "auto", "light" or
/// "dark", as theme.ts stores it. Each page says it as it starts and again when it changes.
#[tauri::command]
pub async fn window_theme(app: tauri::AppHandle, theme: String) {
    #[cfg(target_os = "linux")]
    let system = system_dark(&app).await;
    #[cfg(not(target_os = "linux"))]
    let system = false;
    apply(&app, &theme, system);
}

fn apply(app: &tauri::AppHandle, theme: &str, system_dark: bool) {
    use tauri::Manager;
    let native = native(theme, system_dark);
    if let Ok(mut chosen) = CHOSEN.lock() {
        *chosen = Some((theme.to_owned(), native));
    }
    for window in app.webview_windows().values() {
        window.set_theme(native).ok();
    }
}

/// A window just made, in the appearance chosen this run, before it is first shown: its page
/// says it again once loaded, but on Windows the frame would first be drawn in the system's.
pub fn dress(window: &tauri::WebviewWindow) {
    if let Some(native) = CHOSEN.lock().ok().and_then(|c| c.as_ref().map(|c| c.1)) {
        window.set_theme(native).ok();
    }
    #[cfg(windows)]
    plain_title_bar(window);
}

/// On Windows, the title bar drawn without its icon, as Windows' own newer apps draw theirs: a
/// 256 px icon shrunk to the caption's 16 px read as a blur at the top of every window. The
/// system's title bar is kept (a drawn one loses Windows 11's snap layouts in Tauri), and so is
/// the window's icon: the taskbar, Alt+Tab and the window menu (Alt+Space) still show it.
#[cfg(windows)]
fn plain_title_bar(window: &tauri::WebviewWindow) {
    use windows::Win32::UI::Controls::{
        SetWindowThemeAttribute, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWICON,
    };
    let w = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Ok(hwnd) = w.hwnd() else { return };
        let options = WTA_OPTIONS {
            dwFlags: WTNCA_NODRAWICON,
            dwMask: WTNCA_NODRAWICON,
        };
        // SAFETY: a live window of this process, on its own thread; the options outlive the
        // call, which copies them.
        let _ = unsafe {
            SetWindowThemeAttribute(
                hwnd,
                WTA_NONCLIENT,
                (&options as *const WTA_OPTIONS).cast(),
                std::mem::size_of::<WTA_OPTIONS>() as u32,
            )
        };
    });
}

/// The locale dates are written in here, as a BCP 47 tag (`en-GB`): `LC_ALL`, then `LC_TIME`,
/// then `LANG`, as the C library reads them. WebKitGTK's `navigator.language` follows `LANG`
/// alone, so a British `LC_TIME` under an American `LANG` would start the week on Sunday; every
/// window is given this before its page runs (main.rs, "time-locale"). None for C, POSIX or
/// nothing set.
pub fn system_time_locale() -> Option<String> {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    tag(&var("LC_ALL")
        .or_else(|| var("LC_TIME"))
        .or_else(|| var("LANG"))?)
}

/// `en_GB.UTF-8@euro` as `en-GB`.
fn tag(posix: &str) -> Option<String> {
    let bare = posix.split(['.', '@']).next()?.trim();
    if bare.is_empty() || bare == "C" || bare == "POSIX" {
        return None;
    }
    Some(bare.replace('_', "-"))
}

#[cfg(test)]
mod tests {

    /// The portal's accent: three channels from 0 to 1 are a colour; anything else is unset.
    #[test]
    fn an_accent_is_three_channels_in_range() {
        assert_eq!(
            super::accent_rgb(&[0.454902, 0.890196, 1.0]),
            Some([116, 227, 255])
        );
        assert_eq!(super::accent_rgb(&[0.0, 0.0, 0.0]), Some([0, 0, 0]));
        // GNOME and KDE say "unset" with values outside the range.
        assert_eq!(super::accent_rgb(&[-1.0, -1.0, -1.0]), None);
        assert_eq!(super::accent_rgb(&[1.2, 0.5, 0.5]), None);
        assert_eq!(super::accent_rgb(&[f64::NAN, 0.5, 0.5]), None);
        assert_eq!(super::accent_rgb(&[0.5, 0.5]), None);
        assert_eq!(super::accent_rgb(&[]), None);
    }

    /// The portal's value as each desktop sends it: the spec's structure, COSMIC's old plain
    /// array, and an old portal's `Read`, which wraps it once more.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_accent_is_read_in_every_shape_a_portal_sends() {
        use zbus::zvariant::{StructureBuilder, Value};
        let spec = Value::Structure(
            StructureBuilder::new()
                .add_field(0.25f64)
                .add_field(0.5f64)
                .add_field(1.0f64)
                .build()
                .unwrap(),
        );
        assert_eq!(
            super::accent_rgb(&super::doubles(&spec)),
            Some([64, 128, 255])
        );
        let cosmic = Value::from(vec![0.25f64, 0.5, 1.0]);
        assert_eq!(
            super::accent_rgb(&super::doubles(&cosmic)),
            Some([64, 128, 255])
        );
        let wrapped = Value::Value(Box::new(spec.try_clone().unwrap()));
        assert_eq!(
            super::accent_rgb(&super::doubles(&wrapped)),
            Some([64, 128, 255])
        );
        assert_eq!(super::accent_rgb(&super::doubles(&Value::from(3u32))), None);
    }

    /// File Explorer: one click opens only with both the double-click and the classic style
    /// off; the other flags in the word change nothing.
    #[test]
    fn explorer_opens_with_one_click_only_when_it_says_so() {
        // Folder Options' default: "Double-click to open an item".
        assert!(!super::explorer_single_click(1 << 5));
        assert!(super::explorer_single_click(0));
        // Classic style always takes a double-click.
        assert!(!super::explorer_single_click(1 << 7));
        assert!(!super::explorer_single_click((1 << 5) | (1 << 7)));
        // Show extensions, hidden files, check boxes: not about clicks.
        assert!(super::explorer_single_click(0b11 | (1 << 13)));
        assert!(!super::explorer_single_click(0b11 | (1 << 5) | (1 << 13)));
        assert!(super::explorer_single_click(!((1 << 5) | (1 << 7))));
    }

    /// Plasma: the session found among XDG_CURRENT_DESKTOP's names, and kdeglobals' boolean
    /// read as KConfig reads it, unset being a double-click.
    #[test]
    fn plasma_is_found_and_its_click_setting_read() {
        assert!(super::plasma("KDE"));
        assert!(super::plasma("ubuntu:KDE"));
        assert!(super::plasma("kde"));
        assert!(!super::plasma("GNOME"));
        assert!(!super::plasma("Hyprland"));
        assert!(!super::plasma(""));
        assert!(!super::plasma("KDEish"));
        for yes in ["true", "True", "on", "yes", "1", " true "] {
            assert!(super::kde_single_click(Some(yes)), "{yes}");
        }
        for no in ["false", "0", "off", "no", ""] {
            assert!(!super::kde_single_click(Some(no)), "{no}");
        }
        assert!(!super::kde_single_click(None));
    }

    /// The portal's text as Plasma sends it, and wrapped once more by an old portal's `Read`.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_kdeglobals_entry_is_read_as_text() {
        use zbus::zvariant::Value;
        assert_eq!(super::text(&Value::from("true")).as_deref(), Some("true"));
        let wrapped = Value::Value(Box::new(Value::from("false")));
        assert_eq!(super::text(&wrapped).as_deref(), Some("false"));
        assert_eq!(super::text(&Value::from(true)).as_deref(), Some("true"));
        assert_eq!(super::text(&Value::from(1u32)), None);
    }

    /// The sizes zoom.ts steps through are taken; nothing outside half to double is.
    #[test]
    fn only_a_readable_zoom_is_taken() {
        for z in [0.5, 0.67, 1.0, 1.25, 2.0] {
            assert!(super::zoom_allowed(z), "{z}");
        }
        for z in [0.0, 0.25, 2.5, f64::NAN, f64::INFINITY, -1.0] {
            assert!(!super::zoom_allowed(z), "{z}");
        }
    }
    #[test]
    fn a_posix_locale_reads_as_a_language_tag() {
        assert_eq!(super::tag("en_GB.UTF-8").as_deref(), Some("en-GB"));
        assert_eq!(super::tag("de_DE@euro").as_deref(), Some("de-DE"));
        assert_eq!(super::tag("fr").as_deref(), Some("fr"));
        assert_eq!(super::tag("C.UTF-8"), None);
        assert_eq!(super::tag("POSIX"), None);
    }

    #[test]
    fn the_chosen_appearance_is_the_windows_own() {
        use tauri::Theme::{Dark, Light};
        assert_eq!(super::native("dark", false), Some(Dark));
        assert_eq!(super::native("light", false), Some(Light));
        // Chosen over a dark GTK: Light is still light.
        assert_eq!(super::native("light", true), Some(Light));
        // The system's: handed back, or on Linux GTK's own dark put back.
        assert_eq!(super::native("auto", false), None);
        assert_eq!(super::native("auto", true), Some(Dark));
        assert_eq!(super::native("anything else", false), None);
    }

    #[test]
    fn the_portals_color_scheme_says_dark_before_gtk() {
        // 1 prefers dark, 2 prefers light, whatever GTK says: GNOME's dark style leaves GTK3
        // light.
        assert!(super::dark(Some(1), false));
        assert!(!super::dark(Some(2), true));
        // No preference, an unknown value or no portal: GTK's own.
        assert!(super::dark(Some(0), true));
        assert!(!super::dark(Some(0), false));
        assert!(super::dark(Some(7), true));
        assert!(super::dark(None, true));
        assert!(!super::dark(None, false));
    }

    #[test]
    fn only_the_portals_high_contrast_value_asks_for_more() {
        assert!(super::more(1));
        assert!(!super::more(0));
        assert!(!super::more(2));
    }
}
