//! What a bug report needs to know about the computer Skykeep runs on, read by Skykeep itself so
//! nobody is asked to find it: which system and version, which web view draws the window, how
//! this copy was installed, and on Linux the desktop, the keyring and FUSE that sign-in and the
//! folders depend on.
//!
//! Only facts about the system and Skykeep: never a user name, a path in the home folder, a host
//! name or anything of the person's. The lines go into Settings › Save Diagnostic Report, which
//! is written to Downloads for the person to read and send themselves.

use tauri::utils::config::BundleType;
use tauri::AppHandle;

/// Each fact as a label and its value, in the order a report shows them.
pub async fn facts(app: &AppHandle) -> Vec<(&'static str, String)> {
    let mut out = vec![
        (
            "Skykeep",
            format!(
                "{} ({})",
                app.package_info().version,
                std::env::consts::ARCH
            ),
        ),
        ("Installed from", installed_from(app)),
        ("System", system()),
    ];
    #[cfg(target_os = "linux")]
    {
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
        out.push(("Kernel", known(kernel.trim())));
        out.push((
            "Desktop",
            desktop(
                &std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
                &std::env::var("XDG_SESSION_TYPE").unwrap_or_default(),
                std::env::var_os("WAYLAND_DISPLAY").is_some(),
            ),
        ));
    }
    out.push(("Web view", web_view()));
    #[cfg(target_os = "linux")]
    {
        out.push(("Keyring", keyring().await));
        out.push(("FUSE", fuse()));
    }
    out
}

/// `text`, or "unknown" when there is none.
#[cfg(any(target_os = "linux", test))]
fn known(text: &str) -> String {
    if text.is_empty() {
        "unknown".into()
    } else {
        text.into()
    }
}

/// The web view's engine and version: WebKitGTK on Linux, WebView2 on Windows.
fn web_view() -> String {
    let engine = if cfg!(windows) {
        "WebView2"
    } else if cfg!(target_os = "linux") {
        "WebKitGTK"
    } else {
        "WebKit"
    };
    match tauri::webview_version() {
        Ok(v) if !v.is_empty() => format!("{engine} {v}"),
        _ => format!("{engine}, version unknown"),
    }
}

// ---- How this copy was installed ----

/// What a copy's install looks like from inside it, for [`channel`].
#[derive(Default)]
struct Install<'a> {
    os: &'a str,
    bundle: Option<BundleType>,
    appimage: bool,
    flatpak: bool,
    snap: bool,
    msix: bool,
    scoop: bool,
    /// The pacman package that owns this copy, by its folder in pacman's database
    /// (`skykeep-git-0.1.58-1`), on Arch and its relatives.
    pacman: Option<String>,
    /// Whether the files a Fedora COPR build installs beside the program are there.
    copr: bool,
    debug: bool,
}

/// Where this copy came from, in the words the bug form's "How you installed it" uses. Tauri's
/// bundler writes the bundle it made into the program (`.deb`, `.rpm`, the AppImage, the `.exe`,
/// the `.msi`); a program built with `cargo build` carries none, which is how the AUR, COPR and
/// Flatpak build it, so those are told by what installed them.
fn channel(i: &Install) -> String {
    if i.debug {
        return "a development build".into();
    }
    if i.msix {
        return "Microsoft Store (MSIX)".into();
    }
    if i.flatpak {
        return "Flatpak".into();
    }
    if i.snap {
        return "Snap".into();
    }
    if i.os == "windows" && i.scoop {
        return "Scoop".into();
    }
    if let Some(package) = &i.pacman {
        return format!("AUR or a PKGBUILD ({package})");
    }
    match (i.os, i.bundle.as_ref()) {
        ("windows", Some(BundleType::Nsis)) => "Windows installer (.exe)".into(),
        ("windows", Some(BundleType::Msi)) => "Windows installer (.msi)".into(),
        ("linux", Some(BundleType::AppImage)) if i.appimage => "AppImage".into(),
        ("linux", Some(BundleType::AppImage)) => "AppImage, unpacked".into(),
        ("linux", Some(BundleType::Deb)) => ".deb".into(),
        ("linux", Some(BundleType::Rpm)) => ".rpm".into(),
        ("linux", None) if i.copr => "Fedora COPR".into(),
        (_, None) => "built from source".into(),
        (_, Some(other)) => format!("{other:?}"),
    }
}

/// This copy's [`channel`].
fn installed_from(app: &AppHandle) -> String {
    #[cfg(target_os = "linux")]
    let appimage = {
        use tauri::Manager;
        app.env().appimage.is_some()
    };
    #[cfg(not(target_os = "linux"))]
    let appimage = {
        let _ = app;
        false
    };
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(std::path::Path::to_path_buf));
    let scoop = cfg!(windows)
        && exe_dir.as_ref().is_some_and(|dir| {
            dir.join("scoop-install.json").is_file()
                || (dir.join("install.json").is_file() && dir.join("manifest.json").is_file())
        });
    let in_usr = exe_dir
        .as_ref()
        .is_some_and(|d| d == std::path::Path::new("/usr/bin"));
    channel(&Install {
        os: std::env::consts::OS,
        bundle: tauri::utils::platform::bundle_type(),
        appimage,
        flatpak: std::env::var_os("FLATPAK_ID").is_some()
            || std::path::Path::new("/.flatpak-info").exists(),
        snap: std::env::var_os("SNAP_NAME").is_some(),
        msix: crate::package::packaged(),
        scoop,
        pacman: in_usr
            .then(|| pacman_package(std::path::Path::new("/var/lib/pacman/local")))
            .flatten(),
        copr: in_usr && std::path::Path::new("/usr/share/licenses/skykeep/LICENSE").is_file(),
        debug: cfg!(debug_assertions),
    })
}

/// The Skykeep package pacman's database lists, by its folder's name (`skykeep-0.1.58-1`,
/// `skykeep-git-…`, `skykeep-bin-…`): the database is readable by everyone.
fn pacman_package(db: &std::path::Path) -> Option<String> {
    std::fs::read_dir(db)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .find(|name| {
            ["skykeep-", "skykeep-git-", "skykeep-bin-"]
                .iter()
                .any(|p| {
                    name.strip_prefix(p)
                        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
                })
        })
}

// ---- The system ----

/// The system's name and version.
#[cfg(target_os = "linux")]
fn system() -> String {
    let release = std::fs::read_to_string("/etc/os-release")
        .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    os_release(&release)
}

#[cfg(windows)]
fn system() -> String {
    let key = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    windows_name(&WindowsVersion {
        build: registry_text(key, "CurrentBuild").unwrap_or_default(),
        revision: registry_number(key, "UBR"),
        display: registry_text(key, "DisplayVersion").unwrap_or_default(),
        edition: registry_text(key, "EditionID").unwrap_or_default(),
    })
}

#[cfg(not(any(target_os = "linux", windows)))]
fn system() -> String {
    std::env::consts::OS.into()
}

/// A distribution's name and version from its os-release: the PRETTY_NAME, with VERSION_ID
/// after it when the pretty name leaves it out (Arch has none; Fedora's carries it).
#[cfg(any(target_os = "linux", test))]
fn os_release(text: &str) -> String {
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|v| !v.is_empty())
    };
    let name = field("PRETTY_NAME")
        .or_else(|| field("NAME"))
        .unwrap_or_else(|| "Linux".into());
    match field("VERSION_ID") {
        Some(v) if !name.contains(&v) => format!("{name} ({v})"),
        _ => name,
    }
}

/// What Windows says of itself in the registry.
#[cfg(any(windows, test))]
struct WindowsVersion {
    build: String,
    revision: Option<u32>,
    display: String,
    edition: String,
}

/// "Windows 11 Professional 24H2 (build 26100.2605)". The registry's ProductName still says
/// Windows 10 on Windows 11, so the name is told by the build: 22000 and later is 11.
#[cfg(any(windows, test))]
fn windows_name(v: &WindowsVersion) -> String {
    let number = v.build.parse::<u32>().ok();
    let mut name = match number {
        Some(b) if b >= 22000 => "Windows 11".to_string(),
        Some(_) => "Windows 10".to_string(),
        None => "Windows".to_string(),
    };
    for part in [&v.edition, &v.display] {
        if !part.is_empty() {
            name.push(' ');
            name.push_str(part);
        }
    }
    if !v.build.is_empty() {
        name.push_str(&format!(" (build {}", v.build));
        if let Some(r) = v.revision {
            name.push_str(&format!(".{r}"));
        }
        name.push(')');
    }
    name
}

/// A text value under HKEY_LOCAL_MACHINE.
#[cfg(windows)]
fn registry_text(key: &str, name: &str) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut buf = [0u16; 256];
    let mut len = u32::try_from(std::mem::size_of_val(&buf)).ok()?;
    // SAFETY: a buffer of `len` bytes, alive for the call; Windows writes at most that many and
    // says how many it wrote.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut len),
        )
    }
    .ok()
    .ok()?;
    let units = (len as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..units]);
    let text = text.trim_end_matches('\0').trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// A number (REG_DWORD) under HKEY_LOCAL_MACHINE.
#[cfg(windows)]
fn registry_number(key: &str, name: &str) -> Option<u32> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut value = 0u32;
    let mut len = 4u32;
    // SAFETY: four bytes for a REG_DWORD, alive for the call.
    unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            &key,
            &name,
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut value).cast()),
            Some(&mut len),
        )
    }
    .ok()
    .ok()?;
    Some(value)
}

// ---- Linux: desktop, keyring, FUSE ----

/// "KDE (Wayland)": the desktop, and the session type, said by the session or, when it says
/// none, by whether a Wayland display is there.
#[cfg(any(target_os = "linux", test))]
fn desktop(current: &str, session: &str, wayland_display: bool) -> String {
    let session = match session.to_ascii_lowercase().as_str() {
        "wayland" => "Wayland",
        "x11" => "X11",
        "tty" => "a text console",
        _ if wayland_display => "Wayland",
        _ => "session type unknown",
    };
    format!("{} ({session})", known(current))
}

/// Who answers for the Secret Service, the keyring Skykeep keeps the sign-in in: the program
/// that owns `org.freedesktop.secrets` on the session bus (gnome-keyring, KWallet, KeePassXC), or
/// that one would start when asked, or none.
#[cfg(target_os = "linux")]
async fn keyring() -> String {
    const NAME: &str = "org.freedesktop.secrets";
    let Ok(bus) = zbus::Connection::session().await else {
        return "no session bus".into();
    };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(&bus).await else {
        return "no session bus".into();
    };
    let Ok(name) = zbus::names::BusName::try_from(NAME) else {
        return "unknown".into();
    };
    if dbus.name_has_owner(name.clone()).await.unwrap_or(false) {
        let program = dbus
            .get_connection_unix_process_id(name)
            .await
            .ok()
            .and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty());
        return match program {
            Some(p) => format!("Secret Service, by {p}"),
            // Inside Flatpak the owner's process is not visible.
            None => "Secret Service".into(),
        };
    }
    let activatable = dbus
        .list_activatable_names()
        .await
        .unwrap_or_default()
        .iter()
        .any(|n| n.as_str() == NAME);
    if activatable {
        "Secret Service, started when asked".into()
    } else {
        "none found (no Secret Service on the session bus)".into()
    }
}

/// Whether the iCloud Drive and Photos folders can be mounted: /dev/fuse there and usable by
/// this user, and the fusermount3 helper that mounting needs.
#[cfg(target_os = "linux")]
fn fuse() -> String {
    let dev = std::path::Path::new("/dev/fuse");
    let usable = {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(dev.as_os_str().as_bytes()).unwrap_or_default();
        // SAFETY: a NUL-terminated path, alive for the call.
        unsafe { libc::access(path.as_ptr(), libc::R_OK | libc::W_OK) == 0 }
    };
    let helper = [
        "/usr/bin/fusermount3",
        "/bin/fusermount3",
        "/usr/local/bin/fusermount3",
    ]
    .iter()
    .any(|p| std::path::Path::new(p).exists());
    fuse_text(dev.exists(), usable, helper)
}

#[cfg(any(target_os = "linux", test))]
fn fuse_text(exists: bool, usable: bool, helper: bool) -> String {
    match (exists, usable, helper) {
        (false, _, _) => "not available (no /dev/fuse)".into(),
        (true, false, _) => "/dev/fuse is there but not usable by this user".into(),
        (true, true, false) => "available, but fusermount3 was not found".into(),
        (true, true, true) => "available".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_distribution_is_named_with_its_version_once() {
        let fedora = "NAME=\"Fedora Linux\"\nVERSION_ID=43\nPRETTY_NAME=\"Fedora Linux 43 (KDE Plasma Desktop Edition)\"\n";
        assert_eq!(
            os_release(fedora),
            "Fedora Linux 43 (KDE Plasma Desktop Edition)"
        );
        let arch = "NAME=\"Arch Linux\"\nPRETTY_NAME=\"Arch Linux\"\nID=arch\n";
        assert_eq!(os_release(arch), "Arch Linux");
        let debian = "PRETTY_NAME='Debian GNU/Linux trixie/sid'\nVERSION_ID=\"13\"\n";
        assert_eq!(os_release(debian), "Debian GNU/Linux trixie/sid (13)");
        assert_eq!(os_release(""), "Linux");
    }

    #[test]
    fn windows_is_named_by_its_build_not_its_product_name() {
        let eleven = WindowsVersion {
            build: "26100".into(),
            revision: Some(2605),
            display: "24H2".into(),
            edition: "Professional".into(),
        };
        assert_eq!(
            windows_name(&eleven),
            "Windows 11 Professional 24H2 (build 26100.2605)"
        );
        let ten = WindowsVersion {
            build: "19045".into(),
            revision: None,
            display: "22H2".into(),
            edition: "Core".into(),
        };
        assert_eq!(windows_name(&ten), "Windows 10 Core 22H2 (build 19045)");
        let unread = WindowsVersion {
            build: String::new(),
            revision: None,
            display: String::new(),
            edition: String::new(),
        };
        assert_eq!(windows_name(&unread), "Windows");
    }

    #[test]
    fn every_channel_is_told_apart() {
        let on = |os, bundle| Install {
            os,
            bundle,
            ..Install::default()
        };
        assert_eq!(
            channel(&on("windows", Some(BundleType::Nsis))),
            "Windows installer (.exe)"
        );
        assert_eq!(
            channel(&on("windows", Some(BundleType::Msi))),
            "Windows installer (.msi)"
        );
        assert_eq!(
            channel(&Install {
                msix: true,
                ..on("windows", Some(BundleType::Msi))
            }),
            "Microsoft Store (MSIX)"
        );
        assert_eq!(
            channel(&Install {
                scoop: true,
                ..on("windows", None)
            }),
            "Scoop"
        );
        assert_eq!(channel(&on("linux", Some(BundleType::Deb))), ".deb");
        assert_eq!(channel(&on("linux", Some(BundleType::Rpm))), ".rpm");
        assert_eq!(
            channel(&Install {
                appimage: true,
                ..on("linux", Some(BundleType::AppImage))
            }),
            "AppImage"
        );
        assert_eq!(
            channel(&on("linux", Some(BundleType::AppImage))),
            "AppImage, unpacked"
        );
        // The Snap and skykeep-bin are the release's .deb, repackaged: told by what holds them.
        assert_eq!(
            channel(&Install {
                snap: true,
                ..on("linux", Some(BundleType::Deb))
            }),
            "Snap"
        );
        assert_eq!(
            channel(&Install {
                pacman: Some("skykeep-bin-0.1.58-1".into()),
                ..on("linux", Some(BundleType::Deb))
            }),
            "AUR or a PKGBUILD (skykeep-bin-0.1.58-1)"
        );
        assert_eq!(
            channel(&Install {
                flatpak: true,
                ..on("linux", None)
            }),
            "Flatpak"
        );
        assert_eq!(
            channel(&Install {
                copr: true,
                ..on("linux", None)
            }),
            "Fedora COPR"
        );
        assert_eq!(channel(&on("linux", None)), "built from source");
        assert_eq!(
            channel(&Install {
                debug: true,
                ..on("linux", Some(BundleType::Deb))
            }),
            "a development build"
        );
    }

    #[test]
    fn pacmans_database_names_the_package_and_nothing_like_it() {
        let db = tempfile::tempdir().unwrap();
        std::fs::create_dir(db.path().join("skykeep-helper-1.0-1")).unwrap();
        std::fs::create_dir(db.path().join("glibc-2.42-1")).unwrap();
        assert_eq!(pacman_package(db.path()), None);
        std::fs::create_dir(db.path().join("skykeep-git-0.1.58.r3.gabc-1")).unwrap();
        assert_eq!(
            pacman_package(db.path()).as_deref(),
            Some("skykeep-git-0.1.58.r3.gabc-1")
        );
        assert_eq!(pacman_package(&db.path().join("missing")), None);
    }

    #[test]
    fn the_desktop_and_session_are_said_even_when_unset() {
        assert_eq!(desktop("KDE", "wayland", false), "KDE (Wayland)");
        assert_eq!(desktop("GNOME", "x11", false), "GNOME (X11)");
        assert_eq!(desktop("Hyprland", "", true), "Hyprland (Wayland)");
        assert_eq!(desktop("", "", false), "unknown (session type unknown)");
    }

    #[test]
    fn fuse_says_what_is_missing() {
        assert_eq!(fuse_text(true, true, true), "available");
        assert_eq!(
            fuse_text(false, false, true),
            "not available (no /dev/fuse)"
        );
        assert_eq!(
            fuse_text(true, false, true),
            "/dev/fuse is there but not usable by this user"
        );
        assert_eq!(
            fuse_text(true, true, false),
            "available, but fusermount3 was not found"
        );
    }

    /// The keyring and FUSE asked of the computer running the tests: an answer every time,
    /// with or without a session bus (CI's containers have none).
    #[cfg(target_os = "linux")]
    #[test]
    fn the_keyring_and_fuse_always_answer() {
        let keyring = tauri::async_runtime::block_on(keyring());
        let fuse = fuse();
        println!(
            "Keyring: {keyring}\nFUSE: {fuse}\nSystem: {}\nWeb view: {}",
            system(),
            web_view()
        );
        assert!(!keyring.is_empty() && !fuse.is_empty());
    }
}
