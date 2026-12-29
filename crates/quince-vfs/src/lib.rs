//! iCloud Drive as a folder other apps can use, on demand.
//!
//! The platform-free engine: which item an inode is, what a folder holds, and a file's bytes
//! read in chunks into a sparse cache on disk — only the parts an app actually reads, each
//! fetched once (Apple's download links answer byte ranges; proven live). The platform's
//! own front end (`fuse` on Linux, `cloud` on Windows) asks it and never waits on the
//! network for what the library already knows. Design: docs/mount-design.md.

#[cfg(windows)]
pub mod cloud;
#[cfg(windows)]
mod cloud_keep;
#[cfg(windows)]
mod cloud_local;
#[cfg(windows)]
pub use cloud_local::{held_by_programs, unsent};
#[cfg(windows)]
pub mod room;
// Used by the Windows folder; tested everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod downloads;
// Used by the Windows folder; tested everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod failing;
#[cfg(target_os = "linux")]
pub mod fuse;
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub mod keeping;
pub mod ops;
pub mod transfer;
// Used by the Windows folder; tested everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod vacated;
pub mod writes;

use quince_core::drive::DriveItem;
use quince_core::problem::Kind;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

/// Where the folders' own notes go besides stderr: the app's diagnostics log, when the person
/// turned it on (`SKYKEEP_LOG=1`). A Windows app has no console, so a note printed alone was
/// lost — a folder that would not open in File Explorer left nothing to read (#44).
static NOTES: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// Sends the folders' notes to `sink` as well as stderr. Set once, at start.
pub fn set_notes(sink: fn(&str)) {
    let _ = NOTES.set(sink);
}

/// `part` put in place of `to` so that it survives a power cut: the rename itself made durable
/// (on Linux the folder holding it flushed after; on Windows a write-through move). A plain
/// rename can be lost when the power goes moments later, leaving the OLD file, so a journal of
/// changes not yet sent could forget the newest. `part` must already be flushed by the caller.
pub(crate) fn replace_durably(part: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        // SAFETY: two path strings alive for the call.
        unsafe {
            MoveFileExW(
                &crate::cloud::long_path(part),
                &crate::cloud::long_path(to),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(part, to)?;
        match to.parent() {
            Some(dir) => std::fs::File::open(dir)?.sync_all(),
            None => Ok(()),
        }
    }
}

/// A note about the folders: printed, and kept in the diagnostics log when it is on. Only
/// what happened and Windows' or Apple's answer: never a name, a path or an id (the log's
/// promise; see `note_about` for those).
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn note(public: &str) {
    note_about(public, "");
}

/// Tries again now: rouses every save, delete and rename waiting out its back-off (up to
/// five minutes) to try at once. The app calls it when what held them is gone, as iCloud Drive
/// turned back on in Settings.
pub fn retry_now() {
    RETRY_NOW.notify_waiters();
}

static RETRY_NOW: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// A back-off's wait, cut short by [`retry_now`].
pub(crate) async fn back_off(wait: std::time::Duration) {
    tokio::select! {
        () = tokio::time::sleep(wait) => {}
        () = RETRY_NOW.notified() => {}
    }
}

/// A note with what it was about (a file's name, its path, Apple's id for it): that part is
/// printed for whoever runs Skykeep from a terminal, and left out of the diagnostics log.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn note_about(public: &str, private: &str) {
    if private.is_empty() {
        eprintln!("quince: {public}");
    } else {
        eprintln!("quince: {public} ({private})");
    }
    if let Some(sink) = NOTES.get() {
        sink(&format!("folder: {public}"));
    }
}

/// A future the engine waits on, as the app's own async code gives it.
pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// Why a file wasn't sent, and whether that is Apple's last word on it. `settled`: the same bytes
/// sent again get the same answer (a photo iCloud can't take, a file Drive refuses), so the
/// folder stops trying until the file changes. Before, every refusal was tried again for ever:
/// every 25 s on Windows, a 300 MB video sent whole each time (health audit, 25 Nov).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub reason: String,
    /// What kind of trouble it was, for the window to say `reason` in the reader's language.
    pub kind: Kind,
    pub settled: bool,
    /// Apple answered that the file is not there (deleted on another device): its own answer,
    /// never a guess from a request that failed on the way.
    pub gone: bool,
}

impl Failed {
    /// The same failure, said as the kind it is.
    #[must_use]
    pub fn of_kind(mut self, kind: Kind) -> Failed {
        self.kind = kind;
        self
    }

    /// Apple's last word on these bytes.
    #[must_use]
    pub fn settled(reason: impl Into<String>) -> Failed {
        Failed {
            reason: reason.into(),
            kind: Kind::Unknown,
            settled: true,
            gone: false,
        }
    }

    /// Apple has no such file: it was deleted elsewhere.
    #[must_use]
    pub fn gone(reason: impl Into<String>) -> Failed {
        Failed {
            reason: reason.into(),
            kind: Kind::NotFound,
            settled: false,
            gone: true,
        }
    }
}

/// A failure of the moment (the network, Apple busy): tried again.
impl From<String> for Failed {
    fn from(reason: String) -> Failed {
        Failed {
            reason,
            kind: Kind::Unknown,
            settled: false,
            gone: false,
        }
    }
}

impl From<&str> for Failed {
    fn from(reason: &str) -> Failed {
        reason.to_string().into()
    }
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// A send, which may be refused for good ([`Failed`]).
pub type Sends<T> = Pin<Box<dyn Future<Output = Result<T, Failed>> + Send>>;

/// A send whose failures are all of the moment (none says Apple's last word).
pub fn sends<T: 'static>(
    work: impl Future<Output = Result<T, String>> + Send + 'static,
) -> Sends<T> {
    Box::pin(async move { work.await.map_err(Failed::from) })
}

/// A file the app keeps whole, as asked for: here already, or on its way ([`Remote::arriving`]).
pub enum Arriving {
    Whole(PathBuf),
    Landing(Arc<dyn Landing>),
}

/// A file being downloaded front to back into a file on this computer, readable as it lands.
pub trait Landing: Send + Sync {
    /// How long it is once whole.
    fn total(&self) -> u64;
    /// Waits until at least `upto` bytes of it can be read (at most [`Landing::total`]: then
    /// only once it is whole and in place), or until its download ended; answers how many can
    /// be read, or `None` when the download failed.
    fn wait_for(&self, upto: u64) -> Pin<Box<dyn Future<Output = Option<u64>> + Send + '_>>;
    /// Where what has landed is read from now: the file being written, or once whole the
    /// place it is kept (it moves there when it is done, so a read that finds it gone waits
    /// for the whole and reads it there).
    fn path(&self) -> PathBuf;
}

/// Up to `n` bytes of a landing file from `at`, once they have landed (fewer only at its
/// end); `None` when its download failed or the bytes can't be read. Read from the file
/// being written, or, when it has just moved into place, from there once it is whole.
pub async fn read_landing(landing: &dyn Landing, at: u64, n: u64) -> Option<Vec<u8>> {
    let end = at.saturating_add(n).min(landing.total());
    let want = end.saturating_sub(at);
    if want > 0 {
        landing.wait_for(end).await?;
    }
    let read = |path: PathBuf| -> Option<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(path).ok()?;
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut buf = Vec::with_capacity(usize::try_from(want).ok()?);
        f.take(want).read_to_end(&mut buf).ok()?;
        (buf.len() as u64 == want).then_some(buf)
    };
    if let Some(bytes) = read(landing.path()) {
        return Some(bytes);
    }
    landing.wait_for(landing.total()).await?;
    read(landing.path())
}

/// Part of a file as Apple sent it, and how long Apple says the whole file is, where it said.
#[derive(Debug, Clone, Default)]
pub struct Part {
    pub bytes: Vec<u8>,
    /// The file's length as served (a range answer's `Content-Range` total, a whole answer's
    /// length): the truth where a listing's size is not.
    pub total: Option<u64>,
}

/// Whether a listing's size for `item` may not be the size of the file served for it.
///
/// Keynote, Pages and Numbers documents are packages — folders on a Mac — that iCloud lists
/// with one size and serves, flattened into one file, with another (rclone #9798, measured:
/// both larger and smaller). Their length is taken from what is served, never the listing.
#[must_use]
pub fn served_size_differs(item: &DriveItem) -> bool {
    !item.is_container()
        && item.extension.as_deref().is_some_and(|e| {
            ["pages", "numbers", "key"]
                .iter()
                .any(|k| e.eq_ignore_ascii_case(k))
        })
}

/// Apple's side, as the app reaches it with the signed-in session.
pub trait Remote: Send + Sync + 'static {
    /// A folder's items, fetched from Apple (and kept in the library by the app).
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>>;
    /// `len` bytes of a file from `offset` (fewer only at its end).
    fn read(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>>;
    /// [`Remote::read`], with the file's length as served where Apple says it.
    fn read_part(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Part> {
        let bytes = self.read(item, offset, len);
        Box::pin(async move {
            Ok(Part {
                bytes: bytes.await?,
                total: None,
            })
        })
    }
    /// A new folder in `parent`, as Apple made it. Read-only by default.
    fn mkdir(&self, _parent: &DriveItem, _name: &str) -> Fut<DriveItem> {
        Box::pin(async { Err("read-only".to_string()) })
    }
    /// Why Apple would refuse to rename an item to `name`, asked before anything is done: a
    /// rename over another file deletes that file first, and must not when the rename can't
    /// follow.
    ///
    /// # Errors
    /// The reason, as Apple would give it.
    fn renamable(&self, _name: &str) -> Result<(), String> {
        Ok(())
    }
    /// An item given a new name in its folder.
    fn rename(&self, _item: &DriveItem, _name: &str) -> Fut<()> {
        Box::pin(async { Err("read-only".to_string()) })
    }
    /// An item moved into another folder, its name kept.
    fn move_to(&self, _item: &DriveItem, _folder: &DriveItem) -> Fut<()> {
        Box::pin(async { Err("read-only".to_string()) })
    }
    /// A file sent into `folder`, named after the file at `path`; Apple names it "name 2"
    /// when the name is taken. Answers the file as Apple filed it.
    fn upload(&self, _folder: &DriveItem, _path: &Path) -> Sends<DriveItem> {
        Box::pin(async { Err(Failed::settled("read-only")) })
    }
    /// New contents for `item`, written into that same file at Apple: its id, shares and
    /// history kept. Refused by Apple when the file is no longer the version `item` names —
    /// changed on another device — and then `Ok(None)`, nothing written. Read-only by default.
    fn replace(&self, _item: &DriveItem, _path: &Path) -> Sends<Option<DriveItem>> {
        Box::pin(async { Err(Failed::settled("read-only")) })
    }
    /// Whether new files may be written into `folder`. Every folder by default; a folder that
    /// is a view, not a place (the Photos folder's Favorites), says no.
    fn accepts(&self, _folder: &DriveItem) -> bool {
        true
    }
    /// An item deleted — into Apple's Recently Deleted, where it can be put back for 30 days.
    fn delete(&self, _item: &DriveItem) -> Fut<()> {
        Box::pin(async { Err("read-only".to_string()) })
    }
    /// Whether Apple says `item` is no longer where it was: not in its folder's listing. Asked
    /// after a delete or rename failed, so one of an item deleted on another device, or with its
    /// folder, ends rather than waiting for good (`ops`). Only Apple's own answer counts: a
    /// listing that fails on the way says nothing (`Err`), and the change is tried again.
    fn absent(&self, item: &DriveItem) -> Fut<bool> {
        let id = item.drivewsid.clone();
        let Some(listed) = item.parent_id.as_deref().map(|f| self.list(f)) else {
            return Box::pin(async { Err("no folder".to_string()) });
        };
        Box::pin(async move { Ok(!listed.await?.iter().any(|i| i.drivewsid == id)) })
    }
    /// Where a file's whole bytes are kept on this computer by the app, read from there, not
    /// copied into the folder's own cache: here already, or landing as its download goes (see
    /// [`Landing`]), so a reader is given its first bytes while the rest is on its way. `None`:
    /// no such place, the cache is used.
    fn arriving(&self, _item: &DriveItem) -> Option<Fut<Arriving>> {
        None
    }
    /// Whether a file's bytes are on this computer already, without fetching them.
    fn is_local(&self, _item: &DriveItem) -> bool {
        false
    }
    /// The account's iCloud storage, `(used, total)` in bytes: a file manager checks there is
    /// room before it copies anything in.
    fn space(&self) -> Fut<(u64, u64)> {
        Box::pin(async { Err("unknown".to_string()) })
    }
    /// Apple's own pictures of a folder's files, by item id: for a file manager's thumbnails,
    /// so it never downloads a file to draw one. None by default.
    fn thumbnails(&self, _folder: &str) -> Fut<HashMap<String, Vec<u8>>> {
        Box::pin(async { Ok(HashMap::new()) })
    }
}

/// What the library already knows, read without the network.
pub trait Store: Send + Sync + 'static {
    /// A folder's items as last stored; `None` when it has never been listed.
    fn children(&self, folder: &str) -> Option<Vec<DriveItem>>;
    /// A number that moves whenever anything [`Store::children`] answers may have changed, and
    /// only then — so a folder's listing worked out once can be used again while it stays.
    /// `None` (the default): not known, and every look reads the store again.
    fn version(&self) -> Option<u64> {
        None
    }
}

/// The root of iCloud Drive, as Apple names it.
pub const ROOT: &str = "FOLDER::com.apple.CloudDocs::root";

/// Inode numbers for Apple's items, the same for an item for as long as the folder is
/// mounted. 1 is the root, as FUSE requires.
#[derive(Default)]
pub struct Inodes {
    by_ino: HashMap<u64, DriveItem>,
    by_id: HashMap<String, u64>,
    /// Where each item is in the folder, as the file manager names it ("Work/Deck.key").
    paths: HashMap<u64, String>,
    next: u64,
    /// Moves on every change to the table — never for a call that changed nothing — so what was
    /// worked out from it can be told for still current.
    generation: u64,
}

impl Inodes {
    #[must_use]
    pub fn new() -> Self {
        let mut me = Self {
            next: 2,
            ..Self::default()
        };
        let root = DriveItem {
            drivewsid: ROOT.into(),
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
        me.by_ino.insert(1, root);
        me.by_id.insert(ROOT.into(), 1);
        me
    }

    /// The inode of an item, given one the first time it is seen; its details kept fresh.
    pub fn ino(&mut self, item: &DriveItem) -> u64 {
        if let Some(&ino) = self.by_id.get(&item.drivewsid) {
            if ino != 1 && self.by_ino.get(&ino) != Some(item) {
                self.by_ino.insert(ino, item.clone());
                self.generation += 1;
            }
            return ino;
        }
        let ino = self.next;
        self.next += 1;
        self.by_id.insert(item.drivewsid.clone(), ino);
        self.by_ino.insert(ino, item.clone());
        self.generation += 1;
        ino
    }

    /// Where the table is in its changes: the same number, the same table.
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Where an item is, from the folder's top, as last listed.
    #[must_use]
    pub fn path(&self, ino: u64) -> Option<&str> {
        if ino == 1 {
            return Some("");
        }
        self.paths.get(&ino).map(String::as_str)
    }

    /// Record where an item is: its folder's path and its name in it.
    pub fn place(&mut self, ino: u64, parent: u64, name: &str) {
        let at = match self.path(parent) {
            Some("") => name.to_string(),
            Some(p) => format!("{p}/{name}"),
            None => return,
        };
        if self.paths.get(&ino) != Some(&at) {
            self.paths.insert(ino, at);
            self.generation += 1;
        }
    }

    /// An inode for a file made on this computer and not yet at Apple: its own id
    /// ("LOCAL::<inode>") until Apple files it.
    pub fn local(&mut self, folder: &str, name: &str) -> u64 {
        let ino = self.next;
        self.next += 1;
        let item = Self::local_item(ino, folder, name);
        self.by_id.insert(item.drivewsid.clone(), ino);
        self.by_ino.insert(ino, item);
        self.generation += 1;
        ino
    }

    /// What a file of this computer's own, not at Apple, is known as: "LOCAL::<inode>".
    #[must_use]
    pub fn local_item(ino: u64, folder: &str, name: &str) -> DriveItem {
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_string())),
            _ => (name.to_string(), None),
        };
        DriveItem {
            drivewsid: format!("LOCAL::{ino}"),
            parent_id: Some(folder.to_string()),
            name: stem,
            extension: ext,
            kind: "FILE".into(),
            size: Some(0),
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: None,
            share: None,
        }
    }

    /// An inode given to the item Apple filed for it (a local file sent, or a file replaced):
    /// the same inode, so a program holding it open carries on.
    pub fn bind(&mut self, ino: u64, item: &DriveItem) {
        if let Some(old) = self.by_ino.get(&ino).map(|i| i.drivewsid.clone()) {
            if old != item.drivewsid {
                self.by_id.remove(&old);
            }
        }
        if let Some(other) = self.by_id.insert(item.drivewsid.clone(), ino) {
            if other != ino {
                self.by_ino.remove(&other);
            }
        }
        self.by_ino.insert(ino, item.clone());
        self.generation += 1;
    }

    /// The inode an item already has, by Apple's id.
    #[must_use]
    pub fn ino_of(&self, id: &str) -> Option<u64> {
        self.by_id.get(id).copied()
    }

    #[must_use]
    pub fn item(&self, ino: u64) -> Option<&DriveItem> {
        self.by_ino.get(&ino)
    }
}

/// Which file system a name is made for: the folder on Linux (FUSE), or Windows Explorer's
/// (Cloud Files on NTFS), whose names forbid more and ignore case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Names {
    Linux,
    Windows,
}

impl Names {
    /// This computer's.
    pub const HERE: Names = if cfg!(windows) {
        Names::Windows
    } else {
        Names::Linux
    };
}

/// A folder's items as names a file manager shows: the name with its extension, NFC as Apple
/// keeps them. Two that would share a name (Apple's names differ by case or by a character a
/// path cannot hold) are told apart, never one hiding the other.
#[must_use]
pub fn named(items: &[DriveItem]) -> Vec<(String, DriveItem)> {
    named_on(items, Names::HERE)
}

/// One of Apple's names as `on` can hold it. Linux forbids only "/" and NUL. Windows also
/// forbids `< > : " \ | ? *` and control characters, reserves device names (CON, NUL, COM1…,
/// with any extension) and drops a trailing dot or space: each is shown as its look-alike, as
/// rclone's encoding does, so the file is there under a name that reads the same. A name
/// Windows can't hold, left as it is, failed the whole folder in Nextcloud (#9524) — every
/// file in it unreachable until a restart.
#[must_use]
pub fn shown_name(name: &str, on: Names) -> String {
    // Composed (NFC), as Linux and Windows programs write "é": a Mac stores names decomposed
    // ("e" and an accent), and shown that way a typed `cd Café` found nothing, and a file saved
    // here under the same name sat beside it as a second, identical-looking one (rclone
    // d15f114). A downloaded folder composes its names the same way (folder_download).
    let mut base: String = quince_core::fold::composed(name)
        .chars()
        .map(|c| match (on, c) {
            (Names::Linux, '/') => '∕',
            (Names::Linux, '\0') => '�',
            (Names::Windows, '\0') => '\u{2400}',
            (Names::Linux, c) => c,
            (Names::Windows, '<') => '＜',
            (Names::Windows, '>') => '＞',
            (Names::Windows, ':') => '：',
            (Names::Windows, '"') => '＂',
            (Names::Windows, '/') => '／',
            (Names::Windows, '\\') => '＼',
            (Names::Windows, '|') => '｜',
            (Names::Windows, '?') => '？',
            (Names::Windows, '*') => '＊',
            // Control characters as their pictures (␁…␟).
            (Names::Windows, c) if (c as u32) < 0x20 => {
                char::from_u32(0x2400 + c as u32).unwrap_or('�')
            }
            (Names::Windows, c) => c,
        })
        .collect();
    if base == "." || base == ".." || base.is_empty() {
        return format!("{base}_");
    }
    if on == Names::Windows {
        // A trailing dot or space is dropped by Windows itself: the name would change under us.
        if base.ends_with('.') {
            base.pop();
            base.push('．');
        } else if base.ends_with(' ') {
            base.pop();
            base.push('␠');
        }
        // CON, PRN, AUX, NUL, COM0–9, LPT0–9 — alone or before an extension — open a device.
        let stem = base
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit());
        if device {
            let cut = base.find('.').unwrap_or(base.len());
            base.insert(cut, '_');
        }
    }
    base
}

/// [`named`] for the names `on` holds. On Windows two names that differ only in case are one
/// name (NTFS ignores case), so they are told apart like any two the same (Nextcloud #9736).
#[must_use]
pub fn named_on(items: &[DriveItem], on: Names) -> Vec<(String, DriveItem)> {
    let base_of = |item: &DriveItem| shown_name(&item.display_name(), on);
    let key = |name: &str| match on {
        Names::Linux => name.to_string(),
        Names::Windows => name.to_uppercase(),
    };
    // Every name the folder holds as it is, so a number given to tell two apart never lands on
    // a third that is really called that ("Report (2).pdf" beside two "Report.pdf"s).
    let real: std::collections::HashSet<String> = items.iter().map(|i| key(&base_of(i))).collect();
    let mut given: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut taken: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let base = base_of(item);
        let n = taken.entry(key(&base)).or_insert(0);
        *n += 1;
        let name = if *n == 1 && given.insert(key(&base)) {
            base
        } else {
            // "Report (2).pdf": the second of two with the same name.
            loop {
                *n = (*n).max(2);
                let candidate = match base.rsplit_once('.') {
                    Some((stem, ext)) if !item.is_container() && !stem.is_empty() => {
                        format!("{stem} ({n}).{ext}")
                    }
                    _ => format!("{base} ({n})"),
                };
                if !real.contains(&key(&candidate)) && given.insert(key(&candidate)) {
                    break candidate;
                }
                *n += 1;
            }
        };
        out.push((name, item.clone()));
    }
    out
}

/// How much of a file is fetched at a time: a picture or a page in one request, a film in a
/// few. Each chunk is fetched once and kept.
pub const CHUNK: u64 = 4 * 1024 * 1024;

/// A file's bytes kept on disk as they are read: a sparse file the file's own size, and which
/// of its chunks are there. Keyed by the item and its version (Apple's etag), so a file
/// changed on another device is never served from an older copy.
pub struct Cache {
    dir: PathBuf,
    have: Mutex<HashMap<PathBuf, Vec<bool>>>,
    fetching: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
    /// The most disk it may use, in bytes (`u64::MAX`: no limit).
    budget: u64,
    /// Bytes fetched since it was last counted, to know when to count again.
    since: std::sync::atomic::AtomicU64,
    /// Kept on this computer: never let go of to make room. See [`Kept`].
    kept: Mutex<Kept>,
    /// Files whose length as served is known, by cache path: what they are read, kept and
    /// shown as (see [`served_size_differs`]). Written beside the bytes (`.size`).
    sizes: Mutex<HashMap<PathBuf, u64>>,
}

/// What is kept on this computer ("Keep on This Computer", as Finder's Keep Downloaded): the
/// files and folders the person chose, and every file inside a chosen folder (worked out by
/// the folder, as it lists them). Written beside the bytes, so a trim at launch — before any
/// folder is listed — already keeps them.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Kept {
    /// Chosen: files and folders, by Apple's id.
    pub chosen: std::collections::BTreeSet<String>,
    /// Files inside a chosen folder, by id.
    pub within: std::collections::BTreeSet<String>,
}

/// The cache's own file of what is kept: a dot file, never taken for a cached file.
const KEPT_FILE: &str = ".kept.json";

/// An id as the cache names its files.
fn safe_id(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A file read in the last few minutes is never let go of: it may well be open.
const IN_USE: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl Cache {
    /// # Errors
    /// When the folder cannot be made.
    pub fn new(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            have: Mutex::new(HashMap::new()),
            fetching: Mutex::new(HashMap::new()),
            budget: u64::MAX,
            since: std::sync::atomic::AtomicU64::new(0),
            kept: Mutex::new(
                std::fs::read(dir.join(KEPT_FILE))
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default(),
            ),
            sizes: Mutex::new(HashMap::new()),
        })
    }

    /// The file's length as served, once known: from a read of it here or written beside its
    /// bytes by an earlier run.
    #[must_use]
    pub fn served_size(&self, item: &DriveItem) -> Option<u64> {
        let path = self.path(item);
        let mut sizes = self
            .sizes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(n) = sizes.get(&path) {
            return Some(*n);
        }
        let n = std::fs::read_to_string(path.with_extension("size"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        sizes.insert(path, n);
        Some(n)
    }

    /// The file's length: as served where that is known, else as listed. What it is read up
    /// to and shown as.
    #[must_use]
    pub fn size(&self, item: &DriveItem) -> u64 {
        self.served_size(item)
            .unwrap_or_else(|| u64::try_from(item.size.unwrap_or(0)).unwrap_or(0))
    }

    /// The length as served taken as the file's. One differing from what was assumed so far
    /// starts its bytes here over: kept chunks were cut to a length the file does not have.
    fn learnt_size(&self, item: &DriveItem, served: u64) -> std::io::Result<()> {
        let path = self.path(item);
        if self.size(item) != served {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension("have"));
            self.have
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&path);
        }
        let part = path.with_extension("size.part");
        std::fs::write(&part, served.to_string())?;
        std::fs::rename(&part, path.with_extension("size"))?;
        self.sizes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(path, served);
        Ok(())
    }

    /// The file's length, asked of Apple first where a listing's may not be it and it is not
    /// known yet (see [`served_size_differs`]).
    ///
    /// # Errors
    /// When Apple cannot be reached to say, or the disk refuses.
    pub async fn sized(&self, remote: &dyn Remote, item: &DriveItem) -> Result<u64, String> {
        if !served_size_differs(item) || self.served_size(item).is_some() {
            return Ok(self.size(item));
        }
        // Asked once: where Apple does not say, the listing's length stands until a read of
        // the file finds it is not.
        let part = remote.read_part(item, 0, 1).await?;
        let total = part.total.unwrap_or_else(|| self.size(item));
        self.learnt_size(item, total).map_err(|e| e.to_string())?;
        Ok(total)
    }

    /// What is kept on this computer, as it stands.
    #[must_use]
    pub fn kept(&self) -> Kept {
        let k = self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Kept {
            chosen: k.chosen.clone(),
            within: k.within.clone(),
        }
    }

    /// What is kept changed, and written down whole (or not at all).
    pub fn set_kept(&self, change: impl FnOnce(&mut Kept)) {
        let mut k = self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        change(&mut k);
        self.write_kept(&k);
    }

    /// The files a walk found inside what is chosen: in place of those noted before, or, when
    /// not every folder could be listed, added to them. Written only when that changes any (a
    /// large Drive's ids are megabytes), and not at all once `still` says the walk is out of date.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn note_within(
        &self,
        found: std::collections::BTreeSet<String>,
        all: bool,
        still: impl FnOnce() -> bool,
    ) {
        let mut k = self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !still() || k.chosen.is_empty() {
            return;
        }
        if all {
            if k.within == found {
                return;
            }
            k.within = found;
        } else {
            let before = k.within.len();
            k.within.extend(found);
            if k.within.len() == before {
                return;
            }
        }
        self.write_kept(&k);
    }

    fn write_kept(&self, k: &Kept) {
        if let Ok(json) = serde_json::to_vec(k) {
            let part = self.dir.join(".kept.json.part");
            // Flushed, then put in place durably: "Always keep on this device" is the person's
            // choice, never quietly back to what it was after a power cut.
            let written = std::fs::File::create(&part).and_then(|mut f| {
                std::io::Write::write_all(&mut f, &json)?;
                f.sync_all()
            });
            if let Err(e) = written.and_then(|()| replace_durably(&part, &self.dir.join(KEPT_FILE)))
            {
                note(&format!(
                    "what to keep on this device could not be saved: {e}"
                ));
            }
        }
    }

    /// The files and folders chosen, without the files inside them.
    #[must_use]
    pub fn chosen(&self) -> std::collections::BTreeSet<String> {
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .chosen
            .clone()
    }

    /// Whether a file or folder is one of those chosen.
    #[must_use]
    pub fn is_chosen(&self, id: &str) -> bool {
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .chosen
            .contains(id)
    }

    /// Whether a file's bytes are kept: chosen, or inside a chosen folder.
    #[must_use]
    pub fn is_kept(&self, id: &str) -> bool {
        let k = self
            .kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        k.chosen.contains(id) || k.within.contains(id)
    }

    /// Every byte of a file fetched now, a chunk at a time, what is there already skipped:
    /// for a file kept on this computer. Left where it is as soon as `wanted` says no.
    ///
    /// # Errors
    /// When Apple cannot be reached, the disk refuses, or it is no longer wanted.
    pub async fn fetch_whole(
        &self,
        remote: &dyn Remote,
        item: &DriveItem,
        wanted: impl Fn() -> bool,
    ) -> Result<(), String> {
        let mut at = 0;
        // Its length as served, which a read may still learn: asked each time round.
        while at < self.sized(remote, item).await? {
            if !wanted() {
                return Err("no longer kept".into());
            }
            let len = CHUNK.min(self.size(item) - at);
            self.read(remote, item, at, len).await?;
            at += len;
        }
        Ok(())
    }

    /// The most disk the cache may use. Past it, the files read longest ago are let go of —
    /// to fetch again if they are read again — down to four fifths of it (rclone's
    /// vfs-cache-max-size, least recently used first).
    #[must_use]
    pub fn with_budget(mut self, bytes: u64) -> Self {
        self.budget = bytes;
        self
    }

    /// Bytes on disk now: what the sparse files really take, not their full sizes.
    #[must_use]
    pub fn used(&self) -> u64 {
        std::fs::read_dir(&self.dir)
            .map(|d| {
                d.flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| on_disk(&m))
                    .sum()
            })
            .unwrap_or(0)
    }

    /// Down to four fifths of the budget, the files read longest ago first; never one read in
    /// the last few minutes. Answers how many bytes were let go of.
    ///
    /// The budget is for what is not kept by choice: counted in it, a folder kept larger than
    /// the budget had every other file let go of the moment it was read.
    pub fn evict(&self) -> u64 {
        // No more than everything: what is kept need not be told apart.
        if self.used() <= self.budget {
            return 0;
        }
        let target = self.budget / 5 * 4;
        let held: std::collections::HashSet<String> = {
            let k = self
                .kept
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            k.chosen
                .iter()
                .chain(&k.within)
                .map(|i| safe_id(i))
                .collect()
        };
        let mut files: Vec<(std::time::SystemTime, PathBuf, u64)> = std::fs::read_dir(&self.dir)
            .map(|d| {
                d.flatten()
                    .filter(|e| {
                        e.path()
                            .extension()
                            .is_none_or(|x| x != "have" && x != "part" && x != "size")
                    })
                    // Its own files, and what is kept on this computer, are never let go of.
                    .filter(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        let id = name.split('~').next().unwrap_or_default().to_string();
                        !name.starts_with('.') && !held.contains(&id)
                    })
                    .filter_map(|e| {
                        let m = e.metadata().ok()?;
                        let have = std::fs::metadata(e.path().with_extension("have"))
                            .map_or(0, |h| on_disk(&h));
                        Some((m.modified().ok()?, e.path(), on_disk(&m) + have))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut used: u64 = files.iter().map(|(_, _, bytes)| bytes).sum();
        if used <= self.budget {
            return 0;
        }
        files.sort_by_key(|(t, ..)| *t);
        let mut freed = 0;
        for (when, path, bytes) in files {
            if used <= target {
                break;
            }
            if when.elapsed().map_or(true, |e| e < IN_USE) {
                continue;
            }
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(path.with_extension("have"));
            self.have
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&path);
            used = used.saturating_sub(bytes);
            freed += bytes;
        }
        freed
    }

    /// The versions before these files' own let go of: a kept file changed at Apple is fetched
    /// again beside the bytes it had, and a trim, which spares what is kept, spared those too.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn let_go_of_older<'a>(&self, files: impl Iterator<Item = &'a DriveItem>) {
        let now: HashMap<String, String> = files
            .filter_map(|f| {
                let name = self.path(f).file_name()?.to_string_lossy().into_owned();
                Some((name.split('~').next()?.to_string(), name))
            })
            .collect();
        for entry in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let version = name.split('.').next().unwrap_or_default();
            let Some(current) = name.split('~').next().and_then(|id| now.get(id)) else {
                continue;
            };
            // Read a moment ago: a program may have it open yet.
            let lately = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().map_or(true, |e| e < IN_USE));
            if version != current && !lately {
                let _ = std::fs::remove_file(entry.path());
                self.have
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&self.dir.join(version));
            }
        }
    }

    /// The free and total bytes of the disk the cache is on.
    #[cfg(target_os = "linux")]
    pub(crate) fn space(&self) -> Option<(u64, u64)> {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::CString::new(self.dir.as_os_str().as_bytes()).ok()?;
        // SAFETY: statvfs fills the struct it is given and reads only the path.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut s) } != 0 {
            return None;
        }
        Some((s.f_bavail * s.f_frsize, s.f_blocks * s.f_frsize))
    }

    fn path(&self, item: &DriveItem) -> PathBuf {
        self.dir.join(format!(
            "{}~{}",
            safe_id(&item.drivewsid),
            safe_id(item.etag.as_deref().unwrap_or("-"))
        ))
    }

    fn chunks(size: u64) -> usize {
        usize::try_from(size.div_ceil(CHUNK)).unwrap_or(0)
    }

    /// Which chunks are there, from memory or the file kept beside the bytes.
    fn present(&self, path: &Path, size: u64) -> Vec<bool> {
        let mut have = self
            .have
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        have.entry(path.to_path_buf())
            .or_insert_with(|| {
                let n = Self::chunks(size);
                let mut v = vec![false; n];
                if let Ok(bytes) = std::fs::read(path.with_extension("have")) {
                    for (i, b) in bytes.iter().take(n).enumerate() {
                        v[i] = *b == 1;
                    }
                }
                v
            })
            .clone()
    }

    fn mark(&self, path: &Path, chunk: usize, size: u64) -> std::io::Result<()> {
        let mut have = self
            .have
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let v = have
            .entry(path.to_path_buf())
            .or_insert_with(|| vec![false; Self::chunks(size)]);
        if chunk < v.len() {
            v[chunk] = true;
        }
        let bytes: Vec<u8> = v.iter().map(|&b| u8::from(b)).collect();
        // Written beside, after the bytes themselves: a chunk is never claimed before it is
        // on disk, so a crash between the two only costs fetching it again.
        let part = path.with_extension("have.part");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, path.with_extension("have"))
    }

    /// Whether every byte of a file is on disk already.
    #[must_use]
    pub fn whole(&self, item: &DriveItem) -> bool {
        // A length not known yet is a file not here yet.
        if served_size_differs(item) && self.served_size(item).is_none() {
            return false;
        }
        let size = self.size(item);
        size == 0 || self.present(&self.path(item), size).iter().all(|&b| b)
    }

    /// `len` bytes of a file from `offset`: from disk, each chunk missing fetched once.
    ///
    /// # Errors
    /// When Apple cannot be reached for a missing chunk, or the disk refuses.
    pub async fn read(
        &self,
        remote: &dyn Remote,
        item: &DriveItem,
        offset: u64,
        len: u64,
    ) -> Result<Vec<u8>, String> {
        // Read again, once, where a fetch learns the file is not the length it was read as.
        for _ in 0..2 {
            if let Some(bytes) = self.read_sized(remote, item, offset, len).await? {
                return Ok(bytes);
            }
        }
        Err("the file's length kept changing while it was read".into())
    }

    /// [`Cache::read`] at the length known now: `None` when a fetch found the file is another
    /// length, now taken as its own, to be read again at that.
    async fn read_sized(
        &self,
        remote: &dyn Remote,
        item: &DriveItem,
        offset: u64,
        len: u64,
    ) -> Result<Option<Vec<u8>>, String> {
        let size = self.sized(remote, item).await?;
        if offset >= size || len == 0 {
            return Ok(Some(Vec::new()));
        }
        let end = (offset + len).min(size);
        let path = self.path(item);
        let lock = {
            let mut f = self
                .fetching
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Arc::clone(f.entry(path.clone()).or_default())
        };
        {
            // One fetch at a time for a file: two readers of the same part wait for one fetch.
            let _one = lock.lock().await;
            // In use from now, before any part is fetched: marked only after the read, a long
            // read of a file last read long ago could have it let go of mid-way by the
            // eviction its own fetches set off — and the parts already found read back as
            // zeros.
            if let Ok(f) = std::fs::File::options().write(true).open(&path) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
            let first = usize::try_from(offset / CHUNK).unwrap_or(0);
            let last = usize::try_from((end - 1) / CHUNK).unwrap_or(0);
            for chunk in first..=last {
                if self
                    .present(&path, size)
                    .get(chunk)
                    .copied()
                    .unwrap_or(false)
                {
                    continue;
                }
                let from = chunk as u64 * CHUNK;
                let want = CHUNK.min(size - from);
                let Part { bytes, total } = remote.read_part(item, from, want).await?;
                // Served at another length than it was read as: that length is the file's,
                // and it is read again at it — never cut short at the listing's.
                if let Some(total) = total.filter(|t| *t != size) {
                    self.learnt_size(item, total).map_err(|e| e.to_string())?;
                    return Ok(None);
                }
                // Fewer only at its end: a package served shorter than listed ends here.
                if total.is_none() && served_size_differs(item) && (bytes.len() as u64) < want {
                    self.learnt_size(item, from + bytes.len() as u64)
                        .map_err(|e| e.to_string())?;
                    return Ok(None);
                }
                if bytes.len() as u64 != want {
                    return Err(format!("Apple sent {} of {want} bytes", bytes.len()));
                }
                let p = path.clone();
                tokio::task::spawn_blocking(move || put(&p, from, &bytes, size))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                self.mark(&path, chunk, size).map_err(|e| e.to_string())?;
                // Counted again only once a good part of the budget has come in since.
                let came = self
                    .since
                    .fetch_add(want, std::sync::atomic::Ordering::Relaxed)
                    + want;
                if self.budget != u64::MAX && came > self.budget / 10 {
                    self.since.store(0, std::sync::atomic::Ordering::Relaxed);
                    // A walk of one folder's names and sizes: quick, and only now and then.
                    self.evict();
                }
            }
        }
        let p = path.clone();
        tokio::task::spawn_blocking(move || {
            let bytes = get(&p, offset, end - offset)?;
            // Read now: the last to be let go of (its time moved at most once a minute).
            if let Ok(f) = std::fs::File::options().write(true).open(&p) {
                let stale = f
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok());
                if stale.is_some_and(|e| e > std::time::Duration::from_secs(60)) {
                    let _ = f.set_modified(std::time::SystemTime::now());
                }
            }
            Ok::<_, std::io::Error>(bytes)
        })
        .await
        .map_err(|e| e.to_string())?
        .map(Some)
        .map_err(|e| e.to_string())
    }
}

/// What a file really takes on disk: a sparse file only its blocks written. (Windows says only
/// its length.)
#[cfg(unix)]
fn on_disk(m: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    m.blocks() * 512
}
#[cfg(not(unix))]
fn on_disk(m: &std::fs::Metadata) -> u64 {
    m.len()
}

#[cfg(unix)]
fn write_at(file: &std::fs::File, bytes: &[u8], at: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.write_all_at(bytes, at)
}
#[cfg(not(unix))]
fn write_at(mut file: &std::fs::File, bytes: &[u8], at: u64) -> std::io::Result<()> {
    use std::io::{Seek, Write};
    file.seek(std::io::SeekFrom::Start(at))?;
    file.write_all(bytes)
}

#[cfg(unix)]
fn read_at(file: &std::fs::File, out: &mut [u8], at: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(out, at)
}
#[cfg(not(unix))]
fn read_at(mut file: &std::fs::File, out: &mut [u8], at: u64) -> std::io::Result<()> {
    use std::io::{Read, Seek};
    file.seek(std::io::SeekFrom::Start(at))?;
    file.read_exact(out)
}

/// Bytes written at `at` in the sparse file, made its full size first.
fn put(path: &Path, at: u64, bytes: &[u8], size: u64) -> std::io::Result<()> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    if file.metadata()?.len() != size {
        file.set_len(size)?;
    }
    write_at(&file, bytes, at)?;
    file.sync_data()
}

fn get(path: &Path, at: u64, len: u64) -> std::io::Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut out = vec![0u8; usize::try_from(len).unwrap_or(0)];
    read_at(&file, &mut out, at)?;
    Ok(out)
}

/// Whether the program asking is a file manager's thumbnailer. Reading a whole file only to
/// draw a small picture of it would download every file a folder shows: such a read of a
/// file not on this computer is refused, and the file manager draws its plain icon instead.
/// (GLib treats a FUSE folder as local — glocalfile.c's is_remote_fs_type — so GNOME Files
/// thumbnails everything in it.)
///
/// Named exactly, never broadly: a viewer opening a picture (Loupe's glycin loaders), a
/// Flatpak app (bwrap) or KDE copying a file (a kioworker) must still read it. KDE's thumbnail
/// worker is a kioworker running thumbnail.so, told apart by its command line.
#[must_use]
pub fn is_thumbnailer(comm: &str, cmdline: &str) -> bool {
    let comm = comm.trim();
    let named = [
        "gnome-thumbnail",
        "totem-video-thu",
        "evince-thumbnai",
        "ffmpegthumbnail",
        "gst-video-thumb",
        "gdk-pixbuf-thum",
        "tumblerd",
        "papers-thumbnai",
    ]
    .iter()
    .any(|t| comm.starts_with(t));
    named || (comm == "kioworker" && cmdline.contains("thumbnail"))
}

/// Apple's pictures of a folder's files written into the freedesktop thumbnail cache, where
/// GNOME Files, Dolphin and every other file manager look before reading a file to draw it:
/// thumbnails appear at once, and nothing is downloaded for them. Each is named by the MD5 of
/// its file's URI and carries the file's time, which the file manager checks; one already
/// there for the same version is left alone. `mount` is where the folder is mounted, `cache`
/// the thumbnail cache's root (~/.cache/thumbnails).
pub fn write_thumbnails(
    mount: &Path,
    cache: &Path,
    files: &[(String, DriveItem)],
    pictures: &HashMap<String, Vec<u8>>,
) {
    use md5::Digest;
    for (path, item) in files {
        let Some(picture) = pictures.get(&item.drivewsid) else {
            continue;
        };
        let uri = quince_media::file_uri(&mount.join(path));
        let mtime = item.modified_at.unwrap_or(0);
        let name = format!("{:x}.png", md5::Md5::digest(uri.as_bytes()));
        for (dir, px) in [("normal", 128), ("large", 256), ("x-large", 512)] {
            let at = cache.join(dir).join(&name);
            if std::fs::read(&at)
                .ok()
                .and_then(|b| quince_media::thumbnail_mtime(&b))
                == Some(mtime)
            {
                continue;
            }
            let Ok(png) = quince_media::freedesktop_thumbnail(picture, px, &uri, mtime) else {
                continue;
            };
            let _ = std::fs::create_dir_all(cache.join(dir));
            // As the specification asks: private to its owner, and never seen half-written.
            let part = at.with_extension("png.part");
            if std::fs::write(&part, &png).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o600));
                }
                let _ = std::fs::rename(&part, &at);
            }
        }
    }
}

#[cfg(test)]
mod tests {

    /// A file put in place durably replaces the one there, whole; a missing one is an error
    /// said, never a silent nothing.
    #[test]
    fn a_file_is_replaced_durably_or_the_failure_is_said() {
        let dir = tempfile::tempdir().unwrap();
        let (part, to) = (dir.path().join("j.json.part"), dir.path().join("j.json"));
        std::fs::write(&to, b"old").unwrap();
        std::fs::write(&part, b"new").unwrap();
        super::replace_durably(&part, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert!(!part.exists());
        assert!(
            super::replace_durably(&part, &to).is_err(),
            "nothing to put in place"
        );
        assert_eq!(
            std::fs::read(&to).unwrap(),
            b"new",
            "and what was there stays"
        );
    }
    use super::*;

    fn item(
        id: &str,
        name: &str,
        ext: Option<&str>,
        kind: &str,
        size: i64,
        etag: &str,
    ) -> DriveItem {
        DriveItem {
            drivewsid: id.into(),
            parent_id: Some(ROOT.into()),
            name: name.into(),
            extension: ext.map(Into::into),
            kind: kind.into(),
            size: Some(size),
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: Some(etag.into()),
            share: None,
        }
    }

    #[test]
    fn names_are_never_lost_to_each_other() {
        let items = [
            item("a", "Report", Some("pdf"), "FILE", 1, "e"),
            item("b", "Report", Some("pdf"), "FILE", 1, "e"),
            item("c", "a/b", None, "FOLDER", 0, "e"),
            item("d", "..", None, "FOLDER", 0, "e"),
        ];
        let names: Vec<String> = named_on(&items, Names::Linux)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(names, ["Report.pdf", "Report (2).pdf", "a∕b", ".._"]);
    }

    /// A number given to tell two apart never takes the name of a third that really has it.
    #[test]
    fn a_numbered_name_never_hides_a_real_one() {
        let items = [
            item("a", "Report", Some("pdf"), "FILE", 1, "e"),
            item("b", "Report", Some("pdf"), "FILE", 1, "e"),
            item("c", "Report (2)", Some("pdf"), "FILE", 1, "e"),
        ];
        let names: Vec<String> = named(&items).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["Report.pdf", "Report (3).pdf", "Report (2).pdf"]);
    }

    /// Windows: forbidden characters, device names, a trailing dot or space, and names that
    /// differ only in case all shown, each under its own name (Nextcloud #9524, #9736).
    #[test]
    fn windows_names_are_all_shown() {
        let items = [
            item("a", "a:b?", Some("txt"), "FILE", 1, "e"),
            item("b", "CON", Some("txt"), "FILE", 1, "e"),
            item("c", "notes.", None, "FOLDER", 0, "e"),
            item("d", "Report", Some("pdf"), "FILE", 1, "e"),
            item("e", "report", Some("PDF"), "FILE", 1, "e"),
        ];
        let names: Vec<String> = named_on(&items, Names::Windows)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert_eq!(
            names,
            [
                "a：b？.txt",
                "CON_.txt",
                "notes．",
                "Report.pdf",
                "report (2).PDF"
            ]
        );
        // Linux keeps its own rules.
        assert_eq!(shown_name("a:b?", Names::Linux), "a:b?");
    }

    #[test]
    fn inodes_are_stable() {
        let mut inodes = Inodes::new();
        let a = item("FILE::x::1", "a", None, "FILE", 1, "e");
        let first = inodes.ino(&a);
        assert_eq!(inodes.ino(&a), first);
        assert_ne!(first, 1);
        assert_eq!(inodes.item(1).map(|i| i.drivewsid.as_str()), Some(ROOT));
    }

    struct Bytes(Vec<u8>, Mutex<Vec<(u64, u64)>>);
    impl Remote for Bytes {
        fn list(&self, _: &str) -> Fut<Vec<DriveItem>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn read(&self, _: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
            self.1.lock().unwrap().push((offset, len));
            let out = self.0
                [usize::try_from(offset).unwrap()..usize::try_from(offset + len).unwrap()]
                .to_vec();
            Box::pin(async move { Ok(out) })
        }
    }

    /// A file served as Apple's download links serve one: a range answered with what of it
    /// there is, and the length as served (`Content-Range`'s total) beside it.
    struct Served(Vec<u8>, Mutex<Vec<(u64, u64)>>);
    impl Remote for Served {
        fn list(&self, _: &str) -> Fut<Vec<DriveItem>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn read(&self, _: &DriveItem, _: u64, _: u64) -> Fut<Vec<u8>> {
            unreachable!("read in parts")
        }
        fn read_part(&self, _: &DriveItem, offset: u64, len: u64) -> Fut<Part> {
            self.1.lock().unwrap().push((offset, len));
            let n = self.0.len() as u64;
            let (from, to) = (offset.min(n), (offset + len).min(n));
            let part = Part {
                bytes: self.0[usize::try_from(from).unwrap()..usize::try_from(to).unwrap()]
                    .to_vec(),
                total: Some(n),
            };
            Box::pin(async move { Ok(part) })
        }
    }

    /// Every byte of a file read through the cache, as a program reading to the end would.
    async fn read_all(cache: &Cache, remote: &dyn Remote, f: &DriveItem) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let got = cache
                .read(remote, f, out.len() as u64, 1024 * 1024)
                .await
                .unwrap();
            if got.is_empty() {
                return out;
            }
            out.extend(got);
        }
    }

    /// A Keynote document listed at one size and served, flattened, at a larger one: read
    /// whole — not cut at the listed length — and shown at its served length from then on,
    /// across a restart too.
    #[tokio::test]
    async fn a_package_served_larger_than_listed_is_read_whole() {
        let dir = tempfile::tempdir().unwrap();
        let served: Vec<u8> = (0..CHUNK + 5_000).map(|i| (i % 253) as u8).collect();
        let remote = Served(served.clone(), Mutex::new(Vec::new()));
        let f = item("FILE::x::k", "Deck", Some("key"), "FILE", 70_000, "v1");
        let cache = Cache::new(dir.path()).unwrap();
        assert_eq!(
            cache.size(&f),
            70_000,
            "the listing's, until Apple has said"
        );
        assert!(!cache.whole(&f));
        assert_eq!(read_all(&cache, &remote, &f).await, served);
        assert_eq!(cache.size(&f), served.len() as u64);
        assert!(cache.whole(&f));
        // Its length asked once (one byte), then each chunk fetched once.
        assert_eq!(
            remote.1.lock().unwrap().clone(),
            vec![(0, 1), (0, CHUNK), (CHUNK, 5_000)]
        );
        let again = Cache::new(dir.path()).unwrap();
        assert_eq!(again.size(&f), served.len() as u64, "kept beside the bytes");
        assert_eq!(read_all(&again, &remote, &f).await, served);
        assert_eq!(remote.1.lock().unwrap().len(), 3, "nothing fetched again");
    }

    /// A Pages document served smaller than listed: read to its real end, never an error for
    /// the bytes the listing promised and Apple never had — and found so even by a read that
    /// was already part way through at the listing's length.
    #[tokio::test]
    async fn a_package_served_smaller_than_listed_ends_where_it_ends() {
        let dir = tempfile::tempdir().unwrap();
        let served: Vec<u8> = (0..30_000u32).map(|i| (i % 241) as u8).collect();
        let remote = Served(served.clone(), Mutex::new(Vec::new()));
        let f = item(
            "FILE::x::p",
            "Essay",
            Some("pages"),
            "FILE",
            9_000_000,
            "v1",
        );
        let cache = Cache::new(dir.path()).unwrap();
        assert_eq!(read_all(&cache, &remote, &f).await, served);
        assert_eq!(cache.size(&f), 30_000);
        let other = tempfile::tempdir().unwrap();
        let fresh = Cache::new(other.path()).unwrap();
        // A plain file whose listing is right is read as before: no length asked for.
        let plain_remote = Served(vec![7; 10], Mutex::new(Vec::new()));
        let txt = item("FILE::x::t", "notes", Some("txt"), "FILE", 10, "v1");
        assert_eq!(read_all(&fresh, &plain_remote, &txt).await, vec![7; 10]);
        assert_eq!(plain_remote.1.lock().unwrap().clone(), vec![(0, 10)]);
    }

    /// Learnt from a chunk rather than asked for — a remote that cannot say up front — the
    /// mismatch is still caught: what was kept at the wrong length is let go of and read again.
    #[tokio::test]
    async fn a_length_found_mid_read_starts_the_file_over() {
        let dir = tempfile::tempdir().unwrap();
        let served: Vec<u8> = (0..CHUNK + 10).map(|i| (i % 239) as u8).collect();
        let remote = Served(served.clone(), Mutex::new(Vec::new()));
        let f = item("FILE::x::n", "Budget", Some("numbers"), "FILE", 100, "v1");
        let cache = Cache::new(dir.path()).unwrap();
        // As if an earlier run had read it at the listing's length and said so.
        cache.learnt_size(&f, 100).unwrap();
        assert_eq!(
            cache.read(&remote, &f, 0, 100).await.unwrap(),
            served[..100]
        );
        assert_eq!(cache.size(&f), served.len() as u64);
        assert_eq!(read_all(&cache, &remote, &f).await, served);
    }

    /// Only the chunks read are fetched, each once; the bytes are the file's; a new version
    /// of the file is never served from the old one's copy.
    #[tokio::test]
    async fn reads_fetch_each_chunk_once() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path()).unwrap();
        let size = CHUNK * 2 + 100;
        let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        let remote = Bytes(data.clone(), Mutex::new(Vec::new()));
        let f = item(
            "FILE::x::1",
            "film",
            Some("mov"),
            "FILE",
            i64::try_from(size).unwrap(),
            "v1",
        );
        let got = cache.read(&remote, &f, CHUNK - 10, 20).await.unwrap();
        assert_eq!(
            got,
            data[usize::try_from(CHUNK - 10).unwrap()..usize::try_from(CHUNK + 10).unwrap()]
        );
        assert_eq!(
            remote.1.lock().unwrap().clone(),
            vec![(0, CHUNK), (CHUNK, CHUNK)],
            "the two chunks it spans"
        );
        cache.read(&remote, &f, 5, 5).await.unwrap();
        assert_eq!(remote.1.lock().unwrap().len(), 2, "kept, not fetched again");
        let tail = cache.read(&remote, &f, size - 50, 500).await.unwrap();
        assert_eq!(tail.len(), 50, "cut at the end of the file");
        assert!(cache.whole(&f));
        // Kept across a restart: a new cache over the same folder knows what is there.
        let again = Cache::new(dir.path()).unwrap();
        assert!(again.whole(&f));
        // Changed on another device: a new version is fetched afresh.
        let f2 = item(
            "FILE::x::1",
            "film",
            Some("mov"),
            "FILE",
            i64::try_from(size).unwrap(),
            "v2",
        );
        assert!(!again.whole(&f2));
    }

    /// Past its budget, the cache lets go of the files read longest ago — never one just read
    /// — and one let go of is fetched again when read again.
    #[tokio::test]
    async fn the_cache_keeps_to_its_budget() {
        let dir = tempfile::tempdir().unwrap();
        // Room for about two whole files.
        let cache = Cache::new(dir.path())
            .unwrap()
            .with_budget(CHUNK * 2 + CHUNK / 2);
        let data: Vec<u8> = (0..CHUNK).map(|i| (i % 249) as u8).collect();
        let remote = Bytes(data.clone(), Mutex::new(Vec::new()));
        let files: Vec<DriveItem> = (0..4)
            .map(|n| {
                item(
                    &format!("FILE::x::{n}"),
                    "f",
                    Some("bin"),
                    "FILE",
                    i64::try_from(CHUNK).unwrap(),
                    "v1",
                )
            })
            .collect();
        for (n, f) in files.iter().enumerate() {
            cache.read(&remote, f, 0, CHUNK).await.unwrap();
            // Read long ago, oldest first — as if over days.
            let p = cache.path(f);
            let ago = std::time::SystemTime::now()
                - std::time::Duration::from_secs(3600 * (10 - n as u64));
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(ago)
                .unwrap();
        }
        // Let go of as the reads came in: kept to its budget all along.
        cache.evict();
        assert!(
            cache.used() <= CHUNK * 2 + CHUNK / 2,
            "kept to its budget: {} used",
            cache.used()
        );
        assert!(
            !cache.whole(&files[0]) && !cache.whole(&files[1]) && cache.whole(&files[3]),
            "the oldest went, the newest stayed"
        );
        let fetched = remote.1.lock().unwrap().len();
        assert_eq!(
            cache.read(&remote, &files[0], 0, 10).await.unwrap(),
            data[..10],
            "fetched again when read again"
        );
        assert_eq!(remote.1.lock().unwrap().len(), fetched + 1);
        // One read just now is never let go of, whatever the budget.
        let tight = Cache::new(dir.path()).unwrap().with_budget(1);
        tight.evict();
        assert!(tight.whole(&files[0]), "just read: kept");
    }

    #[test]
    fn thumbnailers_are_known() {
        assert!(is_thumbnailer("gnome-thumbnail", ""));
        assert!(is_thumbnailer("totem-video-thu\n", ""));
        assert!(is_thumbnailer(
            "kioworker",
            "/usr/lib/kf6/kioworker /usr/lib/qt6/plugins/kf6/kio/thumbnail.so"
        ));
        assert!(!is_thumbnailer(
            "kioworker",
            "/usr/lib/kf6/kioworker /usr/lib/qt6/plugins/kf6/kio/file.so"
        ));
        assert!(
            !is_thumbnailer("glycin-image-rs", ""),
            "a viewer opening a picture"
        );
        assert!(!is_thumbnailer("libreoffice", ""));
    }

    /// A file landing as a download writes it, moved into place once whole: driven by hand.
    struct Down {
        part: PathBuf,
        kept: PathBuf,
        total: u64,
        state: Mutex<(u64, bool, bool)>, // landed, whole, failed
        more: tokio::sync::Notify,
    }

    impl Down {
        fn land(&self, bytes: &[u8]) {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&self.part)
                .unwrap();
            f.write_all(bytes).unwrap();
            self.state.lock().unwrap().0 += bytes.len() as u64;
            self.more.notify_waiters();
        }
        fn end(&self, whole: bool) {
            let mut s = self.state.lock().unwrap();
            if whole {
                s.1 = true;
            } else {
                s.2 = true;
            }
            drop(s);
            self.more.notify_waiters();
        }
    }

    impl Landing for Down {
        fn total(&self) -> u64 {
            self.total
        }
        fn wait_for(&self, upto: u64) -> Pin<Box<dyn Future<Output = Option<u64>> + Send + '_>> {
            Box::pin(async move {
                loop {
                    let wake = self.more.notified();
                    let (have, whole, failed) = *self.state.lock().unwrap();
                    if failed {
                        return None;
                    }
                    if whole || (upto < self.total && have >= upto) {
                        return Some(have);
                    }
                    wake.await;
                }
            })
        }
        fn path(&self) -> PathBuf {
            if self.state.lock().unwrap().1 {
                self.kept.clone()
            } else {
                self.part.clone()
            }
        }
    }

    /// A read of a file still downloading waits for its own bytes only, is answered from the
    /// file being written, and across the moment it moves into place from where it is kept;
    /// a read at the end is cut at the end, and a broken download is said, never waited out.
    #[tokio::test]
    async fn a_landing_file_is_read_as_its_bytes_arrive() {
        let dir = tempfile::tempdir().unwrap();
        let bytes: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let down = Down {
            part: dir.path().join("f.part"),
            kept: dir.path().join("f"),
            total: bytes.len() as u64,
            state: Mutex::new((0, false, false)),
            more: tokio::sync::Notify::new(),
        };
        std::fs::write(&down.part, b"").unwrap();
        down.land(&bytes[..5000]);
        // Landed already: answered at once.
        assert_eq!(read_landing(&down, 0, 4096).await.unwrap(), &bytes[..4096]);
        // Not yet landed: waits (polled first, on this task), then reads the bytes once here.
        let (later, ()) = tokio::join!(read_landing(&down, 6000, 3000), async {
            down.land(&bytes[5000..8000]);
            down.land(&bytes[8000..9500]);
        });
        assert_eq!(later.unwrap(), &bytes[6000..9000]);
        // Moved into place before it is said to be whole: the read finds the file gone and
        // waits for the whole, then reads it where it is kept.
        down.land(&bytes[9500..]);
        std::fs::rename(&down.part, &down.kept).unwrap();
        let (across, ()) = tokio::join!(read_landing(&down, 100, 200), async { down.end(true) });
        assert_eq!(across.unwrap(), &bytes[100..300]);
        // At the end: what there is.
        assert_eq!(
            read_landing(&down, 9990, 100).await.unwrap(),
            &bytes[9990..]
        );

        let broken = Down {
            part: dir.path().join("g.part"),
            kept: dir.path().join("g"),
            total: 10_000,
            state: Mutex::new((0, false, false)),
            more: tokio::sync::Notify::new(),
        };
        std::fs::write(&broken.part, b"").unwrap();
        broken.land(&bytes[..100]);
        broken.end(false);
        assert_eq!(read_landing(&broken, 0, 4096).await, None);
    }

    /// A name a Mac stored decomposed is shown composed, as it is typed here, on both systems,
    /// and two that differ only so are told apart like any two the same.
    #[test]
    fn names_are_shown_composed() {
        let decomposed = "Cafe\u{301}";
        assert_eq!(shown_name(decomposed, Names::Linux), "Caf\u{e9}");
        assert_eq!(shown_name(decomposed, Names::Windows), "Caf\u{e9}");
        let named = named_on(
            &[
                item("mac", "Cafe\u{301}", None, "FOLDER", 0, "e"),
                item("pc", "Caf\u{e9}", None, "FOLDER", 0, "e"),
            ],
            Names::Linux,
        );
        let names: Vec<&str> = named.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Caf\u{e9}", "Caf\u{e9} (2)"]);
    }
}
