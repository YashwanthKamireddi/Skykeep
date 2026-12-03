//! Theme files: the folder Skykeep reads them from, read, and shown in the file manager.
//!
//! A theme is a small JSON file of colours and font names (docs/theming.md), made by anyone,
//! or written by a tool such as Matugen, pywal or a desktop shell. It is data only: the page
//! reads it (src/lib/themes.ts), checks every value, and draws it through Skykeep's own
//! design, keeping text readable whatever it says. Nothing in it is run, and nothing is
//! fetched. Where the folder is depends on how Skykeep is installed ([`themes_dir`]).

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::Manager;

/// No more files than this are read, and none larger: a folder of anything else, or one huge
/// file, never slows a window down.
const MOST_FILES: usize = 64;
const LARGEST: u64 = 64 * 1024;

/// One theme file as found: its name (the file's, without `.json`) and its text, unread.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ThemeFile {
    pub file: String,
    pub text: String,
}

/// Where themes live, the folder Themes Folder opens and tools such as Matugen, pywal or a
/// desktop shell write to. Worked out by [`themes_dir`] from what the system says.
fn folder(app: &tauri::AppHandle) -> Option<PathBuf> {
    themes_dir(&Place {
        windows: cfg!(windows),
        flatpak: std::env::var_os("FLATPAK_ID").is_some(),
        home: std::env::var_os("HOME").map(PathBuf::from),
        config: app.path().config_dir().ok(),
        documents: app.path().document_dir().ok(),
    })
}

/// What the system says about where this copy runs.
struct Place {
    windows: bool,
    flatpak: bool,
    home: Option<PathBuf>,
    config: Option<PathBuf>,
    documents: Option<PathBuf>,
}

/// The themes folder for each way Skykeep is installed:
/// - Windows: `Documents\Skykeep\Themes`, for every installer. The Store package's writes to
///   `%APPDATA%` are redirected into a private copy, so the folder Skykeep made there and the
///   one Explorer opened would not be the same; Documents is never redirected.
/// - Flatpak: the host's `~/.config/skykeep/themes`, which the manifest grants (and only that
///   folder), where tools on the host write; the sandbox's own config folder is private.
/// - Everywhere else on Linux: `$XDG_CONFIG_HOME/skykeep/themes`, normally `~/.config`. In a
///   Snap that is the snap's own (`~/snap/skykeep/current/.config`): the `home` interface
///   doesn't reach hidden folders, and reaching `~/.config` needs a permission the Snap Store
///   reviews by hand. Themes Folder opens whichever this is, and docs/theming.md says so.
fn themes_dir(at: &Place) -> Option<PathBuf> {
    if at.windows {
        return at
            .documents
            .as_ref()
            .map(|d| d.join("Skykeep").join("Themes"));
    }
    if at.flatpak {
        return at
            .home
            .as_ref()
            .map(|h| h.join(".config").join("skykeep").join("themes"));
    }
    at.config.as_ref().map(|c| c.join("skykeep").join("themes"))
}

/// The theme files in `dir`, by name, without their text: `.json` files only, the first
/// `MOST_FILES` by name, each no larger than `LARGEST`. Names that differ only in case
/// (`Aurora.json`, `Aurora.JSON`) are one theme, the first by name. A folder that isn't there
/// has none.
fn found(dir: &Path) -> Vec<(String, PathBuf, std::fs::Metadata)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        })
        .collect();
    paths.sort();
    let mut seen = std::collections::HashSet::new();
    paths
        .into_iter()
        .filter_map(|p| {
            let meta = std::fs::metadata(&p).ok()?;
            if !meta.is_file() || meta.len() > LARGEST {
                return None;
            }
            let file = p.file_stem()?.to_string_lossy().into_owned();
            seen.insert(file.to_lowercase()).then_some((file, p, meta))
        })
        .take(MOST_FILES)
        .collect()
}

/// Every theme file in `dir`, read. Never more than `LARGEST` bytes of one, even if it grows
/// between being listed and being read; text that isn't UTF-8 is kept (its odd bytes replaced)
/// so the page can say the file can't be read, rather than the theme vanishing without a word.
fn read_folder(dir: &Path) -> Vec<ThemeFile> {
    use std::io::Read;
    found(dir)
        .into_iter()
        .filter_map(|(file, path, _)| {
            let mut bytes = Vec::new();
            std::fs::File::open(&path)
                .ok()?
                .take(LARGEST + 1)
                .read_to_end(&mut bytes)
                .ok()?;
            if bytes.len() as u64 > LARGEST {
                return None;
            }
            Some(ThemeFile {
                file,
                text: String::from_utf8_lossy(&bytes).into_owned(),
            })
        })
        .collect()
}

/// What the folder holds, cheaply: each theme's name, size and when it was last written. The
/// watcher ([`watch`]) tells the windows only when it changes, and a window asks it before
/// reading the files again, so a change it already has costs one listing, not every file's text.
fn stamp(dir: &Path) -> String {
    found(dir)
        .into_iter()
        .map(|(file, _, meta)| {
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            format!("{file}:{}:{modified}", meta.len())
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// The event every window hears when the themes folder changed: a theme added, removed or saved.
pub const CHANGED: &str = "quince://themes";

/// How long a burst of changes (an editor saving: truncate, write, rename) is let finish before
/// the folder is looked at; and how often it is looked at where it can't be watched.
#[cfg(any(target_os = "linux", windows))]
const SETTLE: std::time::Duration = std::time::Duration::from_millis(150);
const POLL: std::time::Duration = std::time::Duration::from_secs(2);

/// The themes folder watched for the whole app, on a thread of its own that sleeps until the
/// system says something in it changed (inotify on Linux, change notices on Windows). Every
/// window is told ([`CHANGED`]) and reads it then: before, each window asked every two seconds
/// while a theme was chosen. Where nothing can be watched, the folder's stamp is looked at
/// every two seconds here instead, once for every window.
pub fn watch(app: &tauri::AppHandle) {
    use tauri::Emitter;
    let Some(dir) = folder(app) else {
        return;
    };
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("themes-watch".into())
        .spawn(move || {
            watch_folder(&dir, || {
                let _ = app.emit(CHANGED, ());
            })
        });
}

/// Calls `tell` each time `dir`'s stamp changes, forever. Each round sets the watch up first and
/// only then looks, so a change made between a look and the next wait is never missed.
fn watch_folder(dir: &Path, tell: impl Fn()) {
    let mut last = stamp(dir);
    loop {
        let watching = changes::Watch::new(dir);
        let now = stamp(dir);
        if now != last {
            last = now;
            tell();
        }
        match watching {
            Ok(w) => {
                if w.wait().is_err() {
                    std::thread::sleep(POLL);
                }
            }
            Err(_) => std::thread::sleep(POLL),
        }
    }
}

/// Where to watch for `dir`: the folder itself, every name in it; or, while it isn't there yet,
/// the nearest folder above it that is, for the one name on the way down to it.
fn watched_place(dir: &Path) -> Option<(PathBuf, Option<std::ffi::OsString>)> {
    if dir.is_dir() {
        return Some((dir.to_path_buf(), None));
    }
    let mut child = dir;
    let mut at = dir.parent()?;
    while !at.is_dir() {
        child = at;
        at = at.parent()?;
    }
    Some((at.to_path_buf(), child.file_name().map(ToOwned::to_owned)))
}

/// Theme files in `dir` that are links (pywal's file linked in from `~/.cache/wal`): the folder
/// each one's file is in, and its name, so a save there is heard too.
#[cfg(target_os = "linux")]
fn linked(dir: &Path) -> Vec<(PathBuf, std::ffi::OsString)> {
    found(dir)
        .into_iter()
        .filter(|(_, path, _)| {
            path.symlink_metadata()
                .is_ok_and(|m| m.file_type().is_symlink())
        })
        .filter_map(|(_, path, _)| {
            let target = std::fs::canonicalize(path).ok()?;
            Some((
                target.parent()?.to_path_buf(),
                target.file_name()?.to_owned(),
            ))
        })
        .collect()
}

#[cfg(target_os = "linux")]
mod changes {
    use super::{linked, watched_place, SETTLE};
    use std::collections::HashMap;
    use std::ffi::{CString, OsString};
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    /// An inotify instance on the themes folder (or the folder above it, while it isn't there)
    /// and on the folders of the files it links to; each watch with the one name it is for, if any.
    pub struct Watch {
        fd: OwnedFd,
        only: HashMap<i32, Option<OsString>>,
    }

    const MASK: u32 = libc::IN_CREATE
        | libc::IN_DELETE
        | libc::IN_MODIFY
        | libc::IN_CLOSE_WRITE
        | libc::IN_MOVED_FROM
        | libc::IN_MOVED_TO
        | libc::IN_ATTRIB
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF
        | libc::IN_ONLYDIR;

    impl Watch {
        pub fn new(dir: &Path) -> io::Result<Watch> {
            let (place, name) = watched_place(dir).ok_or(io::ErrorKind::NotFound)?;
            // SAFETY: no pointers; the descriptor it returns is owned below.
            let raw = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
            if raw < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `raw` is a new descriptor of ours, closed once, when the Watch is dropped.
            let fd = unsafe { OwnedFd::from_raw_fd(raw) };
            let mut w = Watch {
                fd,
                only: HashMap::new(),
            };
            let links = if name.is_none() {
                linked(dir)
            } else {
                Vec::new()
            };
            w.add(&place, name)?;
            for (folder, file) in links {
                // A link whose folder can't be watched is only missed, never the end of the rest.
                let _ = w.add(&folder, Some(file));
            }
            Ok(w)
        }

        fn add(&mut self, folder: &Path, name: Option<OsString>) -> io::Result<()> {
            let path = CString::new(folder.as_os_str().as_bytes()).map_err(io::Error::other)?;
            // SAFETY: a NUL-terminated path alive for the call, on our own inotify descriptor.
            let wd = unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), path.as_ptr(), MASK) };
            if wd < 0 {
                return Err(io::Error::last_os_error());
            }
            // Two links into one folder: that folder for any of their names.
            let was = self.only.insert(wd, name.clone());
            if was.is_some() && was != Some(name) {
                self.only.insert(wd, None);
            }
            Ok(())
        }

        /// Sleeps until something this watch is for changes, then until the burst is over.
        pub fn wait(&self) -> io::Result<()> {
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                let n = self.read(&mut buf)?;
                if self.heard(&buf[..n]) {
                    break;
                }
            }
            // The rest of the burst, for no more than a few seconds of a folder never quiet.
            for _ in 0..20 {
                let mut poll = libc::pollfd {
                    fd: self.fd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one pollfd of ours, for the length said.
                let ready = unsafe { libc::poll(&mut poll, 1, SETTLE.as_millis() as i32) };
                if ready <= 0 {
                    break;
                }
                self.read(&mut buf)?;
            }
            Ok(())
        }

        fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
            loop {
                // SAFETY: the buffer is ours and as long as said; blocks until events come.
                let n =
                    unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
                if n >= 0 {
                    return Ok(n as usize);
                }
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            }
        }

        /// Whether any event in `events` is one this watch is for.
        fn heard(&self, events: &[u8]) -> bool {
            const HEAD: usize = std::mem::size_of::<libc::inotify_event>();
            let mut at = 0;
            while at + HEAD <= events.len() {
                // SAFETY: the kernel wrote whole events; read unaligned, the header in bounds.
                let e: libc::inotify_event =
                    unsafe { std::ptr::read_unaligned(events[at..].as_ptr().cast()) };
                let len = e.len as usize;
                let name = events.get(at + HEAD..at + HEAD + len).unwrap_or(&[]);
                let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
                at += HEAD + len;
                // Too much at once, or a watched folder gone or moved: everything is looked at again.
                if e.mask
                    & (libc::IN_Q_OVERFLOW
                        | libc::IN_IGNORED
                        | libc::IN_DELETE_SELF
                        | libc::IN_MOVE_SELF)
                    != 0
                {
                    return true;
                }
                match self.only.get(&e.wd) {
                    Some(None) => return true,
                    Some(Some(only)) if only.as_bytes() == name => return true,
                    _ => {}
                }
            }
            false
        }
    }
}

#[cfg(windows)]
mod changes {
    use super::{watched_place, SETTLE};
    use std::ffi::OsString;
    use std::io;
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::*;

    /// Windows' change notices on the themes folder (or the folder above it, while it isn't there).
    pub struct Watch {
        dir: HANDLE,
        only: Option<OsString>,
    }

    impl Drop for Watch {
        fn drop(&mut self) {
            // SAFETY: our own handle, closed once.
            let _ = unsafe { CloseHandle(self.dir) };
        }
    }

    impl Watch {
        pub fn new(dir: &Path) -> io::Result<Watch> {
            let (place, only) = watched_place(dir).ok_or(io::ErrorKind::NotFound)?;
            let path = windows::core::HSTRING::from(place.as_os_str());
            // SAFETY: a path string alive for the call; the handle is closed when dropped.
            let dir = unsafe {
                CreateFileW(
                    &path,
                    FILE_LIST_DIRECTORY.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS,
                    None,
                )
            }
            .map_err(io::Error::other)?;
            Ok(Watch { dir, only })
        }

        /// Sleeps until something this watch is for changes, then until the burst is over.
        pub fn wait(&self) -> io::Result<()> {
            let mut buf = vec![0u32; 4 * 1024];
            loop {
                let mut got = 0u32;
                // SAFETY: the buffer is ours and as long as said; the call waits for changes.
                unsafe {
                    ReadDirectoryChangesW(
                        self.dir,
                        buf.as_mut_ptr().cast(),
                        (buf.len() * 4) as u32,
                        false,
                        FILE_NOTIFY_CHANGE_FILE_NAME
                            | FILE_NOTIFY_CHANGE_DIR_NAME
                            | FILE_NOTIFY_CHANGE_LAST_WRITE
                            | FILE_NOTIFY_CHANGE_SIZE,
                        Some(&mut got),
                        None,
                        None,
                    )
                }
                .map_err(io::Error::other)?;
                if got == 0 || self.heard(&buf, got as usize) {
                    break;
                }
            }
            std::thread::sleep(SETTLE);
            Ok(())
        }

        /// Whether any notice in the first `got` bytes is one this watch is for.
        fn heard(&self, buf: &[u32], got: usize) -> bool {
            let Some(only) = &self.only else {
                return true;
            };
            let bytes = buf.as_ptr().cast::<u8>();
            let mut at = 0usize;
            while at < got {
                // SAFETY: Windows wrote a chain of FILE_NOTIFY_INFORMATION within `got` bytes.
                let info = unsafe { &*bytes.add(at).cast::<FILE_NOTIFY_INFORMATION>() };
                let len = info.FileNameLength as usize / 2;
                // SAFETY: the name follows the header, `len` UTF-16 units long.
                let name = unsafe { std::slice::from_raw_parts(info.FileName.as_ptr(), len) };
                if OsString::from_wide(name).eq_ignore_ascii_case(only) {
                    return true;
                }
                if info.NextEntryOffset == 0 {
                    break;
                }
                at += info.NextEntryOffset as usize;
            }
            false
        }
    }
}

/// Elsewhere nothing is watched: the folder's stamp is looked at every [`POLL`](super::POLL).
#[cfg(not(any(target_os = "linux", windows)))]
mod changes {
    pub struct Watch;
    impl Watch {
        pub fn new(_: &std::path::Path) -> std::io::Result<Watch> {
            Err(std::io::ErrorKind::Unsupported.into())
        }
        pub fn wait(&self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::Unsupported.into())
        }
    }
}

/// The theme files there are now.
#[tauri::command]
pub async fn themes_read(app: tauri::AppHandle) -> Vec<ThemeFile> {
    let Some(dir) = folder(&app) else {
        return Vec::new();
    };
    tauri::async_runtime::spawn_blocking(move || read_folder(&dir))
        .await
        .unwrap_or_default()
}

/// The themes folder's stamp ([`stamp`]): changes whenever a theme is added, removed or saved.
#[tauri::command]
pub async fn themes_stamp(app: tauri::AppHandle) -> String {
    let Some(dir) = folder(&app) else {
        return String::new();
    };
    tauri::async_runtime::spawn_blocking(move || stamp(&dir))
        .await
        .unwrap_or_default()
}

/// The themes folder, made if it isn't there yet, opened in the file manager.
#[tauri::command]
pub async fn themes_open(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = folder(&app).ok_or("There's no config folder to keep themes in.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("skykeep-themes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// JSON files are read by name, in order; anything else, and anything too large, is not.
    #[test]
    fn only_theme_files_are_read() {
        let dir = scratch("only");
        std::fs::write(dir.join("dusk.json"), r#"{"schema":1}"#).unwrap();
        std::fs::write(dir.join("Aurora.JSON"), "{}").unwrap();
        std::fs::write(dir.join("notes.txt"), "not a theme").unwrap();
        std::fs::write(dir.join("huge.json"), vec![b' '; (LARGEST + 1) as usize]).unwrap();
        std::fs::create_dir(dir.join("folder.json")).unwrap();
        let found = read_folder(&dir);
        let names: Vec<_> = found.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(names, ["Aurora", "dusk"]);
        assert_eq!(found[1].text, r#"{"schema":1}"#);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Each install's folder: Documents on Windows (never redirected under the Store package),
    /// the host's ~/.config in a Flatpak, the config folder elsewhere (a Snap's own).
    #[test]
    fn each_install_has_its_themes_folder() {
        let at = |windows, flatpak| Place {
            windows,
            flatpak,
            home: Some(PathBuf::from("/home/a")),
            config: Some(PathBuf::from(if flatpak {
                "/home/a/.var/app/x/config"
            } else {
                "/home/a/.config"
            })),
            documents: Some(PathBuf::from("C:/Users/a/Documents")),
        };
        assert_eq!(
            themes_dir(&at(true, false)),
            Some(PathBuf::from("C:/Users/a/Documents/Skykeep/Themes"))
        );
        assert_eq!(
            themes_dir(&at(false, true)),
            Some(PathBuf::from("/home/a/.config/skykeep/themes"))
        );
        assert_eq!(
            themes_dir(&at(false, false)),
            Some(PathBuf::from("/home/a/.config/skykeep/themes"))
        );
        let snap = Place {
            config: Some(PathBuf::from("/home/a/snap/skykeep/12/.config")),
            ..at(false, false)
        };
        assert_eq!(
            themes_dir(&snap),
            Some(PathBuf::from(
                "/home/a/snap/skykeep/12/.config/skykeep/themes"
            ))
        );
        assert_eq!(
            themes_dir(&Place {
                documents: None,
                ..at(true, false)
            }),
            None
        );
    }

    /// Names differing only in case are one theme; text that isn't UTF-8 is still listed; the
    /// stamp changes when a file is saved and not otherwise.
    #[test]
    fn names_text_and_stamps() {
        let dir = scratch("names");
        std::fs::write(dir.join("Aurora.JSON"), "{}").unwrap();
        std::fs::write(dir.join("aurora.json"), "{}").unwrap();
        std::fs::write(dir.join("latin1.json"), [b'{', 0xe9, b'}']).unwrap();
        let read = read_folder(&dir);
        let names: Vec<_> = read.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(names, ["Aurora", "latin1"]);
        assert!(read[1].text.contains('\u{fffd}'));
        let before = stamp(&dir);
        assert_eq!(before, stamp(&dir));
        std::fs::write(dir.join("latin1.json"), "{\"schema\":1}").unwrap();
        assert_ne!(before, stamp(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The folder watched: a theme saved is heard, in a folder made after the watch began
    /// too, and so is a save to the file a theme links to (pywal's, in ~/.cache/wal); nothing
    /// is said while nothing changes.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_folder_is_watched_not_polled() {
        use std::sync::mpsc;
        use std::time::Duration;
        let root = scratch("watched");
        let dir = root.join("config").join("skykeep").join("themes");
        let wal = root.join("wal");
        std::fs::create_dir_all(&wal).unwrap();
        std::fs::write(wal.join("skykeep.json"), "{}").unwrap();
        let (tx, rx) = mpsc::channel();
        let watched = dir.clone();
        std::thread::spawn(move || watch_folder(&watched, move || tx.send(()).unwrap()));
        let heard = |what: &str| {
            assert!(
                rx.recv_timeout(Duration::from_secs(5)).is_ok(),
                "{what} heard"
            );
            // One burst, one word: nothing more follows it.
            assert!(
                rx.recv_timeout(Duration::from_millis(600)).is_err(),
                "{what} said once"
            );
        };
        std::thread::sleep(Duration::from_millis(200));
        assert!(rx.try_recv().is_err(), "nothing said while nothing changes");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("dusk.json"), r#"{"schema":1}"#).unwrap();
        heard("a theme saved in a folder made after the watch began");
        std::fs::write(dir.join("dusk.json"), r#"{"schema":1,"name":"Dusk"}"#).unwrap();
        heard("the theme saved again");
        std::os::unix::fs::symlink(wal.join("skykeep.json"), dir.join("pywal.json")).unwrap();
        heard("a linked theme added");
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(wal.join("skykeep.json"), r#"{"schema":1,"name":"pywal"}"#).unwrap();
        heard("the linked file saved where it lives");
        std::fs::write(root.join("config").join("other.conf"), "x").unwrap();
        assert!(
            rx.recv_timeout(Duration::from_millis(800)).is_err(),
            "a change beside the folder is not a change in it"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// No more than MOST_FILES are read, and a missing folder has none.
    #[test]
    fn a_crowded_or_missing_folder_is_bounded() {
        let dir = scratch("crowded");
        for i in 0..(MOST_FILES + 10) {
            std::fs::write(dir.join(format!("t{i:03}.json")), "{}").unwrap();
        }
        assert_eq!(read_folder(&dir).len(), MOST_FILES);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(read_folder(&dir).is_empty());
    }
}
