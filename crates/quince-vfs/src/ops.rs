//! Deletes and renames made in a Drive folder, written down until Apple has them.
//!
//! A program deleting or renaming a file is answered at once, and Apple is told behind it: a
//! delete first waits a moment for the save it may be part of (`writes::SETTLE`), and Apple may
//! be out of reach for an hour. Held only in memory, such a change was lost to a crash, a kill, a
//! quit with Apple out of reach, or (on Windows) four failed tries in forty seconds: the deleted
//! file came back with the next listing, and the renamed one went back to its old name (backend
//! review, 23 Dec). Each is now written down here before anything else is done with it, on the
//! disk as the files waiting to go are (`writes`, whose journal this one follows: a list, a log of
//! each change since, folded together once the log outgrows the list), and leaves the list only
//! once Apple has it or has said it never will. A start takes up what is left.
//!
//! Tried until Apple answers, the waits doubling from 5 seconds to 5 minutes; never given up
//! after so many tries. An item Apple no longer has (deleted on another device, or with its
//! folder) has nothing left to change, and that is done too. Only a refusal that would be the
//! same every time (someone else's share, a name Apple won't take) ends one unsent, and it is
//! said.
//!
//! Each item's changes go in the order they were made, one after another. A delete takes the
//! place of the item's renames not yet tried (renamed, then deleted, is deleted); a file made
//! here and deleted before it was ever sent is never written down at all (`fuse`, `cloud`).

use crate::{Failed, Remote};
use quince_core::drive::DriveItem;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The first wait after a try Apple did not take.
pub const FIRST_RETRY: Duration = Duration::from_secs(5);

/// The longest wait between tries.
pub const LONGEST_RETRY: Duration = Duration::from_secs(300);

/// How long one try may take at Apple before it counts as failed.
pub const TRY_WAIT: Duration = Duration::from_secs(60);

/// What is to change at Apple.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    /// The item into Recently Deleted: a file, or a folder (Apple takes what is in it too).
    Delete { item: DriveItem },
    /// The item moved into `to` and given `name`, each only if it differs.
    Move {
        item: DriveItem,
        to: Box<DriveItem>,
        name: String,
    },
}

impl Change {
    /// The Apple item it changes, as it was when the change was made.
    #[must_use]
    pub fn item(&self) -> &DriveItem {
        match self {
            Change::Delete { item } | Change::Move { item, .. } => item,
        }
    }

    fn item_mut(&mut self) -> &mut DriveItem {
        match self {
            Change::Delete { item } | Change::Move { item, .. } => item,
        }
    }

    #[must_use]
    pub fn is_delete(&self) -> bool {
        matches!(self, Change::Delete { .. })
    }
}

/// One change made here and not yet at Apple.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Op {
    pub change: Change,
    /// The folder (Apple's id) and the name the item left: a save putting a new file at that
    /// name takes the change's place, its new contents going into the same Apple file.
    pub folder: String,
    pub name: String,
    /// In the Windows folder, the path the item left and, renamed, the path it is at now: a file
    /// standing for it at either says whether the change still stands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<PathBuf>,
    /// A try at Apple has begun, and may have landed: no save takes its place from then on. Not
    /// kept across restarts.
    #[serde(skip)]
    pub begun: bool,
    /// Why the last try did not go (not kept across restarts).
    #[serde(skip)]
    pub failure: Option<String>,
}

impl Op {
    /// `item`, at `name` in `folder`, deleted.
    #[must_use]
    pub fn delete(item: DriveItem, folder: &str, name: &str) -> Op {
        Op {
            change: Change::Delete { item },
            folder: folder.to_string(),
            name: name.to_string(),
            left: None,
            now: None,
            begun: false,
            failure: None,
        }
    }

    /// `item`, at `name` in `folder`, moved into `to` as `new_name`.
    #[must_use]
    pub fn rename(item: DriveItem, to: DriveItem, new_name: &str, folder: &str, name: &str) -> Op {
        Op {
            change: Change::Move {
                item,
                to: Box::new(to),
                name: new_name.to_string(),
            },
            folder: folder.to_string(),
            name: name.to_string(),
            left: None,
            now: None,
            begun: false,
            failure: None,
        }
    }

    /// The same, with the Windows folder's paths (`left`, `now`).
    #[must_use]
    pub fn at(mut self, left: Option<PathBuf>, now: Option<PathBuf>) -> Op {
        self.left = left;
        self.now = now;
        self
    }
}

/// Whether a change is written down. A delete of a new file whose first send is still on its way
/// names it by an id of this run only (`LOCAL::<inode>`), which the next run gives another file:
/// read back after a restart, it would delete that file as it landed. Once the send lands it
/// names Apple's id, and is written down from then on.
fn kept(op: &Op) -> bool {
    !op.change.item().drivewsid.starts_with("LOCAL::")
}

/// `item` as a move into `to` named `name` leaves it: what a later change of it starts from.
fn moved(item: &DriveItem, to: &DriveItem, name: &str) -> DriveItem {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !item.is_container() => {
            (s.to_string(), Some(e.to_string()))
        }
        _ => (name.to_string(), None),
    };
    DriveItem {
        parent_id: Some(to.drivewsid.clone()),
        name: stem,
        extension: ext,
        ..item.clone()
    }
}

/// The journal's files, in the folder it is given.
const LIST: &str = "changes.json";
const LOG: &str = "changes.log";

/// The log is folded into the list once it is past this and twice the list's size.
const FOLD_PAST: u64 = 64 * 1024;

#[derive(Default)]
struct State {
    /// By number, in the order they were made.
    ops: BTreeMap<u64, Op>,
    next: u64,
    /// Changed since the journal last had them.
    touched: BTreeSet<u64>,
}

/// As `writes`' journal: the log open to append, how many lines it has had this run, and the
/// sizes that say when to fold.
#[derive(Default)]
struct Journal {
    log: Option<Arc<std::fs::File>>,
    written: u64,
    log_bytes: u64,
    list_bytes: u64,
}

/// The changes made here not yet at Apple, written down in a folder of their own.
pub struct Ops {
    dir: PathBuf,
    state: Mutex<State>,
    journal: Mutex<Journal>,
    /// How many of the journal's lines are surely on the disk: one flush covers every line
    /// written before it, so changes made together share it.
    flushed: Mutex<u64>,
    /// Told whenever a change leaves the list: one waiting its turn behind an earlier change of
    /// the same item looks again.
    left: tokio::sync::Notify,
}

impl Ops {
    /// The journal in `dir`, with whatever was left in it when the folder last went away. A
    /// journal that can't be read is never written over: it goes, as it is, into
    /// `unreadable-changes-<seconds>` beside it, and the diagnostics log says so. A folder that
    /// can't be made is said too, and every change is still made, only not written down.
    #[must_use]
    pub fn open(dir: &Path) -> Ops {
        if let Err(e) = std::fs::create_dir_all(dir) {
            crate::note(&format!(
                "the list of deletes and renames still to send could not be made: {e}"
            ));
        }
        let me = Ops {
            dir: dir.to_path_buf(),
            state: Mutex::new(State::default()),
            journal: Mutex::new(Journal::default()),
            flushed: Mutex::new(0),
            left: tokio::sync::Notify::new(),
        };
        let kept = read(dir).unwrap_or_else(|()| {
            me.set_aside();
            BTreeMap::new()
        });
        let had_log = dir.join(LOG).exists();
        {
            let mut state = me.lock_state();
            state.next = kept.keys().next_back().map_or(1, |k| k + 1);
            state.ops = kept;
        }
        if had_log {
            // Folded once at start: the list whole, the log emptied.
            me.save_all();
        }
        me
    }

    /// How many changes the journal in `dir` holds, read without opening it for writing: for a
    /// folder that is not up (Sign Out asks).
    #[must_use]
    pub fn count_in(dir: &Path) -> usize {
        if !dir.join(LIST).exists() && !dir.join(LOG).exists() {
            return 0;
        }
        // One that can't be read is set aside by the next start, its changes kept there: it
        // counts as one waiting, so a sign-out still warns.
        read(dir).map_or(1, |ops| ops.len())
    }

    fn lock_state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_journal(&self) -> MutexGuard<'_, Journal> {
        self.journal
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `op` written down, on the disk before this returns, and its number. A delete takes the
    /// place of the same item's renames and deletes not yet tried: they would only be undone.
    pub fn record(&self, op: Op) -> u64 {
        let id = {
            let mut state = self.lock_state();
            let State { ops, next, touched } = &mut *state;
            if op.change.is_delete() {
                let id = &op.change.item().drivewsid;
                let replaced: Vec<u64> = ops
                    .iter()
                    .filter(|(_, o)| &o.change.item().drivewsid == id && !o.begun)
                    .map(|(k, _)| *k)
                    .collect();
                for k in replaced {
                    ops.remove(&k);
                    touched.insert(k);
                }
            }
            let id = *next;
            *next += 1;
            ops.insert(id, op);
            touched.insert(id);
            id
        };
        self.save();
        self.left.notify_waiters();
        id
    }

    /// The change numbered `id`, while it waits.
    #[must_use]
    pub fn get(&self, id: u64) -> Option<Op> {
        self.lock_state().ops.get(&id).cloned()
    }

    /// Every change waiting, in the order made.
    #[must_use]
    pub fn pending(&self) -> Vec<(u64, Op)> {
        self.lock_state()
            .ops
            .iter()
            .map(|(k, o)| (*k, o.clone()))
            .collect()
    }

    /// How many changes wait.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.lock_state().ops.len()
    }

    /// Whether a change of Apple's item `id` waits: the folder never shows it back where it was.
    #[must_use]
    pub fn holds(&self, id: &str) -> bool {
        self.lock_state()
            .ops
            .values()
            .any(|o| o.change.item().drivewsid == id)
    }

    /// The change numbered `id`, marked as begun at Apple; `None` once it no longer waits.
    pub fn begin(&self, id: u64) -> Option<Op> {
        let mut state = self.lock_state();
        let op = state.ops.get_mut(&id)?;
        op.begun = true;
        Some(op.clone())
    }

    /// The last try at `id` failed, and why.
    pub fn failed(&self, id: u64, why: &str) {
        if let Some(op) = self.lock_state().ops.get_mut(&id) {
            op.failure = Some(why.chars().take(160).collect());
        }
    }

    /// `id` no longer waits (done at Apple, refused for good, or no longer wanted), written down.
    /// A rename done, the same item's later changes start from where it left the item.
    pub fn finish(&self, id: u64) {
        {
            let mut state = self.lock_state();
            let State { ops, touched, .. } = &mut *state;
            let Some(op) = ops.remove(&id) else {
                return;
            };
            touched.insert(id);
            if let Change::Move { item, to, name } = &op.change {
                let after = moved(item, to, name);
                for (k, later) in ops.range_mut(id..) {
                    if later.change.item().drivewsid == item.drivewsid {
                        *later.change.item_mut() = after.clone();
                        touched.insert(*k);
                    }
                }
            }
        }
        self.save();
        self.left.notify_waiters();
    }

    /// The first change `pick` chooses that no try has begun on, taken off the list (written
    /// down): a save taking a deleted file's name takes its delete's place.
    pub fn take(&self, pick: impl Fn(&Op) -> bool) -> Option<Op> {
        let op = {
            let mut state = self.lock_state();
            let id = *state.ops.iter().find(|(_, o)| !o.begun && pick(o))?.0;
            state.touched.insert(id);
            state.ops.remove(&id)?
        };
        self.save();
        self.left.notify_waiters();
        Some(op)
    }

    /// `change` given each change in turn; those it says it changed are written down.
    pub fn change_each(&self, mut change: impl FnMut(&mut Op) -> bool) -> bool {
        let any = {
            let mut state = self.lock_state();
            let State { ops, touched, .. } = &mut *state;
            let mut any = false;
            for (k, op) in ops.iter_mut() {
                if change(op) {
                    touched.insert(*k);
                    any = true;
                }
            }
            any
        };
        if any {
            self.save();
        }
        any
    }

    /// Until no change of the same item made before `id` waits, or `id` no longer does.
    async fn turn(&self, id: u64) {
        loop {
            let notified = self.left.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let earlier = {
                let state = self.lock_state();
                let Some(op) = state.ops.get(&id) else {
                    return;
                };
                let item = &op.change.item().drivewsid;
                state
                    .ops
                    .range(..id)
                    .any(|(_, o)| &o.change.item().drivewsid == item)
            };
            if !earlier {
                return;
            }
            notified.await;
        }
    }

    /// What changed since the last save, on the disk before this returns (see `writes`'
    /// `Writes::save`, which this follows). A save the disk refuses keeps those changes marked,
    /// so the next save writes them down.
    fn save(&self) {
        let upto = {
            let mut journal = self.lock_journal();
            // Taken and written under the journal's lock: lines land in the order their states
            // were taken, so the last line for a change is its newest state.
            let (touched, lines) = {
                let mut state = self.lock_state();
                let touched = std::mem::take(&mut state.touched);
                let mut lines = Vec::new();
                for key in &touched {
                    let now = state.ops.get(key).filter(|o| kept(o));
                    if let Ok(line) = serde_json::to_vec(&(key, now)) {
                        lines.extend_from_slice(&line);
                        lines.push(b'\n');
                    }
                }
                (touched, lines)
            };
            if !lines.is_empty() {
                if let Err(e) = self.append(&mut journal, &lines) {
                    self.lock_state().touched.extend(touched);
                    crate::note(&format!(
                        "the list of deletes and renames still to send could not be saved: {e}"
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
                        .open(self.dir.join(LOG))?,
                );
                journal.log_bytes = log.metadata()?.len();
                journal.list_bytes = std::fs::metadata(self.dir.join(LIST)).map_or(0, |m| m.len());
                journal.log = Some(Arc::clone(&log));
                log
            }
        };
        if let Err(e) = std::io::Write::write_all(&mut &*log, lines) {
            // Part of a line left at the end would run into the next save's first line: cut
            // back to where this save began, so the next one writes these lines again whole.
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .open(self.dir.join(LOG))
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

    /// Every change waiting written whole into the list, put in place durably, and the log
    /// emptied. A power cut before the log is emptied replays it over the new list, which
    /// already holds where every line of it ends.
    fn fold(&self, journal: &mut Journal) -> std::io::Result<()> {
        let json = {
            let state = self.lock_state();
            let keep: Vec<(u64, &Op)> = state
                .ops
                .iter()
                .filter(|(_, o)| kept(o))
                .map(|(k, o)| (*k, o))
                .collect();
            serde_json::to_vec(&keep).map_err(std::io::Error::other)?
        };
        let part = self.dir.join(LIST).with_extension("json.part");
        let mut f = std::fs::File::create(&part)?;
        std::io::Write::write_all(&mut f, &json)?;
        f.sync_all()?;
        crate::replace_durably(&part, &self.dir.join(LIST))?;
        journal.list_bytes = json.len() as u64;
        if journal.log.is_some() || self.dir.join(LOG).exists() {
            // Through a handle of its own: on Windows a handle opened to append may not cut a
            // file short. The appending handle goes on writing at the new end.
            let log = std::fs::OpenOptions::new()
                .write(true)
                .open(self.dir.join(LOG))?;
            log.set_len(0)?;
            log.sync_all()?;
        }
        journal.log_bytes = 0;
        journal.written += 1;
        Ok(())
    }

    /// The journal on the disk at least up to line `upto`: one flush for every save waiting on
    /// it. `flushed` is taken before the journal, never under it (as in `writes`).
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
                    "the list of deletes and renames still to send could not be saved: {e}"
                ));
                return;
            }
        }
        *flushed = now;
    }

    /// Everything waiting written whole as the list, the log emptied.
    fn save_all(&self) {
        let upto = {
            let mut journal = self.lock_journal();
            self.lock_state().touched.clear();
            if let Err(e) = self.fold(&mut journal) {
                crate::note(&format!(
                    "the list of deletes and renames still to send could not be saved: {e}"
                ));
            }
            journal.written
        };
        self.flush_to(upto);
    }

    /// A journal that can't be read, set aside as it is (see `open`).
    fn set_aside(&self) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let aside = self.dir.join(format!("unreadable-changes-{secs}"));
        let moved = std::fs::create_dir_all(&aside).and_then(|()| {
            for name in [LIST, LOG] {
                let from = self.dir.join(name);
                if from.exists() {
                    std::fs::rename(&from, aside.join(name))?;
                }
            }
            Ok(())
        });
        // Where, for the person's own log only: the folder names their home.
        crate::note_about(
            &match moved {
                Ok(()) => "the list of deletes and renames still to send could not be read; it was set aside".to_string(),
                Err(e) => format!("the list of deletes and renames still to send could not be read nor set aside: {e}"),
            },
            &aside.display().to_string(),
        );
    }
}

/// The list in `dir`, with every line of the log after it laid over. A last line cut short by a
/// crash part way through writing it was never a change that returned, and is passed over;
/// anything else that can't be read is `Err`.
fn read(dir: &Path) -> Result<BTreeMap<u64, Op>, ()> {
    let mut ops: BTreeMap<u64, Op> = match std::fs::read(dir.join(LIST)) {
        Ok(bytes) => serde_json::from_slice::<Vec<(u64, Op)>>(&bytes)
            .map_err(|_| ())?
            .into_iter()
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(_) => return Err(()),
    };
    let log = match std::fs::read(dir.join(LOG)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return Err(()),
    };
    let mut lines = log.split_inclusive(|b| *b == b'\n').peekable();
    while let Some(line) = lines.next() {
        match serde_json::from_slice::<(u64, Option<Op>)>(line) {
            Ok((key, Some(op))) => {
                ops.insert(key, op);
            }
            Ok((key, None)) => {
                ops.remove(&key);
            }
            Err(_) if lines.peek().is_none() && !line.ends_with(b"\n") => {}
            Err(_) => return Err(()),
        }
    }
    ops.retain(|_, o| kept(o));
    Ok(ops)
}

/// What a change came to at Apple.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    /// Apple made it.
    Made,
    /// Apple no longer has the item: nothing is left to change.
    Gone,
}

/// One try at `change` at Apple.
///
/// # Errors
/// What Apple or the way to it said. `settled`: Apple's last word, the same every time.
pub async fn send(remote: &dyn Remote, change: &Change) -> Result<Done, Failed> {
    let item = change.item();
    // A new file's first send that never went: nothing of it at Apple.
    if item.drivewsid.starts_with("LOCAL::") {
        return Ok(Done::Gone);
    }
    match change {
        Change::Delete { item } => {
            // Declined where the change was made; never sent should one get here all the same.
            if item.shared_with_me() {
                return Err(Failed::settled(quince_core::drive::SHARED_READ_ONLY));
            }
            match remote.delete(item).await {
                Ok(()) => Ok(Done::Made),
                // Changed on another device since: kept, and asked no more.
                Err(e) if e == quince_core::drive::CHANGED_SINCE_DELETED => Err(Failed::settled(e)),
                // Already gone from Apple (deleted on another device, or with its folder): done.
                // Anything else, the network or Apple busy, is tried again.
                Err(e) => match remote.absent(item).await {
                    Ok(true) => Ok(Done::Gone),
                    _ => Err(e.into()),
                },
            }
        }
        Change::Move { item, to, name } => {
            let moving = item.parent_id.as_deref() != Some(to.drivewsid.as_str());
            let renaming = item.display_name() != *name;
            if item.shared_with_me() || (moving && to.shared_with_me()) {
                return Err(Failed::settled(quince_core::drive::SHARED_READ_ONLY));
            }
            if renaming {
                remote.renamable(name).map_err(Failed::settled)?;
            }
            let step = async {
                if moving {
                    remote.move_to(item, to).await?;
                }
                if renaming {
                    remote
                        .rename(&moved(item, to, &item.display_name()), name)
                        .await?;
                }
                Ok::<(), String>(())
            };
            let Err(e) = step.await else {
                return Ok(Done::Made);
            };
            // An earlier try may have landed with its answer lost, or part of this one (moved,
            // not yet renamed): where it goes says.
            if let Ok(there) = remote.list(&to.drivewsid).await {
                if let Some(now) = there.iter().find(|i| i.drivewsid == item.drivewsid) {
                    let wanted = quince_core::fold::composed(name);
                    if quince_core::fold::composed(&now.display_name()) == wanted {
                        return Ok(Done::Made);
                    }
                    remote.rename(now, name).await?;
                    return Ok(Done::Made);
                }
            }
            // Neither where it was nor where it goes: deleted, or moved, on another device.
            match remote.absent(item).await {
                Ok(true) => Ok(Done::Gone),
                _ => Err(e.into()),
            }
        }
    }
}

/// `id` sent to Apple, once every earlier change of the same item has gone, and tried again until
/// Apple has it or refuses it for good. Answers how it ended, the change still on the list: the
/// caller lets go of it (`Ops::finish`) once what follows from it is done (the folder listed
/// again, say), so the folder never shows the item back in between. `None`: it no longer waits
/// (a save took its place, or a delete took the place of a rename).
pub async fn drive(remote: &dyn Remote, ops: &Ops, id: u64) -> Option<(Op, Result<Done, Failed>)> {
    let mut wait = FIRST_RETRY;
    loop {
        ops.turn(id).await;
        let op = ops.begin(id)?;
        let tried = tokio::time::timeout(TRY_WAIT, send(remote, &op.change))
            .await
            .unwrap_or_else(|_| Err("Apple did not answer in time".into()));
        match tried {
            Ok(done) => return Some((op, Ok(done))),
            Err(e) if e.settled => {
                crate::note_about(
                    &format!("a delete or rename was refused: {}", e.reason),
                    &op.change.item().drivewsid,
                );
                return Some((op, Err(e)));
            }
            Err(e) => {
                if op.failure.is_none() {
                    crate::note_about(
                        &format!("a delete or rename is waiting for iCloud: {}", e.reason),
                        &op.change.item().drivewsid,
                    );
                }
                ops.failed(id, &e.reason);
                crate::back_off(wait).await;
                wait = (wait * 2).min(LONGEST_RETRY);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The journal against a stand-in for Apple that keeps its folders and can be made to fail.
    use super::*;
    use crate::{Fut, ROOT};

    fn file(id: &str, folder: &str, name: &str) -> DriveItem {
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
        DriveItem {
            drivewsid: id.to_string(),
            parent_id: Some(folder.to_string()),
            name: stem.to_string(),
            extension: (!ext.is_empty()).then(|| ext.to_string()),
            kind: "FILE".into(),
            size: Some(1),
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: Some("v1".into()),
            share: None,
        }
    }

    fn folder(id: &str) -> DriveItem {
        DriveItem {
            drivewsid: id.to_string(),
            parent_id: Some(ROOT.to_string()),
            name: id.to_string(),
            extension: None,
            kind: "FOLDER".into(),
            size: None,
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: None,
            share: None,
        }
    }

    #[derive(Default)]
    struct Apple {
        folders: Mutex<std::collections::HashMap<String, Vec<DriveItem>>>,
        /// Every change, in order: "delete <id>", "move <id> <folder>", "rename <id> <name>".
        log: Mutex<Vec<String>>,
        /// Apple out of reach while set.
        down: Mutex<bool>,
    }

    impl Apple {
        fn with(items: &[DriveItem]) -> Apple {
            let me = Apple::default();
            for i in items {
                me.folders
                    .lock()
                    .unwrap()
                    .entry(i.parent_id.clone().unwrap())
                    .or_default()
                    .push(i.clone());
            }
            me
        }
        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
        fn down(&self) -> Result<(), String> {
            if *self.down.lock().unwrap() {
                Err("iCloud can't be reached".into())
            } else {
                Ok(())
            }
        }
        fn take(&self, id: &str) -> Option<DriveItem> {
            let mut folders = self.folders.lock().unwrap();
            for list in folders.values_mut() {
                if let Some(at) = list.iter().position(|i| i.drivewsid == id) {
                    return Some(list.remove(at));
                }
            }
            None
        }
    }

    impl Remote for Apple {
        fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
            let r = self.down().map(|()| {
                self.folders
                    .lock()
                    .unwrap()
                    .get(folder)
                    .cloned()
                    .unwrap_or_default()
            });
            Box::pin(async move { r })
        }
        fn read(&self, _item: &DriveItem, _offset: u64, _len: u64) -> Fut<Vec<u8>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn delete(&self, item: &DriveItem) -> Fut<()> {
            let r = self.down().and_then(|()| {
                self.take(&item.drivewsid)
                    .map(|_| {
                        self.log
                            .lock()
                            .unwrap()
                            .push(format!("delete {}", item.drivewsid))
                    })
                    .ok_or_else(|| "no such item".to_string())
            });
            Box::pin(async move { r })
        }
        fn move_to(&self, item: &DriveItem, to: &DriveItem) -> Fut<()> {
            let r = self.down().and_then(|()| {
                let mut it = self.take(&item.drivewsid).ok_or("no such item")?;
                it.parent_id = Some(to.drivewsid.clone());
                self.folders
                    .lock()
                    .unwrap()
                    .entry(to.drivewsid.clone())
                    .or_default()
                    .push(it);
                self.log
                    .lock()
                    .unwrap()
                    .push(format!("move {} {}", item.drivewsid, to.drivewsid));
                Ok(())
            });
            Box::pin(async move { r })
        }
        fn rename(&self, item: &DriveItem, name: &str) -> Fut<()> {
            let r = self.down().and_then(|()| {
                let mut it = self.take(&item.drivewsid).ok_or("no such item")?;
                let renamed = moved(&it, &folder(it.parent_id.as_deref().unwrap()), name);
                it.name = renamed.name;
                it.extension = renamed.extension;
                self.folders
                    .lock()
                    .unwrap()
                    .entry(it.parent_id.clone().unwrap())
                    .or_default()
                    .push(it);
                self.log
                    .lock()
                    .unwrap()
                    .push(format!("rename {} {name}", item.drivewsid));
                Ok(())
            });
            Box::pin(async move { r })
        }
        fn renamable(&self, name: &str) -> Result<(), String> {
            if name.starts_with('.') {
                Err("iCloud Drive doesn't allow names that start with a dot.".into())
            } else {
                Ok(())
            }
        }
    }

    /// Every change waiting sent, in order, as a start does, each let go of once it ends.
    async fn send_all(apple: &Apple, ops: &Ops) -> Vec<(u64, Result<Done, Failed>)> {
        let mut out = Vec::new();
        for (id, _) in ops.pending() {
            if let Some((_, r)) = drive(apple, ops, id).await {
                ops.finish(id);
                out.push((id, r));
            }
        }
        out
    }

    #[test]
    fn a_change_written_down_is_there_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let notes = file("FILE::1", ROOT, "Notes.txt");
        {
            let ops = Ops::open(dir.path());
            ops.record(Op::delete(notes.clone(), ROOT, "Notes.txt"));
            // Dropped with nothing sent: Skykeep killed right after the delete was answered.
        }
        assert_eq!(Ops::count_in(dir.path()), 1, "counted for Sign Out");
        let ops = Ops::open(dir.path());
        let waiting = ops.pending();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].1.change, Change::Delete { item: notes });
        assert!(!waiting[0].1.begun, "a start may take it up afresh");
    }

    #[tokio::test]
    async fn a_crash_between_writing_it_down_and_sending_it_still_sends_it() {
        let dir = tempfile::tempdir().unwrap();
        let notes = file("FILE::1", ROOT, "Notes.txt");
        let apple = Apple::with(std::slice::from_ref(&notes));
        Ops::open(dir.path()).record(Op::delete(notes, ROOT, "Notes.txt"));
        // The next start.
        let ops = Ops::open(dir.path());
        let sent = send_all(&apple, &ops).await;
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].1, Ok(Done::Made));
        assert_eq!(apple.log(), ["delete FILE::1"]);
        assert_eq!(ops.waiting(), 0);
        assert_eq!(Ops::count_in(dir.path()), 0, "let go of on the disk too");
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_apple_cannot_take_is_tried_until_it_can() {
        let dir = tempfile::tempdir().unwrap();
        let notes = file("FILE::1", ROOT, "Notes.txt");
        let apple = Arc::new(Apple::with(std::slice::from_ref(&notes)));
        *apple.down.lock().unwrap() = true;
        let ops = Arc::new(Ops::open(dir.path()));
        let id = ops.record(Op::delete(notes, ROOT, "Notes.txt"));
        let going = {
            let (apple, ops) = (Arc::clone(&apple), Arc::clone(&ops));
            tokio::spawn(async move { drive(apple.as_ref(), &ops, id).await })
        };
        // Far past the four tries in forty seconds the Windows folder used to give it.
        tokio::time::sleep(Duration::from_secs(3600)).await;
        assert!(!going.is_finished(), "still trying after an hour");
        assert!(
            ops.get(id).unwrap().failure.is_some(),
            "why it waits is kept"
        );
        assert_eq!(Ops::count_in(dir.path()), 1, "still written down");
        *apple.down.lock().unwrap() = false;
        let (_, ended) = going.await.unwrap().unwrap();
        assert_eq!(ended, Ok(Done::Made));
        assert_eq!(apple.log(), ["delete FILE::1"]);
    }

    #[tokio::test]
    async fn a_delete_of_what_apple_no_longer_has_is_done() {
        let dir = tempfile::tempdir().unwrap();
        // Deleted on another device meanwhile: Apple has no such file.
        let apple = Apple::default();
        let ops = Ops::open(dir.path());
        ops.record(Op::delete(
            file("FILE::1", ROOT, "Notes.txt"),
            ROOT,
            "Notes.txt",
        ));
        let sent = send_all(&apple, &ops).await;
        assert_eq!(sent[0].1, Ok(Done::Gone));
        assert_eq!(ops.waiting(), 0);
    }

    #[tokio::test]
    async fn a_rename_apple_refuses_for_good_is_said_and_let_go_of() {
        let dir = tempfile::tempdir().unwrap();
        let notes = file("FILE::1", ROOT, "Notes.txt");
        let apple = Apple::with(std::slice::from_ref(&notes));
        let ops = Ops::open(dir.path());
        ops.record(Op::rename(notes, folder(ROOT), ".notes", ROOT, "Notes.txt"));
        let sent = send_all(&apple, &ops).await;
        assert!(sent[0].1.as_ref().is_err_and(|e| e.settled));
        assert!(apple.log().is_empty());
        assert_eq!(ops.waiting(), 0, "never tried again for ever");
    }

    #[tokio::test]
    async fn changes_of_one_item_go_in_the_order_made() {
        let dir = tempfile::tempdir().unwrap();
        let notes = file("FILE::1", ROOT, "Notes.txt");
        let work = folder("FOLDER::work");
        let apple = Arc::new(Apple::with(&[notes.clone(), work.clone()]));
        let ops = Arc::new(Ops::open(dir.path()));
        // Moved into Work, then renamed there: both made from the file as it stood here, before
        // either reached Apple.
        let first = ops.record(Op::rename(
            notes.clone(),
            work.clone(),
            "Notes.txt",
            ROOT,
            "Notes.txt",
        ));
        let second = ops.record(Op::rename(
            notes,
            work,
            "Plan.txt",
            "FOLDER::work",
            "Notes.txt",
        ));
        // The second's sender runs first, and waits its turn.
        let later = {
            let (apple, ops) = (Arc::clone(&apple), Arc::clone(&ops));
            tokio::spawn(async move {
                let ended = drive(apple.as_ref(), &ops, second).await;
                ops.finish(second);
                ended
            })
        };
        tokio::task::yield_now().await;
        assert!(!later.is_finished(), "waits for the move made before it");
        assert!(apple.log().is_empty());
        let (_, ended) = drive(apple.as_ref(), &ops, first).await.unwrap();
        assert_eq!(ended, Ok(Done::Made));
        ops.finish(first);
        let (op, ended) = later.await.unwrap().unwrap();
        assert_eq!(ended, Ok(Done::Made));
        assert_eq!(
            op.change.item().parent_id.as_deref(),
            Some("FOLDER::work"),
            "started from where the move left it: never moved twice"
        );
        assert_eq!(
            apple.log(),
            ["move FILE::1 FOLDER::work", "rename FILE::1 Plan.txt"]
        );
        assert_eq!(ops.waiting(), 0);
    }

    #[tokio::test]
    async fn renamed_then_deleted_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let notes = file("FILE::1", ROOT, "Notes.txt");
        let apple = Apple::with(std::slice::from_ref(&notes));
        let ops = Ops::open(dir.path());
        ops.record(Op::rename(
            notes.clone(),
            folder(ROOT),
            "Plan.txt",
            ROOT,
            "Notes.txt",
        ));
        ops.record(Op::delete(notes, ROOT, "Plan.txt"));
        assert_eq!(ops.waiting(), 1, "the rename is taken by the delete");
        drop(ops);
        let ops = Ops::open(dir.path());
        assert_eq!(ops.waiting(), 1, "and so on the disk");
        send_all(&apple, &ops).await;
        assert_eq!(apple.log(), ["delete FILE::1"]);
    }

    #[tokio::test]
    async fn a_rename_already_tried_is_not_taken_by_a_delete() {
        let dir = tempfile::tempdir().unwrap();
        let notes = file("FILE::1", ROOT, "Notes.txt");
        let ops = Ops::open(dir.path());
        let rename = ops.record(Op::rename(
            notes.clone(),
            folder(ROOT),
            "Plan.txt",
            ROOT,
            "Notes.txt",
        ));
        // On its way: it may have landed, and the delete goes after it.
        ops.begin(rename);
        ops.record(Op::delete(notes, ROOT, "Plan.txt"));
        assert_eq!(ops.waiting(), 2);
    }

    #[test]
    fn a_new_files_delete_before_its_first_send_lands_is_never_written_down() {
        let dir = tempfile::tempdir().unwrap();
        let ops = Ops::open(dir.path());
        let landing = file("LOCAL::7", ROOT, "Draft.txt");
        ops.record(Op::delete(landing, ROOT, "Draft.txt"));
        assert_eq!(ops.waiting(), 1, "held for the send landing");
        drop(ops);
        assert_eq!(
            Ops::count_in(dir.path()),
            0,
            "an id of this run only: never read back by the next"
        );
    }

    #[test]
    fn a_save_taking_the_name_takes_the_deletes_place() {
        let dir = tempfile::tempdir().unwrap();
        let ops = Ops::open(dir.path());
        let notes = file("FILE::1", ROOT, "Notes.txt");
        ops.record(Op::delete(notes.clone(), ROOT, "Notes.txt"));
        let at = |o: &Op| o.folder == ROOT && o.name == "Notes.txt";
        let taken = ops.take(at).unwrap();
        assert_eq!(taken.change.item(), &notes);
        assert_eq!(
            Ops::count_in(dir.path()),
            0,
            "nothing left to delete, on the disk"
        );
        // Once a try has begun it may have landed: no save takes it then.
        let id = ops.record(Op::delete(notes, ROOT, "Notes.txt"));
        ops.begin(id);
        assert!(ops.take(at).is_none());
    }

    #[test]
    fn a_last_line_cut_short_by_a_crash_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        {
            let ops = Ops::open(dir.path());
            ops.record(Op::delete(file("FILE::1", ROOT, "a.txt"), ROOT, "a.txt"));
        }
        // A power cut part way through the next line.
        let mut log = std::fs::OpenOptions::new()
            .append(true)
            .open(dir.path().join(LOG))
            .unwrap();
        std::io::Write::write_all(&mut log, b"[2,{\"change\":{\"kind\":\"del").unwrap();
        drop(log);
        let ops = Ops::open(dir.path());
        assert_eq!(ops.waiting(), 1);
        assert!(
            !dir.path().read_dir().unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("unreadable")),
            "nothing set aside"
        );
        // And the next change is numbered past it, read back whole.
        let next = ops.record(Op::delete(file("FILE::2", ROOT, "b.txt"), ROOT, "b.txt"));
        assert_eq!(next, 2);
        drop(ops);
        assert_eq!(Ops::open(dir.path()).waiting(), 2);
    }

    #[test]
    fn a_journal_that_cannot_be_read_is_set_aside_not_written_over() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(LIST), b"not json").unwrap();
        assert_eq!(Ops::count_in(dir.path()), 1, "still warned of at Sign Out");
        let ops = Ops::open(dir.path());
        assert_eq!(ops.waiting(), 0);
        let aside: Vec<_> = dir
            .path()
            .read_dir()
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("unreadable-changes-"))
            .collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(
            std::fs::read(dir.path().join(&aside[0]).join(LIST)).unwrap(),
            b"not json"
        );
    }

    #[test]
    fn many_changes_fold_and_read_back_whole() {
        let dir = tempfile::tempdir().unwrap();
        {
            let ops = Ops::open(dir.path());
            for n in 0..600 {
                let name = format!("file {n}.txt");
                let id = ops.record(Op::delete(
                    file(&format!("FILE::{n}"), ROOT, &name),
                    ROOT,
                    &name,
                ));
                if n % 2 == 0 {
                    ops.finish(id);
                }
            }
        }
        let ops = Ops::open(dir.path());
        assert_eq!(ops.waiting(), 300);
        assert!(ops.pending().iter().all(|(_, o)| {
            let n: u32 = o.change.item().drivewsid["FILE::".len()..].parse().unwrap();
            n % 2 == 1
        }));
    }
}
