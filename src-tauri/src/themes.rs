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
/// page asks this every two seconds while a theme is chosen, and reads the files again only
/// when it changes, so an idle window costs one directory listing, not every file's text.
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
