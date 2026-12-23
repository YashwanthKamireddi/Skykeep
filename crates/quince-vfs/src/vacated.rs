//! What a name in the Windows folder stood for a moment ago: the Apple file whose placeholder
//! was deleted or renamed away from it (#265).
//!
//! Many Windows programs save by replacing the file, not by writing into it: a temporary file
//! renamed over it (MoveFileEx, Qt's QSaveFile, JetBrains), ReplaceFileW (.NET's File.Replace),
//! Word's dance (the original renamed to ~WRLnnnn.tmp, the new one renamed in, the original
//! deleted), or a delete and then a create. What is left at the name is a new, plain file: the
//! placeholder, and with it which Apple file this was, went with the file it replaced. Windows
//! says so as it happens (a delete or rename of the placeholder, with its identity and path),
//! and this keeps it, by path, for a short while. A plain file that then appears at the path is
//! that Apple file's new contents, written into it in place (`writes::send`): its id, shares and
//! version history kept, as the Linux folder does with a file written here taking another's
//! name (fuse.rs). Apple still refuses the write if another device changed the file meanwhile,
//! so a real conflict stays a conflicted copy.
//!
//! The Apple side of the delete or rename waits for the save to settle, and is not done at all
//! once a new file has taken the name (`settle`): that file is the Apple file now.

use quince_core::drive::DriveItem;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a vacated name is remembered. A replacing save puts its new file in place within
/// milliseconds; it is sent once left alone a couple of seconds (`writes::SETTLE`), and a send
/// that fails puts the name back for its next try (`put_back`).
pub const KEPT: Duration = Duration::from_secs(30);

/// What left a path: the Apple file its placeholder stood for (the version it held), and
/// where that placeholder went if it was renamed rather than deleted.
#[derive(Clone, Debug)]
pub struct Left {
    pub item: DriveItem,
    pub moved_to: Option<PathBuf>,
}

struct Entry {
    path: PathBuf,
    left: Left,
    at: Instant,
    /// Taken by the new file at the path (`take`): its send is under way or done.
    claimed: bool,
}

/// The most files kept in the record of what was read (`read`): the files programs have opened
/// lately and, from the start, every file whose bytes are here (`read_unless_known`), under two
/// hundred bytes each. The oldest goes first.
pub const READ_MOST: usize = 32_768;

/// Vacated paths, by path. Shared by the folder's callbacks (which fill it) and the watcher
/// sending what changes (which takes from it).
///
/// Beside them, the version of each file a program last read here, by path (`read`): what its
/// bytes on this computer are. Not every save that replaces a file is told of: a file renamed
/// over a placeholder, or put in its place by ReplaceFileW, takes it away with no delete or
/// rename notice (measured on Windows 11, #265). The new file at the path is still the next
/// version of the one that was read there, so that version is its base; Apple's check that its
/// file is still that version keeps a change made elsewhere a conflicted copy. Never the version
/// a later listing brought: a program holding the old bytes would write over that change. The
/// same holds for a file written into in place, or deleted or renamed away by a save, after a
/// refresh renewed it to another device's version no program here read (`as_read`).
#[derive(Default)]
pub struct Vacated {
    entries: Mutex<HashMap<String, Entry>>,
    read: Mutex<ReadRecord>,
    renames: Mutex<HashMap<String, Renaming>>,
    /// What this computer's own sends made, so a refresh from a listing a moment behind them
    /// never undoes them (#593).
    pub written: crate::writes::WrittenPast,
}

/// A version of an Apple file, as a program here was given it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub id: String,
    pub etag: Option<String>,
    pub size: Option<i64>,
}

impl Version {
    fn of_item(item: &DriveItem) -> Version {
        Version {
            id: item.drivewsid.clone(),
            etag: item.etag.clone(),
            size: item.size,
        }
    }

    /// `item` at this version when it is this file, else `item` as it is.
    #[must_use]
    pub fn of(&self, item: &DriveItem) -> DriveItem {
        if item.drivewsid == self.id {
            DriveItem {
                etag: self.etag.clone(),
                size: self.size,
                ..item.clone()
            }
        } else {
            item.clone()
        }
    }
}

/// When and how long: what tells a file changed under us.
#[derive(PartialEq, Eq, Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Stamp(pub u64, pub u128);

/// `path`'s stamp now: its size and last write. A rename changes neither.
pub fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    let at = m
        .modified()
        .ok()?
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(Stamp(m.len(), at))
}

/// How long a rename of a file in sync is waited on (`Vacated::renaming`): far past its settle
/// and every try at Apple (`cloud::renamed`). Run out, the file is looked at as any other.
pub const RENAME_KEPT: Duration = Duration::from_secs(180);

/// A file renamed here while in sync with Apple, by Apple's id (#711): its bytes are Apple's, so
/// the rename is all there is to send, for as long as they stay as they were.
struct Renaming {
    /// The file's stamp when it was renamed.
    stamp: Stamp,
    /// Renames of it still on their way to Apple.
    going: u32,
    /// The file as Apple has it since the last of them landed.
    landed: Option<DriveItem>,
    at: Instant,
}

/// Where a rename of a file in sync stands (`Vacated::rename_of`).
#[derive(Debug, PartialEq, Eq)]
pub enum Rename {
    /// Still on its way to Apple.
    Going,
    /// Done at Apple: the file there now, which the one here, unchanged, stands for.
    Landed(Box<DriveItem>),
}

/// What was read, by path (`path_key`), and in which order, to let go of the oldest first.
#[derive(Default)]
struct ReadRecord {
    by_path: HashMap<u64, (Version, u64)>,
    order: std::collections::BTreeMap<u64, u64>,
    next: u64,
}

impl ReadRecord {
    fn put(&mut self, key: u64, version: Version) {
        self.next += 1;
        let at = self.next;
        if let Some((_, was)) = self.by_path.insert(key, (version, at)) {
            self.order.remove(&was);
        }
        self.order.insert(at, key);
        while self.by_path.len() > READ_MOST {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            self.by_path.remove(&oldest);
        }
    }

    fn take(&mut self, key: u64) -> Option<Version> {
        let (version, at) = self.by_path.remove(&key)?;
        self.order.remove(&at);
        Some(version)
    }
}

/// A path's place in the record of what was read: FNV-1a of its name in any case. Two paths with
/// one number are told apart where it counts: a version is only ever used for the Apple file it
/// is of (`Version::of`, `cloud_local::read_here`).
fn path_key(path: &Path) -> u64 {
    key(path).bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Windows names are the same name in any case.
fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// Whether two paths name the same place on Windows.
pub fn same_place(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

impl Vacated {
    fn entries(&self, now: Instant) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.retain(|_, e| now.saturating_duration_since(e.at) < KEPT);
        entries
    }

    /// `path` was left by `left.item`'s placeholder just now.
    pub fn leave(&self, path: &Path, left: Left, now: Instant) {
        self.entries(now).insert(
            key(path),
            Entry {
                path: path.to_path_buf(),
                left,
                at: now,
                claimed: false,
            },
        );
    }

    /// The Apple file a new file at `path` takes the place of, once: a second look finds it
    /// taken. Kept (as claimed) until it expires, so the delete or rename waiting on it knows.
    pub fn take(&self, path: &Path, now: Instant) -> Option<Left> {
        let mut entries = self.entries(now);
        let e = entries.get_mut(&key(path)).filter(|e| !e.claimed)?;
        e.claimed = true;
        Some(e.left.clone())
    }

    /// A send that took `path`'s entry failed: there again for its next try, kept afresh.
    pub fn put_back(&self, path: &Path, left: Left, now: Instant) {
        self.leave(path, left, now);
    }

    /// Whether Apple's file `id` may now be deleted or renamed as Windows said, the save it may
    /// have been part of settled. Not while any path it left has been taken (`taken`: a file
    /// is there now; or claimed by one already): that file is the Apple file now. When it may
    /// be, its entries go, so no file appearing later takes a file changed at Apple.
    pub fn settle(&self, id: &str, now: Instant, taken: impl Fn(&Path) -> bool) -> bool {
        let mut entries = self.entries(now);
        let mine = |e: &Entry| e.left.item.drivewsid == id;
        if entries
            .values()
            .any(|e| mine(e) && (e.claimed || taken(&e.path)))
        {
            return false;
        }
        entries.retain(|_, e| !mine(e));
        true
    }

    /// Whether the placeholder at `at`, Apple's file `id`, was renamed there from a path a save
    /// has taken (`taken`: a file is there now; or claimed by one already). Then its bytes are
    /// the version before the save, not an edit of Apple's file: never sent into it while the
    /// save may still go there. Once the new file has gone into it, this one is let go of and
    /// goes to Apple as a file of its own (cloud_local); should no save take the name, it goes
    /// as it would have once the record of the name runs out.
    ///
    /// .NET's File.Replace with a backup renames the document to the backup and then marks the
    /// backup changed. Sent first, that backup's bytes went into the document's Apple file under
    /// the backup's name, and the save that followed became a conflicted copy.
    pub fn awaits_save(
        &self,
        id: &str,
        at: &Path,
        now: Instant,
        taken: impl Fn(&Path) -> bool,
    ) -> bool {
        self.entries(now).values().any(|e| {
            e.left.item.drivewsid == id
                && e.left
                    .moved_to
                    .as_deref()
                    .is_some_and(|m| same_place(m, at))
                && (e.claimed || taken(&e.path))
        })
    }

    /// Whether Apple's file `id` left a path a moment ago (taken or not).
    pub fn holds(&self, id: &str, now: Instant) -> bool {
        self.entries(now)
            .values()
            .any(|e| e.left.item.drivewsid == id)
    }

    /// A program read `item`'s bytes at `path` (or Skykeep just put `item` there): the version
    /// the file at `path` now holds.
    pub fn read(&self, path: &Path, item: &DriveItem) {
        self.record().put(path_key(path), Version::of_item(item));
    }

    /// `item`'s bytes are at `path` (found so at the start), unless a program's read of it is
    /// known already, which says better what the program has.
    pub fn read_unless_known(&self, path: &Path, item: &DriveItem) {
        let mut r = self.record();
        let key = path_key(path);
        if !r.by_path.contains_key(&key) {
            r.put(key, Version::of_item(item));
        }
    }

    fn record(&self) -> std::sync::MutexGuard<'_, ReadRecord> {
        self.read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The version last read at `path`, if any.
    pub fn last_read(&self, path: &Path) -> Option<Version> {
        self.record()
            .by_path
            .get(&path_key(path))
            .map(|(version, _)| version.clone())
    }

    /// `item`, the Apple file a file at `path` stands for, at the version a program here last
    /// had: the one last read there when it is that file, else `item` as it stands. A refresh
    /// renews a placeholder to another device's save without anyone reading it; a program then
    /// saving over it from what it read before holds that earlier version.
    pub fn as_read(&self, path: &Path, item: &DriveItem) -> DriveItem {
        self.last_read(path)
            .map_or_else(|| item.clone(), |version| version.of(item))
    }

    /// The file at `from` was deleted (`to` None) or renamed to `to`: what was read follows it.
    pub fn read_moved(&self, from: &Path, to: Option<&Path>) {
        let mut r = self.record();
        if let Some(was) = r.take(path_key(from)) {
            if let Some(to) = to {
                r.put(path_key(to), was);
            }
        }
    }

    fn renames(&self, now: Instant) -> std::sync::MutexGuard<'_, HashMap<String, Renaming>> {
        let mut renames = self
            .renames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        renames.retain(|_, r| now.saturating_duration_since(r.at) < RENAME_KEPT);
        renames
    }

    /// Apple's file `id`, at `stamp`, is about to be renamed here (Windows asks first); `in_sync`:
    /// its placeholder is in sync with Apple, so the rename is all that changed. Windows marks a
    /// renamed placeholder out of sync, and the watcher would send its bytes over the version
    /// before the rename, which the rename at Apple has moved on: refused, they went up as a
    /// conflicted copy (#711). Renamed again before the last rename landed, unchanged since, it
    /// is still only renamed; changed here first, its bytes are to go, and nothing is kept.
    pub fn renaming(&self, id: &str, in_sync: bool, stamp: Stamp, now: Instant) {
        let mut renames = self.renames(now);
        match renames.get_mut(id) {
            Some(r) if r.stamp == stamp => {
                r.going += 1;
                r.at = now;
            }
            _ if in_sync => {
                renames.insert(
                    id.to_string(),
                    Renaming {
                        stamp,
                        going: 1,
                        landed: None,
                        at: now,
                    },
                );
            }
            _ => {
                renames.remove(id);
            }
        }
    }

    /// A rename of `id` Windows told of is done with: landed at Apple as `landed`, or (`None`)
    /// not sent there — part of a save, moved out of the folder, refused — when the file is
    /// looked at as any other.
    pub fn renamed(&self, id: &str, landed: Option<DriveItem>, now: Instant) {
        let mut renames = self.renames(now);
        let Some(r) = renames.get_mut(id) else { return };
        match landed {
            Some(item) => {
                r.going = r.going.saturating_sub(1);
                r.landed = Some(item);
                r.at = now;
            }
            None => {
                renames.remove(id);
            }
        }
    }

    /// Where the rename of `id` stands for its file, now at `stamp`: `None` if it was renamed
    /// out of sync, or its bytes have changed since (they are to go, as any change).
    pub fn rename_of(&self, id: &str, stamp: Stamp, now: Instant) -> Option<Rename> {
        let mut renames = self.renames(now);
        let r = renames.get(id)?;
        if r.stamp != stamp {
            renames.remove(id);
            return None;
        }
        if r.going > 0 {
            return Some(Rename::Going);
        }
        r.landed.clone().map(|i| Rename::Landed(Box::new(i)))
    }

    /// The file here stands for `id` as its rename left it, in sync again: nothing waits.
    pub fn rename_settled(&self, id: &str, now: Instant) {
        self.renames(now).remove(id);
    }

    /// `id`'s placeholder is back at `path` (a save undone part way): nothing waits there.
    pub fn forget(&self, path: &Path, id: &str, now: Instant) {
        let mut entries = self.entries(now);
        if entries
            .get(&key(path))
            .is_some_and(|e| e.left.item.drivewsid == id && !e.claimed)
        {
            entries.remove(&key(path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What was read at a path is its base until the file is deleted or renamed away, follows
    /// a rename, is the newest of two reads, and the record never grows past READ_MOST (#265).
    #[test]
    fn what_was_read_is_kept_by_path_bounded() {
        let v = Vacated::default();
        let p = Path::new(r"C:\Drive\Report.docx");
        assert!(v.last_read(p).is_none());
        v.read(p, &item("A"));
        v.read(&PathBuf::from(r"c:\drive\REPORT.docx"), &item("B"));
        assert_eq!(
            v.last_read(p).unwrap().id,
            "FILE::B",
            "the newest, any case"
        );
        let to = Path::new(r"C:\Drive\Old.docx");
        v.read_moved(p, Some(to));
        assert!(
            v.last_read(p).is_none(),
            "renamed away: nothing read here now"
        );
        assert_eq!(v.last_read(to).unwrap().id, "FILE::B");
        v.read_moved(to, None);
        assert!(v.last_read(to).is_none(), "deleted");
        for n in 0..READ_MOST + 10 {
            v.read(&PathBuf::from(format!(r"C:\Drive\{n}.txt")), &item("X"));
        }
        assert_eq!(v.read.lock().unwrap().by_path.len(), READ_MOST);
        assert!(
            v.last_read(Path::new(r"C:\Drive\0.txt")).is_none(),
            "the oldest went"
        );
        assert!(v
            .last_read(&PathBuf::from(format!(r"C:\Drive\{}.txt", READ_MOST + 9)))
            .is_some());
    }

    /// The version a program here had: the one last read at the path, for the file it is of;
    /// what a start finds here only where no read is known (`read_unless_known`).
    #[test]
    fn what_a_program_had_is_the_version_read_there() {
        let v = Vacated::default();
        let p = Path::new(r"C:\Drive\Report.docx");
        let renewed = DriveItem {
            etag: Some("e2".into()),
            size: Some(9),
            ..item("rep")
        };
        assert_eq!(
            v.as_read(p, &renewed),
            renewed,
            "nothing read: as it stands"
        );
        v.read_unless_known(p, &item("rep"));
        let had = v.as_read(p, &renewed);
        assert_eq!(
            (had.drivewsid.as_str(), had.etag.as_deref(), had.size),
            ("FILE::rep", Some("e1"), Some(5)),
            "the version whose bytes were here, not the one renewed to since"
        );
        v.read(p, &renewed);
        v.read_unless_known(p, &item("rep"));
        assert_eq!(
            v.as_read(p, &item("rep")).etag.as_deref(),
            Some("e2"),
            "a program's read is never undone by what a start found"
        );
        assert_eq!(
            v.as_read(p, &item("other")),
            item("other"),
            "another file at the path is as it stands"
        );
    }

    fn item(id: &str) -> DriveItem {
        DriveItem {
            drivewsid: format!("FILE::{id}"),
            parent_id: Some("FOLDER::root".into()),
            name: "Report".into(),
            extension: Some("docx".into()),
            kind: "FILE".into(),
            size: Some(5),
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: Some("e1".into()),
            share: None,
        }
    }

    fn left(id: &str, moved_to: Option<&str>) -> Left {
        Left {
            item: item(id),
            moved_to: moved_to.map(PathBuf::from),
        }
    }

    const P: &str = r"C:\Users\a\iCloud Drive\Report.docx";

    #[test]
    fn a_vacated_name_is_taken_once_in_any_case() {
        let v = Vacated::default();
        let now = Instant::now();
        v.leave(Path::new(P), left("rep", None), now);
        let upper = PathBuf::from(P.to_uppercase());
        let got = v.take(&upper, now).expect("the same name in another case");
        assert_eq!(got.item.drivewsid, "FILE::rep");
        assert!(v.take(Path::new(P), now).is_none(), "taken once");
        assert!(v.holds("FILE::rep", now), "kept, claimed, until it expires");
    }

    #[test]
    fn a_vacated_name_is_forgotten_after_a_while() {
        let v = Vacated::default();
        let then = Instant::now();
        v.leave(Path::new(P), left("rep", None), then);
        let later = then + KEPT + Duration::from_millis(1);
        assert!(v.take(Path::new(P), later).is_none());
        assert!(!v.holds("FILE::rep", later));
        assert!(
            v.settle("FILE::rep", later, |_| true),
            "nothing holds it now"
        );
    }

    #[test]
    fn a_failed_send_puts_the_name_back_for_its_next_try() {
        let v = Vacated::default();
        let then = Instant::now();
        v.leave(Path::new(P), left("rep", None), then);
        let taken = v.take(Path::new(P), then).unwrap();
        let retry = then + KEPT - Duration::from_secs(1);
        v.put_back(Path::new(P), taken, retry);
        // Past the first entry's time, within the second's.
        let next = then + KEPT + Duration::from_secs(5);
        assert!(v.take(Path::new(P), next).is_some());
    }

    /// Word's save: the original renamed to ~WRL0001.tmp (its name vacated), the new file put
    /// at the name, ~WRL0001.tmp deleted. The delete is never done at Apple: the name is taken.
    #[test]
    fn apple_is_changed_only_if_nothing_took_the_name() {
        let v = Vacated::default();
        let now = Instant::now();
        let moved = r"C:\Users\a\iCloud Drive\~WRL0001.tmp";
        v.leave(Path::new(P), left("rep", Some(moved)), now);
        // The new file is at the name, not yet sent.
        assert!(!v.settle("FILE::rep", now, |p| same_place(p, Path::new(P))));
        // Sent: claimed, and the file gone again changes nothing.
        let got = v.take(Path::new(P), now).unwrap();
        assert_eq!(got.moved_to.as_deref(), Some(Path::new(moved)));
        assert!(!v.settle("FILE::rep", now, |_| false));
        // Another Apple file is not held by it.
        assert!(v.settle("FILE::other", now, |_| true));
    }

    /// A plain delete or rename: nothing took the name, so Apple is changed, and the name is
    /// let go so a file made there later is a new file, never written into the changed one.
    #[test]
    fn a_plain_delete_lets_the_name_go() {
        let v = Vacated::default();
        let now = Instant::now();
        v.leave(Path::new(P), left("rep", None), now);
        assert!(v.settle("FILE::rep", now, |_| false));
        assert!(v.take(Path::new(P), now).is_none());
        assert!(!v.holds("FILE::rep", now));
    }

    #[test]
    fn a_placeholder_back_at_its_name_is_waited_for_no_more() {
        let v = Vacated::default();
        let now = Instant::now();
        v.leave(Path::new(P), left("rep", None), now);
        v.forget(Path::new(P), "FILE::other", now);
        assert!(v.holds("FILE::rep", now), "only its own placeholder");
        v.forget(Path::new(P), "FILE::rep", now);
        assert!(!v.holds("FILE::rep", now));
        assert!(v.take(Path::new(P), now).is_none());
    }

    /// .NET's File.Replace with a backup: the document renamed to the backup, which Windows then
    /// marks changed, and the new file put at the document's name. The backup is never sent into
    /// the document's Apple file while the new file may go there (seen on Windows CI: the backup
    /// went first, renamed the Apple file, and the save became a conflicted copy).
    #[test]
    fn a_backup_a_save_set_aside_waits_for_the_save() {
        let v = Vacated::default();
        let now = Instant::now();
        let (doc, bak) = (
            Path::new(r"C:\D\settings.json"),
            Path::new(r"C:\D\settings.json.bak"),
        );
        let left = Left {
            item: item("doc"),
            moved_to: Some(bak.to_path_buf()),
        };
        v.leave(doc, left, now);
        assert!(
            !v.awaits_save("FILE::doc", bak, now, |_| false),
            "a plain rename, nothing at the old name: sent as it is"
        );
        assert!(v.awaits_save("FILE::doc", bak, now, |p| same_place(p, doc)));
        assert!(!v.awaits_save("FILE::other", bak, now, |_| true));
        assert!(
            !v.awaits_save("FILE::doc", doc, now, |_| true),
            "only the file renamed away"
        );
        v.take(doc, now).unwrap();
        assert!(
            v.awaits_save("FILE::doc", bak, now, |_| false),
            "claimed: the save is going there"
        );
        assert!(
            !v.awaits_save("FILE::doc", bak, now + KEPT, |_| true),
            "and not for ever"
        );
    }

    /// A file renamed in sync sends only its rename (#711): it waits while the rename goes, then
    /// stands for Apple's file as the rename left it. Renamed twice before the first landed, it
    /// waits for both; changed since, or renamed out of sync, or a rename not sent, it is looked
    /// at as any other file.
    #[test]
    fn a_rename_in_sync_is_only_a_rename_while_the_bytes_stay() {
        let v = Vacated::default();
        let now = Instant::now();
        let (at, later) = (Stamp(5, 1), Stamp(7, 2));
        let renamed = |etag: &str| DriveItem {
            name: "Report1".into(),
            etag: Some(etag.into()),
            ..item("rep")
        };
        assert_eq!(v.rename_of("FILE::rep", at, now), None, "never renamed");
        v.renaming("FILE::rep", true, at, now);
        assert_eq!(v.rename_of("FILE::rep", at, now), Some(Rename::Going));
        v.renaming("FILE::rep", false, at, now);
        v.renamed("FILE::rep", Some(renamed("e2")), now);
        assert_eq!(
            v.rename_of("FILE::rep", at, now),
            Some(Rename::Going),
            "renamed again, unchanged: waits for that one too"
        );
        v.renamed("FILE::rep", Some(renamed("e3")), now);
        assert_eq!(
            v.rename_of("FILE::rep", at, now),
            Some(Rename::Landed(Box::new(renamed("e3"))))
        );
        v.rename_settled("FILE::rep", now);
        assert_eq!(v.rename_of("FILE::rep", at, now), None, "settled");

        v.renaming("FILE::rep", true, at, now);
        assert_eq!(v.rename_of("FILE::rep", later, now), None, "changed: sent");
        assert_eq!(v.rename_of("FILE::rep", at, now), None, "and for good");

        v.renaming("FILE::rep", false, at, now);
        assert_eq!(v.rename_of("FILE::rep", at, now), None, "out of sync: sent");

        v.renaming("FILE::rep", true, at, now);
        v.renaming("FILE::rep", false, later, now);
        assert_eq!(
            v.rename_of("FILE::rep", later, now),
            None,
            "changed, then renamed"
        );

        v.renaming("FILE::rep", true, at, now);
        v.renamed("FILE::rep", None, now);
        assert_eq!(
            v.rename_of("FILE::rep", at, now),
            None,
            "not sent: as any file"
        );

        v.renaming("FILE::rep", true, at, now);
        assert_eq!(
            v.rename_of("FILE::rep", at, now + RENAME_KEPT),
            None,
            "and not for ever"
        );
    }
}
