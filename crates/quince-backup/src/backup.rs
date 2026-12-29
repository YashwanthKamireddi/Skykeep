//! Backup: every photo and video in iCloud Photos copied, as the original file, into a folder
//! the person chooses (an external drive, say), and kept up to date as new ones arrive. The
//! design and the research behind it: docs/backup.md (icloudpd's open problems designed out).
//!
//! - Complete: the list is the synced library (every asset, personal and Shared Library), never
//!   a live query paged while it shifts.
//! - Few requests: download links looked up 200 records at a time.
//! - Paced: three downloads at once; any refusal or lost connection ends the pass, and the next
//!   one starts two minutes later where this one stopped. Apple is never hammered.
//! - Safe: each file streamed to a `.part` and named only when whole; each photo recorded the
//!   moment it is, so a quit or crash repeats nothing and loses nothing. Never deletes: a photo
//!   deleted in iCloud stays in the backup; Recently Deleted is never copied.
//! - Light: no process of its own. A pass runs when the folder is set, at launch, and when
//!   Apple's push says Photos changed; idle, it costs nothing.
//!
//! Layout: `Photos/<year>/<month>/<file>` by the day it was taken, the file dated that day; a
//! Live Photo's video beside its still, under the same name. Albums as folders of links to
//! those files, taking no extra space: `Albums/<album>/<file>` (albums.rs).

use crate::fetch::stream_to_new_file;
use futures_util::future::BoxFuture;
use quince_core::backup::{Copied, Progress, EDITED, LIVE, ORIGINAL, PHOTOS, SECOND, SHARED};
use quince_core::photos::{Kind, Photo};
use quince_sync::library_lock::LibraryLock;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::folder_download as fd;

const FOLDER_KEY: &str = "backup.folder";
const HIDDEN_KEY: &str = "backup.hidden";
/// iCloud Drive in the backup too: on unless turned off ("0").
const DRIVE_KEY: &str = "backup.drive";
/// Shared Albums in the backup too: off unless turned on ("1"). Other people's photos, and a
/// family album can be large, so it is asked for.
const SHARED_KEY: &str = "backup.shared";
/// Where shared albums' folders go.
const SHARED_TOP: &str = "Shared Albums";

/// Downloads at once: enough to keep a connection busy, few enough to stay polite.
const AT_ONCE: usize = 3;
/// Photos taken per round, looked up together: few enough that their download links (which
/// expire) are still good when the last of the round's videos starts.
const ROUND: usize = 50;
/// Photos asked about at once where only their records are read: CloudKit's most in one lookup.
const LOOKED_AT_ONCE: usize = 200;
/// Tries for one photo whose download link Apple refused (expired), each with fresh links.
const TRIES: u8 = 2;
/// After a pass that had to stop (offline, Apple busy), the next one.
const AGAIN_AFTER: Duration = Duration::from_secs(120);

static RUNNING: AtomicBool = AtomicBool::new(false);
/// A change came in while a pass ran: run again once it ends.
static AGAIN: AtomicBool = AtomicBool::new(false);
/// The folder was checked against the record this run (once per launch and per folder).
static CHECKED: AtomicBool = AtomicBool::new(false);
/// Why the last pass stopped, if it did; and photos iCloud has no file for, left alone this run.
static PROBLEM: Mutex<Option<String>> = Mutex::new(None);
static SKIPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Files the backup's drive can't hold (too large for its format, a name it refuses), left out
/// this run and named in Settings.
static WONT_FIT: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The backup's folder changed, or something was left out of it: a round of copying under way
/// stops where it is.
static CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Why album folders were left out or unfinished on the last pass (a drive with no hard links).
static ALBUMS_NOTE: Mutex<Option<String>> = Mutex::new(None);

/// iCloud Drive's tree is walked folder by folder, so it is gone through only when due: whole
/// once at launch, when backup is turned on or set again, when Drive's change feed has a gap,
/// and once a day; otherwise only the folders the feed says changed (`Scope`). Photos' own
/// pass, one query when nothing is new, runs after every Photos sync.
static DRIVE_DUE: Mutex<Due> = Mutex::new(Due::Whole);
/// Where every folder of iCloud Drive went in the backup, kept from this run's last whole pass
/// on: what a pass of only the folders that changed goes by. `None` until a whole pass placed
/// every folder, and after a pass that could not read one.
static DRIVE_TREE: Mutex<Option<HashMap<String, fd::Spot>>> = Mutex::new(None);
/// When the last whole pass of iCloud Drive began: a whole one is due again a day on, a safety
/// net under the change feed.
static DRIVE_WHOLE_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
const WHOLE_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
static DRIVE_RUNNING: AtomicBool = AtomicBool::new(false);
/// How iCloud Drive's last pass ended: the files it couldn't copy, if any.
static DRIVE_NOTE: Mutex<Option<String>> = Mutex::new(None);
/// The pass under way, stopped when backup is turned off.
static DRIVE_STOP: Mutex<Option<crate::folder_download::Stop>> = Mutex::new(None);
/// iCloud Drive's pass as it goes: files and bytes in the backup of all there are.
static DRIVE_NOW: Mutex<DriveCount> = Mutex::new(DriveCount::ZERO);
/// The last finished pass's count, kept across launches ("files,bytes").
const DRIVE_LAST_KEY: &str = "backup.drive.last";

#[derive(Clone, Copy, Default)]
struct DriveCount {
    files: u64,
    bytes: u64,
    files_total: u64,
    bytes_total: u64,
}

impl DriveCount {
    const ZERO: DriveCount = DriveCount {
        files: 0,
        bytes: 0,
        files_total: 0,
        bytes_total: 0,
    };
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub folder: Option<String>,
    pub hidden: bool,
    pub copied: i64,
    pub total: i64,
    pub running: bool,
    pub problem: Option<String>,
    /// Hidden is locked this run: including it asks for the unlock first (the window's sheet).
    pub hidden_locked: bool,
    /// iCloud Drive is in the backup too.
    pub drive: bool,
    /// iCloud Drive's pass is under way.
    pub drive_running: bool,
    /// What iCloud Drive's last pass couldn't copy, said in words.
    pub drive_note: Option<String>,
    /// Shared Albums are in the backup too; their photos copied, of all there are.
    pub shared: bool,
    pub shared_copied: i64,
    pub shared_total: i64,
    /// Freeing up iCloud space: how it goes, or how it last ended.
    pub free_up: crate::free_up::Progress,
    /// Why albums aren't folders in the backup, said in words, if they aren't.
    pub albums_note: Option<String>,
    /// Photos' bytes in the backup, and of all there are.
    pub photos_bytes: i64,
    pub photos_bytes_total: i64,
    /// iCloud Drive: files and bytes in the backup, of all there are (as it goes, or as the
    /// last pass finished).
    pub drive_files: u64,
    pub drive_files_total: u64,
    pub drive_bytes: u64,
    pub drive_bytes_total: u64,
}

struct Settings {
    folder: Option<PathBuf>,
    hidden: bool,
    drive: bool,
    shared: bool,
}

async fn settings<H: Host>(host: &H) -> Settings {
    // Read beside a sync pass, not in the writer's turn: Settings asks for the status while
    // a Photos store can hold the writer for seconds (desktop audit H1).
    let [folder, hidden, drive, shared] = host
        .library()
        .read(|library| {
            Ok([FOLDER_KEY, HIDDEN_KEY, DRIVE_KEY, SHARED_KEY]
                .map(|key| library.state(key).ok().flatten()))
        })
        .await
        .unwrap_or_default();
    let folder = folder.filter(|f| !f.is_empty()).map(PathBuf::from);
    let hidden = hidden.as_deref() == Some("1");
    let drive = drive.as_deref() != Some("0");
    let shared = shared.as_deref() == Some("1");
    Settings {
        folder,
        hidden,
        drive,
        shared,
    }
}

pub async fn status<H: Host>(host: &H) -> Status {
    let Settings {
        folder,
        hidden,
        drive,
        shared,
    } = settings(host).await;
    let (shared_copied, shared_total) = host
        .library()
        .read(|library| library.backup_shared_progress())
        .await
        .unwrap_or_default();
    let Progress {
        copied,
        total,
        copied_bytes,
        total_bytes,
    } = host
        .library()
        .read(|library| library.backup_progress(hidden))
        .await
        .unwrap_or_default();
    let drive_count = if DRIVE_RUNNING.load(Ordering::SeqCst) {
        DRIVE_NOW.lock().map(|c| *c).unwrap_or_default()
    } else {
        let last = host
            .library()
            .read(|library| library.state(DRIVE_LAST_KEY))
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut parts = last.split(',').map(|p| p.parse::<u64>().unwrap_or(0));
        let (files, bytes) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        DriveCount {
            files,
            bytes,
            files_total: files,
            bytes_total: bytes,
        }
    };
    Status {
        folder: folder.map(|f| f.display().to_string()),
        hidden,
        copied,
        total,
        running: RUNNING.load(Ordering::SeqCst),
        problem: PROBLEM.lock().ok().and_then(|p| p.clone()),
        hidden_locked: !host.hidden_open(),
        drive,
        drive_running: DRIVE_RUNNING.load(Ordering::SeqCst),
        drive_note: DRIVE_NOTE.lock().ok().and_then(|n| n.clone()),
        shared,
        shared_copied,
        shared_total,
        free_up: crate::free_up::progress(),
        albums_note: ALBUMS_NOTE.lock().ok().and_then(|n| n.clone()),
        photos_bytes: copied_bytes,
        photos_bytes_total: total_bytes,
        drive_files: drive_count.files,
        drive_files_total: drive_count.files_total,
        drive_bytes: drive_count.bytes,
        drive_bytes_total: drive_count.bytes_total,
    }
}

/// A CloudKit or iCloud Drive service: the HTTP client, the service's address and the
/// session's query parameters.
pub type Service = (reqwest::Client, String, Vec<(String, String)>);

/// What a backup needs from the app it runs in: the desktop app (src-tauri) and the Mac app
/// (quince-mobile) each give it their own library, session and way of telling the window.
pub trait Host: Clone + Send + Sync + 'static {
    /// The account's library.
    fn library(&self) -> &LibraryLock;
    /// CloudKit (`ckdatabasews`), for Photos.
    fn cloudkit(&self) -> BoxFuture<'_, Result<Service, String>>;
    /// iCloud Drive (`drivews`), and its download service's address (`docws`).
    fn drive(&self) -> BoxFuture<'_, Result<(Service, String), String>>;
    /// The folders on this computer that are iCloud itself, Drive's and Photos', wherever the
    /// person has them (`library` is the one held): never a place for a backup.
    fn synced(&self, library: &quince_core::Library) -> Vec<PathBuf>;
    /// The Hidden album is unlocked this run (the Apple ID password or Windows Hello).
    fn hidden_open(&self) -> bool;
    /// How the backup is going, for the window: about once a second while it runs, and once
    /// when a pass ends.
    fn tell(&self, status: Status);
    /// Changes just recorded in the library go to Apple now (the outbox worker woken).
    fn send_changes(&self);
    /// Runs `work` in the background, on the app's runtime.
    fn spawn(&self, work: BoxFuture<'static, ()>);
}

/// The backup folder, if one is set: for Show in Folder.
pub async fn folder<H: Host>(host: &H) -> Option<PathBuf> {
    settings(host).await.folder
}

/// Backup on into `folder` (chosen by the person, so theirs to write), or off (`None`); with
/// the Hidden album or without; with iCloud Drive or without. A new folder starts from
/// nothing: what is there is checked as it is copied, never assumed.
pub async fn set<H: Host>(
    host: &H,
    folder: Option<String>,
    hidden: bool,
    drive: bool,
) -> Result<Status, String> {
    let (moved, less);
    {
        let mut library = host.library().lock().await;
        // A copy put in the iCloud Drive or Photos folder is only in iCloud again: no backup, and
        // Free Up Space took it for one.
        if let Some(f) = &folder {
            if crate::export::in_icloud(Path::new(f), &host.synced(&library)) {
                return Err("That folder is in iCloud, so a backup there would only be in iCloud again. Choose one outside it.".into());
            }
        }
        // Hidden copied into a plain folder would step around its lock: turned on only while
        // it is unlocked (the Apple ID password or Windows Hello, in Photos).
        let had_hidden = library.state(HIDDEN_KEY).ok().flatten().as_deref() == Some("1");
        if hidden && !had_hidden && !host.hidden_open() {
            return Err("Unlock the Hidden album in Photos first, then include it.".into());
        }
        let before = library.state(FOLDER_KEY).ok().flatten().unwrap_or_default();
        let after = folder.clone().unwrap_or_default();
        moved = before != after;
        if moved {
            library.backup_clear().map_err(|e| e.to_string())?;
            CHECKED.store(false, Ordering::SeqCst);
            // Another drive may hold what the last one couldn't.
            for left_out in [&SKIPPED, &WONT_FIT] {
                left_out
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clear();
            }
        }
        less = moved || (had_hidden && !hidden);
        library
            .set_state(FOLDER_KEY, &after)
            .map_err(|e| e.to_string())?;
        library
            .set_state(HIDDEN_KEY, if hidden { "1" } else { "0" })
            .map_err(|e| e.to_string())?;
        library
            .set_state(DRIVE_KEY, if drive { "1" } else { "0" })
            .map_err(|e| e.to_string())?;
    }
    if less {
        CHANGED.notify_waiters();
    }
    if let Ok(mut p) = PROBLEM.lock() {
        *p = None;
    }
    // Off, another folder, or iCloud Drive left out: a pass of it under way stops; on, it is
    // gone through.
    if moved || !drive {
        if let Some(stop) = DRIVE_STOP.lock().ok().and_then(|s| s.clone()) {
            stop.stop();
        }
    }
    if folder.is_some() && drive {
        drive_due();
    }
    kick(host);
    Ok(status(host).await)
}

/// Shared Albums in the backup, or left out. Nothing already copied is removed either way.
pub async fn set_shared<H: Host>(host: &H, on: bool) -> Result<Status, String> {
    {
        let mut library = host.library().lock().await;
        library
            .set_state(SHARED_KEY, if on { "1" } else { "0" })
            .map_err(|e| e.to_string())?;
    }
    if !on {
        CHANGED.notify_waiters();
    }
    kick(host);
    Ok(status(host).await)
}

/// What of iCloud Drive the next pass goes through.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Due {
    Nothing,
    /// The folders Drive's change feed named.
    Folders(HashSet<String>),
    Whole,
}

impl Due {
    fn and(self, other: Due) -> Due {
        match (self, other) {
            (Due::Whole, _) | (_, Due::Whole) => Due::Whole,
            (Due::Nothing, d) | (d, Due::Nothing) => d,
            (Due::Folders(mut a), Due::Folders(b)) => {
                a.extend(b);
                Due::Folders(a)
            }
        }
    }
}

fn add_due(due: Due) {
    let mut now = DRIVE_DUE.lock().unwrap_or_else(PoisonError::into_inner);
    *now = std::mem::replace(&mut *now, Due::Nothing).and(due);
}

/// iCloud Drive gone through whole on the next pass: what changed is not known (the change
/// feed lost its place, or a zone was read for the first time). The caller kicks a pass after.
pub fn drive_due() {
    add_due(Due::Whole);
}

/// Items of iCloud Drive changed at Apple (its change feed), each by the folder it is in now:
/// those folders gone through on the next pass. An item whose folder is not known (`None`)
/// makes it a whole pass. The caller kicks a pass after.
pub fn drive_changed(folders: &[Option<String>]) {
    let named: Option<HashSet<String>> = folders.iter().cloned().collect();
    add_due(named.map_or(Due::Whole, Due::Folders));
}

/// Copy what isn't copied yet, if backup is on: at launch, when Photos changed, when turned on.
pub fn kick<H: Host>(host: &H) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    let host = host.clone();
    let work = host.clone();
    work.spawn(Box::pin(quince_record::because(
        quince_record::Why::Backup,
        async move {
            let retry = loop {
                AGAIN.store(false, Ordering::SeqCst);
                let ended = pass(&host).await;
                if let Ok(mut p) = PROBLEM.lock() {
                    *p = ended.clone().err().or_else(wont_fit);
                }
                if !AGAIN.load(Ordering::SeqCst) {
                    break ended.is_err();
                }
            };
            RUNNING.store(false, Ordering::SeqCst);
            host.tell(status(&host).await);
            // A kick between the last look at `AGAIN` and the store above found a pass still
            // running and left it to this one: it runs now, not at the next change or launch.
            if AGAIN.swap(false, Ordering::SeqCst) {
                kick(&host);
            } else if retry {
                tokio::time::sleep(AGAIN_AFTER).await;
                kick(&host);
            }
        },
    )));
}

/// What the backup's drive couldn't hold this run, said in words.
fn wont_fit() -> Option<String> {
    let left_out = WONT_FIT.lock().unwrap_or_else(PoisonError::into_inner);
    match left_out.as_slice() {
        [] => None,
        [one] => Some(format!(
            "{one} can't be saved on this drive: it's too large for the drive's format, or the drive doesn't allow its name."
        )),
        [first, rest @ ..] => Some(format!(
            "{first} and {} more can't be saved on this drive: they're too large for the drive's format, or the drive doesn't allow their names.",
            rest.len()
        )),
    }
}

/// Whether the backup still goes to `folder`. A pass goes on for hours, and the person can point
/// the backup elsewhere, or turn it off, meanwhile. Asked with the library held wherever a copy
/// is recorded: recorded all the same, a file on the old drive counted as copied to the new one,
/// which then read as a drive not connected, for good (`ready`), with nothing ever copied there.
fn still(library: &quince_core::Library, folder: &Path) -> bool {
    library
        .state(FOLDER_KEY)
        .ok()
        .flatten()
        .is_some_and(|f| !f.is_empty() && Path::new(&f) == folder)
}

/// Files copied into `folder`, recorded while the backup still goes there. `false` when it no
/// longer does, and the pass is over.
async fn record<H: Host>(host: &H, folder: &Path, files: &[Copied]) -> Result<bool, String> {
    let mut library = host.library().lock().await;
    if !still(&library, folder) {
        return Ok(false);
    }
    library.backup_copied(files).map_err(|e| e.to_string())?;
    Ok(true)
}

/// One pass: Photos, then iCloud Drive when it is due, only into the backup's own folder.
async fn pass<H: Host>(host: &H) -> Result<(), String> {
    let Settings {
        folder: Some(folder),
        hidden,
        drive,
        shared,
    } = settings(host).await
    else {
        return Ok(());
    };
    let recorded = {
        let library = host.library().lock().await;
        library.backup_files().map_err(|e| e.to_string())?
    };
    let at = folder.clone();
    tokio::task::spawn_blocking(move || ready(&at, &recorded))
        .await
        .map_err(|e| e.to_string())??;
    second_originals(host, &folder, hidden).await?;
    photos_pass(host, &folder).await?;
    albums_pass(host, &folder).await?;
    if shared {
        shared_pass(host, &folder).await?;
    }
    // Pointed elsewhere, turned off or changed while Photos was copied: the pass this change
    // asked for (`kick`) goes by the settings as they are now.
    let drive = drive && {
        let library = host.library().lock().await;
        still(&library, &folder) && library.state(DRIVE_KEY).ok().flatten().as_deref() != Some("0")
    };
    if drive {
        let due = std::mem::replace(
            &mut *DRIVE_DUE.lock().unwrap_or_else(PoisonError::into_inner),
            Due::Nothing,
        );
        if due != Due::Nothing {
            if let Err(e) = drive_pass(host, &folder, due.clone()).await {
                // Due again: the next pass (two minutes on) carries on where this one stopped.
                add_due(due);
                return Err(e);
            }
        }
    }
    Ok(())
}

/// The walk a pass makes for what is `due`: only the folders that changed, when this run has
/// placed every folder and the day's whole pass is not due; `None` for a whole walk.
fn scope_for(due: Due) -> Option<fd::Scope> {
    let Due::Folders(changed) = due else {
        return None;
    };
    let fresh = DRIVE_WHOLE_AT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some_and(|at| at.elapsed() < WHOLE_EVERY);
    let placed = DRIVE_TREE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .filter(|_| fresh)?;
    fd::Scope::plan(changed, placed)
}

/// How many files a Drive pass copies before it writes down that it did, at most…
const RECORD_EVERY_FILES: usize = 200;
/// …and how long it goes, at most, with any copied and not yet written down.
const RECORD_EVERY: Duration = Duration::from_secs(30);

/// iCloud Drive's tree into `folder/iCloud Drive` — whole, or only what changed (`due`) —
/// carried on in place every time by the same engine as a Drive folder's download
/// (folder_download.rs): any size, safe names, whole files only, unchanged files left alone. A
/// file changed in iCloud since keeps the version it had, in `folder/Earlier versions`.
/// Nothing is ever deleted.
async fn drive_pass<H: Host>(host: &H, folder: &Path, due: Due) -> Result<(), String> {
    let scope = scope_for(due);
    if scope.as_ref().is_some_and(|s| !s.reaches_anything()) {
        return Ok(());
    }
    if scope.is_none() {
        *DRIVE_WHOLE_AT
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(std::time::Instant::now());
    }
    let ((http, drivews, params), docws) = host.drive().await?;
    let drive = fd::Drive {
        http,
        drivews,
        docws,
        params,
        retry_after: Duration::from_secs(1),
        free_space: fd::free_space,
        room_every: fd::ROOM_EVERY,
    };
    let root = quince_core::drive::DriveItem {
        drivewsid: quince_vfs::ROOT.to_string(),
        parent_id: None,
        name: "iCloud Drive".into(),
        extension: None,
        kind: "FOLDER".into(),
        size: None,
        child_count: None,
        created_at: None,
        modified_at: None,
        etag: None,
        share: None,
    };
    let top = folder.join("iCloud Drive");
    let earlier = folder.join("Earlier versions");
    // The backup's own record of what it copied: a file is current by it, not by the date on
    // the copy, which a NAS or FAT disk may not keep.
    let known: HashMap<String, Copied> = {
        let library = host.library().lock().await;
        library
            .backup_files()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter(|c| c.source == fd::DRIVE && c.part == fd::FILE)
            .map(|c| (c.item.clone(), c))
            .collect()
    };
    let copied = Mutex::new(Vec::new());
    let walked = Mutex::new(fd::Walked::default());
    let stop = fd::Stop::default();
    if let Ok(mut s) = DRIVE_STOP.lock() {
        *s = Some(stop.clone());
    }
    // Changed before there was anything to stop.
    if !still(&*host.library().lock().await, folder) {
        stop.stop();
    }
    if let Ok(mut c) = DRIVE_NOW.lock() {
        *c = DriveCount::default();
    }
    DRIVE_RUNNING.store(true, Ordering::SeqCst);
    host.tell(status(host).await);
    // The window told how it goes about once a second, never a message per file.
    let ticker = {
        let teller = host.clone();
        let (tick, ticker) = futures_util::future::abortable(async move {
            while DRIVE_RUNNING.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_secs(1)).await;
                teller.tell(status(&teller).await);
            }
        });
        host.spawn(Box::pin(async move {
            let _ = tick.await;
        }));
        ticker
    };
    // The engine's own reports, counted: the tree's size once known, each file as it is whole
    // in the backup (one already there and unchanged included).
    let counting: fd::Emit = std::sync::Arc::new(|e: fd::DownloadEvent| {
        if let Ok(mut c) = DRIVE_NOW.lock() {
            match e.state {
                "found" | "planned" => {
                    c.files_total = e.sent;
                    c.bytes_total = e.total;
                }
                "done" if !e.folder => {
                    c.files += 1;
                    c.bytes += e.total;
                }
                _ => {}
            }
        }
    });
    let request = fd::Request {
        batch: "backup",
        title: "iCloud Drive",
        items: vec![root],
        into: folder,
        journal: None,
        backup: Some(fd::Backup {
            top: &top,
            earlier: &earlier,
            known: &known,
            copied: &copied,
            scope: scope.as_ref(),
            walked: &walked,
        }),
    };
    // Recorded as the pass goes, not only once it ends: a crash or a power cut half way through
    // a tree of a hundred thousand files lost the record of every one copied, and on a disk that
    // keeps no dates (a NAS, FAT) the next pass fetched them all again.
    let mut recorded: Vec<Copied> = Vec::new();
    let report = {
        let mut run = std::pin::pin!(fd::run(&drive, request, counting, &stop));
        let mut last = std::time::Instant::now();
        loop {
            let tick = std::pin::pin!(tokio::time::sleep(Duration::from_secs(5)));
            match futures_util::future::select(run.as_mut(), tick).await {
                futures_util::future::Either::Left((report, _)) => break report,
                futures_util::future::Either::Right(_) => {
                    let mut c = copied.lock().unwrap_or_else(PoisonError::into_inner);
                    let due = c.len() >= RECORD_EVERY_FILES
                        || (!c.is_empty() && last.elapsed() >= RECORD_EVERY);
                    // Only when the library is free: waiting for it here would hold up every
                    // download under way. Busy, it is tried again at the next tick.
                    let Some(mut library) = due.then(|| host.library().try_lock().ok()).flatten()
                    else {
                        continue;
                    };
                    if !still(&library, folder) {
                        continue;
                    }
                    // One transaction: all of the batch is written down, or none of it and it
                    // is kept to be written with the rest.
                    if library.backup_copied(&c).is_ok() {
                        recorded.append(&mut c);
                        last = std::time::Instant::now();
                    }
                }
            }
        }
    };
    DRIVE_RUNNING.store(false, Ordering::SeqCst);
    ticker.abort();
    if let Ok(mut s) = DRIVE_STOP.lock() {
        *s = None;
    }
    // Recorded however the pass ended: what is whole in the backup is never fetched again.
    let rest = copied.into_inner().unwrap_or_else(|e| e.into_inner());
    let here = record(host, folder, &rest).await?;
    recorded.extend(rest);
    let copied = recorded;
    let walked = walked.into_inner().unwrap_or_else(|e| e.into_inner());
    let whole_tree = report
        .as_ref()
        .is_ok_and(|r| r.problem.is_none() && !r.cancelled)
        && walked.missed == 0;
    {
        // What the next pass of only what changed goes by: every folder's place, kept only
        // while it is known for every folder.
        let mut tree = DRIVE_TREE.lock().unwrap_or_else(PoisonError::into_inner);
        let placed = walked.folders.into_iter();
        *tree = match (&scope, tree.take()) {
            (None, _) if whole_tree => Some(placed.collect()),
            (Some(_), Some(mut tree)) if whole_tree => {
                tree.extend(placed);
                Some(tree)
            }
            _ => None,
        };
    }
    if !here {
        return Ok(());
    }
    let report = report?;
    if let Some(problem) = report.problem {
        return Err(problem);
    }
    // Kept for the next launch: what the backup holds of iCloud Drive. A pass of what changed
    // adds what it copied anew to what the last pass counted.
    let done = DRIVE_NOW.lock().map(|c| *c).unwrap_or_default();
    {
        let mut library = host.library().lock().await;
        let (files, bytes) = if scope.is_none() {
            (done.files, done.bytes)
        } else {
            let last = library
                .state(DRIVE_LAST_KEY)
                .ok()
                .flatten()
                .unwrap_or_default();
            let mut parts = last.split(',').map(|p| p.parse::<u64>().unwrap_or(0));
            let (mut files, mut bytes) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
            for c in &copied {
                let size = u64::try_from(c.size).unwrap_or(0);
                match known.get(&c.item) {
                    Some(was) => {
                        bytes = (bytes + size).saturating_sub(u64::try_from(was.size).unwrap_or(0));
                    }
                    None => {
                        files += 1;
                        bytes += size;
                    }
                }
            }
            (files, bytes)
        };
        let _ = library.set_state(DRIVE_LAST_KEY, &format!("{files},{bytes}"));
    }
    let missed = report.failed.len() + report.more_failed;
    if let Ok(mut n) = DRIVE_NOTE.lock() {
        *n = (missed > 0).then(|| match report.failed.first() {
            Some(first) if missed == 1 => {
                format!("1 iCloud Drive file couldn't be backed up: {first}")
            }
            _ => format!("{missed} iCloud Drive files couldn't be backed up"),
        });
    }
    Ok(())
}

/// Shared Albums' photos into `Shared Albums/<album>/`, as Apple keeps them (full size for
/// photos shared since iOS 27, Apple's smaller copies before). Never deletes: a photo taken out
/// of a shared album, or an album that ends, stays in the backup.
async fn shared_pass<H: Host>(host: &H, folder: &Path) -> Result<(), String> {
    let taken = Arc::new(Mutex::new(Names::new({
        let library = host.library().lock().await;
        library.backup_paths().map_err(|e| e.to_string())?
    })));
    let mut refused: HashMap<String, u8> = HashMap::new();
    let mut shown = std::time::Instant::now();
    loop {
        let skip = SKIPPED.lock().map(|s| s.clone()).unwrap_or_default();
        let mut changed = std::pin::pin!(CHANGED.notified());
        changed.as_mut().enable();
        let (round, recorded) = {
            let library = host.library().lock().await;
            let on = library.state(SHARED_KEY).ok().flatten().as_deref() == Some("1");
            if !on || !still(&library, folder) {
                return Ok(());
            }
            (
                library
                    .backup_shared_pending(ROUND, &skip)
                    .map_err(|e| e.to_string())?,
                library.backup_files().map_err(|e| e.to_string())?,
            )
        };
        if round.is_empty() {
            return Ok(());
        }
        let albums: Vec<(String, Option<String>)> = round
            .iter()
            .map(|p| (p.place.zone.clone(), p.title.clone()))
            .collect();
        let dirs = shared_dirs(&recorded, &albums);
        let round = round
            .into_iter()
            .map(|p| {
                let dest = Dest {
                    place: Some((p.place.zone.clone(), p.place.database, p.place.owner)),
                    dir: dirs[&p.place.zone].clone(),
                    source: SHARED,
                    item: format!("{}/{}", p.place.zone, p.photo.id),
                };
                (p.photo, dest)
            })
            .collect();
        let Some(copied) = until(changed, copy_round(host, folder, round, &taken)).await else {
            return Ok(());
        };
        for (item, outcome) in copied? {
            match outcome {
                Outcome::Copied(files) => {
                    if !record(host, folder, &files).await? {
                        return Ok(());
                    }
                }
                Outcome::Refreshed => {
                    let tries = refused.entry(item.clone()).or_default();
                    *tries += 1;
                    if *tries >= TRIES {
                        skip_this_run(item);
                    }
                }
                Outcome::Skipped => skip_this_run(item),
                Outcome::WontFit(name) => {
                    leave_out(name);
                    skip_this_run(item);
                }
            }
        }
        if shown.elapsed() > Duration::from_secs(1) {
            host.tell(status(host).await);
            shown = std::time::Instant::now();
        }
    }
}

/// Each shared album's folder: the one its photos already went to, so a renamed album keeps
/// its folder; for an album new to the backup, its title made one safe name, apart from every
/// other shared album's (`Trip`, `Trip 2`).
fn shared_dirs(
    recorded: &[Copied],
    albums: &[(String, Option<String>)],
) -> HashMap<String, String> {
    let mut dirs: HashMap<String, String> = HashMap::new();
    for c in recorded.iter().filter(|c| c.source == SHARED) {
        if let (Some((zone, _)), Some((dir, _))) = (c.item.split_once('/'), c.path.rsplit_once('/'))
        {
            dirs.entry(zone.to_string())
                .or_insert_with(|| dir.to_string());
        }
    }
    let mut used: HashSet<String> = dirs.values().map(|d| d.to_lowercase()).collect();
    for (zone, title) in albums {
        if dirs.contains_key(zone) {
            continue;
        }
        let base = crate::names::file_name(title.as_deref().unwrap_or(""), "Shared Album");
        let dir = (1..)
            .map(|n| {
                if n == 1 {
                    format!("{SHARED_TOP}/{base}")
                } else {
                    format!("{SHARED_TOP}/{base} {n}")
                }
            })
            .find(|d| !used.contains(&d.to_lowercase()))
            .unwrap_or_else(|| format!("{SHARED_TOP}/{base}"));
        used.insert(dir.to_lowercase());
        dirs.insert(zone.clone(), dir);
    }
    dirs
}

/// Albums as folders of links to the photos just backed up (albums.rs): only links, made and
/// taken away as Apple's albums change, after Photos' own pass so every photo has its file.
async fn albums_pass<H: Host>(host: &H, folder: &Path) -> Result<(), String> {
    let (albums, members, files) = {
        let library = host.library().lock().await;
        (
            library.albums().map_err(|e| e.to_string())?,
            {
                // Photos Skykeep freed from iCloud stay in their albums' folders.
                let mut members = library.backup_album_members().map_err(|e| e.to_string())?;
                let mut seen: HashSet<(String, String)> = members.iter().cloned().collect();
                for m in library.freed_album_members().map_err(|e| e.to_string())? {
                    if seen.insert(m.clone()) {
                        members.push(m);
                    }
                }
                members
            },
            library.backup_files().map_err(|e| e.to_string())?,
        )
    };
    let at = folder.to_path_buf();
    let laid = tokio::task::spawn_blocking(move || {
        crate::albums::lay_out(
            &at,
            &crate::albums::Library {
                albums: &albums,
                members: &members,
                files: &files,
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?;
    if !laid.made.is_empty() || !laid.gone.is_empty() {
        let mut library = host.library().lock().await;
        if !still(&library, folder) {
            return Ok(());
        }
        library
            .backup_forget(&laid.gone)
            .map_err(|e| e.to_string())?;
        library
            .backup_copied(&laid.made)
            .map_err(|e| e.to_string())?;
    }
    if let Ok(mut n) = ALBUMS_NOTE.lock() {
        *n = laid.note;
    }
    Ok(())
}

/// The file that says a folder is the backup: made when the backup is first written there.
pub(crate) const MARKER: &str = ".skykeep-backup";

/// Whether `folder` is the backup the library records (`recorded`), there to be written to.
///
/// A network drive or a disk mounted at a fixed folder (`/mnt/nas`) leaves that folder in place,
/// empty, when it is not mounted. Taken for the backup, every file the record names was missing:
/// the record was forgotten and the whole library downloaded again into the computer's own
/// disk, filling it, and copied a second time once the drive was back. As restic, borg and
/// Time Machine know their own folder, the backup marks its folder, and writes only where the
/// mark is. A folder with no mark is the backup when it holds a file the record names (one set
/// up before the mark), or when nothing has been backed up yet; marked then. An empty folder
/// the record says was written to is a drive not there: nothing is forgotten or written, and
/// the pass after next (two minutes on) carries on once it is.
fn ready(folder: &Path, recorded: &[quince_core::backup::Copied]) -> Result<(), String> {
    let away = || {
        format!(
            "The backup folder isn't there: {}. Connect its drive and it carries on.",
            folder.display()
        )
    };
    if !folder.is_dir() {
        return Err(away());
    }
    let marker = folder.join(MARKER);
    if marker.is_file() {
        return Ok(());
    }
    let holds_backup = recorded
        .iter()
        .any(|c| std::fs::metadata(folder.join(&c.path)).is_ok_and(|m| m.len() as i64 == c.size));
    if !recorded.is_empty() && !holds_backup {
        return Err(away());
    }
    std::fs::write(
        &marker,
        "Skykeep backs up iCloud to this folder. It copies here only while this file is here.\n",
    )
    .map_err(|e| format!("The backup folder can't be written to: {e}"))
}

/// `work`, dropped where it is once `changed` says the backup was changed: `None`. A file half
/// copied goes with it (`stream_to_new_file`); one just finished is found again by its name and
/// size if the backup still wants it.
async fn until<T>(
    changed: std::pin::Pin<&mut tokio::sync::futures::Notified<'_>>,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    match futures_util::future::select(changed, std::pin::pin!(work)).await {
        futures_util::future::Either::Left(_) => None,
        futures_util::future::Either::Right((out, _)) => Some(out),
    }
}

/// How far [`second_originals`] has looked: the last photo's id, or [`ALL_LOOKED`].
const SECOND_KEY: &str = "backup.second";
const ALL_LOOKED: &str = "*";

/// Once: photos backed up before Skykeep copied both files of a RAW and JPEG pair (0.4.0 and
/// earlier). The library doesn't say which photos are pairs, so Apple is asked, 200 at a time;
/// each that is goes back to be copied whole, where the file already in the folder is found and
/// only the other is fetched.
async fn second_originals<H: Host>(host: &H, folder: &Path, hidden: bool) -> Result<(), String> {
    loop {
        let photos = {
            let mut library = host.library().lock().await;
            if !still(&library, folder) {
                return Ok(());
            }
            let after = library
                .state(SECOND_KEY)
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            if after == ALL_LOOKED {
                return Ok(());
            }
            let photos = library
                .backup_single_originals(hidden, &after, LOOKED_AT_ONCE)
                .map_err(|e| e.to_string())?;
            if photos.is_empty() {
                library
                    .set_state(SECOND_KEY, ALL_LOOKED)
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
            photos
        };
        let last = photos[photos.len() - 1].id.clone();
        let mut groups: HashMap<PlaceKey, Vec<Photo>> = HashMap::new();
        for (photo, dest) in own_dests(host, photos).await? {
            groups.entry(dest.place).or_default().push(photo);
        }
        let service = host.cloudkit().await?;
        let mut pairs = Vec::new();
        for (place, photos) in groups {
            let (zc, zone) = zone_of(&service, &place).await;
            let masters: Vec<String> = photos.iter().map(|p| p.master.clone()).collect();
            let records = zc
                .lookup_records(&zone, &masters)
                .await
                .map_err(|e| e.to_string())?;
            pairs.extend(
                photos
                    .into_iter()
                    .filter(|p| {
                        records.get(&p.master).is_some_and(|m| {
                            quince_icloud::photos::second_original(m, "").is_some()
                        })
                    })
                    .map(|p| (PHOTOS.to_string(), p.id)),
            );
        }
        let mut library = host.library().lock().await;
        if !still(&library, folder) {
            return Ok(());
        }
        library.backup_forget(&pairs).map_err(|e| e.to_string())?;
        library
            .set_state(SECOND_KEY, &last)
            .map_err(|e| e.to_string())?;
    }
}

/// Photos' pass: check the folder against the record (once), then copy everything not copied.
async fn photos_pass<H: Host>(host: &H, folder: &Path) -> Result<(), String> {
    let folder = folder.to_path_buf();
    if !CHECKED.swap(true, Ordering::SeqCst) {
        check(host, &folder).await?;
    }
    let taken = Arc::new(Mutex::new(Names::new({
        let library = host.library().lock().await;
        library.backup_paths().map_err(|e| e.to_string())?
    })));
    let mut refused: HashMap<String, u8> = HashMap::new();
    let mut shown = std::time::Instant::now();
    loop {
        let skip = SKIPPED.lock().map(|s| s.clone()).unwrap_or_default();
        let mut changed = std::pin::pin!(CHANGED.notified());
        changed.as_mut().enable();
        let round: Vec<Photo> = {
            let library = host.library().lock().await;
            if !still(&library, &folder) {
                return Ok(());
            }
            let hidden = library.state(HIDDEN_KEY).ok().flatten().as_deref() == Some("1");
            library
                .backup_pending(hidden, ROUND, &skip)
                .map_err(|e| e.to_string())?
        };
        if round.is_empty() {
            return Ok(());
        }
        let round = own_dests(host, round).await?;
        let Some(copied) = until(changed, copy_round(host, &folder, round, &taken)).await else {
            return Ok(());
        };
        for (id, outcome) in copied? {
            match outcome {
                Outcome::Copied(files) => {
                    if !record(host, &folder, &files).await? {
                        return Ok(());
                    }
                }
                // Its link refused (expired): looked up afresh in the next round, a few times.
                Outcome::Refreshed => {
                    let tries = refused.entry(id.clone()).or_default();
                    *tries += 1;
                    if *tries >= TRIES {
                        skip_this_run(id);
                    }
                }
                Outcome::Skipped => skip_this_run(id),
                Outcome::WontFit(name) => {
                    leave_out(name);
                    skip_this_run(id);
                }
            }
        }
        if shown.elapsed() > Duration::from_secs(1) {
            host.tell(status(host).await);
            shown = std::time::Instant::now();
        }
    }
}

/// A photo iCloud has no copyable file of, or keeps refusing: left alone until the next launch,
/// never retried in a loop that stalls the rest.
fn skip_this_run(id: String) {
    if let Ok(mut s) = SKIPPED.lock() {
        s.push(id);
    }
}

/// A file the drive can't hold, to be named in Settings.
fn leave_out(name: String) {
    if let Ok(mut w) = WONT_FIT.lock() {
        w.push(name);
    }
}

/// Every recorded file gone from the folder or another size: its photo let go of, to be
/// copied again whole.
async fn check<H: Host>(host: &H, folder: &Path) -> Result<(), String> {
    let files = {
        let library = host.library().lock().await;
        library.backup_files().map_err(|e| e.to_string())?
    };
    let folder = folder.to_path_buf();
    let gone = tokio::task::spawn_blocking(move || {
        let mut gone: Vec<(String, String)> = files
            .into_iter()
            .filter(|c| {
                std::fs::metadata(folder.join(&c.path))
                    .map(|m| m.len() as i64)
                    .ok()
                    != Some(c.size)
            })
            .map(|c| (c.source, c.item))
            .collect();
        gone.sort();
        gone.dedup();
        // The drive itself gone part way (a network drive dropped, a cable pulled) reads as every
        // file gone. Forgotten then, the whole backup was begun again where it had been mounted.
        if gone.is_empty() || folder.join(MARKER).is_file() {
            Ok(gone)
        } else {
            Err("The backup drive went away while it was being checked.".to_string())
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    if !gone.is_empty() {
        let mut library = host.library().lock().await;
        library.backup_forget(&gone).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// What came of one photo in a round.
pub(crate) enum Outcome {
    /// Its files, in the folder and whole.
    Copied(Vec<Copied>),
    /// Apple refused its download link (it expires): tried again with a fresh one.
    Refreshed,
    /// iCloud has no file of it to copy, or no longer has the photo.
    Skipped,
    /// The drive can't hold this file, by its name, though it takes others.
    WontFit(String),
}

/// Where a group of photos lives in Apple's databases: the personal library, or the Shared
/// Library's zone. One lookup per group.
pub(crate) type PlaceKey = Option<(String, String, Option<String>)>;

/// Where a photo goes in the backup: the zone it is asked of, the folder it lands in, and
/// how it is recorded (`source`, `item`).
pub(crate) struct Dest {
    pub(crate) place: PlaceKey,
    pub(crate) dir: String,
    pub(crate) source: &'static str,
    pub(crate) item: String,
}

/// The library's own photos, each to its month's folder, asked of its Shared Library's zone
/// when it is in one.
async fn own_dests<H: Host>(host: &H, round: Vec<Photo>) -> Result<Vec<(Photo, Dest)>, String> {
    let library = host.library().lock().await;
    round
        .into_iter()
        .map(|photo| {
            let place = library
                .shared_library_of(&photo.id)
                .map_err(|e| e.to_string())?
                .map(|s| (s.zone, s.database, s.owner));
            let dest = Dest {
                place,
                dir: month_folder(photo.taken_at),
                source: PHOTOS,
                item: photo.id.clone(),
            };
            Ok((photo, dest))
        })
        .collect()
}

/// One round: links looked up together, files copied three at a time. Answers what came of
/// each item; `Err` an outage that ends the pass (offline, Apple refusing, the disk).
async fn copy_round<H: Host>(
    host: &H,
    folder: &Path,
    round: Vec<(Photo, Dest)>,
    taken: &Arc<Mutex<Names>>,
) -> Result<Vec<(String, Outcome)>, String> {
    copy_photos(&host.cloudkit().await?, folder, round, taken, &|_, _| {}).await
}

/// [`copy_round`] with the service already in hand: a download of an album or the library
/// (`photo_download`) copies its photos the same way, and hears of each as it lands (`each`).
pub(crate) async fn copy_photos(
    service: &Service,
    folder: &Path,
    round: Vec<(Photo, Dest)>,
    taken: &Arc<Mutex<Names>>,
    each: &(dyn Fn(&str, &Outcome) + Sync),
) -> Result<Vec<(String, Outcome)>, String> {
    use futures_util::StreamExt;
    let mut groups: HashMap<PlaceKey, Vec<(Photo, Dest)>> = HashMap::new();
    for (photo, dest) in round {
        groups
            .entry(dest.place.clone())
            .or_default()
            .push((photo, dest));
    }
    let http = &service.0;
    let mut outcomes = Vec::new();
    for (key, photos) in groups {
        let (zc, zone) = zone_of(service, &key).await;
        let mut names: Vec<String> = photos.iter().map(|(p, _)| p.id.clone()).collect();
        names.extend(photos.iter().map(|(p, _)| p.master.clone()));
        let records = zc
            .lookup_records(&zone, &names)
            .await
            .map_err(|e| e.to_string())?;
        let jobs = photos.into_iter().map(|(photo, dest)| {
            let (records, http) = (&records, &http);
            async move {
                let outcome = match (records.get(&photo.id), records.get(&photo.master)) {
                    (Some(asset), Some(master)) => {
                        copy_one(http, folder, &photo, &dest, asset, master, taken).await?
                    }
                    // Gone from iCloud since the library last heard.
                    _ => Outcome::Skipped,
                };
                Ok::<_, String>((dest.item, outcome))
            }
        });
        let mut done = futures_util::stream::iter(jobs).buffer_unordered(AT_ONCE);
        while let Some(result) = done.next().await {
            let (id, outcome) = result?;
            each(&id, &outcome);
            outcomes.push((id, outcome));
        }
    }
    Ok(outcomes)
}

/// Where a group of photos is asked of: the personal library's zone, or their Shared Library's.
async fn zone_of<'a>(
    (http, root, params): &'a Service,
    place: &PlaceKey,
) -> (quince_icloud::cloudkit::ZoneClient<'a>, String) {
    let zc = quince_icloud::cloudkit::ZoneClient::new(
        http,
        root,
        quince_icloud::photos::CONTAINER,
        params.clone(),
    );
    match place {
        Some((zone, database, owner)) => (
            zc.in_database(if database == "shared" {
                quince_icloud::cloudkit::Database::Shared
            } else {
                quince_icloud::cloudkit::Database::Private
            })
            .owned_by(owner.clone()),
            zone.clone(),
        ),
        None => {
            let zone = quince_icloud::photos::library_zone(&zc).await;
            (zc, zone)
        }
    }
}

/// One photo copied: its original, a Live Photo's video beside it, and the edited version
/// beside it when the photo was edited on a device ([`edit_stem`]). A file already in the
/// folder under its own name and of the size Apple gives is taken as it is, not fetched again
/// (a backup folder pointed at again, or a copy that landed just before a quit).
async fn copy_one(
    http: &reqwest::Client,
    folder: &Path,
    photo: &Photo,
    dest: &Dest,
    asset: &serde_json::Value,
    master: &serde_json::Value,
    taken: &Arc<Mutex<Names>>,
) -> Result<Outcome, String> {
    let mut files = Vec::new();
    let outcome = copy_parts(http, folder, photo, dest, asset, master, taken, &mut files).await?;
    if !matches!(outcome, Outcome::Copied(_)) {
        // Its files that did arrive are free to be found when it is tried again: kept as
        // taken, the next try fetched each a second time, as `IMG_1 2.HEIC`.
        let mut names = taken.lock().unwrap_or_else(PoisonError::into_inner);
        for f in &files {
            names.release(&f.path);
        }
    }
    Ok(outcome)
}

/// [`copy_one`]'s files, each put in `files` as it lands.
#[allow(clippy::too_many_arguments)]
async fn copy_parts(
    http: &reqwest::Client,
    folder: &Path,
    photo: &Photo,
    dest: &Dest,
    asset: &serde_json::Value,
    master: &serde_json::Value,
    taken: &Arc<Mutex<Names>>,
    files: &mut Vec<Copied>,
) -> Result<Outcome, String> {
    let video = photo.kind == Kind::Video;
    let Some((url, name)) = quince_icloud::photos::download_choice(
        asset,
        master,
        quince_icloud::photos::Want::Originals,
        video,
    ) else {
        return Ok(Outcome::Skipped);
    };
    let dir = dest.dir.as_str();
    let expected = size_of(master, "resOriginalRes");
    let rel = match fetch(http, folder, taken, dir, &name, &url, expected).await? {
        Fetched::Done(rel, size) => {
            dated(&folder.join(&rel), photo.taken_at).await;
            files.push(copied(dest, ORIGINAL, &rel, size));
            rel
        }
        Fetched::Found(rel, size) => {
            files.push(copied(dest, ORIGINAL, &rel, size));
            rel
        }
        Fetched::Refused => return Ok(Outcome::Refreshed),
        Fetched::Missing => return Ok(Outcome::Skipped),
        Fetched::WontFit => return Ok(Outcome::WontFit(name)),
    };
    // A camera's RAW beside its JPEG, or the other way round: both are originals.
    let stem = Path::new(&rel)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if let Some((url, name)) = quince_icloud::photos::second_original(master, &stem) {
        let expected = size_of(master, "resOriginalAltRes");
        match fetch(http, folder, taken, dir, &name, &url, expected).await? {
            Fetched::Done(second, size) => {
                dated(&folder.join(&second), photo.taken_at).await;
                files.push(copied(dest, SECOND, &second, size));
            }
            Fetched::Found(second, size) => files.push(copied(dest, SECOND, &second, size)),
            Fetched::Refused => return Ok(Outcome::Refreshed),
            Fetched::WontFit => leave_out(name),
            Fetched::Missing => {}
        }
    }
    if photo.kind == Kind::Live {
        if let Some(live) = quince_icloud::photos::links_of(master).live {
            let stem = Path::new(&rel)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let expected = size_of(master, "resOriginalVidComplRes");
            match fetch(
                http,
                folder,
                taken,
                dir,
                &format!("{stem}.MOV"),
                &live,
                expected,
            )
            .await?
            {
                Fetched::Done(live_rel, size) => {
                    dated(&folder.join(&live_rel), photo.taken_at).await;
                    files.push(copied(dest, LIVE, &live_rel, size));
                }
                Fetched::Found(live_rel, size) => files.push(copied(dest, LIVE, &live_rel, size)),
                Fetched::Refused => return Ok(Outcome::Refreshed),
                Fetched::WontFit => leave_out(format!("{stem}.MOV")),
                // A still without its video is still a photo: kept, the video left out.
                Fetched::Missing => {}
            }
        }
    }
    // The original alone loses every crop, filter and straightening made on an iPhone or a
    // Mac: restored from the backup, each photo came back as shot. A video's edit isn't one
    // file Apple keeps whole, so a video keeps its original only.
    if photo.kind != Kind::Video {
        let stem = Path::new(&rel)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some((url, name)) = quince_icloud::photos::edit_choice(asset, &edit_stem(&stem)) {
            let expected = size_of(asset, "resJPEGFullRes");
            match fetch(http, folder, taken, dir, &name, &url, expected).await? {
                Fetched::Done(edit_rel, size) => {
                    dated(&folder.join(&edit_rel), photo.taken_at).await;
                    files.push(copied(dest, EDITED, &edit_rel, size));
                }
                Fetched::Found(edit_rel, size) => files.push(copied(dest, EDITED, &edit_rel, size)),
                Fetched::Refused => return Ok(Outcome::Refreshed),
                Fetched::WontFit => leave_out(name),
                // The original is the photo: kept, the edit left out.
                Fetched::Missing => {}
            }
        }
    }
    Ok(Outcome::Copied(files.clone()))
}

/// The name an edited version takes beside its original, as an iPhone names the two to a
/// computer it is plugged into: `IMG_0001.HEIC`'s edit is `IMG_E0001.JPG`. A name of another
/// shape gets `-edited` after it, so the two still sort together.
fn edit_stem(stem: &str) -> String {
    match stem.strip_prefix("IMG_") {
        Some(rest) => format!("IMG_E{rest}"),
        None => format!("{stem}-edited"),
    }
}

fn copied(dest: &Dest, part: &str, path: &str, size: u64) -> Copied {
    Copied {
        source: dest.source.into(),
        item: dest.item.clone(),
        part: part.into(),
        path: path.into(),
        size: size as i64,
        version: None,
    }
}

/// The size Apple gives for a record's file, when it gives one.
fn size_of(record: &serde_json::Value, resource: &str) -> Option<u64> {
    record
        .pointer(&format!("/fields/{resource}/value/size"))
        .and_then(serde_json::Value::as_u64)
}

enum Fetched {
    Done(String, u64),
    /// Already in the folder, whole: taken as it is, left untouched.
    Found(String, u64),
    /// Apple refused the link (expired, 401/403/410).
    Refused,
    /// Apple has no such file (404).
    Missing,
    /// This drive can't hold this file, though it takes others ([`only_this_file`]).
    WontFit,
}

/// One file into `dir`: taken as it is when already there whole, otherwise downloaded under a
/// free name and checked against the size Apple gives. `Err` an outage that ends the pass.
async fn fetch(
    http: &reqwest::Client,
    folder: &Path,
    taken: &Arc<Mutex<Names>>,
    dir: &str,
    name: &str,
    url: &str,
    expected: Option<u64>,
) -> Result<Fetched, String> {
    // Already there whole: the first of `name`, `name 2`, … on disk that no other photo has
    // and that is the size Apple gives (two photos may share a name; each has its own file).
    if let Some(size) = expected {
        let found = taken
            .lock()
            .map(|mut t| t.adopt(folder, dir, name, size))
            .unwrap_or(None);
        if let Some(rel) = found {
            return Ok(Fetched::Found(rel, size));
        }
    }
    let rel = taken
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .reserve(folder, dir, name);
    let path = folder.join(&rel);
    // The name was made one plain file name, but nothing is written until that is proven:
    // a file anywhere but directly in the month's folder is left out, never created.
    let month = folder.join(dir);
    if !crate::saving::directly_in(&month, &path) {
        return Ok(Fetched::Missing);
    }
    if let Err(e) = tokio::fs::create_dir_all(&month).await {
        return Err(disk_trouble(e.kind(), &e.to_string(), folder));
    }
    // A `.part` under this name is what a download cut short by a quit or a crash left behind:
    // no other is being written (passes never overlap, and this name was given to this file
    // alone). Left there, it refused the new download, the pass ended on it, and as the same
    // photo came first again every pass after it did too: nothing more was ever backed up.
    // Only a file or a link goes, never what a link points to.
    let part = crate::fetch::part_of(&path);
    if tokio::fs::symlink_metadata(&part)
        .await
        .is_ok_and(|m| !m.is_dir())
    {
        if let Err(e) = tokio::fs::remove_file(&part).await {
            return Err(disk_trouble(e.kind(), &e.to_string(), folder));
        }
    }
    match stream_to_new_file(http, url, &path).await {
        Ok(size) if expected.is_none_or(|e| e == size) => Ok(Fetched::Done(rel, size)),
        Ok(_) => {
            // Shorter or longer than Apple said: not kept, and tried again next pass.
            tokio::fs::remove_file(&path).await.ok();
            Err("A download arrived incomplete. It's tried again shortly.".into())
        }
        Err(f) => match (f.status, f.disk) {
            (_, Some(kind)) if only_this_file(kind, expected, fd::free_space(folder)) => {
                Ok(Fetched::WontFit)
            }
            (_, Some(kind)) => Err(disk_trouble(kind, &f.message, folder)),
            (Some(401 | 403 | 410), _) => Ok(Fetched::Refused),
            (Some(404), _) => Ok(Fetched::Missing),
            // Offline, Apple busy or refusing service: the pass ends, and carries on later.
            _ => Err(f.message),
        },
    }
}

/// Whether the disk refused this one file and would take the next: too large for its format, or
/// a name it doesn't allow. Read as the disk's trouble, a 4 GB video on a FAT32 drive ended every
/// pass, and as the newest come first, no older photo was ever backed up. Windows can call that a
/// full disk, so full with room for the file, past FAT32's limit, is the same.
fn only_this_file(kind: std::io::ErrorKind, size: Option<u64>, free: Option<u64>) -> bool {
    use std::io::ErrorKind::{FileTooLarge, InvalidFilename, StorageFull};
    match kind {
        FileTooLarge | InvalidFilename => true,
        StorageFull => size.is_some_and(|s| s > u64::from(u32::MAX) && free.is_some_and(|f| f > s)),
        _ => false,
    }
}

/// The disk's trouble, in words a person can act on.
fn disk_trouble(kind: std::io::ErrorKind, message: &str, folder: &Path) -> String {
    match kind {
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => format!(
            "The backup drive is full. Free up space on it, or choose another folder. ({})",
            folder.display()
        ),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
            format!(
                "Skykeep can't write to the backup folder: {}. Choose another folder.",
                folder.display()
            )
        }
        _ => format!("The backup folder couldn't be written: {message}"),
    }
}

/// `Photos/<year>/<month>`, by the day it was taken on this computer's clock.
fn month_folder(taken_at: i64) -> String {
    format!("Photos/{}", month_of(taken_at))
}

/// `<year>/<month>`, by the day it was taken on this computer's clock.
pub(crate) fn month_of(taken_at: i64) -> String {
    let zone = jiff::tz::TimeZone::system();
    let (y, m) = jiff::Timestamp::from_second(taken_at)
        .map(|t| t.to_zoned(zone).date())
        .map_or((1970, 1), |d| (d.year(), d.month()));
    format!("{y:04}/{m:02}")
}

/// The names in the backup folder: those a photo has (recorded, found or being copied), and
/// those on disk, compared ignoring case (a backup drive is often exFAT or NTFS, where
/// `IMG_1.HEIC` and `img_1.heic` are one file). Kept apart: a file on disk is not yet any
/// photo's, so a photo can find its own among them.
pub(crate) struct Names {
    claimed: HashSet<String>,
    on_disk: HashMap<String, HashSet<String>>,
}

impl Names {
    pub(crate) fn new(claimed: HashSet<String>) -> Self {
        Names {
            claimed,
            on_disk: HashMap::new(),
        }
    }

    /// `name`, then `name 2`, `name 3`, … in `dir`. The name is the photo's owner's (a Shared
    /// Library's are other people's), so it is made one plain file name first, the same way a
    /// single download is ([`crate::names::file_name`]): `../../x` or `a\b` would otherwise put
    /// the file outside the month's folder.
    fn candidates<'a>(dir: &'a str, name: &str) -> impl Iterator<Item = String> + 'a {
        let name = crate::names::file_name(name, "Photo");
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.clone(), String::new()),
        };
        (1..).map(move |n| {
            if n == 1 {
                format!("{dir}/{stem}{ext}")
            } else {
                format!("{dir}/{stem} {n}{ext}")
            }
        })
    }

    fn present(&mut self, folder: &Path, dir: &str, rel: &str) -> bool {
        let listed = self.on_disk.entry(dir.to_lowercase()).or_insert_with(|| {
            std::fs::read_dir(folder.join(dir))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| {
                    format!(
                        "{}/{}",
                        dir.to_lowercase(),
                        e.file_name().to_string_lossy().to_lowercase()
                    )
                })
                .collect()
        });
        listed.contains(&rel.to_lowercase())
    }

    /// A file already on disk for this photo: the first of `name`, `name 2`, … that is there,
    /// is no other photo's, and is `size` bytes. Claimed when found.
    fn adopt(&mut self, folder: &Path, dir: &str, name: &str, size: u64) -> Option<String> {
        for rel in Self::candidates(dir, name) {
            if !self.present(folder, dir, &rel) {
                return None;
            }
            let key = rel.to_lowercase();
            if !self.claimed.contains(&key)
                && std::fs::metadata(folder.join(&rel)).map(|m| m.len()).ok() == Some(size)
            {
                self.claimed.insert(key);
                return Some(rel);
            }
        }
        None
    }

    /// A file written this run that no photo has after all: on disk, for its photo to find.
    fn release(&mut self, rel: &str) {
        let key = rel.to_lowercase();
        self.claimed.remove(&key);
        if let Some((dir, _)) = key.rsplit_once('/') {
            if let Some(listed) = self.on_disk.get_mut(dir) {
                listed.insert(key.clone());
            }
        }
    }

    /// A name for a new file: the first of `name`, `name 2`, … neither on disk nor any photo's.
    fn reserve(&mut self, folder: &Path, dir: &str, name: &str) -> String {
        for rel in Self::candidates(dir, name) {
            let key = rel.to_lowercase();
            if !self.claimed.contains(&key) && !self.present(folder, dir, &rel) {
                self.claimed.insert(key);
                return rel;
            }
        }
        unreachable!("a free name is always found")
    }
}

/// The file dated the day the photo was taken, as a camera's own files are.
async fn dated(path: &Path, taken_at: i64) {
    let path = path.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        let when = std::time::UNIX_EPOCH + Duration::from_secs(taken_at.max(0) as u64);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(when))
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shared album keeps the folder its photos went to, renamed or not; new ones get their
    /// title as a safe name, two of one title told apart.
    #[test]
    fn a_shared_album_keeps_its_folder() {
        let recorded = [Copied {
            source: SHARED.into(),
            item: "z1/p".into(),
            part: ORIGINAL.into(),
            path: "Shared Albums/Goa/IMG_1.JPG".into(),
            size: 1,
            version: None,
        }];
        let albums = [
            ("z1".to_string(), Some("Goa, renamed".to_string())),
            ("z2".into(), Some("goa".into())),
            ("z3".into(), Some("../../away".into())),
            ("z4".into(), None),
        ];
        let dirs = shared_dirs(&recorded, &albums);
        assert_eq!(dirs["z1"], "Shared Albums/Goa");
        assert_eq!(dirs["z2"], "Shared Albums/goa 2");
        assert_eq!(dirs["z3"], "Shared Albums/away");
        assert_eq!(dirs["z4"], "Shared Albums/Shared Album");
    }

    /// A backup writes only into its own folder: a new one, or one made before the mark, is
    /// marked; a mount point left empty by a drive not mounted is refused, with nothing written
    /// and the record kept.
    #[test]
    fn a_backup_writes_only_into_its_own_folder() {
        let base = std::env::temp_dir().join(format!("skykeep-marker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let copied = |path: &str, size: i64| quince_core::backup::Copied {
            source: "photos".into(),
            item: path.into(),
            part: "original".into(),
            path: path.into(),
            size,
            version: None,
        };
        // New: nothing recorded yet, so the folder is marked and written to.
        let new = base.join("new");
        std::fs::create_dir_all(&new).unwrap();
        assert!(ready(&new, &[]).is_ok());
        assert!(new.join(MARKER).is_file());

        // Made before the mark: it holds a recorded file, so it is marked.
        let old = base.join("old");
        std::fs::create_dir_all(old.join("Photos/2026/11")).unwrap();
        std::fs::write(old.join("Photos/2026/11/IMG_1.JPG"), b"12345").unwrap();
        let record = [
            copied("Photos/2026/11/IMG_1.JPG", 5),
            copied("Photos/2026/11/IMG_2.JPG", 9),
        ];
        assert!(ready(&old, &record).is_ok());
        assert!(old.join(MARKER).is_file());

        // A mount point the drive is not mounted on: empty, though the record names files.
        let unmounted = base.join("nas");
        std::fs::create_dir_all(&unmounted).unwrap();
        assert!(ready(&unmounted, &record).is_err());
        assert_eq!(
            std::fs::read_dir(&unmounted).unwrap().count(),
            0,
            "nothing written"
        );

        // Marked: written to, whatever the record says.
        std::fs::write(unmounted.join(MARKER), b"").unwrap();
        assert!(ready(&unmounted, &record).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn names_never_collide_on_disk_or_between_copies() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        std::fs::create_dir_all(folder.join("Photos/2026/11")).unwrap();
        std::fs::write(folder.join("Photos/2026/11/IMG_1.HEIC"), b"x").unwrap();
        let mut names = Names::new(HashSet::new());
        let a = names.reserve(folder, "Photos/2026/11", "IMG_1.HEIC");
        let b = names.reserve(folder, "Photos/2026/11", "IMG_1.HEIC");
        let c = names.reserve(folder, "Photos/2026/11", "img_1.heic");
        assert_eq!(a, "Photos/2026/11/IMG_1 2.HEIC");
        assert_eq!(b, "Photos/2026/11/IMG_1 3.HEIC");
        assert_eq!(
            c, "Photos/2026/11/img_1 4.heic",
            "names differing only in case"
        );
    }

    /// Two photos of one name, copied as `IMG_7.HEIC` and `IMG_7 2.HEIC`, are each found again
    /// as they are (a folder pointed at again): neither is copied a second time.
    #[test]
    fn photos_sharing_a_name_each_find_their_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let month = folder.join("Photos/2024/03");
        std::fs::create_dir_all(&month).unwrap();
        std::fs::write(month.join("IMG_7.HEIC"), vec![0u8; 10]).unwrap();
        std::fs::write(month.join("IMG_7 2.HEIC"), vec![0u8; 20]).unwrap();
        let mut names = Names::new(HashSet::new());
        assert_eq!(
            names
                .adopt(folder, "Photos/2024/03", "IMG_7.HEIC", 10)
                .as_deref(),
            Some("Photos/2024/03/IMG_7.HEIC")
        );
        assert_eq!(
            names
                .adopt(folder, "Photos/2024/03", "IMG_7.HEIC", 20)
                .as_deref(),
            Some("Photos/2024/03/IMG_7 2.HEIC")
        );
        // A third of that name has no file yet: none found, and a new name taken for it.
        assert_eq!(
            names.adopt(folder, "Photos/2024/03", "IMG_7.HEIC", 30),
            None
        );
        assert_eq!(
            names.reserve(folder, "Photos/2024/03", "IMG_7.HEIC"),
            "Photos/2024/03/IMG_7 3.HEIC"
        );
    }

    /// A Shared Library photo's name is someone else's: whatever it holds, the file it is
    /// copied to, and any file found for it, sits directly in the month's folder.
    #[test]
    fn hostile_names_stay_in_the_month_folder() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let month = "Photos/2026/11";
        std::fs::create_dir_all(folder.join(month)).unwrap();
        // A file outside, where `../x` points: never taken as this photo's.
        std::fs::write(folder.join("Photos/2026/x.JPG"), vec![0u8; 5]).unwrap();
        let mut names = Names::new(HashSet::new());
        for hostile in [
            "../x.JPG",
            "../../../../.config/autostart/x.desktop",
            "a/b.JPG",
            "a\\b.JPG",
            "..",
            ".",
            "CON",
            "CON.JPG",
            "x\0y.JPG",
            "/etc/passwd",
            "C:\\Windows\\x.JPG",
            "name:stream.JPG",
            "",
        ] {
            assert_eq!(names.adopt(folder, month, hostile, 5), None, "{hostile:?}");
            let rel = names.reserve(folder, month, hostile);
            let path = folder.join(&rel);
            assert!(
                crate::saving::directly_in(&folder.join(month), &path),
                "{hostile:?} became {rel:?}"
            );
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            assert!(!name.contains('\0') && !name.starts_with('.'), "{name:?}");
            let stem = name.split('.').next().unwrap_or_default().to_uppercase();
            assert_ne!(stem, "CON", "{name:?}");
        }
    }

    /// Apple's files, by path: what each download link answers.
    async fn apple(files: &[(&str, Vec<u8>)]) -> wiremock::MockServer {
        let server = wiremock::MockServer::start().await;
        for (path, bytes) in files {
            wiremock::Mock::given(wiremock::matchers::path(*path))
                .respond_with(wiremock::ResponseTemplate::new(200).set_body_bytes(bytes.clone()))
                .mount(&server)
                .await;
        }
        server
    }

    fn names(claimed: &[&str]) -> Arc<Mutex<Names>> {
        Arc::new(Mutex::new(Names::new(
            claimed.iter().map(|p| p.to_lowercase()).collect(),
        )))
    }

    fn listed(dir: &Path) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        out.sort();
        out
    }

    /// Two different photos named IMG_0001.JPG taken the same month, of the same size (the
    /// hardest case: no size tells them apart): both kept, each its own bytes. Run again over
    /// the folder (the record lost, a folder pointed at again), each finds its own file and
    /// nothing is fetched, written or renamed; a third of that name gets a third file.
    #[tokio::test(flavor = "multi_thread")]
    async fn two_photos_of_one_name_in_one_month_both_survive_every_run() {
        let (a, b, c) = (vec![1u8; 100], vec![2u8; 100], vec![3u8; 40]);
        let server = apple(&[("/a", a.clone()), ("/b", b.clone()), ("/c", c.clone())]).await;
        let http = reqwest::Client::new();
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let month = "Photos/2026/01";
        let get = |taken: Arc<Mutex<Names>>, link: &'static str, size: usize| {
            let (http, url) = (http.clone(), format!("{}{link}", server.uri()));
            async move {
                fetch(
                    &http,
                    folder,
                    &taken,
                    month,
                    "IMG_0001.JPG",
                    &url,
                    Some(size as u64),
                )
                .await
                .unwrap()
            }
        };

        let first = names(&[]);
        let Fetched::Done(ra, 100) = get(Arc::clone(&first), "/a", 100).await else {
            panic!("a not copied")
        };
        let Fetched::Done(rb, 100) = get(Arc::clone(&first), "/b", 100).await else {
            panic!("b not copied")
        };
        assert_eq!(ra, "Photos/2026/01/IMG_0001.JPG");
        assert_eq!(rb, "Photos/2026/01/IMG_0001 2.JPG");
        assert_eq!(std::fs::read(folder.join(&ra)).unwrap(), a);
        assert_eq!(std::fs::read(folder.join(&rb)).unwrap(), b);
        let asked = server.received_requests().await.unwrap().len();
        assert_eq!(asked, 2);

        // Run again with nothing recorded: each found as it is, none fetched again.
        let again = names(&[]);
        let Fetched::Found(fa, _) = get(Arc::clone(&again), "/a", 100).await else {
            panic!("a fetched again")
        };
        let Fetched::Found(fb, _) = get(Arc::clone(&again), "/b", 100).await else {
            panic!("b fetched again")
        };
        assert_ne!(fa, fb, "never both taken as one file");
        assert_eq!(server.received_requests().await.unwrap().len(), asked);

        // Run again with both recorded: a third photo of that name is a third file.
        let recorded = names(&[&ra, &rb]);
        let Fetched::Done(rc, 40) = get(recorded, "/c", 40).await else {
            panic!("c not copied")
        };
        assert_eq!(rc, "Photos/2026/01/IMG_0001 3.JPG");
        assert_eq!(
            listed(&folder.join(month)),
            ["IMG_0001 2.JPG", "IMG_0001 3.JPG", "IMG_0001.JPG"]
        );
        assert_eq!(std::fs::read(folder.join(&ra)).unwrap(), a, "a untouched");
        assert_eq!(std::fs::read(folder.join(&rb)).unwrap(), b, "b untouched");
        assert_eq!(std::fs::read(folder.join(&rc)).unwrap(), c);
    }

    /// Skykeep quit (or the computer slept for good) half way through a video: its `.part` is
    /// left. The next pass copies that photo whole all the same; the leftover never ends the
    /// pass, so it never stops every pass after it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_download_cut_short_by_a_quit_never_stalls_the_backup() {
        let video = vec![7u8; 5000];
        let server = apple(&[("/v", video.clone())]).await;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let month = "Photos/2026/02";
        std::fs::create_dir_all(folder.join(month)).unwrap();
        std::fs::write(folder.join(month).join("IMG_0002.MOV.part"), [0u8; 1200]).unwrap();

        let got = fetch(
            &reqwest::Client::new(),
            folder,
            &names(&[]),
            month,
            "IMG_0002.MOV",
            &format!("{}/v", server.uri()),
            Some(5000),
        )
        .await;
        let Ok(Fetched::Done(rel, 5000)) = got else {
            panic!("the backup stopped on a leftover part")
        };
        assert_eq!(rel, "Photos/2026/02/IMG_0002.MOV");
        assert_eq!(std::fs::read(folder.join(&rel)).unwrap(), video);
        assert_eq!(
            listed(&folder.join(month)),
            ["IMG_0002.MOV"],
            "nothing left over"
        );
    }

    #[test]
    fn a_photo_goes_under_the_month_it_was_taken() {
        // 15 Jul 2025, midday UTC: July in every time zone.
        assert!(month_folder(1_752_580_800).ends_with("/2025/07"));
        assert!(month_folder(1_752_580_800).starts_with("Photos/"));
    }

    fn still(id: &str) -> Photo {
        Photo {
            id: id.into(),
            master: format!("M{id}"),
            taken_at: 1_767_268_800,
            added_at: None,
            kind: Kind::Image,
            width: 1,
            height: 1,
            duration: None,
            filename: Some("IMG_0001.HEIC".into()),
            size: None,
            uti: None,
            favorite: false,
            hidden: false,
            deleted: false,
            deleted_at: None,
            expunge_at: None,
            title: None,
            caption: None,
            rating: 0,
            keywords: Vec::new(),
            latitude: None,
            longitude: None,
            rendered: 0,
            subtype: 0,
            burst: None,
            burst_pick: false,
            burst_count: 0,
            live_size: None,
            change_tag: None,
        }
    }

    /// A photo edited on an iPhone keeps both in the backup: the original as shot and the edit
    /// beside it, named as the iPhone names it (`IMG_E0001.JPG`), each recorded as its own
    /// part. Restored from the backup, the edit is there. A photo never edited keeps its
    /// original alone, and nothing more is asked of Apple for it.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_edited_photo_keeps_its_edit_beside_the_original() {
        let (original, edit) = (vec![1u8; 300], vec![2u8; 120]);
        let server = apple(&[
            ("/orig/IMG_0001.HEIC", original.clone()),
            ("/edit/IMG_E0001.JPG", edit.clone()),
        ])
        .await;
        let master = serde_json::json!({ "recordName": "MA", "recordType": "CPLMaster", "fields": {
            "filenameEnc": { "value": "SU1HXzAwMDEuSEVJQw==" },
            "resOriginalFileType": { "value": "public.heic" },
            "resOriginalRes": { "value": {
                "downloadURL": format!("{}/orig/${{f}}", server.uri()), "size": 300 } }
        }});
        let edited = serde_json::json!({ "recordName": "A", "recordType": "CPLAsset", "fields": {
            "adjustmentType": { "value": "com.apple.photo" },
            "resJPEGFullFileType": { "value": "public.jpeg" },
            "resJPEGFullRes": { "value": {
                "downloadURL": format!("{}/edit/${{f}}", server.uri()), "size": 120 } }
        }});
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let http = reqwest::Client::new();
        let dest = |item: &str| Dest {
            place: None,
            dir: "Photos/2026/01".into(),
            source: PHOTOS,
            item: item.into(),
        };

        let photo = still("A");
        let Outcome::Copied(files) = copy_one(
            &http,
            folder,
            &photo,
            &dest("A"),
            &edited,
            &master,
            &names(&[]),
        )
        .await
        .unwrap() else {
            panic!("not copied")
        };
        let parts: Vec<(&str, &str)> = files
            .iter()
            .map(|c| (c.part.as_str(), c.path.as_str()))
            .collect();
        assert_eq!(
            parts,
            [
                (ORIGINAL, "Photos/2026/01/IMG_0001.HEIC"),
                (EDITED, "Photos/2026/01/IMG_E0001.JPG"),
            ]
        );
        assert_eq!(files[1].size, 120);
        assert_eq!(
            std::fs::read(folder.join(&files[0].path)).unwrap(),
            original
        );
        assert_eq!(std::fs::read(folder.join(&files[1].path)).unwrap(), edit);

        // A camera's RAW beside its JPEG: both are copied, under one name.
        let mut pair = master.clone();
        pair["fields"]["resOriginalAltFileType"] =
            serde_json::json!({ "value": "com.adobe.raw-image" });
        pair["fields"]["resOriginalAltRes"] = serde_json::json!({ "value": {
            "downloadURL": format!("{}/edit/IMG_E0001.JPG", server.uri()), "size": 120 } });
        let raw = tempfile::tempdir().unwrap();
        let bare = serde_json::json!({ "recordName": "C", "recordType": "CPLAsset", "fields": {} });
        let Outcome::Copied(files) = copy_one(
            &http,
            raw.path(),
            &still("C"),
            &dest("C"),
            &bare,
            &pair,
            &names(&[]),
        )
        .await
        .unwrap() else {
            panic!("not copied")
        };
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].part, SECOND);
        assert_eq!(files[1].path, "Photos/2026/01/IMG_0001.DNG");
        assert_eq!(
            std::fs::read(raw.path().join(&files[1].path)).unwrap(),
            edit
        );

        // Never edited: the original alone, in a folder of its own.
        let plain =
            serde_json::json!({ "recordName": "B", "recordType": "CPLAsset", "fields": {} });
        let other = tempfile::tempdir().unwrap();
        let asked = server.received_requests().await.unwrap().len();
        let Outcome::Copied(files) = copy_one(
            &http,
            other.path(),
            &still("B"),
            &dest("B"),
            &plain,
            &master,
            &names(&[]),
        )
        .await
        .unwrap() else {
            panic!("not copied")
        };
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].part, ORIGINAL);
        assert_eq!(server.received_requests().await.unwrap().len(), asked + 1);
        assert_eq!(
            listed(&other.path().join("Photos/2026/01")),
            ["IMG_0001.HEIC"]
        );
    }

    /// The app a backup runs in, with Apple played by a local server.
    #[derive(Clone)]
    struct Desk {
        library: Arc<LibraryLock>,
        apple: String,
        synced: Vec<PathBuf>,
    }

    impl Host for Desk {
        fn library(&self) -> &LibraryLock {
            &self.library
        }
        fn cloudkit(&self) -> BoxFuture<'_, Result<Service, String>> {
            Box::pin(async { Ok((reqwest::Client::new(), self.apple.clone(), Vec::new())) })
        }
        fn drive(&self) -> BoxFuture<'_, Result<(Service, String), String>> {
            Box::pin(async { Err("not asked for here".into()) })
        }
        fn synced(&self, _: &quince_core::Library) -> Vec<PathBuf> {
            self.synced.clone()
        }
        fn hidden_open(&self) -> bool {
            true
        }
        fn tell(&self, _: Status) {}
        fn send_changes(&self) {}
        fn spawn(&self, _: BoxFuture<'static, ()>) {}
    }

    /// Photo `A`, 300 bytes, sent `slowly`; with `raw`, 120 bytes, beside it.
    async fn desk(folder: &Path, raw: bool, slowly: Duration) -> (Desk, wiremock::MockServer) {
        use wiremock::{matchers, Mock, ResponseTemplate};
        let server = apple(&[("/raw", vec![2u8; 120])]).await;
        Mock::given(matchers::path("/orig"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(vec![1u8; 300])
                    .set_delay(slowly),
            )
            .mount(&server)
            .await;
        let mut master = serde_json::json!({
            "recordName": "MA", "recordType": "CPLMaster", "recordChangeTag": "1", "fields": {
                "filenameEnc": { "value": "SU1HXzAwMDEuSEVJQw==" },
                "resOriginalFileType": { "value": "public.heic" },
                "resOriginalRes": { "value": {
                    "downloadURL": format!("{}/orig", server.uri()), "size": 300 } }
            }
        });
        if raw {
            master["fields"]["resOriginalAltFileType"] =
                serde_json::json!({ "value": "com.adobe.raw-image" });
            master["fields"]["resOriginalAltRes"] = serde_json::json!({ "value": {
                "downloadURL": format!("{}/raw", server.uri()), "size": 120 } });
        }
        let asset = serde_json::json!({
            "recordName": "A", "recordType": "CPLAsset", "recordChangeTag": "1", "fields": {}
        });
        Mock::given(matchers::path_regex("records/lookup$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "records": [asset, master] })),
            )
            .mount(&server)
            .await;
        let mut library = quince_core::Library::in_memory().unwrap();
        library.put_photos(&[still("A")]).unwrap();
        library
            .set_state(FOLDER_KEY, &folder.display().to_string())
            .unwrap();
        let desk = Desk {
            library: Arc::new(LibraryLock::new(library, None)),
            apple: server.uri(),
            synced: Vec::new(),
        };
        (desk, server)
    }

    /// The backup pointed at another drive while the first is being copied to: that copy stops,
    /// nothing of it counts for the new folder, and the new one gets everything. Recorded all
    /// the same, the new folder read as a drive not connected, and nothing was backed up again.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_backup_pointed_elsewhere_midway_starts_whole_there() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (desk, _server) = desk(old.path(), false, Duration::from_millis(1500)).await;
        let began = std::time::Instant::now();
        let (host, at) = (desk.clone(), old.path().to_path_buf());
        let copying = tokio::spawn(async move { photos_pass(&host, &at).await });
        tokio::time::sleep(Duration::from_millis(500)).await;
        set(&desk, Some(new.path().display().to_string()), false, false)
            .await
            .unwrap();
        copying.await.unwrap().unwrap();
        assert!(began.elapsed() < Duration::from_millis(1400), "stopped");
        assert!(desk.library.lock().await.backup_files().unwrap().is_empty());
        // A copy that lands after the change is not the new folder's either.
        let late = [copied(
            &Dest {
                place: None,
                dir: String::new(),
                source: PHOTOS,
                item: "A".into(),
            },
            ORIGINAL,
            "Photos/2026/01/IMG_0001.HEIC",
            300,
        )];
        assert!(!record(&desk, old.path(), &late).await.unwrap());

        photos_pass(&desk, new.path()).await.unwrap();
        let files = desk.library.lock().await.backup_files().unwrap();
        assert_eq!(files.len(), 1);
        assert!(new.path().join(&files[0].path).is_file());
    }

    /// The iCloud Drive folder, or one in it, is refused as the backup's; one saved there before
    /// never lets Free Up Space remove anything, and backup can still be turned off.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_backup_in_icloud_itself_is_refused_and_frees_nothing() {
        let home = tempfile::tempdir().unwrap();
        let bad = home.path().join("iCloud Drive/Backup");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join(MARKER), b"").unwrap();
        // Saved there by an earlier version.
        let (mut desk, server) = desk(&bad, false, Duration::ZERO).await;
        desk.synced = vec![home.path().join("iCloud Drive")];
        let ids = || vec!["A".to_string()];
        assert!(crate::free_up::run(&desk, ids())
            .await
            .unwrap_err()
            .contains("in iCloud"));
        assert!(crate::free_up::run_drive(&desk, ids())
            .await
            .unwrap_err()
            .contains("in iCloud"));
        assert!(server.received_requests().await.unwrap().is_empty());

        set(&desk, None, false, false).await.unwrap();
        assert!(folder(&desk).await.is_none(), "off");
        let chosen = Some(bad.display().to_string());
        assert!(set(&desk, chosen, false, false)
            .await
            .unwrap_err()
            .contains("in iCloud"));
        assert!(folder(&desk).await.is_none(), "not saved");
    }

    /// A RAW and JPEG pair backed up when only one of the two was copied: the other is fetched
    /// on the next pass, the one already there left as it is, and Apple is asked only once.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_pair_backed_up_as_one_file_gets_its_other() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let (desk, server) = desk(folder, true, Duration::ZERO).await;
        let month = month_folder(still("A").taken_at);
        std::fs::create_dir_all(folder.join(&month)).unwrap();
        std::fs::write(folder.join(&month).join("IMG_0001.HEIC"), [1u8; 300]).unwrap();
        let dest = Dest {
            place: None,
            dir: month.clone(),
            source: PHOTOS,
            item: "A".into(),
        };
        let had = copied(&dest, ORIGINAL, &format!("{month}/IMG_0001.HEIC"), 300);
        desk.library.lock().await.backup_copied(&[had]).unwrap();

        second_originals(&desk, folder, false).await.unwrap();
        photos_pass(&desk, folder).await.unwrap();
        assert_eq!(
            listed(&folder.join(&month)),
            ["IMG_0001.DNG", "IMG_0001.HEIC"]
        );
        assert_eq!(desk.library.lock().await.backup_files().unwrap().len(), 2);
        let asked = server.received_requests().await.unwrap();
        assert!(
            asked.iter().all(|r| r.url.path() != "/orig"),
            "the file already there is not fetched again"
        );
        second_originals(&desk, folder, false).await.unwrap();
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            asked.len(),
            "looked for once"
        );
    }

    /// A link refused after a photo's first file arrived: tried again, that file is found, not
    /// fetched a second time beside itself.
    #[test]
    fn a_file_let_go_of_is_found_on_the_next_try() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let month = "Photos/2026/01";
        std::fs::create_dir_all(folder.join(month)).unwrap();
        let mut names = Names::new(HashSet::new());
        let rel = names.reserve(folder, month, "IMG_1.HEIC");
        std::fs::write(folder.join(&rel), [0u8; 9]).unwrap();
        names.release(&rel);
        assert_eq!(names.adopt(folder, month, "IMG_1.HEIC", 9), Some(rel));
    }

    /// One file a drive can't hold is that file's trouble; a full or read-only drive is the
    /// drive's, and ends the pass.
    #[test]
    fn a_file_the_drive_cannot_hold_is_told_from_a_full_drive() {
        use std::io::ErrorKind::{FileTooLarge, PermissionDenied, StorageFull};
        let film = Some(5_000_000_000);
        assert!(only_this_file(FileTooLarge, film, None));
        // FAT32 on Windows: "full", with room for it.
        assert!(only_this_file(StorageFull, film, Some(90_000_000_000)));
        assert!(!only_this_file(StorageFull, film, Some(1_000)));
        assert!(!only_this_file(
            StorageFull,
            Some(3_000_000),
            Some(4_000_000)
        ));
        assert!(!only_this_file(
            PermissionDenied,
            film,
            Some(90_000_000_000)
        ));
    }
}
