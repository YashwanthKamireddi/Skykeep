//! The clock times are written in: 12-hour ("1:30 PM") or 24-hour ("13:30") (#405).
//!
//! Settings › General › Time Format chooses it, and Automatic, the default, follows this
//! computer, as a Mac's apps follow its own 24-hour switch. The page's engine knows only the
//! language's clock: WebKitGTK and WebView2 take it from the display language, so an English
//! desktop set to a 24-hour clock still read "1 PM" everywhere. The desktop's own setting is read
//! here instead, where each desktop keeps it:
//!
//! - GNOME (and Unity, Pantheon): `org.gnome.desktop.interface clock-format`, through the
//!   Settings portal, followed as it changes.
//! - Plasma: the Region & Language "Time" format, `LC_TIME` in `plasma-localerc`. Plasma has no
//!   separate switch: a 24-hour clock is chosen as a format that has one (en_GB, en_SE, even C).
//! - Any other Linux desktop: the C library's order, `LC_ALL`, then `LC_TIME`, then `LANG`.
//! - Windows: Region › "Short time", the pattern the taskbar's own clock uses.
//!
//! Android's app is native and reads the phone's own "Use 24-hour format" (`Clock.kt`).

#[cfg(target_os = "linux")]
use tauri::Emitter;

/// Told to every window when the desktop's clock changes: "h12", "h23", or null when the
/// desktop no longer says.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const CHANGED: &str = "quince://hour-cycle";

/// The library's key for Settings' choice: "12", "24", or "auto". Under `settings.`, so it is
/// this computer's and stays through a sign-out.
pub const CHOSEN_KEY: &str = "settings.timeFormat";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HourCycle {
    /// 1 to 12, with AM and PM.
    H12,
    /// 0 to 23.
    H23,
}

impl HourCycle {
    /// As `Intl.DateTimeFormat`'s `hourCycle` says it.
    pub fn name(self) -> &'static str {
        match self {
            HourCycle::H12 => "h12",
            HourCycle::H23 => "h23",
        }
    }
}

/// Settings' choice, for the alerts the backend writes itself: `None` is Automatic. Read from
/// the library at start (`remember`) and kept as the page changes it, so an alert that rings
/// before any window has loaded is already in the right clock.
static CHOSEN: std::sync::Mutex<Option<HourCycle>> = std::sync::Mutex::new(None);

/// The library's value as a choice: Automatic for anything but "12" or "24".
fn chosen_of(value: Option<&str>) -> Option<HourCycle> {
    match value {
        Some("12") => Some(HourCycle::H12),
        Some("24") => Some(HourCycle::H23),
        _ => None,
    }
}

/// Settings' choice as the library kept it, taken up at start.
pub fn remember(value: Option<&str>) {
    if let Ok(mut c) = CHOSEN.lock() {
        *c = chosen_of(value);
    }
}

/// Settings › General › Time Format chosen: "auto", "12" or "24". The page keeps its own copy to
/// draw from at once; this one is for the alerts.
#[tauri::command]
pub async fn time_format_set(
    choice: String,
    data: tauri::State<'_, crate::state::Data>,
) -> Result<(), String> {
    if !matches!(choice.as_str(), "auto" | "12" | "24") {
        return Err(format!("{choice} isn't a time format Skykeep has."));
    }
    let next = chosen_of(Some(&choice));
    let same = CHOSEN.lock().map(|c| *c == next).unwrap_or(false);
    remember(Some(&choice));
    if same {
        return Ok(());
    }
    let mut library = data.0.lock().await;
    library
        .set_state(CHOSEN_KEY, &choice)
        .map_err(|e| e.to_string())
}

/// Whether a time the backend writes (an alert, a search result) is on a 12-hour clock: as
/// chosen in Settings, else as this computer has it, else 12-hour, the clock of the language
/// those are written in. Never waits: GNOME's answer is the one last heard (`following`).
pub fn twelve_hour_now() -> bool {
    let chosen = CHOSEN.lock().ok().and_then(|c| *c);
    let gnome = GNOME.lock().ok().and_then(|c| *c);
    let cycle = chosen.or(gnome).or_else(system_now);
    cycle.is_none_or(|c| c == HourCycle::H12)
}

/// GNOME's clock as last read from the portal (`following`, `heard`), for `twelve_hour_now`.
static GNOME: std::sync::Mutex<Option<HourCycle>> = std::sync::Mutex::new(None);

/// Whether the portal's changes are being heard, so `GNOME` is current and a focused window
/// need not ask the portal again.
#[cfg(target_os = "linux")]
static FOLLOWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This computer's clock now: "h12", "h23", or null where it says nothing and the page's own
/// locale decides. Asked when a window starts and whenever one is focused, as Windows and
/// Plasma don't say when it changes.
#[tauri::command]
pub async fn system_hour_cycle() -> Option<&'static str> {
    system().await.map(HourCycle::name)
}

async fn system() -> Option<HourCycle> {
    #[cfg(target_os = "linux")]
    if gnome(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()) {
        use std::sync::atomic::Ordering;
        // GNOME says when its clock changes, so the answer heard last is still true: a
        // window focused costs no call on the bus.
        let clock = if FOLLOWING.load(Ordering::Relaxed) {
            GNOME.lock().ok().and_then(|c| *c)
        } else {
            match crate::bus::settings_portal().await {
                Some(settings) => gnome_clock(&settings).await,
                None => None,
            }
        };
        if let Some(c) = clock {
            return Some(c);
        }
    }
    system_now()
}

/// What can be read without waiting: everything but GNOME's portal. Put in every window before
/// its first line runs (lib.rs, "time-locale"), so Calendar's first frame is in the right
/// clock; GNOME's answer follows a moment later, before any event is drawn.
pub fn system_now() -> Option<HourCycle> {
    #[cfg(windows)]
    {
        windows_short_time().as_deref().and_then(pattern_cycle)
    }
    #[cfg(target_os = "linux")]
    {
        let env = |k: &str| std::env::var(k).ok();
        let plasma_file = plasma(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
            .then(plasma_localerc)
            .flatten();
        time_locale(&env, plasma_file.as_deref())
            .as_deref()
            .and_then(locale_cycle)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        None
    }
}

/// Whether the session is one whose clock GNOME's `clock-format` sets, from
/// `XDG_CURRENT_DESKTOP` (a colon-separated list, `ubuntu:GNOME`). Only there: elsewhere the
/// GTK portal still answers, with the schema's default, which no one chose.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn gnome(desktop: &str) -> bool {
    desktop.split(':').any(|d| {
        ["GNOME", "Unity", "Pantheon"]
            .iter()
            .any(|g| d.eq_ignore_ascii_case(g))
    })
}

/// Whether the session is Plasma's.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn plasma(desktop: &str) -> bool {
    desktop.split(':').any(|d| d.eq_ignore_ascii_case("KDE"))
}

/// GNOME's `clock-format`: "24h" or "12h".
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn gnome_cycle(value: &str) -> Option<HourCycle> {
    match value.trim() {
        "24h" => Some(HourCycle::H23),
        "12h" => Some(HourCycle::H12),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
async fn gnome_clock(settings: &zbus::Proxy<'static>) -> Option<HourCycle> {
    let key = ("org.gnome.desktop.interface", "clock-format");
    let value: zbus::zvariant::OwnedValue = match settings.call("ReadOne", &key).await {
        Ok(v) => v,
        Err(_) => settings.call("Read", &key).await.ok()?,
    };
    gnome_cycle(&text(&value)?)
}

/// A portal string, or one an old portal's `Read` wrapped once more.
#[cfg(target_os = "linux")]
fn text(value: &zbus::zvariant::Value<'_>) -> Option<String> {
    use zbus::zvariant::Value;
    match value {
        Value::Value(inner) => text(inner),
        Value::Str(s) => Some(s.as_str().to_owned()),
        _ => None,
    }
}

/// GNOME's clock followed while the app runs: a change in its Settings redraws every window's
/// times at once. Plasma and Windows say nothing when theirs changes; the page asks again on
/// focus. The portal's `SettingChanged` is listened to once, by appearance.rs's `watch`, which
/// calls this as it starts listening, `heard` for each change, and `stopped` if it ends.
#[cfg(target_os = "linux")]
pub async fn following(settings: &zbus::Proxy<'static>) {
    if !gnome(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()) {
        return;
    }
    let now = gnome_clock(settings).await;
    if let Ok(mut g) = GNOME.lock() {
        *g = now;
    }
    FOLLOWING.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// A setting the portal says changed: GNOME's clock is kept and told to every window.
#[cfg(target_os = "linux")]
pub fn heard(app: &tauri::AppHandle, ns: &str, key: &str, value: &zbus::zvariant::Value<'_>) {
    if ns != "org.gnome.desktop.interface" || key != "clock-format" {
        return;
    }
    if !gnome(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()) {
        return;
    }
    let cycle = text(value).as_deref().and_then(gnome_cycle);
    if let Ok(mut g) = GNOME.lock() {
        *g = cycle;
    }
    let _ = app.emit(CHANGED, cycle.map(HourCycle::name));
}

/// The portal no longer heard: GNOME's clock is asked for afresh again.
#[cfg(target_os = "linux")]
pub fn stopped() {
    FOLLOWING.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// `plasma-localerc`, where Region & Language keeps its formats.
#[cfg(target_os = "linux")]
fn plasma_localerc() -> Option<String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".config")))?;
    std::fs::read_to_string(config.join("plasma-localerc")).ok()
}

/// A key of `[Formats]` in `plasma-localerc`, as KConfig writes it (`LC_TIME=en_GB.UTF-8`, or
/// with a flag, `LC_TIME[$e]=`).
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn plasma_format(file: &str, key: &str) -> Option<String> {
    let mut in_formats = false;
    for line in file.lines() {
        let line = line.trim();
        if line.starts_with('[') && !line.contains('=') {
            in_formats = line == "[Formats]";
            continue;
        }
        if !in_formats {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.split('[').next().unwrap_or(k).trim();
        if k == key && !v.trim().is_empty() {
            return Some(v.trim().to_owned());
        }
    }
    None
}

/// The locale times are written in, as the C library picks it: `LC_ALL`, then `LC_TIME`, then
/// `LANG`. On Plasma, its Region & Language's formats come before the variables it last
/// exported, which hold until the next login.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn time_locale(env: &dyn Fn(&str) -> Option<String>, plasma_file: Option<&str>) -> Option<String> {
    let var = |k: &str| env(k).filter(|v| !v.trim().is_empty());
    let plasma = |k: &str| plasma_file.and_then(|f| plasma_format(f, k));
    var("LC_ALL")
        .or_else(|| plasma("LC_TIME"))
        .or_else(|| var("LC_TIME"))
        .or_else(|| plasma("LANG"))
        .or_else(|| var("LANG"))
}

/// A POSIX locale's clock: C and POSIX are 24-hour (Plasma users pick `LC_TIME=C` for just
/// that); any other by its region, as CLDR prefers it.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn locale_cycle(posix: &str) -> Option<HourCycle> {
    let bare = posix.split(['.', '@']).next()?.trim();
    if bare.is_empty() {
        return None;
    }
    if bare == "C" || bare == "POSIX" {
        return Some(HourCycle::H23);
    }
    Some(if twelve_hour(&bare.replace('_', "-")) {
        HourCycle::H12
    } else {
        HourCycle::H23
    })
}

/// Whether a locale's clock is a twelve-hour one: CLDR's preferred hour cycle, by region. A
/// language alone (`fr`) or a region not listed reads a 24-hour clock.
fn twelve_hour(tag: &str) -> bool {
    const TWELVE: &[&str] = &[
        "AE", "AG", "AL", "AS", "AU", "BB", "BD", "BH", "BM", "BN", "BS", "BT", "CA", "CO", "DM",
        "DZ", "EG", "EH", "ER", "ET", "FJ", "FM", "GH", "GM", "GU", "GY", "HK", "IN", "IQ", "JM",
        "JO", "KH", "KI", "KN", "KP", "KR", "KW", "KY", "LB", "LC", "LR", "LS", "LY", "MH", "MO",
        "MP", "MR", "MW", "MY", "NA", "NZ", "OM", "PA", "PG", "PH", "PK", "PR", "PS", "PW", "QA",
        "SA", "SB", "SD", "SL", "SO", "SS", "SY", "SZ", "TC", "TD", "TN", "TO", "TT", "TW", "UM",
        "US", "VC", "VG", "VI", "VU", "WS", "YE", "ZM",
    ];
    // French Canada keeps a 24-hour clock where English Canada does not.
    if tag.starts_with("fr-CA") {
        return false;
    }
    tag.split('-')
        .skip(1)
        .find(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_uppercase()))
        .is_some_and(|region| TWELVE.contains(&region))
}

/// Windows' Region › Short time, as the taskbar's clock writes it (`h:mm tt`, `HH:mm`).
#[cfg(windows)]
fn windows_short_time() -> Option<String> {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SSHORTTIME};
    let mut buf = [0u16; 80];
    // SAFETY: the user's own locale (a null name), and a buffer the call writes at most its
    // length into, answering how many it wrote, its closing nul included.
    let n = unsafe {
        GetLocaleInfoEx(
            windows::core::PCWSTR::null(),
            LOCALE_SSHORTTIME,
            Some(&mut buf),
        )
    };
    let n = usize::try_from(n).ok().filter(|&n| n > 0)?;
    Some(String::from_utf16_lossy(&buf[..n - 1]))
}

/// A Windows time pattern's clock: `H` is 24-hour, `h` 12-hour. Text in single quotes is
/// literal (`HH 'h' mm`, as Canadian French writes it), never a code.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn pattern_cycle(pattern: &str) -> Option<HourCycle> {
    let mut quoted = false;
    for c in pattern.chars() {
        match c {
            '\'' => quoted = !quoted,
            'H' if !quoted => return Some(HourCycle::H23),
            'h' if !quoted => return Some(HourCycle::H12),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::HourCycle::{H12, H23};
    use super::*;

    #[test]
    fn gnome_is_found_among_the_sessions_names() {
        assert!(gnome("GNOME"));
        assert!(gnome("ubuntu:GNOME"));
        assert!(gnome("Pantheon"));
        assert!(!gnome("KDE"));
        assert!(!gnome("Hyprland"));
        assert!(!gnome(""));
        assert!(plasma("KDE"));
        assert!(!plasma("GNOME"));
    }

    #[test]
    fn gnomes_clock_format_is_its_clock() {
        assert_eq!(gnome_cycle("24h"), Some(H23));
        assert_eq!(gnome_cycle("12h"), Some(H12));
        assert_eq!(gnome_cycle("auto"), None);
    }

    /// #405: Plasma's Region & Language Time format, read from plasma-localerc before the
    /// variables it exported at login; LC_ALL, as for every program, before anything.
    #[test]
    fn plasmas_time_format_comes_before_the_language() {
        let file =
            "[Formats]\nLANG=en_US.UTF-8\nLC_TIME=en_SE.UTF-8\n\n[Translations]\nLANGUAGE=en_US\n";
        let env = |k: &str| (k == "LANG").then(|| "en_US.UTF-8".to_owned());
        let locale = time_locale(&env, Some(file));
        assert_eq!(locale.as_deref(), Some("en_SE.UTF-8"));
        assert_eq!(locale.as_deref().and_then(locale_cycle), Some(H23));

        // KDE's own advice for 24-hour time under English: LC_TIME=C.
        let c = "[Formats]\nLANG=en_US.UTF-8\nLC_TIME=C\n";
        assert_eq!(
            time_locale(&env, Some(c)).as_deref().and_then(locale_cycle),
            Some(H23)
        );

        // A flag after the key, as KConfig writes some; another group's LC_TIME is not it.
        let flagged = "[Other]\nLC_TIME=en_US\n[Formats]\nLC_TIME[$e]=de_DE.UTF-8\n";
        assert_eq!(
            plasma_format(flagged, "LC_TIME").as_deref(),
            Some("de_DE.UTF-8")
        );

        // Only a language set: the file's LANG, before the exported one.
        let lang_only = "[Formats]\nLANG=fi_FI.UTF-8\n";
        assert_eq!(
            time_locale(&env, Some(lang_only)).as_deref(),
            Some("fi_FI.UTF-8")
        );

        let all = |k: &str| match k {
            "LC_ALL" => Some("en_US.UTF-8".to_owned()),
            _ => None,
        };
        assert_eq!(
            time_locale(&all, Some(file)).as_deref(),
            Some("en_US.UTF-8")
        );
    }

    /// Elsewhere on Linux: the C library's order, empty variables passed over.
    #[test]
    fn the_c_librarys_order_picks_the_locale() {
        let env = |k: &str| match k {
            "LC_ALL" => Some(String::new()),
            "LC_TIME" => Some("en_GB.UTF-8".to_owned()),
            "LANG" => Some("en_US.UTF-8".to_owned()),
            _ => None,
        };
        assert_eq!(time_locale(&env, None).as_deref(), Some("en_GB.UTF-8"));
        let lang = |k: &str| (k == "LANG").then(|| "en_US.UTF-8".to_owned());
        assert_eq!(time_locale(&lang, None).as_deref(), Some("en_US.UTF-8"));
        assert_eq!(time_locale(&|_: &str| None, None), None);
    }

    #[test]
    fn a_locales_clock_is_its_regions() {
        assert_eq!(locale_cycle("en_US.UTF-8"), Some(H12));
        assert_eq!(locale_cycle("en_IN"), Some(H12));
        assert_eq!(locale_cycle("en_GB.UTF-8"), Some(H23));
        assert_eq!(locale_cycle("fi_FI.UTF-8"), Some(H23));
        assert_eq!(locale_cycle("de_DE@euro"), Some(H23));
        assert_eq!(locale_cycle("fr_CA.UTF-8"), Some(H23));
        assert_eq!(locale_cycle("C.UTF-8"), Some(H23));
        assert_eq!(locale_cycle("POSIX"), Some(H23));
        assert_eq!(locale_cycle(""), None);
        assert!(twelve_hour("en-US"));
        assert!(!twelve_hour("fr"));
    }

    /// Windows' Short time patterns, as Region offers them.
    #[test]
    fn a_windows_time_pattern_says_its_clock() {
        assert_eq!(pattern_cycle("h:mm tt"), Some(H12));
        assert_eq!(pattern_cycle("hh:mm tt"), Some(H12));
        assert_eq!(pattern_cycle("HH:mm"), Some(H23));
        assert_eq!(pattern_cycle("H:mm"), Some(H23));
        assert_eq!(pattern_cycle("tt h:mm"), Some(H12));
        // Canadian French: the quoted h is a letter, not the hour.
        assert_eq!(pattern_cycle("HH 'h' mm"), Some(H23));
        assert_eq!(pattern_cycle("'h' mm"), None);
        assert_eq!(pattern_cycle(""), None);
    }

    /// The choice kept in the library: Automatic unless 12 or 24 was chosen.
    #[test]
    fn the_chosen_format_is_read_back() {
        assert_eq!(chosen_of(Some("12")), Some(H12));
        assert_eq!(chosen_of(Some("24")), Some(H23));
        assert_eq!(chosen_of(Some("auto")), None);
        assert_eq!(chosen_of(None), None);
        assert!(
            CHOSEN_KEY.starts_with("settings."),
            "kept through a sign-out"
        );
    }
}
