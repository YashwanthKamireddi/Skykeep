//! Theme files: the folder Skykeep reads them from, read, and shown in the file manager.
//!
//! A theme is a small JSON file of colours and font names (docs/theming.md), made by anyone,
//! or written by a tool such as Matugen, pywal or a desktop shell. It is data only: the page
//! reads it (src/lib/themes.ts), checks every value, and draws it through Skykeep's own
//! design, keeping text readable whatever it says. Nothing in it is run, and nothing is
//! fetched. The folder is `skykeep/themes` in the system's config folder: `~/.config` on
//! Linux, `%APPDATA%` on Windows.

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

fn folder(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path()
        .config_dir()
        .ok()
        .map(|c| c.join("skykeep").join("themes"))
}

/// Every theme file in `dir`, by name: `.json` files only, the first `MOST_FILES` by name, each
/// no larger than `LARGEST`. A folder that isn't there has none.
fn read_folder(dir: &Path) -> Vec<ThemeFile> {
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
    paths
        .into_iter()
        .take(MOST_FILES)
        .filter_map(|p| {
            let meta = std::fs::metadata(&p).ok()?;
            if !meta.is_file() || meta.len() > LARGEST {
                return None;
            }
            Some(ThemeFile {
                file: p.file_stem()?.to_string_lossy().into_owned(),
                text: std::fs::read_to_string(&p).ok()?,
            })
        })
        .collect()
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
