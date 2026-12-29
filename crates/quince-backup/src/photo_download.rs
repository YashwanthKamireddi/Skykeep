//! An album, or the whole library, saved into a folder the person chose: every photo and video
//! as its original, as Photos' Export Unmodified Originals saves them, at any size.
//!
//! - **Where it goes.** A folder named for the album ("Goa"), or for the library ("iCloud
//!   Photos") with a folder for each year and month inside, as the backup lays them out: a
//!   hundred thousand photos are never one folder no file manager can open. The name is made
//!   one plain name before it touches a path, and every file is checked to sit in its folder.
//! - **What is there already stays.** A file under the photo's name that is the size Apple
//!   gives is taken as that photo's, not fetched again; nothing is ever written over, and a
//!   different file under the same name leaves it be and gets the next number ("IMG_1 2.HEIC").
//!   So downloading the same album into the same place again only fetches what is new.
//! - **Resumable.** What was asked for and where it went is kept in a small journal until it
//!   finishes cleanly; Resume — after Cancel, a lost connection, a full disk or a restart —
//!   goes on in the same folder, and what is already there is skipped as above.
//! - **Bounded.** The library is read a page at a time and each page's download links looked
//!   up together, three files fetched at once (the backup's own copying, `backup::copy_photos`):
//!   the memory of a page however large the library, and Apple asked politely.
//! - **What is left out.** Recently Deleted, and the Hidden album: a folder on disk has no lock.
//!
//! The window hears it as it hears a Drive folder's download (`folder_download::DOWNLOAD`): the
//! count and bytes once known, then each photo as it lands.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::backup::{copy_photos, month_of, Dest, Names, Outcome, Service};
use crate::folder_download::{free_space, DownloadEvent, DownloadReport, Emit, Stop};
use quince_core::backup::PHOTOS;
use quince_core::photos::Photo;
use quince_sync::library_lock::LibraryLock;

/// Photos taken per round, looked up together (as the backup's rounds).
const ROUND: usize = 50;
/// Tries for one photo whose download link Apple refused (they expire), each with fresh links.
const TRIES: u8 = 2;
/// How many failures are named one by one; past this they are counted.
const NAMED_FAILURES: usize = 200;
/// Room kept free on the disk beyond what a round needs.
const MARGIN: u64 = 64 << 20;

/// The library's folder, when the whole library is downloaded.
pub const LIBRARY_FOLDER: &str = "iCloud Photos";

/// One download asked for.
pub struct Request<'a> {
    pub batch: &'a str,
    /// The album's name, or [`LIBRARY_FOLDER`]: what the folder is called.
    pub title: &'a str,
    /// The album, or `None` for the whole library.
    pub album: Option<&'a str>,
    /// The folder chosen: the download's own folder is made inside it.
    pub into: &'a Path,
    pub journal: Option<&'a Journal>,
}

/// Downloads of Photos not yet finished cleanly, one small file each in Skykeep's data folder.
pub struct Journal {
    dir: PathBuf,
}

/// An unfinished download, as the journal keeps it.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub key: String,
    pub title: String,
    pub album: Option<String>,
    /// The folder that was chosen.
    pub into: PathBuf,
    /// The download's own folder inside it.
    pub folder: PathBuf,
    pub started_at: i64,
}

impl Journal {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// What a download is known by: the album, or the library. The same again is the same
    /// download, and goes on where that one was.
    pub fn key(album: Option<&str>) -> String {
        use sha2::Digest;
        let what = album.map_or_else(|| "library".to_string(), |a| format!("album:{a}"));
        let digest = sha2::Sha256::digest(what.as_bytes());
        digest[..16].iter().map(|b| format!("{b:02x}")).collect()
    }

    fn file(&self, key: &str) -> Option<PathBuf> {
        (key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| self.dir.join(format!("{key}.json")))
    }

    pub fn load(&self, key: &str) -> Option<Record> {
        let text = std::fs::read(self.file(key)?).ok()?;
        serde_json::from_slice::<Record>(&text)
            .ok()
            .filter(|r| r.key == key)
    }

    /// Kept whole or not at all: written beside itself and moved into place.
    pub fn save(&self, record: &Record) -> std::io::Result<()> {
        let file = self
            .file(&record.key)
            .ok_or_else(|| std::io::Error::other("not a download's key"))?;
        std::fs::create_dir_all(&self.dir)?;
        let fresh = file.with_extension("json.new");
        std::fs::write(
            &fresh,
            serde_json::to_vec(record).map_err(std::io::Error::other)?,
        )?;
        quince_core::files::rename(&fresh, &file)
    }

    pub fn forget(&self, key: &str) {
        if let Some(file) = self.file(key) {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Every download not yet finished, oldest first.
    pub fn unfinished(&self) -> Vec<Record> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut records: Vec<Record> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                self.load(name.strip_suffix(".json")?)
            })
            .collect();
        records.sort_by_key(|r| r.started_at);
        records
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The download's own folder in `into`: made, or the one there already — a real folder, never
/// a link to somewhere else.
fn own_folder(into: &Path, name: &str) -> Result<PathBuf, String> {
    let path = into.join(name);
    if !crate::saving::directly_in(into, &path) {
        return Err("That name can\u{2019}t be saved here.".into());
    }
    match std::fs::create_dir(&path) {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && !m.is_symlink()) {
                Ok(path)
            } else {
                Err(format!(
                    "Something else is already called \u{201c}{name}\u{201d} in that folder."
                ))
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Download an album or the library into `request.into` (see the module's description).
pub async fn run(
    library: &LibraryLock,
    service: &Service,
    request: Request<'_>,
    emit: Emit,
    stop: &Stop,
) -> Result<DownloadReport, String> {
    let key = Journal::key(request.album);
    let top = crate::names::file_name(request.title, "Photos");
    let into = request.into.to_path_buf();
    let folder = {
        let (into, top) = (into.clone(), top.clone());
        tokio::task::spawn_blocking(move || own_folder(&into, &top))
            .await
            .map_err(|e| e.to_string())??
    };
    if let Some(journal) = request.journal {
        let started_at = journal.load(&key).map_or_else(now, |r| r.started_at);
        journal
            .save(&Record {
                key: key.clone(),
                title: request.title.to_string(),
                album: request.album.map(str::to_string),
                into: into.clone(),
                folder: folder.clone(),
                started_at,
            })
            .map_err(|e| e.to_string())?;
    }
    let event = |id: String, name: &str, within: &str, sent: u64, total: u64, state, error| {
        emit(DownloadEvent {
            id,
            batch: request.batch.to_string(),
            name: name.to_string(),
            within: within.to_string(),
            sent,
            total,
            state,
            folder: false,
            error,
        });
    };

    let (count, bytes) = library
        .read(|l| l.download_count(request.album))
        .await
        .map_err(|e| e.to_string())?;
    let as_u64 = |n: i64| u64::try_from(n).unwrap_or(0);
    event(
        format!("{}:planned", request.batch),
        &top,
        "",
        as_u64(count),
        as_u64(bytes),
        "planned",
        None,
    );

    let mut report = DownloadReport {
        key: key.clone(),
        saved: vec![folder.to_string_lossy().into_owned()],
        ..DownloadReport::default()
    };
    let mut failed = 0usize;
    let mut fail = |report: &mut DownloadReport, photo: &Photo, within: &str, why: &str| {
        failed += 1;
        let name = photo.filename.clone().unwrap_or_else(|| photo.id.clone());
        event(
            format!("{}:{}", request.batch, photo.id),
            &name,
            within,
            0,
            0,
            "failed",
            Some(why.to_string()),
        );
        if report.failed.len() < NAMED_FAILURES {
            report.failed.push(format!("{within}/{name}: {why}"));
        } else {
            report.more_failed += 1;
        }
    };

    // Names in the download's folders: none claimed yet, what is on disk read as each folder
    // is first written to, so a photo finds its own file there.
    let taken = Arc::new(Mutex::new(Names::new(HashSet::new())));
    let mut after: Option<(i64, String)> = None;
    // Photos whose links Apple refused, asked for again with the next round's fresh ones.
    let mut again: Vec<(Photo, u8)> = Vec::new();
    loop {
        if stop.stopped() {
            report.cancelled = true;
            break;
        }
        let page = library
            .read(|l| {
                l.download_page(
                    request.album,
                    after.as_ref().map(|(t, id)| (*t, id.as_str())),
                    ROUND,
                )
            })
            .await
            .map_err(|e| e.to_string())?;
        if let Some(last) = page.last() {
            after = Some((last.taken_at, last.id.clone()));
        }
        let mut round: Vec<(Photo, u8)> = std::mem::take(&mut again);
        round.extend(page.into_iter().map(|p| (p, 0)));
        if round.is_empty() {
            break;
        }
        // Room for the round, and some over: a full disk stops it before a file is cut short.
        let need: u64 = round
            .iter()
            .map(|(p, _)| as_u64(p.size.unwrap_or(0)))
            .sum::<u64>()
            + MARGIN;
        let room = {
            let into = into.clone();
            tokio::task::spawn_blocking(move || free_space(&into))
                .await
                .ok()
                .flatten()
        };
        if room.is_some_and(|room| room < need) {
            report.problem = Some(
                "There isn\u{2019}t enough space left on the disk. Free up some space, then resume."
                    .into(),
            );
            break;
        }
        let tries: std::collections::HashMap<String, u8> =
            round.iter().map(|(p, n)| (p.id.clone(), *n)).collect();
        let photos: std::collections::HashMap<String, Photo> = round
            .iter()
            .map(|(p, _)| (p.id.clone(), p.clone()))
            .collect();
        let ids: Vec<String> = round.iter().map(|(p, _)| p.id.clone()).collect();
        let places = library
            .read(|l| {
                ids.iter()
                    .map(|id| l.shared_library_of(id))
                    .collect::<quince_core::Result<Vec<_>>>()
            })
            .await
            .map_err(|e| e.to_string())?;
        let dests = {
            let mut out = Vec::with_capacity(round.len());
            for ((photo, _), place) in round.into_iter().zip(places) {
                let place = place.map(|s| (s.zone, s.database, s.owner));
                let dir = if request.album.is_some() {
                    top.clone()
                } else {
                    format!("{top}/{}", month_of(photo.taken_at))
                };
                let item = photo.id.clone();
                out.push((
                    photo,
                    Dest {
                        place,
                        dir,
                        source: PHOTOS,
                        item,
                    },
                ));
            }
            out
        };
        let within = |photo: &Photo| {
            if request.album.is_some() {
                top.clone()
            } else {
                format!("{top}/{}", month_of(photo.taken_at))
            }
        };
        // Each photo told as it lands, not when its round ends: a Cancel in the middle of a
        // round still counts what arrived.
        let landed = |id: &str, outcome: &Outcome| {
            let (Outcome::Copied(files), Some(photo)) = (outcome, photos.get(id)) else {
                return;
            };
            let size = files.iter().map(|f| as_u64(f.size)).sum();
            let name = files
                .first()
                .and_then(|f| f.path.rsplit('/').next())
                .unwrap_or_default()
                .to_string();
            event(
                format!("{}:{}", request.batch, photo.id),
                &name,
                &within(photo),
                size,
                size,
                "done",
                None,
            );
        };
        let outcomes = match stop
            .guard(copy_photos(service, &into, dests, &taken, &landed))
            .await
        {
            None => {
                report.cancelled = true;
                break;
            }
            Some(Err(problem)) => {
                report.problem = Some(problem);
                break;
            }
            Some(Ok(outcomes)) => outcomes,
        };
        for (id, outcome) in outcomes {
            let Some(photo) = photos.get(&id) else {
                continue;
            };
            let at = within(photo);
            match outcome {
                Outcome::Copied(_) => {}
                Outcome::Refreshed => {
                    let tries = tries.get(&id).copied().unwrap_or(0) + 1;
                    if tries < TRIES {
                        again.push((photo.clone(), tries));
                    } else {
                        fail(
                            &mut report,
                            photo,
                            &at,
                            "iCloud didn\u{2019}t send it. Resume to try again.",
                        );
                    }
                }
                Outcome::WontFit(_) => fail(
                    &mut report,
                    photo,
                    &at,
                    "It\u{2019}s too large for this drive\u{2019}s format, or the drive doesn\u{2019}t allow its name.",
                ),
                Outcome::Skipped => fail(
                    &mut report,
                    photo,
                    &at,
                    "iCloud has no copy of it to download.",
                ),
            }
        }
    }

    let finished = !report.cancelled && report.problem.is_none() && failed == 0;
    report.resumable = !finished && request.journal.is_some();
    if let Some(journal) = request.journal {
        if finished {
            journal.forget(&key);
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The download's folder is never one that is a link elsewhere, nor a file: an existing real
    /// folder of that name is gone on in (what is there is skipped, nothing written over).
    #[test]
    fn the_own_folder_is_a_real_folder_inside_the_chosen_one() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        let made = own_folder(&dir, "Goa").unwrap();
        assert_eq!(made, dir.join("Goa"));
        assert_eq!(own_folder(&dir, "Goa").unwrap(), made, "gone on in");
        std::fs::write(dir.join("Notes"), b"x").unwrap();
        assert!(own_folder(&dir, "Notes").is_err(), "a file is not a folder");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&made, dir.join("Link")).unwrap();
            assert!(own_folder(&dir, "Link").is_err(), "a link is not followed");
        }
    }
}
