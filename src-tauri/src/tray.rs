//! The tray: ksni's on Linux, Tauri's on Windows and macOS.

use crate::apps;
use crate::quit::shutdown;
use crate::windows::show_window;
#[cfg(target_os = "linux")]
use crate::{bus, login};
#[cfg(not(target_os = "linux"))]
use crate::{phone, words};
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(not(target_os = "linux"))]
use tauri::Manager;

/// How long a launch at login waits, its window put away, for a tray to come up before it shows
/// the window after all. Plasma starts the autostart entries while its panel is still loading,
/// and the panel's tray registers seconds later — longer on a slow disk. Shorter than a put-away
/// window is kept (`apps::KEPT`), so the window is still there to show.
#[cfg(target_os = "linux")]
const TRAY_WAIT: Duration = Duration::from_secs(30);

#[cfg(target_os = "linux")]
const _: () = assert!(TRAY_WAIT.as_secs() < apps::KEPT.as_secs());

/// The window put away at login before a tray was there: the tray asked for again every second,
/// off the main thread, and the window shown if none has come within [`TRAY_WAIT`] (stock
/// GNOME has none) — never left running with no way back to it. A window shown meanwhile (a
/// launch from the menu, a search result) ends the wait.
#[cfg(target_os = "linux")]
pub(crate) fn await_tray(app: &tauri::AppHandle) {
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("tray-wait".into())
        .spawn(move || {
            let since = std::time::Instant::now();
            while since.elapsed() < TRAY_WAIT {
                std::thread::sleep(Duration::from_secs(1));
                if login::was_shown() {
                    return;
                }
                if linux_tray::made() && status_notifier_host().unwrap_or(true) {
                    TRAY_HOST.keep(true);
                    return;
                }
            }
            quiet!("no tray came up within {TRAY_WAIT:?} of login, so the window shows");
            let app = handle.clone();
            handle
                .run_on_main_thread(move || {
                    if !login::was_shown() {
                        show_window(&app);
                    }
                })
                .ok();
        });
    if spawned.is_err() {
        show_window(app);
    }
}

/// Elsewhere the tray is made at launch or not at all: none now, none later.
#[cfg(not(target_os = "linux"))]
pub(crate) fn await_tray(app: &tauri::AppHandle) {
    show_window(app);
}

/// Whether the tray icon can be seen, so a closed window can be put away behind it. On Linux a
/// tray icon is a StatusNotifierItem, shown only where a host is on the session bus (KDE's
/// panel, waybar, Quickshell, Ubuntu's AppIndicator extension…). Stock GNOME (Fedora, Debian)
/// has none: the icon is made and never shown, and a window put away there left Skykeep running
/// with no way back but its launcher and no way to quit at all. Where no host is there, closing
/// the window quits, as it does where no tray could be made.
///
/// Asked when it matters rather than once at start, because a panel started at login can
/// register after Skykeep. A bus that cannot be asked is taken as a tray that is there.
#[cfg(target_os = "linux")]
pub(crate) fn tray_reachable(_app: &tauri::AppHandle) -> bool {
    linux_tray::made() && TRAY_HOST.reachable(|| status_notifier_host().unwrap_or(true))
}

/// Whether a tray host is there, as last asked. It is asked where a window shows or closes —
/// on the main thread, where a call on the session bus froze every window for as long as it
/// took (up to a second) — so the answer kept is used there, and asked again behind it for the
/// next time. A panel coming or going is heard of from ksni too (`watcher_online`/`_offline`).
/// Only the very first question, with nothing kept yet, waits for its answer.
#[cfg(target_os = "linux")]
static TRAY_HOST: HostSeen = HostSeen::new();

#[cfg(target_os = "linux")]
struct HostSeen {
    /// 0 not asked yet, 1 no host, 2 a host.
    seen: std::sync::atomic::AtomicU8,
    asking: AtomicBool,
}

#[cfg(target_os = "linux")]
impl HostSeen {
    const fn new() -> Self {
        Self {
            seen: std::sync::atomic::AtomicU8::new(0),
            asking: AtomicBool::new(false),
        }
    }

    fn keep(&self, host: bool) {
        self.seen.store(if host { 2 } else { 1 }, Ordering::SeqCst);
    }

    /// The answer kept, asked again in the background; asked now only when none is kept.
    fn reachable(&'static self, ask: fn() -> bool) -> bool {
        match self.seen.load(Ordering::SeqCst) {
            0 => {
                let host = ask();
                self.keep(host);
                host
            }
            seen => {
                self.ask_again(ask);
                seen == 2
            }
        }
    }

    /// Asked off the main thread, one question at a time.
    fn ask_again(&'static self, ask: fn() -> bool) {
        if self.asking.swap(true, Ordering::SeqCst) {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("tray-host".into())
            .spawn(move || {
                self.keep(ask());
                self.asking.store(false, Ordering::SeqCst);
            });
        if spawned.is_err() {
            self.asking.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn tray_reachable(app: &tauri::AppHandle) -> bool {
    app.tray_by_id("quince").is_some()
}

/// Whether a StatusNotifierItem host is registered: `None` when the session bus cannot be
/// asked, `Some(false)` when no watcher, or no host behind it, is there.
#[cfg(target_os = "linux")]
fn status_notifier_host() -> Option<bool> {
    let reply = bus::call_blocking(
        "org.kde.StatusNotifierWatcher",
        "/StatusNotifierWatcher",
        "org.freedesktop.DBus.Properties",
        "Get",
        &(
            "org.kde.StatusNotifierWatcher",
            "IsStatusNotifierHostRegistered",
        ),
        Duration::from_secs(1),
    )?;
    let reply = match reply {
        Ok(reply) => reply,
        // No watcher on the bus at all: nothing shows tray icons here.
        Err(zbus::Error::MethodError(name, _, _))
            if name.as_str() == "org.freedesktop.DBus.Error.ServiceUnknown" =>
        {
            return Some(false)
        }
        Err(_) => return None,
    };
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
    Some(bool::try_from(value).unwrap_or(false))
}

/// The tray on Linux: a StatusNotifierItem spoken over D-Bus by ksni, not Tauri's tray.
/// Tauri's goes through libayatana-appindicator, which never passes a click on — a left click
/// could only open the menu. Here a left click (the host's Activate) opens the window at once,
/// and the right click's menu is the one Windows and macOS have.
///
/// Made even where no host is there yet (`assume_sni_available`): a panel that starts after
/// Skykeep at login picks the icon up when it registers. Where none ever does (stock GNOME),
/// `tray_reachable` says so, and closing the window quits.
#[cfg(target_os = "linux")]
mod linux_tray {
    use super::shutdown;
    use ksni::TrayMethods;
    use std::sync::atomic::{AtomicBool, Ordering};

    static MADE: AtomicBool = AtomicBool::new(false);

    /// Whether the tray's D-Bus service is up.
    pub fn made() -> bool {
        MADE.load(Ordering::SeqCst)
    }

    struct SkykeepTray {
        app: tauri::AppHandle,
        icon: Vec<ksni::Icon>,
        /// Where the named mark was written (`write_mark_theme`); none if it could not be,
        /// and then the pixels alone are offered.
        theme: Option<String>,
    }

    impl SkykeepTray {
        /// `then` on the main thread, where the windows live; the tray's calls arrive on
        /// ksni's own.
        fn on_main(&self, then: fn(&tauri::AppHandle)) {
            let app = self.app.clone();
            self.app.run_on_main_thread(move || then(&app)).ok();
        }
    }

    impl ksni::Tray for SkykeepTray {
        fn id(&self) -> String {
            "skykeep".into()
        }
        fn title(&self) -> String {
            "Skykeep".into()
        }
        fn icon_name(&self) -> String {
            self.theme
                .as_ref()
                .map_or_else(String::new, |_| MARK_NAME.into())
        }
        fn icon_theme_path(&self) -> String {
            self.theme.clone().unwrap_or_default()
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icon.clone()
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip {
                title: "Skykeep".into(),
                ..Default::default()
            }
        }
        // The left click: opens Skykeep's window, or closes it when it is in front.
        fn activate(&mut self, _x: i32, _y: i32) {
            self.on_main(|app| {
                crate::apps::toggle_skykeep(app);
            });
        }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            use ksni::MenuItem;
            // Plain lines, no icons: the six apps, then Skykeep's own window (the account,
            // sync, Backup and settings), then Quit. Icons beside them did not show in some
            // panels' menus and made the list read busy. A click on the tray's icon opens
            // Skykeep too. No quick captures: each app's own window makes a new note or reminder.
            let item = |label: &str, then: fn(&tauri::AppHandle)| -> MenuItem<Self> {
                StandardItem {
                    label: label.into(),
                    activate: Box::new(move |tray: &mut Self| tray.on_main(then)),
                    ..Default::default()
                }
                .into()
            };
            // In the window's language (words.rs); `refresh` lays it out again when that changes.
            use crate::words;
            let mut menu = Vec::new();
            if let Some(line) = crate::phone::tray_line() {
                menu.push(
                    StandardItem {
                        label: line,
                        activate: Box::new(|tray: &mut Self| {
                            tray.on_main(crate::apps::open_skykeep)
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
                menu.push(MenuItem::Separator);
            }
            menu.extend([
                item(words::NOTES.get(), |app| crate::apps::open(app, "notes")),
                item(words::REMINDERS.get(), |app| {
                    crate::apps::open(app, "reminders");
                }),
                item(words::CALENDAR.get(), |app| {
                    crate::apps::open(app, "calendar");
                }),
                item(words::CONTACTS.get(), |app| {
                    crate::apps::open(app, "contacts");
                }),
                item(words::DRIVE.get(), |app| crate::apps::open(app, "drivews")),
                item(words::PHOTOS.get(), |app| crate::apps::open(app, "photos")),
                MenuItem::Separator,
                item(words::OPEN_SKYKEEP.get(), crate::apps::open_skykeep),
                item(words::QUIT_SKYKEEP.get(), |app| shutdown(app, 0)),
            ]);
            menu
        }
        // A panel restarting, or not there yet: the icon comes back when it does. Either way
        // whether a host is there is asked again, so closing the window knows (TRAY_HOST).
        fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
            super::TRAY_HOST.ask_again(|| super::status_notifier_host().unwrap_or(true));
            true
        }
        fn watcher_online(&self) {
            super::TRAY_HOST.ask_again(|| super::status_notifier_host().unwrap_or(true));
        }
    }

    /// The tray's mark at every size a panel draws one, each made from the vector master with
    /// a margin all round (as Vesktop's), as StatusNotifierItem wants it: ARGB32, in network
    /// byte order. Given only 64px, a panel shrank it itself — soft, and the k clipped at an
    /// edge it rounded off.
    const MARKS: [(u32, &[u8]); 6] = [
        (16, include_bytes!("../icons/tray-16.png")),
        (22, include_bytes!("../icons/tray-22.png")),
        (24, include_bytes!("../icons/tray-24.png")),
        (32, include_bytes!("../icons/tray-32.png")),
        (48, include_bytes!("../icons/tray-48.png")),
        (64, include_bytes!("../icons/tray-64.png")),
    ];

    fn pixmap() -> Vec<ksni::Icon> {
        MARKS
            .iter()
            .filter_map(|(_, bytes)| tauri::image::Image::from_bytes(bytes).ok())
            .map(|image| ksni::Icon {
                width: image.width() as i32,
                height: image.height() as i32,
                data: image
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[3], p[0], p[1], p[2]])
                    .collect(),
            })
            .collect()
    }

    /// The tray's mark by name, as most panels look a tray icon up first. A panel given only
    /// pixels may draw something else in their place: kestrel shows the app's launcher icon for
    /// an item without a name (Electron apps send white silhouettes), so the whole app tile
    /// was drawn at 22 px, its mark tiny. Hosts look the name up their own ways: directly in
    /// the theme path (kestrel, libappindicator's hosts) or as a theme inside it (GTK, Qt).
    const MARK_NAME: &str = "io.github.yashwanthkamireddi.Skykeep.Tray";

    /// The mark written under `dir` as a small icon theme of its own, both ways a host looks a
    /// name up in it: `<dir>/<name>.png` and `<dir>/hicolor/<N>x<N>/apps/<name>.png`, with the
    /// theme's index. A file already as it should be is left alone, so a start writes nothing.
    pub(super) fn write_mark_theme(dir: &std::path::Path) -> std::io::Result<()> {
        let mut files: Vec<(std::path::PathBuf, &[u8])> = MARKS
            .iter()
            .map(|(size, bytes)| {
                let at = dir.join(format!("hicolor/{size}x{size}/apps/{MARK_NAME}.png"));
                (at, *bytes)
            })
            .collect();
        files.push((
            dir.join(format!("{MARK_NAME}.png")),
            MARKS[MARKS.len() - 1].1,
        ));
        let index = MARKS.iter().fold(
            String::from("[Icon Theme]\nName=Hicolor\nDirectories="),
            |mut s, (size, _)| {
                s.push_str(&format!("{size}x{size}/apps,"));
                s
            },
        );
        let index = MARKS.iter().fold(index, |mut s, (size, _)| {
            s.push_str(&format!(
                "\n\n[{size}x{size}/apps]\nSize={size}\nContext=Applications\nType=Fixed"
            ));
            s
        }) + "\n";
        files.push((dir.join("hicolor/index.theme"), index.as_bytes()));
        for (path, bytes) in files {
            if std::fs::read(&path).ok().as_deref() == Some(bytes) {
                continue;
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, bytes)?;
        }
        Ok(())
    }

    /// The named mark is found both ways a host looks for it, every size the pixels come in,
    /// and a second start rewrites nothing; a stale file is put right.
    #[test]
    fn the_tray_mark_is_written_as_a_theme_once() {
        let dir = std::env::temp_dir().join(format!("skykeep-tray-{}", std::process::id()));
        write_mark_theme(&dir).unwrap();
        let flat = dir.join(format!("{MARK_NAME}.png"));
        assert_eq!(std::fs::read(&flat).unwrap(), MARKS[5].1);
        for (size, bytes) in MARKS {
            let at = dir.join(format!("hicolor/{size}x{size}/apps/{MARK_NAME}.png"));
            assert_eq!(std::fs::read(at).unwrap(), bytes, "{size}px");
        }
        let index = std::fs::read_to_string(dir.join("hicolor/index.theme")).unwrap();
        assert!(index.contains("[22x22/apps]\nSize=22"));
        let written = std::fs::metadata(&flat).unwrap().modified().unwrap();
        write_mark_theme(&dir).unwrap();
        assert_eq!(
            std::fs::metadata(&flat).unwrap().modified().unwrap(),
            written
        );
        std::fs::write(&flat, b"old").unwrap();
        write_mark_theme(&dir).unwrap();
        assert_eq!(std::fs::read(&flat).unwrap(), MARKS[5].1);
        std::fs::remove_dir_all(dir).ok();
    }

    /// The tray's handle, held so ksni's service keeps a reason to wait (see `spawn`).
    static HANDLE: std::sync::OnceLock<ksni::Handle<SkykeepTray>> = std::sync::OnceLock::new();

    /// Lay the menu out again: its words are in a new language.
    pub async fn refresh() {
        if let Some(handle) = HANDLE.get() {
            handle.update(|_| {}).await;
        }
    }

    pub fn spawn(app: tauri::AppHandle) {
        // In the app's cache folder, a path the panel outside a Flatpak or Snap can read too
        // (~/.var/app/<id>/cache, ~/snap/<name>/<rev>/.cache).
        use tauri::Manager;
        let theme = app.path().app_cache_dir().ok().and_then(|cache| {
            let dir = cache.join("tray-icon");
            match write_mark_theme(&dir) {
                Ok(()) => Some(dir.to_string_lossy().into_owned()),
                Err(e) => {
                    quiet!("the tray's icon is offered as pixels only: {e}");
                    None
                }
            }
        });
        let tray = SkykeepTray {
            app,
            icon: pixmap(),
            theme,
        };
        // Inside the Flatpak sandbox the per-process bus name the spec asks for cannot be
        // owned; the watcher takes the item by its unique name instead.
        let sandboxed = std::path::Path::new("/.flatpak-info").exists();
        tauri::async_runtime::spawn(async move {
            match tray
                .disable_dbus_name(sandboxed)
                .assume_sni_available(true)
                .spawn()
                .await
            {
                // Kept for as long as the app runs. Dropped, it closed ksni's command channel,
                // and when the session bus then went too (logging out, a session ending) both
                // of ksni's waits were over and its loop panicked ("all futures in select!
                // were completed").
                Ok(handle) => {
                    let _ = HANDLE.set(handle);
                    MADE.store(true, Ordering::SeqCst);
                }
                Err(e) => quiet!("no tray on this desktop, so closing the window quits: {e}"),
            }
        });
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    linux_tray::spawn(app.handle().clone());
    // Asked now, off the main thread, so the first window shown or closed has its answer kept.
    TRAY_HOST.ask_again(|| status_notifier_host().unwrap_or(true));
    Ok(())
}

/// The tray's menu, in the window's language. As the Linux tray lists them (ksni's menu),
/// plain lines, no icons and nothing nested: the six apps, then Skykeep's own window, and
/// Quit. A click on the icon opens Skykeep too.
#[cfg(not(target_os = "linux"))]
fn tray_menu<M: Manager<tauri::Wry>>(app: &M) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    let named = [
        &words::NOTES,
        &words::REMINDERS,
        &words::CALENDAR,
        &words::CONTACTS,
        &words::DRIVE,
        &words::PHOTOS,
    ];
    let apps_items = apps::APPS
        .iter()
        .zip(named)
        .map(|((key, _), name)| {
            MenuItem::with_id(app, format!("app:{key}"), name.get(), true, None::<&str>)
        })
        .collect::<tauri::Result<Vec<_>>>()?;
    let settings = MenuItem::with_id(
        app,
        "skykeep",
        words::OPEN_SKYKEEP.get(),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", words::QUIT_SKYKEEP.get(), true, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let phone_line = PredefinedMenuItem::separator(app)?;
    // The iPhone, as a Mac's Batteries widget shows it (phone.rs), opening Skykeep.
    let phone = phone::tray_line()
        .map(|said| MenuItem::with_id(app, "skykeep", said, true, None::<&str>))
        .transpose()?;
    let mut items: Vec<&dyn tauri::menu::IsMenuItem<_>> = Vec::new();
    if let Some(phone) = &phone {
        items.extend([phone as &dyn tauri::menu::IsMenuItem<_>, &phone_line]);
    }
    items.extend(
        apps_items
            .iter()
            .map(|i| i as &dyn tauri::menu::IsMenuItem<_>),
    );
    items.extend([&line as &dyn tauri::menu::IsMenuItem<_>, &settings, &quit]);
    Menu::with_items(app, &items)
}

/// The tray's menu again: in a new language, or with the iPhone's line changed.
pub(crate) async fn refresh_tray(app: &tauri::AppHandle) {
    #[cfg(target_os = "linux")]
    {
        let _ = app;
        linux_tray::refresh().await;
    }
    #[cfg(not(target_os = "linux"))]
    if let Some(tray) = app.tray_by_id("quince") {
        if let Ok(menu) = tray_menu(app) {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

/// A place in the tray, so Quince stays running — and ringing reminders — with its window
/// closed, and can be opened again or quit from there.
#[cfg(not(target_os = "linux"))]
pub(crate) fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = tray_menu(app)?;
    let mut tray = TrayIconBuilder::with_id("quince")
        .tooltip("Skykeep")
        .menu(&menu)
        // A click opens the window, as a tray icon does on Windows (and in most Linux panels);
        // the menu is the right click's. A Mac menu-bar extra opens its menu on any click.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "skykeep" => apps::open_skykeep(app),
            id if id.starts_with("app:") => apps::open(app, &id["app:".len()..]),
            "quit" => shutdown(app, 0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if !cfg!(target_os = "macos") {
                    apps::toggle_skykeep(tray.app_handle());
                }
            }
        });
    // The tray's own mark: the letters without their circle, outlined so they hold on any panel
    // or wallpaper, and sized to sit inside a circle — some trays clip their icons round, which
    // cut the k off. 64px, so every tray scales it down rather than up; the window's icon (on
    // Windows the .ico's 256px entry) shrank into a blur here.
    match tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png")) {
        Ok(icon) => tray = tray.icon(icon),
        Err(_) => {
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
        }
    }
    tray.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {

    /// Whether a tray host is there is asked once, then answered from what was kept while it
    /// is asked again behind — never a wait on the session bus after the first.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_tray_host_is_asked_off_the_main_thread_after_the_first_time() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static HOST: super::HostSeen = super::HostSeen::new();
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        fn ask() -> bool {
            ASKED.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(50));
            false
        }
        let first = std::time::Instant::now();
        assert!(!HOST.reachable(ask));
        assert!(first.elapsed() >= std::time::Duration::from_millis(50));
        HOST.keep(true);
        let again = std::time::Instant::now();
        assert!(HOST.reachable(ask), "the kept answer");
        assert!(again.elapsed() < std::time::Duration::from_millis(40));
        // The question asked again behind lands, and is what the next answer says.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while ASKED.load(Ordering::SeqCst) < 2 || HOST.asking.load(Ordering::SeqCst) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!HOST.reachable(ask));
    }
}
