//! A file's own bytes written through the folder: kept on this computer first, then sent to
//! Apple behind the app writing them.
//!
//! An app saving a file never waits on the network. What it writes goes into a private copy;
//! a few seconds after the last program closes it, the copy goes to Apple. A file saved over
//! gets its new contents in place — the same file at Apple, its id, shares and version history
//! kept, so an app on another device that follows it still has it (#24) — and a file changed
//! on another device meanwhile is never overwritten: Apple refuses a write over a version that
//! is no longer its own, and this computer's version is kept beside it as a conflicted copy.
//! What is waiting to go is written down, so a restart, a crash or an hour offline loses
//! nothing: it goes when it can.

use crate::Remote;
use quince_core::drive::DriveItem;
use quince_core::problem::Kind;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

/// How long a file must be left alone after its last writer closes before it is sent: one
/// save is often several writes and closes, and a scratch file often lives a second.
pub const SETTLE: Duration = Duration::from_secs(2);

/// One file written through the folder and not yet at Apple as written.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    /// The folder it goes into (Apple's id).
    pub folder: String,
    /// Its name, extension and all, as the folder shows it.
    pub name: String,
    /// The Apple file it will replace, as it was when this computer's copy was taken: its
    /// version tells whether it changed elsewhere since. `None` for a new file.
    pub replaces: Option<DriveItem>,
    /// Programs that have it open now (not kept across restarts).
    #[serde(skip)]
    pub open: u32,
    /// Written since it was last sent.
    pub dirty: bool,
    /// Bumped on every write: a send is only counted done for the bytes it sent.
    #[serde(skip)]
    pub generation: u64,
    pub modified: SystemTime,
    /// A send of it is waiting or under way (one at a time; not kept across restarts).
    #[serde(skip)]
    pub sender: bool,
    /// Since when nothing has touched it: it is sent once left alone (SETTLE).
    #[serde(skip)]
    pub quiet_since: Option<std::time::Instant>,
    /// On its way to Apple right now.
    #[serde(skip)]
    pub sending: bool,
    /// Apple refused these bytes for good (`crate::Failed::settled`): not tried again until the
    /// file is written again. Not kept across restarts: a start tries it once more.
    #[serde(skip)]
    pub settled: bool,
    /// Why the last try did not go, said once it has failed (cleared when it goes).
    #[serde(skip)]
    pub failure: Option<String>,
    /// The kind of that failure, for the window's words in the reader's language.
    #[serde(skip)]
    pub failure_kind: Option<Kind>,
    /// A program has it open to write: set as it is opened for writing (or made), cleared once
    /// the last one closes it. Kept across restarts, unlike `open`: still set at a start, the
    /// app was stopped part way through it (killed during a copy of a large file, or a second
    /// save rewriting it), and its bytes are only part of what was being written. Sent as
    /// finished, the half was put at Apple as the file. Such a file stays here, shown, and goes
    /// only once it is written again and closed (`Writes::take_back`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writing: bool,
}

/// Said of a file the app was stopped while writing: its bytes are not all there.
pub const CUT_OFF: &str = "Skykeep stopped while this file was being written, so it was not sent. Save or copy it again to send it.";

/// Said of a file this computer's disk would not take all of.
pub const NOT_WHOLE: &str = "This file couldn't be written whole on this computer, so it was not sent. Check the free space, then save or copy it again.";

impl Pending {
    /// Cut off part way, when the app stopped (`Writes::take_back`) or the disk refused the rest,
    /// and not opened to write since (`writing`): only part of a file, never sent as it is.
    #[must_use]
    pub fn cut_off(&self) -> bool {
        self.writing && matches!(self.failure.as_deref(), Some(CUT_OFF | NOT_WHOLE))
    }
}

/// What is waiting to go, as a person is told it: how many files, how many on their way now,
/// and the reason one would not go, if one would not.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub files: u32,
    pub sending: u32,
    pub failure: Option<String>,
    /// The kind of `failure`, for the window to say it in the reader's language.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_kind: Option<Kind>,
    /// Of `files`, those Apple refused for good (`Pending::settled`): not on their way, so no
    /// restart waits for them, and still shown with why.
    pub settled: u32,
    /// Of `files`, those open in a program that lets no one change them (Word, on Windows):
    /// each goes the moment that program lets go of it, and until then the person is told why
    /// it waits rather than left to wonder (`cloud_local::held_by_programs`).
    pub held: u32,
}

/// Names programs use for their own scratch files, which never leave this computer: Vim's
/// swap files and its "4913" probe, Emacs's locks and backups, LibreOffice's lock files,
/// Microsoft Office's owner files ("~$" and the document's name, there while it is open), Kate's
/// swap files, GLib's atomic-save temporaries, and anything ending "~". The same names Nextcloud
/// and Dropbox leave unsynced (Nextcloud's sync-exclude.lst).
#[must_use]
pub fn stays_local(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    name == "4913"
        || name.ends_with('~')
        || name.starts_with(".#")
        || name.starts_with(".~lock.")
        || name.starts_with("~$")
        || name.starts_with(".goutputstream-")
        || [
            ".swp",
            ".swo",
            ".swx",
            ".tmp",
            ".part",
            ".crdownload",
            ".kate-swp",
        ]
        .iter()
        .any(|s| lower.ends_with(s))
        || (name.starts_with('#') && name.ends_with('#'))
        || lower.ends_with("___jb_tmp___")
        || lower.ends_with("___jb_old___")
        || atomic_scratch(&lower)
}

/// A file written whole and renamed over the one it saves, named `<file>.tmp.<process>.<hex>`
/// as atomic-write helpers of tools and plugins writing into notes name theirs (#593; Obsidian
/// itself writes a note in place): gone a moment later, never a file.
fn atomic_scratch(lower: &str) -> bool {
    let mut parts = lower.rsplitn(3, '.');
    let (Some(hex), Some(pid), Some(rest)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    rest.ends_with(".tmp")
        && !pid.is_empty()
        && pid.bytes().all(|b| b.is_ascii_digit())
        && !hex.is_empty()
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The trash folders the freedesktop.org Trash spec puts at the top of a mount: `.Trash`,
/// shared, and `.Trash-<uid>`, one person's. GIO (GNOME Files' "Move to Trash") makes
/// `.Trash-<uid>` there for any file on a mount other than the home folder's — every file in
/// this one — and moves the file into it: here that is a hidden folder in iCloud Drive, on
/// every device, the file kept in it rather than in Recently Deleted.
#[must_use]
pub fn is_trash_folder(name: &str) -> bool {
    name == ".Trash"
        || name
            .strip_prefix(".Trash-")
            .is_some_and(|uid| !uid.is_empty() && uid.bytes().all(|b| b.is_ascii_digit()))
}

/// A conflicted copy's name, as Dropbox and OneDrive name theirs: "Report (conflicted copy
/// 2026-10-20 18:40).docx" — beside the other device's version, never over it.
#[must_use]
pub fn conflicted(name: &str, when: SystemTime) -> String {
    let secs = when
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days since 1970 as a calendar date (UTC), without a date crate for one label.
    let (y, m, d) = civil(i64::try_from(days).unwrap_or(0));
    let stamp = format!(
        "{y:04}-{m:02}-{d:02} {:02}.{:02}",
        rest / 3600,
        (rest % 3600) / 60
    );
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} (conflicted copy {stamp}).{ext}"),
        _ => format!("{name} (conflicted copy {stamp})"),
    }
}

/// Days since 1970-01-01 as (year, month, day): Howard Hinnant's civil_from_days.
fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// What waits to go, by key, and which keys changed since the journal last had them: every
/// change goes through here, so a save writes down exactly those, never the whole list.
#[derive(Default)]
pub(crate) struct Items {
    map: HashMap<u64, Pending>,
    touched: HashSet<u64>,
}

impl Items {
    pub(crate) fn get(&self, key: &u64) -> Option<&Pending> {
        self.map.get(key)
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn get_mut(&mut self, key: &u64) -> Option<&mut Pending> {
        if self.map.contains_key(key) {
            self.touched.insert(*key);
        }
        self.map.get_mut(key)
    }

    pub(crate) fn insert(&mut self, key: u64, pending: Pending) -> Option<Pending> {
        self.touched.insert(key);
        self.map.insert(key, pending)
    }

    pub(crate) fn remove(&mut self, key: &u64) -> Option<Pending> {
        let was = self.map.remove(key);
        if was.is_some() {
            self.touched.insert(*key);
        }
        was
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&u64, &Pending)> {
        self.map.iter()
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &Pending> {
        self.map.values()
    }

    /// The first that `pick` chooses, to change.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn find_mut(
        &mut self,
        mut pick: impl FnMut(&Pending) -> bool,
    ) -> Option<(u64, &mut Pending)> {
        let key = *self.map.iter().find(|(_, p)| pick(p))?.0;
        self.touched.insert(key);
        self.map.get_mut(&key).map(|p| (key, p))
    }

    /// `change` given each in turn; those it says it changed are written down next save.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn change_each(&mut self, mut change: impl FnMut(&mut Pending) -> bool) -> bool {
        let mut any = false;
        for (key, p) in &mut self.map {
            if change(p) {
                self.touched.insert(*key);
                any = true;
            }
        }
        any
    }
}

/// Whether a waiting file is written down. A scratch-named one never leaves this computer, but it
/// is still a file someone made here ("clip.part", "notes~"), kept through a restart as a disk
/// keeps it; only one set aside for an Apple file (`replaces`), a copy of what Apple still has,
/// is let go.
fn kept(p: &Pending) -> bool {
    p.dirty && (!stays_local(&p.name) || p.replaces.is_none())
}

/// Whether a waiting file is one that goes to Apple: scratch-named ones never do.
fn goes(p: &Pending) -> bool {
    p.dirty && !stays_local(&p.name)
}

/// The journal: `pending.json`, everything waiting as it last stood whole, and `pending.log`,
/// each change since, one line per file — its state, or `null` once it no longer waits. A save
/// appends the files it changed and nothing else; the two are folded together only once the
/// log outgrows the list, so a copy of thousands of files into the folder costs a line and a
/// flush per file. Rewritten whole on every save, the list cost N²/2 flushes and gigabytes
/// written for ten thousand files, on the folder's own request threads (health audit, 25 Nov).
struct Journal {
    /// `pending.log`, open to append, once the first save comes.
    log: Option<Arc<std::fs::File>>,
    /// Lines written to the log since this run began: a save waits until its own are on disk.
    written: u64,
    /// The log's size, and the list's when it was last written whole.
    log_bytes: u64,
    list_bytes: u64,
}

/// The log is folded into the list once it is past this and twice the list's size.
const FOLD_PAST: u64 = 256 * 1024;

/// How long a file this computer sent is taken as there when a listing of its folder does not
/// show it: Apple's listing can be a few seconds behind its own writes (#593).
pub const LISTING_LAG: Duration = Duration::from_secs(60);

/// How long what this computer wrote is remembered (`WrittenPast`): far longer than any listing
/// is behind.
const WRITTEN_KEPT: Duration = Duration::from_secs(600);

/// What this computer's own saves made, so a listing a moment behind them never undoes them.
/// Apple's listing can still show a file's version before a write it has just taken, or not
/// show a file just added (#593). Taken as it came, it put a file just saved here back to the
/// version before that save — the folder served the old bytes, and the next save, made over that
/// version, was refused and went beside the file as a conflicted copy — and it left a file just
/// added out, as if deleted at Apple. A version written past is never a file's version again
/// (Apple gives every version its own etag), so a listing showing one is behind, and this
/// computer's own is shown instead.
#[derive(Default)]
pub struct WrittenPast {
    files: Mutex<HashMap<String, Written>>,
}

struct Written {
    /// The version this computer's last send of the file made.
    now: DriveItem,
    /// Versions of it this computer knew before, written past.
    past: Vec<String>,
    at: std::time::Instant,
}

impl WrittenPast {
    /// `sent` is what a send from this computer made; `before` are versions of that file this
    /// computer knew before it (the one it wrote over among them).
    pub fn sent(&self, sent: &DriveItem, before: &[Option<&DriveItem>]) {
        let mut files = self
            .files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        files.retain(|_, w| w.at.elapsed() < WRITTEN_KEPT);
        let w = files
            .entry(sent.drivewsid.clone())
            .or_insert_with(|| Written {
                now: sent.clone(),
                past: Vec::new(),
                at: std::time::Instant::now(),
            });
        let older = before
            .iter()
            .flatten()
            .filter(|b| b.drivewsid == sent.drivewsid)
            .filter_map(|b| b.etag.clone())
            .chain(w.now.etag.clone());
        for etag in older {
            if Some(&etag) != sent.etag.as_ref() && !w.past.contains(&etag) {
                w.past.push(etag);
            }
        }
        // A few dozen saves back is far more than any listing is behind.
        if w.past.len() > 64 {
            w.past.drain(..w.past.len() - 64);
        }
        w.now = sent.clone();
        w.at = std::time::Instant::now();
    }

    /// This computer's own version of `listed`'s file, when `listed` is one it has written past.
    #[must_use]
    pub fn newer(&self, listed: &DriveItem) -> Option<DriveItem> {
        let files = self
            .files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let w = files.get(&listed.drivewsid)?;
        let etag = listed.etag.as_ref()?;
        w.past.contains(etag).then(|| w.now.clone())
    }

    /// Whether this computer sent `id` within `LISTING_LAG`: a listing of its folder without it
    /// is behind, never a sign it was deleted at Apple.
    #[must_use]
    pub fn just_sent(&self, id: &str) -> bool {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .is_some_and(|w| w.at.elapsed() < LISTING_LAG)
    }

    /// `id` deleted (or moved away) by this computer: a listing without it is right.
    pub fn forget(&self, id: &str) {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
    }

    /// `listed`, a folder's items as a listing has them, with this computer's own saves as they
    /// made them: each file shown at a version this computer wrote past shown at its own, and
    /// each file it sent into `folder` within `LISTING_LAG` and missing from it added.
    #[must_use]
    pub fn over(&self, folder: &str, listed: Vec<DriveItem>) -> Vec<DriveItem> {
        let files = self
            .files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if files.is_empty() {
            return listed;
        }
        let mut out: Vec<DriveItem> = listed
            .into_iter()
            .map(|i| match files.get(&i.drivewsid) {
                Some(w) if i.etag.as_ref().is_some_and(|e| w.past.contains(e)) => w.now.clone(),
                _ => i,
            })
            .collect();
        for w in files.values() {
            if w.now.parent_id.as_deref() == Some(folder)
                && w.at.elapsed() < LISTING_LAG
                && !out.iter().any(|i| i.drivewsid == w.now.drivewsid)
            {
                out.push(w.now.clone());
            }
        }
        out
    }
}

/// What is waiting to go, by inode, with its bytes in a folder of its own on disk.
pub struct Writes {
    dir: PathBuf,
    pub(crate) items: Mutex<Items>,
    journal: Mutex<Journal>,
    /// How many of the journal's lines are surely on the disk: one flush covers every line
    /// written before it, so saves arriving together share it.
    flushed: Mutex<u64>,
    /// What this computer last sent under each name ("folder/name"): the next save of that
    /// name replaces it as its own, never mistaking it for a change made elsewhere.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) sent: Mutex<HashMap<String, DriveItem>>,
    /// One send at a time per name ("folder/name"): a replace is three steps at Apple (send,
    /// old into Recently Deleted, rename), and a second save of the same name arriving
    /// between them took the name and left the first as "name 2" — measured live.
    lanes: Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>,
}

impl Writes {
    /// # Errors
    /// When the folder cannot be made.
    pub fn new(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            items: Mutex::new(Items::default()),
            journal: Mutex::new(Journal {
                log: None,
                written: 0,
                log_bytes: 0,
                list_bytes: 0,
            }),
            flushed: Mutex::new(0),
            sent: Mutex::new(HashMap::new()),
            lanes: Mutex::new(HashMap::new()),
        })
    }

    /// Where a pending file's bytes are: a folder of its own, the file named as it will be
    /// sent (Apple names an upload after the file).
    #[must_use]
    pub fn staging(&self, ino: u64, name: &str) -> PathBuf {
        self.dir.join(ino.to_string()).join(name)
    }

    /// The bytes moved when the file is renamed before it is sent.
    ///
    /// # Errors
    /// When the disk refuses.
    pub fn rename_staging(&self, ino: u64, from: &str, to: &str) -> std::io::Result<()> {
        if from == to {
            return Ok(());
        }
        std::fs::rename(self.staging(ino, from), self.staging(ino, to))?;
        // On the disk before the journal names the new name: after a crash between the journal's
        // line and the rename reaching the disk, the bytes would be under neither name it knows,
        // and the file's save would be dropped.
        sync_dir(&self.dir.join(ino.to_string()))
    }

    /// The bytes let go of, once sent or given up.
    pub fn drop_staging(&self, ino: u64) {
        let _ = std::fs::remove_dir_all(self.dir.join(ino.to_string()));
    }

    /// Files made here under a scratch-like name ("clip.part", "notes~"): never sent, kept on
    /// this computer only (`kept`), so gone if the account's copy here is removed.
    #[must_use]
    pub fn local_only(&self) -> usize {
        self.items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .filter(|p| kept(p) && !goes(p))
            .count()
    }

    /// What is waiting to go: scratch files, which never go, are not counted.
    #[must_use]
    pub fn waiting(&self) -> Waiting {
        let items = self
            .items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut w = Waiting::default();
        for p in items.values().filter(|p| goes(p)) {
            w.files += 1;
            w.sending += u32::from(p.sending);
            w.settled += u32::from(p.settled);
            if w.failure.is_none() {
                w.failure.clone_from(&p.failure);
                w.failure_kind = p.failure_kind;
            }
        }
        w
    }

    /// The lane sends under one name wait in, one after another.
    pub fn lane(&self, key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
        let mut lanes = self
            .lanes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::sync::Arc::clone(lanes.entry(key.to_string()).or_default())
    }

    fn journal(&self) -> PathBuf {
        self.dir.join("pending.json")
    }

    fn log(&self) -> PathBuf {
        self.dir.join("pending.log")
    }

    fn lock_journal(&self) -> MutexGuard<'_, Journal> {
        self.journal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// What changed since the last save written down, and on the disk before this returns, so a
    /// crash or a power cut after it still sends every file waiting. Only the files that
    /// changed are written; their bytes were flushed when their last writer closed them
    /// ([`Writes::flush_bytes`]), so the journal never names bytes the disk never kept.
    /// A save the disk refuses (full, or failing) keeps those files marked as changed, so the
    /// next save writes them down; dropped, they were never written down until the log next
    /// folded, and a crash before that left their bytes named by nothing.
    pub fn save(&self) {
        let upto = {
            let mut journal = self.lock_journal();
            // Taken and written under the journal's lock: lines land in the order their states
            // were taken, so the last line for a file is always its newest state.
            let (touched, lines) = {
                let mut items = self
                    .items
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let touched = std::mem::take(&mut items.touched);
                let mut lines = Vec::new();
                for key in &touched {
                    let now = items.map.get(key).filter(|p| kept(p));
                    if let Ok(line) = serde_json::to_vec(&(key, now)) {
                        lines.extend_from_slice(&line);
                        lines.push(b'\n');
                    }
                }
                (touched, lines)
            };
            if !lines.is_empty() {
                if let Err(e) = self.append(&mut journal, &lines) {
                    self.items
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .touched
                        .extend(touched);
                    crate::note(&format!(
                        "the list of changes still to send could not be saved: {e}"
                    ));
                }
            }
            journal.written
        };
        self.flush_to(upto);
    }

    /// `lines` at the end of the log, and the log folded into the list once it has grown.
    fn append(&self, journal: &mut Journal, lines: &[u8]) -> std::io::Result<()> {
        let log = match &journal.log {
            Some(log) => Arc::clone(log),
            None => {
                let log = Arc::new(
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(self.log())?,
                );
                journal.log_bytes = log.metadata()?.len();
                journal.list_bytes = std::fs::metadata(self.journal()).map_or(0, |m| m.len());
                journal.log = Some(Arc::clone(&log));
                log
            }
        };
        if let Err(e) = std::io::Write::write_all(&mut &*log, lines) {
            // Part of a line left at the end would run into the next save's first line, and a
            // log with a broken line in its middle can't be read at all: cut back to where
            // this save began, so the next one writes these lines again whole.
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .open(self.log())
                .and_then(|f| f.set_len(journal.log_bytes));
            return Err(e);
        }
        journal.written += 1;
        journal.log_bytes += lines.len() as u64;
        if journal.log_bytes > FOLD_PAST && journal.log_bytes > journal.list_bytes * 2 {
            self.fold(journal)?;
        }
        Ok(())
    }

    /// Every file waiting written whole into the list, put in place durably, and the log
    /// emptied. A power cut before the log is emptied replays it over the new list, which
    /// already holds where every line of it ends: nothing is lost either way.
    fn fold(&self, journal: &mut Journal) -> std::io::Result<()> {
        let json = {
            let items = self
                .items
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut keep: Vec<(u64, &Pending)> = items
                .map
                .iter()
                .filter(|(_, p)| kept(p))
                .map(|(k, p)| (*k, p))
                .collect();
            keep.sort_unstable_by_key(|(k, _)| *k);
            serde_json::to_vec(&keep).map_err(std::io::Error::other)?
        };
        let part = self.journal().with_extension("json.part");
        let mut f = std::fs::File::create(&part)?;
        std::io::Write::write_all(&mut f, &json)?;
        f.sync_all()?;
        crate::replace_durably(&part, &self.journal())?;
        journal.list_bytes = json.len() as u64;
        if journal.log.is_some() {
            // Emptied through a handle of its own: the log is held open to append, and on
            // Windows a handle opened to append may not cut a file short ("Access is
            // denied"). The appending handle goes on writing at the new end.
            let log = std::fs::OpenOptions::new().write(true).open(self.log())?;
            log.set_len(0)?;
            log.sync_all()?;
        }
        journal.log_bytes = 0;
        journal.written += 1;
        // `flushed` is left to the `flush_to` every caller makes once the journal is let go of:
        // taken here, under the journal's lock, it was the opposite order to `flush_to`'s, and a
        // save folding while another flushed waited on each other for good.
        Ok(())
    }

    /// The journal on the disk at least up to line `upto`: one flush for every save that waits
    /// on it, never one each.
    fn flush_to(&self, upto: u64) {
        let mut flushed = self
            .flushed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *flushed >= upto {
            return;
        }
        let (now, log) = {
            let journal = self.lock_journal();
            (journal.written, journal.log.clone())
        };
        if let Some(log) = log {
            if let Err(e) = log.sync_data() {
                crate::note(&format!(
                    "the list of changes still to send could not be saved: {e}"
                ));
                return;
            }
        }
        *flushed = now;
    }

    /// Everything waiting written whole as the list, the log emptied; whether the list reached
    /// the disk.
    fn try_save_all(&self) -> std::io::Result<()> {
        let upto = {
            let mut journal = self.lock_journal();
            self.items
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .touched
                .clear();
            if journal.log.is_none() {
                match std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.log())
                {
                    Ok(log) => journal.log = Some(Arc::new(log)),
                    Err(e) => crate::note(&format!(
                        "the list of changes still to send could not be saved: {e}"
                    )),
                }
            }
            // The list itself, put in place durably: the log is only emptied after.
            self.fold(&mut journal)?;
            journal.written
        };
        self.flush_to(upto);
        Ok(())
    }

    /// Before the folder comes down: a moment for the closes still on their way to it. A
    /// program's close returns before the folder hears of it, and a file saved just then read as
    /// cut off part way at the next start.
    pub fn let_closes_land(&self) {
        let still = || {
            self.items
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .values()
                .any(|p| p.open > 0 && p.writing && !p.cut_off())
        };
        for _ in 0..25 {
            if !still() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// A waiting file's bytes on the disk: once its last writer closes it, before the journal
    /// names it as ready to go.
    pub fn flush_bytes(&self, key: u64) {
        let name = self
            .items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&key)
            .map(|p| p.name.clone());
        if let Some(f) = name.and_then(|n| std::fs::File::open(self.staging(key, &n)).ok()) {
            let _ = f.sync_all();
        }
    }

    /// Where a waiting file's bytes are held while every waiting file moves to its new inode:
    /// apart from every inode's own folder, so no move lands on another's.
    fn held(&self, old: u64) -> PathBuf {
        self.dir.join(".restore").join(old.to_string())
    }

    /// What was waiting when the folder last went away, moved to the inodes it has now —
    /// `place` gives each one its new number.
    ///
    /// Inode numbers start again from the same place at every mount, so a file's old number
    /// is often another's new one, or its own: moved straight across, a file whose new number
    /// was its old one had its folder emptied by the clean-up after the move, and two files
    /// trading numbers had one's bytes laid over or deleted with the other's — a file saved
    /// offline and carried over two restarts was lost. Every one is first set aside, out of
    /// the way of all numbers, then placed; one set aside when the app stopped in between is
    /// found there again.
    ///
    /// # Errors
    /// When the disk refuses a move. Nothing is deleted before its bytes are where they go.
    pub fn take_back(
        &self,
        mut place: impl FnMut(&Pending) -> u64,
    ) -> std::io::Result<Vec<(u64, Pending)>> {
        self.finish_restore()?;
        self.set_aside_if_unreadable()?;
        let waiting = self.load();
        let restore = self.dir.join(".restore");
        std::fs::create_dir_all(&restore)?;
        for (old, _) in &waiting {
            // A copy left set aside beside the one the journal names (load() saw it at home)
            // is the older of the two.
            if self.held(*old).exists() {
                std::fs::remove_dir_all(self.held(*old))?;
            }
            std::fs::rename(self.dir.join(old.to_string()), self.held(*old))?;
        }
        self.set_aside_unrecorded()?;
        // From here the numbers change. Each file is linked at its new number, never moved: the
        // copy set aside stays until the journal names the new numbers, so a start that stops
        // anywhere in between finds every file under a number the journal knows
        // (`finish_restore`). Moved, a file placed before the stop had its bytes only under a
        // number the journal never named, and was dropped at the next start.
        mark(&restore, PLACING)?;
        let mut placed = Vec::with_capacity(waiting.len());
        for (old, pending) in waiting {
            let ino = place(&pending);
            let to = self.staging(ino, &pending.name);
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)?;
            }
            match std::fs::remove_file(&to) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            std::fs::hard_link(self.held(old).join(&pending.name), &to)?;
            placed.push((ino, pending));
        }
        {
            let mut items = self
                .items
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (ino, pending) in &placed {
                // Cut off while it was being written: kept, shown and told, never sent as if it
                // were finished (`Pending::writing`). Refused for good until written again
                // (`settled`), so no restart waits for it, and the person is told why.
                let cut_off = pending.writing;
                items.insert(
                    *ino,
                    Pending {
                        dirty: true,
                        settled: cut_off,
                        failure: cut_off.then(|| CUT_OFF.to_string()),
                        failure_kind: None,
                        ..pending.clone()
                    },
                );
            }
        }
        for (_, pending) in placed.iter().filter(|(_, p)| p.writing) {
            crate::note_about(
                "a file was still being written when Skykeep stopped; it was kept, not sent",
                &pending.name,
            );
        }
        self.try_save_all()?;
        // The journal names the new numbers, on the disk: the copies set aside are let go of.
        std::fs::rename(restore.join(PLACING), restore.join(PLACED))?;
        sync_dir(&restore)?;
        std::fs::remove_dir_all(&restore)?;
        Ok(placed)
    }

    /// What a start that stopped part way through [`Writes::take_back`] left, made whole again:
    /// after the journal named the new numbers (`PLACED`), the copies set aside are let go of;
    /// while placing (`PLACING`), the files at new numbers are only links to the copies set
    /// aside, under numbers the journal never named, and go; and the copies set aside go back
    /// to the numbers the journal names.
    fn finish_restore(&self) -> std::io::Result<()> {
        let restore = self.dir.join(".restore");
        if !restore.exists() {
            return Ok(());
        }
        if restore.join(PLACED).exists() {
            return std::fs::remove_dir_all(&restore);
        }
        if restore.join(PLACING).exists() {
            // Every file the journal names was set aside before placing began: a numbered
            // folder here now holds only links made since.
            for entry in std::fs::read_dir(&self.dir)?.flatten() {
                if numbered(&entry.file_name()).is_some() {
                    std::fs::remove_dir_all(entry.path())?;
                }
            }
        }
        for entry in std::fs::read_dir(&restore)?.flatten() {
            let Some(old) = numbered(&entry.file_name()) else {
                continue;
            };
            let home = self.dir.join(old.to_string());
            if !home.exists() {
                std::fs::rename(entry.path(), &home)?;
            }
        }
        match std::fs::remove_file(restore.join(PLACING)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// A journal that can't be read (a disk error, a damaged file) is never written over, nor are
    /// the bytes it named: read as nothing waiting, the next save put an empty journal in its
    /// place, and a new file given an old one's number would delete that file's unsent bytes.
    /// Both go, as they are, into `unreadable-<seconds>` beside them, and the diagnostics log
    /// says where: kept for the person, never sent blind.
    fn set_aside_if_unreadable(&self) -> std::io::Result<()> {
        if self.read_journal().is_ok() {
            return Ok(());
        }
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let aside = self.dir.join(format!("unreadable-{secs}"));
        std::fs::create_dir_all(&aside)?;
        for journal in [self.journal(), self.log()] {
            if let Some(name) = journal.file_name().filter(|_| journal.exists()) {
                std::fs::rename(&journal, aside.join(name))?;
            }
        }
        for entry in std::fs::read_dir(&self.dir)?.flatten() {
            let numbered = entry
                .file_name()
                .to_str()
                .is_some_and(|n| n.parse::<u64>().is_ok());
            if numbered {
                std::fs::rename(entry.path(), aside.join(entry.file_name()))?;
            }
        }
        // Where, for the person's own log only: the folder names their home.
        crate::note_about(
            "the list of changes still to send could not be read; it and their bytes were set aside",
            &aside.display().to_string(),
        );
        Ok(())
    }

    /// Bytes under a number the journal doesn't name, found at a start once every file it names
    /// is set aside: a save the disk refused and a crash before the next one, or a stop while a
    /// file was open to write. Left where they were, a new file given that number shared their
    /// folder, and letting go of that file's bytes (`drop_staging`) deleted these with them.
    /// They go, as they are, into `unrecorded-<seconds>`, and the diagnostics log says where;
    /// a folder with nothing in it is only removed.
    fn set_aside_unrecorded(&self) -> std::io::Result<()> {
        let mut aside = None;
        for entry in std::fs::read_dir(&self.dir)?.flatten() {
            if numbered(&entry.file_name()).is_none() {
                continue;
            }
            if std::fs::remove_dir(entry.path()).is_ok() {
                continue;
            }
            let to = match &aside {
                Some(to) => to,
                None => {
                    let secs = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs());
                    let to = self.dir.join(format!("unrecorded-{secs}"));
                    std::fs::create_dir_all(&to)?;
                    aside.insert(to)
                }
            };
            std::fs::rename(entry.path(), to.join(entry.file_name()))?;
        }
        if let Some(to) = &aside {
            sync_dir(&self.dir)?;
            // Where, for the person's own log only: the folder names their home.
            crate::note_about(
                "files not on the list of changes still to send were set aside, not sent",
                &to.display().to_string(),
            );
        }
        Ok(())
    }

    /// The list, with every line of the log after it laid over: what was waiting when the
    /// folder last went away. A last line cut short by a crash part way through writing it was
    /// never a save that returned, and is passed over; anything else that cannot be read is.
    fn read_journal(&self) -> Result<HashMap<u64, Pending>, ()> {
        let mut waiting: HashMap<u64, Pending> = match std::fs::read(self.journal()) {
            Ok(bytes) => serde_json::from_slice::<Vec<(u64, Pending)>>(&bytes)
                .map_err(|_| ())?
                .into_iter()
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(_) => return Err(()),
        };
        let log = match std::fs::read(self.log()) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(_) => return Err(()),
        };
        let mut lines = log.split_inclusive(|b| *b == b'\n').peekable();
        while let Some(line) = lines.next() {
            match serde_json::from_slice::<(u64, Option<Pending>)>(line) {
                Ok((key, Some(p))) => {
                    waiting.insert(key, p);
                }
                Ok((key, None)) => {
                    waiting.remove(&key);
                }
                Err(_) if lines.peek().is_none() && !line.ends_with(b"\n") => {}
                Err(_) => return Err(()),
            }
        }
        Ok(waiting)
    }

    /// What was waiting when the folder last went away, with where its bytes are.
    #[must_use]
    pub fn load(&self) -> Vec<(u64, Pending)> {
        let mut waiting: Vec<(u64, Pending)> = self
            .read_journal()
            .unwrap_or_default()
            .into_iter()
            .filter(|(ino, p)| self.staging(*ino, &p.name).exists())
            .collect();
        waiting.sort_unstable_by_key(|(ino, _)| *ino);
        waiting
    }

    /// What waits under `key`, as it stands. For a front end whose keys stay the same from one
    /// run to the next (the phone's Files app keys each file by its document), unlike the
    /// folder's inodes.
    #[must_use]
    pub fn get(&self, key: u64) -> Option<Pending> {
        self.items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&key)
            .cloned()
    }

    /// Every key with something waiting to go.
    #[must_use]
    pub fn keys(&self) -> Vec<u64> {
        let items = self
            .items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut keys: Vec<u64> = items
            .iter()
            .filter(|(_, p)| p.dirty)
            .map(|(k, _)| *k)
            .collect();
        keys.sort_unstable();
        keys
    }

    /// Held to go, or changed where it is held (`change` is given what is there, if anything),
    /// and written down at once: once this returns, a crash or a restart still sends it. If the
    /// disk refuses, it stays marked to be written down by the next save (`save`), and its
    /// bytes are never let go of meanwhile: a start finds them (`set_aside_unrecorded`).
    pub fn hold(&self, key: u64, change: impl FnOnce(Option<Pending>) -> Pending) -> Pending {
        let now = {
            let mut items = self
                .items
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = change(items.remove(&key));
            items.insert(key, now.clone());
            now
        };
        self.flush_bytes(key);
        self.save();
        now
    }

    /// No longer waiting (sent, or given up), written down, and its bytes let go of.
    pub fn release(&self, key: u64) {
        self.items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&key);
        self.save();
        self.drop_staging(key);
    }

    /// What the journal kept taken back under the same keys, for a front end whose keys are
    /// stable (see [`Writes::get`]); the folder, whose inodes are not, uses
    /// [`Writes::take_back`]. Answers how many files are waiting.
    pub fn resume(&self) -> usize {
        let kept = self.load();
        let mut items = self
            .items
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (key, pending) in kept {
            items.map.entry(key).or_insert(pending);
        }
        items.values().filter(|p| goes(p)).count()
    }
}

/// How sending one held file went ([`send_held`]).
pub enum Held {
    /// Nothing waits under that key.
    Nothing,
    /// An app still has it open: sent once it closes it.
    Open,
    /// At Apple. `settled`: nothing wrote to it while it went, and it waits no more; else what
    /// was written meanwhile waits, to go as the next version of what was just sent.
    Sent { sent: Box<Sent>, settled: bool },
}

/// One held file sent ([`Writes::hold`]): against the version of Apple's file its copy was
/// taken from when it was opened (`Pending::replaces`), never the version the library has by
/// the time it goes, so a change made on another device in between is kept and this one goes
/// beside it as a conflicted copy (see [`send`]). Once settled, its bytes are moved to
/// `keep_to` (the front end's own copy of the file, current now) or let go of.
///
/// # Errors
/// When Apple cannot be reached or refuses: the file still waits, to be sent again.
pub async fn send_held(
    remote: &dyn Remote,
    writes: &Writes,
    key: u64,
    folder: &DriveItem,
    keep_to: Option<&Path>,
) -> Result<Held, String> {
    let Some(waiting) = writes.get(key) else {
        return Ok(Held::Nothing);
    };
    if waiting.open > 0 {
        return Ok(Held::Open);
    }
    let lane = writes.lane(&format!("{}/{}", waiting.folder, waiting.name));
    let _turn = lane.lock().await;
    // Read again behind the lane: a send of the same save may have been under way (Android
    // starts its work again when the network comes back, while the first run still uploads).
    // That one sent it, or sent it and held what was written meanwhile against the version it
    // made. Sent from what was read before, the save went beside itself as a conflicted copy.
    let Some(pending) = writes.get(key) else {
        return Ok(Held::Nothing);
    };
    if pending.open > 0 {
        return Ok(Held::Open);
    }
    let staged = writes.staging(key, &pending.name);
    let stamp = |p: &Path| {
        std::fs::metadata(p)
            .ok()
            .map(|m| (m.len(), m.modified().ok()))
    };
    let before = (stamp(&staged), pending.generation);
    let sent = send(remote, folder, &staged, pending.replaces.as_ref(), None)
        .await
        .map_err(|e| e.reason)?;
    // Let go of while it went (the account signed out): nothing more to keep.
    let Some(now) = writes.get(key) else {
        return Ok(Held::Sent {
            sent: Box::new(sent),
            settled: true,
        });
    };
    let settled = now.open == 0 && (stamp(&staged), now.generation) == before;
    if settled {
        // A conflicted copy is another file than the one kept at `keep_to`: never put in its place.
        if let Some(to) = keep_to.filter(|_| !sent.conflicted) {
            if let Some(dir) = to.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Sent: the copy kept here takes its place. Refused (the folder gone, a file in
            // the way), it is said, never silently left behind — the file is safe in iCloud.
            if let Err(e) = std::fs::rename(&staged, to) {
                crate::note_about(
                    &format!("a sent file's copy could not be put back in its folder: {e}"),
                    &to.display().to_string(),
                );
            }
        }
        writes.release(key);
    } else {
        // Written again while it went: the next send replaces what just went, which is this
        // phone's own. A conflicted copy is not the file the app has open, so what comes next
        // is checked against the file by its name again, never written over it.
        let item = (!sent.conflicted).then(|| sent.item.clone());
        writes.hold(key, |p| Pending {
            replaces: item,
            ..p.unwrap_or(pending)
        });
    }
    Ok(Held::Sent {
        sent: Box::new(sent),
        settled,
    })
}

/// How a send ended: the file as Apple now has it, and whether it went as a conflicted copy.
pub struct Sent {
    pub item: DriveItem,
    pub conflicted: bool,
}

/// One pending file sent to Apple (see the module's notes). `folder` is the folder's item;
/// `staged` the bytes, named as the file is to be called; `base` the version of Apple's file
/// this computer's copy was taken from; `ours` what this computer itself last sent under that
/// name.
///
/// What it replaces is found when it is sent, not when it was opened: by the version it was
/// taken from, else by its name. It is written over only if it is that version or this
/// computer's own last send, and Apple checks the version again in the same step as the write,
/// so a change landing between this look and the write is refused rather than written over.
/// Anything changed elsewhere is kept, and this computer's version goes beside it.
///
/// # Errors
/// When Apple cannot be reached or refuses; nothing is lost — the copy stays, and the send
/// is tried again.
pub async fn send(
    remote: &dyn Remote,
    folder: &DriveItem,
    staged: &Path,
    base: Option<&DriveItem>,
    ours: Option<&DriveItem>,
) -> Result<Sent, crate::Failed> {
    let name = staged
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("no name")?
        .to_string();
    // Someone else's share is read only here: nothing is sent into it, a conflicted copy
    // neither, and nothing of theirs is written over.
    if folder.shared_with_me() || base.is_some_and(DriveItem::shared_with_me) {
        return Err(crate::Failed::settled(quince_core::drive::SHARED_READ_ONLY));
    }
    let now = remote.list(&folder.drivewsid).await?;
    let listed = base
        .and_then(|b| now.iter().find(|i| i.drivewsid == b.drivewsid))
        .or_else(|| now.iter().find(|i| same_name(i, &name)))
        .cloned();
    // The versions this computer knows to be its own: the one it last sent, and the one it
    // started from. Apple writes over a file only at the version it names and refuses any
    // other (measured, probe drive_modify_in_place), so that refusal, not the listing, says
    // whether another device got there first. Apple's listing can still show the version before
    // a write it has just taken, or not show a file just added: judged by the listing, an
    // editor saving every few seconds (Obsidian, #593) found its own last save "changed
    // elsewhere" and put a conflicted copy beside it each time, or sent a new file twice.
    let mut mine: Vec<&DriveItem> = [ours, base]
        .into_iter()
        .flatten()
        .filter(|m| listed.as_ref().is_none_or(|l| l.drivewsid == m.drivewsid))
        .collect();
    mine.dedup_by(|a, b| a.etag == b.etag);
    // The version the listing shows first, when it is one of ours: no refusal asked for.
    if let Some(l) = &listed {
        mine.sort_by_key(|m| m.etag != l.etag);
    }
    for known in &mine {
        match write_over(remote, folder, known, staged, &name).await {
            Ok(Some(sent)) => return Ok(sent),
            Ok(None) => {}
            // Not in the listing, and Apple itself says it has no such file: deleted on another
            // device. It goes as a new file. Any other failure (the network, Apple busy) says
            // nothing of whether the file is there, and a listing can be a moment behind (#593):
            // taken as deleted, the save went up as a second file beside the first. It is tried
            // again later instead.
            Err(e) if e.gone && listed.is_none() => {}
            Err(e) => return Err(e),
        }
    }
    if listed.is_none() {
        // Nothing there by that version or name, and none of ours to write over: a new file.
        return Ok(Sent {
            item: remote.upload(folder, staged).await?,
            conflicted: false,
        });
    }
    // A new file, and one of its name already there with none of our versions to judge it by:
    // this very file, when Apple took an earlier send whose answer never came back (the
    // connection cut, Skykeep stopped before it heard). Byte for byte the same, it is ours,
    // already sent: never a conflicted copy of itself beside it. Anything else is kept apart.
    if base.is_none() && ours.is_none() {
        if let Some(there) = &listed {
            if same_bytes(remote, there, staged).await {
                return Ok(Sent {
                    item: there.clone(),
                    conflicted: false,
                });
            }
        }
    }
    // Both kept: this computer's beside the other device's, never over it.
    let copy = staged.with_file_name(conflicted(&name, SystemTime::now()));
    std::fs::copy(staged, &copy).map_err(|e| e.to_string())?;
    let sent = remote.upload(folder, &copy).await;
    let _ = std::fs::remove_file(&copy);
    Ok(Sent {
        item: sent?,
        conflicted: true,
    })
}

/// The most a file can be to be compared byte for byte with Apple's ([`same_bytes`]).
const COMPARED_UP_TO: u64 = 64 << 20;

/// Whether Apple's `item` holds exactly the bytes at `staged`. Only for a file small enough to
/// read back; a larger one, or any read that fails, is "not known the same".
async fn same_bytes(remote: &dyn Remote, item: &DriveItem, staged: &Path) -> bool {
    let Ok(len) = std::fs::metadata(staged).map(|m| m.len()) else {
        return false;
    };
    if item.size.and_then(|s| u64::try_from(s).ok()) != Some(len) || len > COMPARED_UP_TO {
        return false;
    }
    let (Ok(ours), Ok(theirs)) = (std::fs::read(staged), remote.read(item, 0, len).await) else {
        return false;
    };
    ours == theirs
}

/// Whether Apple's file has `name`, a name as the folder shows it. Apple keeps a name made on a
/// Mac decomposed ("e" and an accent) and the folder shows it composed (`shown_name`): compared
/// byte for byte, a save in place renamed the file to the very name it had, which moved its
/// version, and the next save, naming the old one, went beside it as a conflicted copy. Case
/// still counts: "notes.txt" renamed "Notes.txt" is a rename.
pub(crate) fn same_name(item: &DriveItem, name: &str) -> bool {
    crate::shown_name(&item.display_name(), crate::Names::HERE) == name
}

/// `staged` written over `known`, the version this computer holds of the file; `None` when
/// Apple refuses it because the file is at another version now (another device saved it).
async fn write_over(
    remote: &dyn Remote,
    folder: &DriveItem,
    known: &DriveItem,
    staged: &Path,
    name: &str,
) -> Result<Option<Sent>, crate::Failed> {
    let Some(item) = remote.replace(known, staged).await? else {
        return Ok(None);
    };
    if same_name(&item, name) {
        return Ok(Some(Sent {
            item,
            conflicted: false,
        }));
    }
    // Renamed here while it waited (an earlier send still on its way when it was): the same
    // file takes its new name. Its contents are at Apple already, so a step that fails is tried
    // again where it stands, never by sending them again.
    let mut tries = 0u64;
    while let Err(e) = remote.rename(&item, name).await {
        tries += 1;
        if tries >= 3 {
            return Err(e.into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(800 * tries)).await;
    }
    // Read back for the version the rename made; sent all the same if that fails.
    let item = remote
        .list(&folder.drivewsid)
        .await
        .ok()
        .and_then(|after| after.into_iter().find(|i| i.drivewsid == item.drivewsid))
        .unwrap_or(item);
    Ok(Some(Sent {
        item,
        conflicted: false,
    }))
}

#[cfg(test)]
mod send_tests {
    //! `send` against a stand-in for Apple that keeps its files and their versions and, as
    //! Apple does (measured, probe `drive_modify_in_place`), refuses a write naming a version
    //! that is no longer the file's.
    use super::*;
    use crate::Fut;

    #[derive(Default)]
    struct Apple {
        files: Mutex<Vec<DriveItem>>,
        /// Every write, in order: "replace <id>", "upload <name>", "delete <id>", "rename <id>".
        log: Mutex<Vec<String>>,
        /// Another device saves the file right after this computer's next look at the folder.
        changed_after_look: Mutex<Option<String>>,
        next: Mutex<u32>,
        /// The next look at the folder lets other work run first, as a request to Apple does.
        pause_next_look: Mutex<bool>,
        /// What the listing shows instead of the files, while set: Apple's listing a moment
        /// behind a write it has taken.
        behind: Mutex<Option<Vec<DriveItem>>>,
        /// How the next write over a file fails, while set.
        replace_fails: Mutex<Option<crate::Failed>>,
    }

    impl Apple {
        fn with(files: Vec<DriveItem>) -> Self {
            Self {
                files: Mutex::new(files),
                ..Self::default()
            }
        }
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
        fn bump(file: &mut DriveItem, size: i64) {
            let n = file
                .etag
                .as_deref()
                .unwrap_or("v0")
                .trim_start_matches('v')
                .parse::<u32>()
                .unwrap_or(0);
            file.etag = Some(format!("v{}", n + 1));
            file.size = Some(size);
        }
    }

    impl Remote for Apple {
        fn list(&self, _folder: &str) -> Fut<Vec<DriveItem>> {
            if let Some(behind) = self.behind.lock().unwrap().clone() {
                return Box::pin(async move { Ok(behind) });
            }
            if std::mem::take(&mut *self.pause_next_look.lock().unwrap()) {
                let listed = self.files.lock().unwrap().clone();
                return Box::pin(async move {
                    tokio::task::yield_now().await;
                    Ok(listed)
                });
            }
            let listed = self.files.lock().unwrap().clone();
            if let Some(id) = self.changed_after_look.lock().unwrap().take() {
                for f in self
                    .files
                    .lock()
                    .unwrap()
                    .iter_mut()
                    .filter(|f| f.drivewsid == id)
                {
                    Apple::bump(f, 999);
                }
            }
            Box::pin(async move { Ok(listed) })
        }
        fn read(&self, _item: &DriveItem, _offset: u64, _len: u64) -> Fut<Vec<u8>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn replace(&self, item: &DriveItem, path: &Path) -> crate::Sends<Option<DriveItem>> {
            self.log
                .lock()
                .unwrap()
                .push(format!("replace {}", item.drivewsid));
            if let Some(failed) = self.replace_fails.lock().unwrap().clone() {
                return Box::pin(async move { Err(failed) });
            }
            let size = i64::try_from(std::fs::metadata(path).unwrap().len()).unwrap();
            let mut files = self.files.lock().unwrap();
            let answer = match files.iter_mut().find(|f| f.drivewsid == item.drivewsid) {
                Some(f) if f.etag == item.etag => {
                    Apple::bump(f, size);
                    Some(f.clone())
                }
                // Apple's OP_LOCK_FAILURE: nothing written.
                _ => None,
            };
            crate::sends(async move { Ok(answer) })
        }
        fn upload(&self, folder: &DriveItem, path: &Path) -> crate::Sends<DriveItem> {
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            self.log.lock().unwrap().push(format!("upload {name}"));
            let mut next = self.next.lock().unwrap();
            *next += 1;
            let (stem, ext) = name
                .rsplit_once('.')
                .map_or((name.as_str(), None), |(s, e)| (s, Some(e)));
            let item = DriveItem {
                drivewsid: format!("FILE::new{next}"),
                parent_id: Some(folder.drivewsid.clone()),
                name: stem.into(),
                extension: ext.map(Into::into),
                size: Some(i64::try_from(std::fs::metadata(path).unwrap().len()).unwrap()),
                etag: Some("v1".into()),
                share: None,
                ..file("unused", "v1")
            };
            self.files.lock().unwrap().push(item.clone());
            crate::sends(async move { Ok(item) })
        }
        fn delete(&self, item: &DriveItem) -> Fut<()> {
            self.log
                .lock()
                .unwrap()
                .push(format!("delete {}", item.drivewsid));
            Box::pin(async { Ok(()) })
        }
        fn rename(&self, item: &DriveItem, _name: &str) -> Fut<()> {
            self.log
                .lock()
                .unwrap()
                .push(format!("rename {}", item.drivewsid));
            Box::pin(async { Ok(()) })
        }
    }

    fn file(id: &str, etag: &str) -> DriveItem {
        DriveItem {
            drivewsid: format!("FILE::{id}"),
            parent_id: Some("FOLDER::f".into()),
            name: "Passwords".into(),
            extension: Some("kdbx".into()),
            kind: "FILE".into(),
            size: Some(10),
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: Some(etag.into()),
            share: None,
        }
    }

    fn folder() -> DriveItem {
        DriveItem {
            drivewsid: "FOLDER::f".into(),
            kind: "FOLDER".into(),
            name: "f".into(),
            extension: None,
            size: None,
            ..file("x", "v1")
        }
    }

    fn staged(dir: &Path, bytes: &[u8]) -> PathBuf {
        let path = dir.join("Passwords.kdbx");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    /// A write over a file that fails on the way (the network), with a listing a moment behind
    /// that doesn't show the file (#593): tried again later, never sent as a second, new file.
    /// Only Apple's own answer that the file is gone sends the save as a new one.
    #[test]
    fn a_failed_write_over_is_no_new_file_unless_apple_says_it_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let apple = Apple::with(vec![file("db", "v1")]);
        let base = file("db", "v1");
        *apple.behind.lock().unwrap() = Some(Vec::new());
        *apple.replace_fails.lock().unwrap() = Some("the network went".to_string().into());
        let tried = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"new contents"),
            Some(&base),
            None,
        ));
        assert!(tried.is_err_and(|e| !e.settled), "tried again later");
        assert_eq!(apple.log(), ["replace FILE::db"], "nothing uploaded");
        // Deleted on another device, and Apple says so: the save goes as a new file.
        apple.files.lock().unwrap().clear();
        *apple.replace_fails.lock().unwrap() = Some(crate::Failed::gone("no such file"));
        let sent = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"new contents"),
            Some(&base),
            None,
        ))
        .unwrap();
        assert!(!sent.conflicted);
        assert_eq!(
            apple.log(),
            [
                "replace FILE::db",
                "replace FILE::db",
                "upload Passwords.kdbx"
            ]
        );
    }

    /// #24: a file saved over is the same file at Apple afterwards, with the new contents —
    /// never a new file given its name with the old one sent to Recently Deleted.
    #[test]
    fn a_file_saved_over_keeps_its_identity() {
        let dir = tempfile::tempdir().unwrap();
        let apple = Apple::with(vec![file("db", "v1")]);
        let base = file("db", "v1");
        let sent = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"new contents"),
            Some(&base),
            None,
        ))
        .unwrap();
        assert!(!sent.conflicted);
        assert_eq!(sent.item.drivewsid, "FILE::db", "the same file");
        assert_eq!(sent.item.size, Some(12));
        assert_eq!(
            apple.log(),
            ["replace FILE::db"],
            "nothing uploaded, deleted or renamed"
        );
        // Saved again from what was just sent: this computer's own, written over again.
        let again = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"newer"),
            Some(&base),
            Some(&sent.item),
        ))
        .unwrap();
        assert_eq!(
            (again.item.drivewsid.as_str(), again.conflicted),
            ("FILE::db", false)
        );
    }

    /// A file changed on another device since this computer's copy was taken: kept, and this
    /// computer's version goes beside it.
    #[test]
    fn a_file_changed_elsewhere_first_is_kept_and_ours_goes_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let apple = Apple::with(vec![file("db", "v2")]);
        let sent = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"ours"),
            Some(&file("db", "v1")),
            None,
        ))
        .unwrap();
        assert!(sent.conflicted);
        // Written over at the version this computer had, which Apple refuses: its refusal, not
        // the listing, says the file changed elsewhere (a listing can be behind, #593).
        assert_eq!(apple.log().len(), 2);
        assert_eq!(apple.log()[0], "replace FILE::db");
        assert!(
            apple.log()[1].starts_with("upload Passwords (conflicted copy "),
            "{:?}",
            apple.log()
        );
        assert_eq!(
            apple.files.lock().unwrap()[0].etag.as_deref(),
            Some("v2"),
            "theirs untouched"
        );
    }

    /// The race a look-then-write left open: another device saves between this computer's look
    /// and its write. Apple refuses the write; theirs stays, ours goes beside it.
    #[test]
    fn a_change_landing_between_the_look_and_the_write_is_never_written_over() {
        let dir = tempfile::tempdir().unwrap();
        let apple = Apple::with(vec![file("db", "v1")]);
        *apple.changed_after_look.lock().unwrap() = Some("FILE::db".into());
        let sent = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"ours"),
            Some(&file("db", "v1")),
            None,
        ))
        .unwrap();
        assert!(sent.conflicted);
        let log = apple.log();
        assert_eq!(log[0], "replace FILE::db");
        assert!(
            log[1].starts_with("upload Passwords (conflicted copy "),
            "{log:?}"
        );
        let theirs = apple.files.lock().unwrap()[0].clone();
        assert_eq!(
            (theirs.etag.as_deref(), theirs.size),
            (Some("v2"), Some(999)),
            "theirs untouched"
        );
    }

    /// Saved again a moment after a save went, while Apple's listing still shows the version
    /// before it (#593: Obsidian saves every few seconds): ours, written over, not a conflict.
    #[test]
    fn a_listing_behind_our_own_save_makes_no_conflicted_copy() {
        let dir = tempfile::tempdir().unwrap();
        let apple = Apple::with(vec![file("db", "v1")]);
        let first = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"first save"),
            Some(&file("db", "v1")),
            None,
        ))
        .unwrap();
        assert_eq!(first.item.etag.as_deref(), Some("v2"));
        *apple.behind.lock().unwrap() = Some(vec![file("db", "v1")]);
        let second = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"second save"),
            Some(&first.item),
            None,
        ))
        .unwrap();
        assert!(!second.conflicted, "{:?}", apple.log());
        assert_eq!(
            second.item.etag.as_deref(),
            Some("v3"),
            "written over our own save"
        );
        assert_eq!(
            apple.log(),
            ["replace FILE::db", "replace FILE::db"],
            "no copy beside it"
        );
        // And a real change elsewhere, listing behind or not, is still never written over.
        apple.files.lock().unwrap()[0].etag = Some("v9".into());
        let third = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"third save"),
            Some(&second.item),
            None,
        ))
        .unwrap();
        assert!(
            third.conflicted,
            "another device's save is kept: {:?}",
            apple.log()
        );
        assert_eq!(apple.files.lock().unwrap()[0].etag.as_deref(), Some("v9"));
    }

    /// Saved again right after it was first added, while Apple's listing does not show it yet:
    /// written over, never sent a second time as another file.
    #[test]
    fn a_new_file_not_listed_yet_is_written_over_not_added_twice() {
        let dir = tempfile::tempdir().unwrap();
        let apple = Apple::with(Vec::new());
        let added = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"one"),
            None,
            None,
        ))
        .unwrap();
        *apple.behind.lock().unwrap() = Some(Vec::new());
        let again = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"one two"),
            Some(&added.item),
            None,
        ))
        .unwrap();
        assert!(!again.conflicted);
        assert_eq!(again.item.drivewsid, added.item.drivewsid, "the same file");
        assert_eq!(apple.files.lock().unwrap().len(), 1, "{:?}", apple.log());
    }

    /// Nothing there by that version or name: a new file.
    #[test]
    fn a_new_file_is_added() {
        let dir = tempfile::tempdir().unwrap();
        let apple = Apple::with(Vec::new());
        let sent = run(send(
            &apple,
            &folder(),
            &staged(dir.path(), b"fresh"),
            None,
            None,
        ))
        .unwrap();
        assert!(!sent.conflicted);
        assert_eq!(apple.log(), ["upload Passwords.kdbx"]);
    }

    /// A file held for the phone's Files app: opened at `base`, its bytes written.
    fn held(writes: &Writes, key: u64, base: DriveItem, bytes: &[u8]) {
        writes.hold(key, |_| Pending {
            folder: "FOLDER::f".into(),
            name: "Passwords.kdbx".into(),
            replaces: Some(base),
            open: 0,
            dirty: true,
            generation: 0,
            modified: SystemTime::now(),
            sender: false,
            quiet_since: None,
            sending: false,
            settled: false,
            failure: None,
            failure_kind: None,
            writing: false,
        });
        let at = writes.staging(key, "Passwords.kdbx");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, bytes).unwrap();
    }

    /// Android, 11 Nov: the folder refresh moved the library's item to another device's newer
    /// version between the open and the send, and the send, taking its base from the library
    /// then, wrote over that device's work. The base is the version opened: theirs is kept.
    #[test]
    fn a_held_file_is_sent_against_the_version_it_was_opened_at() {
        let dir = tempfile::tempdir().unwrap();
        let writes = Writes::new(dir.path()).unwrap();
        held(&writes, 7, file("db", "v1"), b"ours");
        // Saved on another device after the phone opened it.
        let apple = Apple::with(vec![file("db", "v2")]);
        let Held::Sent { sent, settled } =
            run(send_held(&apple, &writes, 7, &folder(), None)).unwrap()
        else {
            panic!("not sent");
        };
        assert!(sent.conflicted && settled);
        assert_eq!(
            apple.files.lock().unwrap()[0].etag.as_deref(),
            Some("v2"),
            "theirs untouched"
        );
        assert!(writes.keys().is_empty(), "nothing waits once sent");
    }

    /// A save the phone held is still there after the app was killed: the journal gives it
    /// back under its key, and it goes, its bytes moved to where the app keeps its copy.
    #[test]
    fn a_held_file_outlives_the_process_and_goes_once() {
        let dir = tempfile::tempdir().unwrap();
        held(
            &Writes::new(dir.path()).unwrap(),
            7,
            file("db", "v1"),
            b"saved offline",
        );
        // The process gone: a new journal over the same folder.
        let writes = Writes::new(dir.path()).unwrap();
        assert_eq!(writes.resume(), 1);
        assert_eq!(
            writes.get(7).unwrap().replaces.unwrap().etag.as_deref(),
            Some("v1")
        );
        let apple = Apple::with(vec![file("db", "v1")]);
        let copy = dir.path().join("copy/Passwords.kdbx");
        let Held::Sent { sent, settled } =
            run(send_held(&apple, &writes, 7, &folder(), Some(&copy))).unwrap()
        else {
            panic!("not sent");
        };
        assert!(settled && !sent.conflicted);
        assert_eq!(apple.log(), ["replace FILE::db"], "in place, the same file");
        assert_eq!(std::fs::read(&copy).unwrap(), b"saved offline");
        assert!(matches!(
            run(send_held(&apple, &writes, 7, &folder(), None)).unwrap(),
            Held::Nothing
        ));
        assert_eq!(
            Writes::new(dir.path()).unwrap().resume(),
            0,
            "the journal says so too"
        );
    }

    /// Two sends of one save at once (Android's work started again while the first run still
    /// uploaded), and the app saving again while the first goes: the second sends the newer
    /// bytes over the version the first made, in place. It sent them against the version
    /// opened, read before it waited its turn, and the save went beside itself as a
    /// conflicted copy.
    #[test]
    fn a_second_send_of_one_save_goes_over_the_firsts_version() {
        let dir = tempfile::tempdir().unwrap();
        let writes = Writes::new(dir.path()).unwrap();
        held(&writes, 7, file("db", "v1"), b"first");
        let apple = Apple::with(vec![file("db", "v1")]);
        *apple.pause_next_look.lock().unwrap() = true;
        let saved_again = async {
            writes.hold(7, |p| {
                let p = p.unwrap();
                Pending {
                    generation: p.generation + 1,
                    ..p
                }
            });
            std::fs::write(writes.staging(7, "Passwords.kdbx"), b"second save").unwrap();
        };
        let into = folder();
        let (first, second, ()) = run(async {
            tokio::join!(
                send_held(&apple, &writes, 7, &into, None),
                send_held(&apple, &writes, 7, &into, None),
                saved_again,
            )
        });
        let (first, second) = (first.unwrap(), second.unwrap());
        assert!(matches!(first, Held::Sent { settled: false, .. }));
        assert!(matches!(second, Held::Sent { settled: true, .. }));
        assert_eq!(
            apple.log(),
            ["replace FILE::db", "replace FILE::db"],
            "both in place, no conflicted copy"
        );
        let files = apple.files.lock().unwrap();
        assert_eq!(
            (files.len(), files[0].size),
            (1, Some(11)),
            "one file, the second save"
        );
        assert!(writes.keys().is_empty(), "nothing waits once sent");
    }

    /// An app that still has the file open: nothing goes until it closes it.
    #[test]
    fn a_held_file_still_open_waits() {
        let dir = tempfile::tempdir().unwrap();
        let writes = Writes::new(dir.path()).unwrap();
        held(&writes, 7, file("db", "v1"), b"half");
        writes.hold(7, |p| Pending {
            open: 1,
            ..p.unwrap()
        });
        let apple = Apple::with(vec![file("db", "v1")]);
        assert!(matches!(
            run(send_held(&apple, &writes, 7, &folder(), None)).unwrap(),
            Held::Open
        ));
        assert!(apple.log().is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A journal that can't be read is set aside with the bytes it named, never written over:
    /// read as nothing waiting, the next save replaced it with an empty one and the unsent
    /// bytes were left for a new file of the same number to delete.
    #[test]
    fn an_unreadable_journal_and_its_bytes_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        std::fs::create_dir_all(dir.path().join("7")).unwrap();
        std::fs::write(dir.path().join("7").join("notes.txt"), b"unsent words").unwrap();
        std::fs::write(dir.path().join("pending.json"), b"{ half a journal").unwrap();
        let waiting = w.take_back(|_| 1).unwrap();
        assert!(waiting.is_empty());
        w.save();
        let aside: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("unreadable-"))
            .map(|e| e.path())
            .collect();
        assert_eq!(aside.len(), 1, "set aside once");
        assert_eq!(
            std::fs::read(aside[0].join("pending.json")).unwrap(),
            b"{ half a journal",
            "the journal as it was"
        );
        assert_eq!(
            std::fs::read(aside[0].join("7").join("notes.txt")).unwrap(),
            b"unsent words",
            "and the bytes it named"
        );
        assert!(
            !dir.path().join("7").exists(),
            "no new file can take its number"
        );
        // A readable journal is never set aside.
        let again = w.take_back(|_| 1).unwrap();
        assert!(again.is_empty());
        let count = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("unreadable-"))
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn scratch_files_never_leave() {
        for n in [
            ".report.docx.swp",
            "4913",
            "notes.txt~",
            ".#notes.txt",
            ".~lock.Deck.odp#",
            ".goutputstream-ABC123",
            "x.crdownload",
            "Daily note.md.tmp.4120.1f3a9c",
            "Main.kt___jb_tmp___",
            "Main.kt___jb_old___",
            // Word's and Excel's owner files, there while a document is open.
            "~$port.docx",
            "~$Budget.xlsx",
            // Kate's swap file, there while edits are unsaved.
            ".plan.txt.kate-swp",
        ] {
            assert!(stays_local(n), "{n}");
        }
        for n in [
            "Report.docx",
            "notes.txt",
            "photo.jpg",
            "a~b.txt",
            "backup.tmp.zip",
            "v1.tmp.notes.md",
            "data.tmp.2024.final",
        ] {
            assert!(!stays_local(n), "{n}");
        }
    }

    /// A listing a moment behind this computer's own saves (#593) never undoes them: a version
    /// written past is shown as this computer's own, a file just sent and missing is shown, a
    /// newer version made elsewhere is shown as it is, and a file deleted here is let go.
    #[test]
    fn a_listing_behind_this_computers_saves_never_undoes_them() {
        let item = |id: &str, etag: &str| DriveItem {
            drivewsid: format!("FILE::{id}"),
            parent_id: Some("FOLDER::f".into()),
            name: id.into(),
            extension: Some("md".into()),
            kind: "FILE".into(),
            size: Some(1),
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: Some(etag.into()),
            share: None,
        };
        let w = WrittenPast::default();
        // Saved twice here: v1 written over by v2, v2 by v3.
        w.sent(&item("note", "v2"), &[Some(&item("note", "v1"))]);
        w.sent(&item("note", "v3"), &[Some(&item("note", "v2"))]);
        // And a new file added here.
        w.sent(&item("new", "n1"), &[]);
        for behind in ["v1", "v2"] {
            assert_eq!(
                w.newer(&item("note", behind))
                    .and_then(|i| i.etag)
                    .as_deref(),
                Some("v3"),
                "{behind} is behind this computer's own save"
            );
        }
        assert!(w.newer(&item("note", "v3")).is_none(), "its own version");
        assert!(
            w.newer(&item("note", "v9")).is_none(),
            "another device's later save is shown as it is"
        );
        let shown = w.over("FOLDER::f", vec![item("note", "v1"), item("other", "o1")]);
        let shown: Vec<(String, Option<String>)> =
            shown.into_iter().map(|i| (i.drivewsid, i.etag)).collect();
        assert_eq!(
            shown,
            [
                ("FILE::note".to_string(), Some("v3".to_string())),
                ("FILE::other".to_string(), Some("o1".to_string())),
                ("FILE::new".to_string(), Some("n1".to_string())),
            ]
        );
        assert!(w.just_sent("FILE::new"));
        assert!(
            w.over("FOLDER::elsewhere", Vec::new()).is_empty(),
            "only its own folder's"
        );
        w.forget("FILE::new");
        assert!(
            !w.just_sent("FILE::new"),
            "deleted here: a listing without it is right"
        );
        assert_eq!(w.over("FOLDER::f", Vec::new()).len(), 1);
    }

    #[test]
    fn a_conflicted_copy_is_named_beside() {
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_792_521_600); // 2026-10-20 18:40 UTC
        assert_eq!(
            conflicted("Report.docx", when),
            "Report (conflicted copy 2026-10-20 18.40).docx"
        );
        assert_eq!(
            conflicted("Makefile", when),
            "Makefile (conflicted copy 2026-10-20 18.40)"
        );
    }

    #[test]
    fn what_waits_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        let p = Pending {
            folder: "F".into(),
            name: "a.txt".into(),
            replaces: None,
            open: 1,
            dirty: true,
            generation: 3,
            modified: SystemTime::now(),
            sender: false,
            quiet_since: None,
            sending: false,
            settled: false,
            failure: None,
            failure_kind: None,
            writing: false,
        };
        // A file to send; a scratch-named file someone made here ("clip.part"), never sent; and
        // an Apple file an editor set aside as its backup, a copy of what Apple still has.
        let set_aside = Pending {
            name: "b.txt~".into(),
            replaces: Some(DriveItem {
                drivewsid: "FILE::b".into(),
                parent_id: Some("F".into()),
                name: "b".into(),
                extension: Some("txt".into()),
                kind: "FILE".into(),
                size: Some(2),
                child_count: None,
                created_at: None,
                modified_at: None,
                etag: Some("e".into()),
                share: None,
            }),
            ..p.clone()
        };
        for (ino, item) in [
            (7, p.clone()),
            (
                8,
                Pending {
                    name: "clip.part".into(),
                    ..p.clone()
                },
            ),
            (9, set_aside),
        ] {
            std::fs::create_dir_all(w.staging(ino, &item.name).parent().unwrap()).unwrap();
            std::fs::write(w.staging(ino, &item.name), b"hi").unwrap();
            w.items.lock().unwrap().insert(ino, item);
        }
        w.save();
        assert_eq!(w.waiting().files, 1, "only what goes to Apple is counted");
        let again = Writes::new(dir.path()).unwrap();
        let back = again.load();
        let names: Vec<_> = back.iter().map(|(i, p)| (*i, p.name.as_str())).collect();
        assert_eq!(
            names,
            [(7, "a.txt"), (8, "clip.part")],
            "the person's scratch-named file is kept; the editor's copy of Apple's is not"
        );
        assert_eq!(back[0].1.open, 0, "nothing is open after a restart");
        assert_eq!(
            again.resume(),
            1,
            "the scratch-named file is not counted as waiting"
        );
    }

    fn waiting(name: &str) -> Pending {
        Pending {
            folder: "F".into(),
            name: name.into(),
            replaces: None,
            open: 0,
            dirty: true,
            generation: 1,
            modified: SystemTime::now(),
            sender: false,
            quiet_since: None,
            sending: false,
            settled: false,
            failure: None,
            failure_kind: None,
            writing: false,
        }
    }

    fn stage(w: &Writes, ino: u64, name: &str, bytes: &[u8]) {
        std::fs::create_dir_all(w.staging(ino, name).parent().unwrap()).unwrap();
        std::fs::write(w.staging(ino, name), bytes).unwrap();
        w.items.lock().unwrap().insert(ino, waiting(name));
    }

    /// Every save that returned is there after a crash, in its file's newest state: a file
    /// sent since is gone, one renamed has its new name, across the log folded into the list
    /// on the way, and past a last line a crash cut short. Only what changed is written at each
    /// save (the whole list each time cost N² for a copy of N files), so this is what keeps a
    /// queued save from being lost.
    #[test]
    fn every_save_survives_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        for ino in 0..3000u64 {
            stage(&w, ino, &format!("f{ino}.txt"), b"x");
            w.save();
        }
        for ino in (0..3000).step_by(3) {
            w.release(ino);
        }
        w.items.lock().unwrap().get_mut(&1).unwrap().folder = "G".into();
        w.save();
        assert!(
            std::fs::metadata(dir.path().join("pending.json")).is_ok_and(|m| m.len() > 0),
            "the log was folded into the list on the way"
        );
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(dir.path().join("pending.log"))
            .unwrap();
        std::io::Write::write_all(&mut log, b"[2,{\"folder\":\"F\",\"na").unwrap();
        drop(w);
        let again = Writes::new(dir.path()).unwrap().load();
        assert_eq!(again.len(), 2000);
        assert!(again
            .iter()
            .all(|(ino, p)| ino % 3 != 0 && p.name == format!("f{ino}.txt")));
        let one = again.iter().find(|(ino, _)| *ino == 1).unwrap();
        assert_eq!(one.1.folder, "G", "its newest state");
    }

    /// A save the disk refuses (full, failing) keeps its files marked to be written down: the
    /// next save writes them. Dropped, nothing named them until the log next folded, and a
    /// crash before that lost the file.
    #[test]
    fn a_save_the_disk_refused_is_written_down_by_the_next() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        // The log can't be opened: every append fails.
        std::fs::create_dir(dir.path().join("pending.log")).unwrap();
        stage(&w, 5, "report.txt", b"not sent yet");
        w.save();
        std::fs::remove_dir(dir.path().join("pending.log")).unwrap();
        w.save();
        drop(w);
        let again = Writes::new(dir.path()).unwrap().load();
        assert_eq!(again.len(), 1, "written down by the save after");
        assert_eq!((again[0].0, again[0].1.name.as_str()), (5, "report.txt"));
    }

    /// Bytes the journal doesn't name at a start (a refused save, then a crash) are set aside,
    /// never left where a new file given their number shares the folder: letting go of that
    /// file's bytes deleted theirs with them.
    #[test]
    fn bytes_the_journal_never_named_are_set_aside_at_a_start() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        stage(&w, 2, "named.txt", b"on the list");
        w.save();
        std::fs::create_dir_all(dir.path().join("5")).unwrap();
        std::fs::write(dir.path().join("5").join("orphan.txt"), b"only here").unwrap();
        std::fs::create_dir_all(dir.path().join("6")).unwrap();
        drop(w);
        let again = Writes::new(dir.path()).unwrap();
        // The named file is given the orphan's number, then sent and let go of.
        let placed = again.take_back(|_| 5).unwrap();
        assert_eq!(placed.len(), 1);
        assert_eq!(
            std::fs::read(again.staging(5, "named.txt")).unwrap(),
            b"on the list"
        );
        again.release(5);
        let aside: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("unrecorded-"))
            .map(|e| e.path())
            .collect();
        assert_eq!(aside.len(), 1, "set aside once");
        assert_eq!(
            std::fs::read(aside[0].join("5").join("orphan.txt")).unwrap(),
            b"only here"
        );
        assert!(
            !dir.path().join("6").exists(),
            "an empty folder only removed"
        );
    }

    /// Inode numbers start from the same place every mount. A file given back its own number
    /// had its bytes deleted by the clean-up after the move; two trading numbers lost one.
    #[test]
    fn files_carried_over_a_restart_keep_their_bytes_whatever_numbers_they_get() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        stage(&w, 2, "a.txt", b"first");
        stage(&w, 3, "b.txt", b"second");
        stage(&w, 4, "c.txt", b"third");
        w.save();
        let again = Writes::new(dir.path()).unwrap();
        // c keeps 4; a and b trade.
        let placed = again
            .take_back(|p| match p.name.as_str() {
                "a.txt" => 3,
                "b.txt" => 2,
                _ => 4,
            })
            .unwrap();
        assert_eq!(placed.len(), 3);
        for (ino, p) in &placed {
            let bytes = std::fs::read(again.staging(*ino, &p.name)).unwrap();
            let want: &[u8] = match p.name.as_str() {
                "a.txt" => b"first",
                "b.txt" => b"second",
                _ => b"third",
            };
            assert_eq!(bytes, want, "{} at {ino}", p.name);
        }
    }

    /// The app stopped while a file was being written (killed during a copy): at the next start
    /// its bytes are kept and it is shown, told as not sent and why, and not on its way — never
    /// taken back as a finished file to send. One written and closed goes as ever.
    #[test]
    fn a_file_cut_off_by_a_stop_is_kept_not_sent() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        stage(&w, 2, "half.iso", b"the first ha");
        stage(&w, 3, "whole.txt", b"all of it");
        w.items.lock().unwrap().get_mut(&2).unwrap().writing = true;
        w.save();
        let again = Writes::new(dir.path()).unwrap();
        let placed = again
            .take_back(|p| if p.name == "half.iso" { 5 } else { 6 })
            .unwrap();
        assert_eq!(placed.len(), 2, "both kept");
        assert_eq!(
            std::fs::read(again.staging(5, "half.iso")).unwrap(),
            b"the first ha",
            "its bytes as they were"
        );
        let half = again.get(5).unwrap();
        assert!(half.cut_off() && half.settled, "not on its way");
        assert_eq!(half.failure.as_deref(), Some(CUT_OFF), "and told why");
        let whole = again.get(6).unwrap();
        assert!(!whole.cut_off() && !whole.settled && whole.failure.is_none());
        assert_eq!(again.waiting().settled, 1);
        // Still cut off at the start after that: the mark is written down, not only held.
        drop(again);
        let third = Writes::new(dir.path()).unwrap();
        third
            .take_back(|p| if p.name == "half.iso" { 2 } else { 3 })
            .unwrap();
        assert!(third.get(2).unwrap().cut_off());
    }

    /// Stopped while placing, one file already at its new number (the old number of
    /// another): every file is found again with its own bytes, and the journal names where.
    /// Moved rather than linked, the placed one had its bytes only under a number the journal
    /// never named, and the other could not go home: both were dropped.
    #[test]
    fn files_placed_when_the_app_stopped_are_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        stage(&w, 2, "a.txt", b"first");
        stage(&w, 3, "b.txt", b"second");
        w.save();
        let restore = dir.path().join(".restore");
        std::fs::create_dir_all(&restore).unwrap();
        for n in ["2", "3"] {
            std::fs::rename(dir.path().join(n), restore.join(n)).unwrap();
        }
        mark(&restore, PLACING).unwrap();
        std::fs::create_dir_all(dir.path().join("3")).unwrap();
        std::fs::hard_link(restore.join("2").join("a.txt"), w.staging(3, "a.txt")).unwrap();

        let again = Writes::new(dir.path()).unwrap();
        let placed = again
            .take_back(|p| if p.name == "a.txt" { 5 } else { 6 })
            .unwrap();
        assert_eq!(placed.len(), 2);
        assert_eq!(std::fs::read(again.staging(5, "a.txt")).unwrap(), b"first");
        assert_eq!(std::fs::read(again.staging(6, "b.txt")).unwrap(), b"second");
        assert!(!restore.exists(), "nothing left set aside");
        let mut named: Vec<u64> = Writes::new(dir.path())
            .unwrap()
            .load()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        named.sort_unstable();
        assert_eq!(named, [5, 6], "the journal names the new numbers");
    }

    /// Stopped after setting the files aside and before placing them: the next start finds
    /// them where they were set aside, not missing.
    #[test]
    fn files_set_aside_when_the_app_stopped_are_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let w = Writes::new(dir.path()).unwrap();
        stage(&w, 9, "a.txt", b"kept");
        w.save();
        std::fs::create_dir_all(dir.path().join(".restore")).unwrap();
        std::fs::rename(dir.path().join("9"), dir.path().join(".restore").join("9")).unwrap();
        let placed = Writes::new(dir.path()).unwrap().take_back(|_| 2).unwrap();
        assert_eq!(placed.len(), 1);
        assert_eq!(std::fs::read(w.staging(2, "a.txt")).unwrap(), b"kept");
    }
}

/// In `.restore` while [`Writes::take_back`] links files at their new numbers, and renamed to
/// [`PLACED`] once the journal names those numbers.
const PLACING: &str = "placing";
const PLACED: &str = "placed";

/// `name` made in `dir`, on the disk before this returns.
fn mark(dir: &std::path::Path, name: &str) -> std::io::Result<()> {
    std::fs::File::create(dir.join(name))?.sync_all()?;
    sync_dir(dir)
}

/// A folder named by a number: a file's bytes waiting under its inode.
fn numbered(name: &std::ffi::OsStr) -> Option<u64> {
    name.to_str().and_then(|n| n.parse::<u64>().ok())
}

/// A folder's entries (a rename in it) made durable, as `fsync` on the folder does on Unix.
/// NTFS journals its own metadata, so on Windows there is nothing more to do.
fn sync_dir(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}
