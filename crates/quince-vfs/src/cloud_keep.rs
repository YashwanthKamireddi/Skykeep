//! All of iCloud Drive kept on this PC (keeping.rs): every file under the folder brought down
//! through Windows' own hydration, so each is a plain file on the disk, and brought down again
//! when it changes at Apple.
//!
//! Nothing is pinned for it: "Always keep on this device" stays the person's own mark in File
//! Explorer, and "Free up space" on a file is kept to. While it is on, the guard that gives files
//! back when the disk runs low (room.rs) gives none back; a pass leaves that room itself.

use crate::keeping::{Held, Holds};
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const UNPINNED: u32 = 0x0010_0000;
/// FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: some or all of the bytes are not here.
const NOT_ALL_HERE: u32 = 0x0040_0000;

pub(crate) struct AllHere {
    pub filler: crate::cloud::Filler,
    pub root: PathBuf,
    pub on: Arc<AtomicBool>,
}

impl Holds for AllHere {
    type File = PathBuf;

    /// Every file in every folder. One no program has opened yet reads as empty to Skykeep, and
    /// how Windows marks one differs with how it was made: so a folder that reads as empty is
    /// filled from what Apple has in it before it is believed. Believed at once, all of it was
    /// "kept" with nothing there.
    fn list(&self) -> (Vec<Held<PathBuf>>, bool) {
        let (mut files, mut whole) = (Vec::new(), true);
        let mut folders = vec![self.root.clone()];
        while let Some(folder) = folders.pop() {
            if !self.on.load(Ordering::SeqCst) {
                return (Vec::new(), true);
            }
            let is_root = folder == self.root;
            let mut found = entries_of(&folder);
            if is_root || found.as_ref().is_ok_and(Vec::is_empty) {
                if let Err(e) = self.filler.fill(&folder, is_root) {
                    crate::note_about(
                        &format!("a folder to keep on this PC: {e}"),
                        &folder.display().to_string(),
                    );
                    whole = false;
                }
                found = entries_of(&folder);
            }
            let Ok(found) = found else {
                whole = false;
                continue;
            };
            for (path, meta) in found {
                let attrs = meta.file_attributes();
                if meta.is_dir() {
                    folders.push(path);
                } else if meta.is_file() && attrs & UNPINNED == 0 {
                    files.push(Held {
                        file: path,
                        size: meta.len(),
                        here: attrs & NOT_ALL_HERE == 0,
                    });
                }
            }
        }
        (files, whole)
    }

    fn wanted(&self, file: &PathBuf) -> bool {
        self.on.load(Ordering::SeqCst)
            && std::fs::symlink_metadata(file).is_ok_and(|m| m.file_attributes() & UNPINNED == 0)
    }

    fn fetch(&self, file: &PathBuf) -> Result<(), String> {
        crate::cloud_local::hydrate(file).map_err(|e| e.to_string())
    }

    fn space(&self) -> Option<(u64, u64)> {
        crate::room::space(&self.root)
    }
}

/// What is in `folder`, all of it or an error.
fn entries_of(folder: &std::path::Path) -> std::io::Result<Vec<(PathBuf, std::fs::Metadata)>> {
    std::fs::read_dir(folder)?
        .map(|entry| entry.and_then(|e| Ok((e.path(), e.metadata()?))))
        .collect()
}
