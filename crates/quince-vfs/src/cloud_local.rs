//! Changes made in File Explorer's iCloud Drive, sent to Apple: new files and folders, and
//! files saved over. (Deletes and renames come as Windows' own notices, in `cloud.rs`.)
//!
//! What is waiting is the files themselves: Windows keeps each placeholder's "in sync" mark on
//! disk, so a file saved here is out of sync until Apple has it, and a file never sent is no
//! placeholder at all. A scan at start finds whatever changed while Skykeep was closed, and
//! nothing else has to be remembered — no second record that could disagree with the disk.
//!
//! Each file is sent once it has been left alone a moment (a save is several writes), from a
//! copy taken first, so a program still writing can never send half a file. It is marked in
//! sync only if it is still exactly what was sent; otherwise it goes again. A file changed at
//! Apple meanwhile is kept beside it as a conflicted copy, never written over (`writes::send`).
//!
//! A file saved by replacing it (renamed over, ReplaceFileW, Word's dance, deleted and made
//! again) is no placeholder any more: it goes into the Apple file whose name it took, which
//! the delete or rename Windows told of says (crate::vacated, #265).
//!
//! iCloud Photos can't replace a photo from a computer, so a photo saved over goes to iCloud as
//! a new photo and the one under it goes back to iCloud's copy (`save_as_new_photo`).

use crate::cloud::{folder_item, identity_of, placeholder_state, renew_unless_changed};
use crate::failing::Failing;
use crate::vacated::{same_place, stamp, Left, Rename, Stamp, Vacated};
use crate::writes::{send, stays_local, SETTLE};
use crate::Remote;
use quince_core::drive::DriveItem;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Storage::CloudFilters::*;

/// The files Explorer and Windows keep for themselves in every folder, never sent: left "syncing"
/// for ever if they stay unmarked (Nextcloud #10995), so they are marked in sync where they are.
fn windows_own(name: &str) -> bool {
    name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db")
}

/// Never sent, never marked: editors' scratch files and Office's "~$" owner files
/// (`writes::stays_local`).
pub(crate) fn scratch(name: &str) -> bool {
    stays_local(name)
}

/// Watch `root` and send what changes there, until `stop` is set. Starts with a scan.
pub fn watch(
    root: PathBuf,
    remote: Arc<dyn Remote>,
    staging: PathBuf,
    rt: tokio::runtime::Handle,
    stop: Arc<std::sync::atomic::AtomicBool>,
    add_only: bool,
    vacated: Arc<Vacated>,
) -> Option<std::thread::JoinHandle<()>> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
    // Whatever changed while Skykeep was closed, looked for behind the start: walked before it
    // returned, a large Drive held the folder from being up — and Settings showed it off —
    // for as long as the walk took (#45). Changes from now on are heard meanwhile (`listen`).
    let found = tx.clone();
    let scanned = root.clone();
    let known = (!add_only).then(|| Arc::clone(&vacated));
    let _ = std::thread::Builder::new()
        .name("quince:cloud-scan".into())
        .spawn(move || {
            for path in scan(&scanned, known.as_deref()) {
                let _ = found.send(path);
            }
        });
    rt.spawn(settle_and_send(
        rx,
        Arc::clone(&remote),
        staging,
        add_only,
        vacated,
    ));
    let watched = root.clone();
    std::thread::Builder::new()
        .name("quince:cloud-watch".into())
        .spawn(move || listen(&watched, &tx, &stop))
        .ok()
}

/// Every file and folder under `root` that is not in sync, without opening a folder never
/// listed (that would fetch it) or reading any file.
///
/// At the start (`known`), each file in sync with all its bytes here is also remembered as that
/// version (`Vacated::read_unless_known`): what a program that read it before Skykeep started
/// has, so that program's next save goes over it, in place. Windows tells of no read of a file
/// whose bytes are here, and a save that puts a new file in its place (renamed over it,
/// ReplaceFileW, moved in) takes the placeholder, and what it stood for, with no word either:
/// after every restart such a save of a file opened before it made a conflicted copy (#265).
fn scan(root: &Path, known: Option<&Vacated>) -> Vec<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            let state = placeholder_state(&path);
            let pending = match &state {
                None => true,
                Some((state, _)) => *state != CF_IN_SYNC_STATE_IN_SYNC,
            };
            if pending {
                out.push(path.clone());
            }
            if let (Some(known), Some((CF_IN_SYNC_STATE_IN_SYNC, Some(identity)))) = (known, &state)
            {
                if !meta.is_dir() && meta.file_attributes() & NOT_ALL_HERE == 0 {
                    if let Ok(item) = serde_json::from_slice::<DriveItem>(identity) {
                        known.read_unless_known(&path, &item);
                    }
                }
            }
            // A folder placeholder still to be listed (recall on open) is all Apple's: nothing
            // of ours can be in it.
            const RECALL_ON_OPEN: u32 = 0x0004_0000;
            if meta.is_dir() && meta.file_attributes() & RECALL_ON_OPEN == 0 {
                dirs.push(path);
            }
        }
    }
    out
}

/// Files that stay on this computer as they are: put where Apple takes none, or refused for
/// good. Never on their way, so nothing waits for them.
static STAYS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
    std::sync::LazyLock::new(std::sync::Mutex::default);

fn stays(path: &Path, on: bool) {
    let mut stays = STAYS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if on {
        stays.insert(path.to_path_buf());
    } else {
        stays.remove(path);
    }
}

/// How many files under `root` are not at Apple yet, or were saved since. `on_the_way`: only
/// those that will go, what an update waits for; else also those that never will, which leaving
/// the account would lose.
#[must_use]
pub fn unsent(root: &Path, on_the_way: bool) -> usize {
    let staying = if on_the_way {
        STAYS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    } else {
        std::collections::HashSet::new()
    };
    scan(root, None)
        .iter()
        .filter(|p| {
            !p.is_dir()
                && !staying.contains(*p)
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !scratch(n) && !windows_own(n))
        })
        .count()
}

/// Windows' change notices for everything under `root`, as paths, until `stop`.
fn listen(
    root: &Path,
    tx: &tokio::sync::mpsc::UnboundedSender<PathBuf>,
    stop: &std::sync::atomic::AtomicBool,
) {
    use windows::Win32::Storage::FileSystem::*;
    // SAFETY: a path string alive for the call; the handle is closed when this returns.
    let Ok(dir) = (unsafe {
        CreateFileW(
            &crate::cloud::long_path(root),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }) else {
        crate::note_about(
            "watching the folder for changes failed",
            &root.display().to_string(),
        );
        return;
    };
    let _close = crate::cloud::Handle(dir);
    let mut buf = vec![0u32; 16 * 1024];
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let mut got = 0u32;
        // SAFETY: the buffer is ours and as long as said; the call waits for changes.
        let read = unsafe {
            ReadDirectoryChangesW(
                dir,
                buf.as_mut_ptr().cast(),
                (buf.len() * 4) as u32,
                true,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_ATTRIBUTES,
                Some(&mut got),
                None,
                None,
            )
        };
        if read.is_err() {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
            continue;
        }
        if got == 0 {
            // More changed than fit: everything is looked at again.
            for path in scan(root, None) {
                let _ = tx.send(path);
            }
            continue;
        }
        let bytes = buf.as_ptr().cast::<u8>();
        let mut at = 0usize;
        loop {
            // SAFETY: Windows wrote a chain of FILE_NOTIFY_INFORMATION within `got` bytes.
            let info = unsafe { &*bytes.add(at).cast::<FILE_NOTIFY_INFORMATION>() };
            let len = info.FileNameLength as usize / 2;
            // SAFETY: the name follows the header, `len` UTF-16 units long.
            let name = unsafe { std::slice::from_raw_parts(info.FileName.as_ptr(), len) };
            let path = root.join(String::from_utf16_lossy(name));
            if info.Action != FILE_ACTION_REMOVED && info.Action != FILE_ACTION_RENAMED_OLD_NAME {
                // A folder of ours renamed or moved: Windows names it alone, and what was
                // waiting in it was known by the old path, now gone. A file saved a moment
                // before stayed unsent until Skykeep started again.
                if (info.Action == FILE_ACTION_RENAMED_NEW_NAME || info.Action == FILE_ACTION_ADDED)
                    && path.is_dir()
                    && placeholder_state(&path).is_some()
                {
                    for within in scan(&path, None) {
                        let _ = tx.send(within);
                    }
                }
                let _ = tx.send(path);
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            at += info.NextEntryOffset as usize;
        }
    }
}

/// Each path sent once nothing has touched it for SETTLE, one at a time, tried again later if
/// Apple could not take it.
async fn settle_and_send(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<PathBuf>,
    remote: Arc<dyn Remote>,
    staging: PathBuf,
    add_only: bool,
    vacated: Arc<Vacated>,
) {
    let mut touched: HashMap<PathBuf, Instant> = HashMap::new();
    let mut failing = Failing::default();
    loop {
        // Woken when the first path waiting is due, and not at all while none waits: a tick
        // every half second woke Skykeep twice a second for as long as it ran, the Drive folder
        // idle or not.
        let due_at = touched.values().min().map(|&at| at + SETTLE);
        let next = async {
            match due_at {
                Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            got = rx.recv() => match got {
                Some(path) => {
                    // Saved again: new work the person waits on, so it goes after the usual
                    // settle and a failure starts its waits over.
                    failing.forget(&path);
                    touched.insert(path, Instant::now());
                }
                None => return,
            },
            () = next => {
                let due: Vec<PathBuf> = touched
                    .iter()
                    .filter(|(_, at)| at.elapsed() >= SETTLE)
                    .map(|(p, _)| p.clone())
                    .collect();
                for path in due {
                    touched.remove(&path);
                    let within = Again::default();
                    stays(&path, false);
                    let went =
                        sync_path(remote.as_ref(), &staging, &path, add_only, &vacated, &within)
                            .await;
                    for left in within
                        .into_inner()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                    {
                        touched.entry(left).or_insert_with(Instant::now);
                    }
                    if let Err(e) = &went {
                        crate::note_about(&format!("sending a saved file: {e}"), &path.display().to_string());
                        if e.settled {
                            stays(&path, true);
                        }
                    }
                    note_held(&path, matches!(went, Ok(Went::Held)));
                    let again = again_at(&went, Instant::now(), &path, &mut failing);
                    // Become the conflicted copy it was sent as, and saved again since: that save
                    // goes from the copy's name.
                    let path = match &went {
                        Ok(Went::BecameCopy(here)) => here.clone(),
                        _ => path,
                    };
                    if let Some(at) = again {
                        // A save noticed meanwhile keeps its own, nearer, time.
                        let at = touched.get(&path).map_or(at, |&noticed| noticed.min(at));
                        touched.insert(path, at);
                    }
                }
            }
        }
    }
}

/// When a path goes again after a send, if it does: a save made while it went goes after the
/// usual settle, as any save does (it waited the 25 seconds meant for Apple being unable to
/// take a file, so a save typed during an upload reached iCloud half a minute late). Apple
/// unable to take it: after the wait its tries in a row at `path` have earned, 25 seconds
/// doubling to an hour (`Failing`); the file itself stays as it is. A conflicted copy the file
/// has still to become, while a program holds it: every `HELD`, sending nothing. Apple's last
/// word on these bytes: not again — the file written again comes back through the watcher and
/// goes afresh. Anything but a failure starts `path`'s waits over.
fn again_at(
    went: &Result<Went, crate::Failed>,
    now: Instant,
    path: &Path,
    failing: &mut Failing,
) -> Option<Instant> {
    if let Err(e) = went {
        if !e.settled {
            return Some(now + failing.failed(path));
        }
    }
    failing.forget(path);
    match went {
        Ok(Went::Done) | Err(_) => None,
        Ok(Went::ChangedMeanwhile | Went::BecameCopy(_)) => Some(now),
        Ok(Went::Held) => Some(now + HELD),
        Ok(Went::AwaitsSave) => Some(now + SETTLE),
    }
}

/// What sending a path came to.
#[derive(Debug, PartialEq, Eq)]
enum Went {
    /// Sent, or nothing to send.
    Done,
    /// Sent, and saved again while it went: the newer save is still to go.
    ChangedMeanwhile,
    /// Made the conflicted copy it was sent as, now at this path, and saved again since it went:
    /// that save is still to go, into the copy.
    BecameCopy(PathBuf),
    /// Sent as a conflicted copy, and open in a program that lets no one change the file (Word):
    /// it becomes that copy once the program lets go of it (`become_copy`).
    Held,
    /// Renamed away by a save that is still going into its Apple file (`Vacated::awaits_save`),
    /// or renamed in sync with its rename still on its way to Apple (`renamed_only`): looked at
    /// again once that has settled.
    AwaitsSave,
}

/// How often a file a program holds is looked at again, to finish what it was waiting for.
const HELD: std::time::Duration = std::time::Duration::from_secs(10);

/// The files waiting on a program to let go of them (`Went::Held`), for Settings to say so: it
/// was looked at again every 10 seconds with nothing shown, and a document left open in Word
/// sat unsent with no word of why.
static HELD_NOW: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// `path` held by a program after its last try, or not.
fn note_held(path: &Path, held: bool) {
    let mut now = HELD_NOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if held {
        now.insert(path.to_path_buf());
    } else {
        now.remove(path);
    }
}

/// How many files are waiting on a program to let go of them.
#[must_use]
pub fn held_by_programs() -> u32 {
    let now = HELD_NOW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    u32::try_from(now.len()).unwrap_or(u32::MAX)
}

/// What was in a folder just made at Apple and is still to go, each looked at on its own next.
type Again = std::sync::Mutex<Vec<PathBuf>>;

fn later(again: &Again, path: PathBuf) {
    again
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(path);
}

/// One path made Apple's: a new folder made there, a new or saved file sent. What is in a new
/// folder goes with it; anything of it not done is left in `again`.
async fn sync_path(
    remote: &dyn Remote,
    staging: &Path,
    path: &Path,
    add_only: bool,
    vacated: &Vacated,
    again: &Again,
) -> Result<Went, crate::Failed> {
    let Some(name) = path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
    else {
        return Ok(Went::Done);
    };
    if scratch(&name) {
        return Ok(Went::Done);
    }
    if !path.exists() {
        // Gone: a conflicted copy it still owed is its own file at Apple, and nothing made at
        // this name later is taken for it.
        Owed::settled(staging, path);
        return Ok(Went::Done);
    }
    let state = placeholder_state(path);
    if windows_own(&name) {
        if state.is_none() {
            let _ = convert(path, None);
        }
        return Ok(Went::Done);
    }
    let Some(parent) = path.parent() else {
        return Ok(Went::Done);
    };
    let folder = match folder_item(parent) {
        Some(f) => f,
        // Its folder isn't at Apple yet: it is sent with that folder's contents once it is.
        None => return Ok(Went::Done),
    };
    if path.is_dir() {
        if state.is_some() {
            // A folder of ours whose own attributes changed: kept or freed, with what is in it.
            let _ = mark_in_sync(path);
            keep_or_free(path).await;
            return Ok(Went::Done);
        }
        if add_only {
            // Photos has no folders to make: it stays here, marked so it never shows waiting.
            let _ = convert(path, None);
            return Ok(Went::Done);
        }
        let made = remote.mkdir(&folder, &name).await?;
        convert(path, Some(&made)).map_err(|e| e.to_string())?;
        // What was copied in with it.
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            let within = entry.path();
            // Each on its own, and what isn't done yet goes again by itself. One that failed used
            // to end the folder's whole send, and the folder, made by then, was not looked into
            // again: the rest sat unsent until Skykeep started anew.
            let went = Box::pin(sync_path(
                remote, staging, &within, add_only, vacated, again,
            ))
            .await;
            match went {
                Ok(Went::Done) => {}
                Err(e) if e.settled => {
                    stays(&within, true);
                    crate::note_about(
                        &format!("sending a file in a new folder: {e}"),
                        &within.display().to_string(),
                    );
                }
                Ok(Went::BecameCopy(here)) => later(again, here),
                Ok(_) | Err(_) => later(again, within),
            }
        }
        return Ok(Went::Done);
    }
    if !add_only {
        if let Some(owed) = Owed::find(staging, path) {
            return become_copy(remote, staging, path, owed, vacated).await;
        }
    }
    let edited_here = matches!(&state, Some((st, _)) if *st != CF_IN_SYNC_STATE_IN_SYNC);
    if add_only && edited_here {
        return save_as_new_photo(remote, staging, path, &name, &folder)
            .await
            .map(|()| Went::Done);
    }
    // The library may be busy: waited for off the runtime's own turn, where a wait panics.
    if add_only && state.is_none() && !tokio::task::block_in_place(|| remote.accepts(&folder)) {
        // Photos: a view (Favorites, Videos) is no place to add a photo. Left as it is.
        stays(path, true);
        return Ok(Went::Done);
    }
    // Not a placeholder, at a path a placeholder left a moment ago: a save that replaced the
    // file. It goes into the Apple file that left (its version then is the base, so a change
    // made elsewhere since still makes a conflicted copy), never beside it by its name.
    let claimed = match &state {
        None if !add_only => vacated.take(path, Instant::now()),
        _ => None,
    };
    if let Some((s, _)) = &state {
        let awaits = *s != CF_IN_SYNC_STATE_IN_SYNC
            && identity_of(path).is_some_and(|i| {
                vacated.awaits_save(&i.drivewsid, path, Instant::now(), Path::exists)
            });
        if awaits {
            return Ok(Went::AwaitsSave);
        }
    }
    if let Some((s, _)) = &state {
        if let Some(went) = renamed_only(path, *s == CF_IN_SYNC_STATE_IN_SYNC, vacated) {
            return Ok(went);
        }
    }
    let base = match &state {
        Some((s, _)) if *s == CF_IN_SYNC_STATE_IN_SYNC => {
            // In sync: only "Free up space" or "Always keep on this device" can have changed.
            keep_or_free(path).await;
            return Ok(Went::Done);
        }
        // Written in place: over the version the program had (`Vacated::as_read`), never one a
        // refresh brought since that no program read here: the placeholder renewed to another
        // device's save and written over from the bytes read before went over that save.
        Some(_) => identity_of(path).map(|i| vacated.as_read(path, &i)),
        None => match &claimed {
            Some(c) => Some(c.item.clone()),
            None if !add_only => read_here(remote, &folder, path, &name, vacated).await?,
            None => None,
        },
    };
    let sending = async {
        if let Some(c) = &claimed {
            keep_moved_whole(c).await?;
        }
        // A copy to send from, so bytes still being written never reach Apple half done.
        let before = stamp(path).ok_or("the file went away")?;
        let dir = staging.join(format!("{}-{}", std::process::id(), stamp_key(&before)));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let staged = dir.join(&name);
        std::fs::copy(path, &staged).map_err(|e| e.to_string())?;
        let sent = if add_only {
            // Only ever an addition: never a replacement of a photo found under the same name.
            remote
                .upload(&folder, &staged)
                .await
                .map(|item| crate::writes::Sent {
                    item,
                    conflicted: false,
                })
        } else {
            send(remote, &folder, &staged, base.as_ref(), base.as_ref()).await
        };
        let _ = std::fs::remove_dir_all(&dir);
        Ok::<_, crate::Failed>((sent?, before))
    };
    let result = sending.await;
    let (sent, before) = match result {
        Ok(done) => done,
        Err(e) => {
            // Not sent: the Apple file it replaces is still its, for the next try.
            if let Some(c) = claimed {
                vacated.put_back(path, c, Instant::now());
            }
            return Err(e);
        }
    };
    if !add_only {
        // A refresh from a listing behind this send never takes the file back past it.
        vacated.written.sent(&sent.item, &[base.as_ref()]);
    }
    if let Some(c) = &claimed {
        let_go_of_moved(remote, staging, c, add_only, vacated).await;
    }
    if sent.conflicted {
        // Apple's file had changed elsewhere: ours went beside it as a conflicted copy, and the
        // file here is that copy from now on, whatever happens next (`become_copy`).
        let owed = Owed {
            item: sent.item,
            sent: before,
        };
        owed.write_down(staging, path);
        return Box::pin(become_copy(remote, staging, path, owed, vacated)).await;
    }
    if stamp(path) != Some(before) {
        // Changed while it was being sent: it goes again, as it is now — over the version just
        // sent, which is ours. Left naming the version before it, the next send found Apple's
        // file "changed elsewhere" (it was this send) and put a conflicted copy beside it: an
        // app saving every few seconds (Obsidian, #169) made a new copy each time a save landed
        // during an upload. So the file now names what was sent, and goes again once it settles.
        if !add_only {
            remember_sent(path, &sent.item, state.is_some()).map_err(|e| e.to_string())?;
            vacated.read(path, &sent.item);
        }
        return Ok(Went::ChangedMeanwhile);
    }
    // A placeholder already (written in place, or one a save renamed here) has its identity
    // moved to what was sent: converting a placeholder fails.
    if state.is_some() {
        update(path, &sent.item).map_err(|e| e.to_string())?;
    } else {
        convert(path, Some(&sent.item)).map_err(|e| e.to_string())?;
    }
    if !add_only {
        // The bytes here are this version now: a save replacing the file next goes over it.
        vacated.read(path, &sent.item);
    }
    Ok(Went::Done)
}

/// A placeholder renamed here while in sync, its bytes untouched since (`Vacated::renaming`):
/// the rename goes to Apple as a rename (`cloud::renamed`), and never its bytes. Windows marks
/// a renamed placeholder out of sync; sent, its bytes went over the version before the rename,
/// which the rename had moved on, and Apple refusing them made a conflicted copy of a file only
/// renamed (#711). It waits for the rename to land, then stands for Apple's file as the rename
/// left it, in sync again, and the version a program here read is that one: the bytes are the
/// same. `None` for any other file, and for one changed since it was renamed: that goes as any
/// change does. One still in sync (`in_sync`) has nothing to wait for.
fn renamed_only(path: &Path, in_sync: bool, vacated: &Vacated) -> Option<Went> {
    let item = identity_of(path)?;
    let now = stamp(path)?;
    match vacated.rename_of(&item.drivewsid, now, Instant::now())? {
        Rename::Going if in_sync => None,
        Rename::Going => Some(Went::AwaitsSave),
        Rename::Landed(landed) => {
            match crate::cloud::settle_rename(path, &landed, || stamp(path) == Some(now)) {
                Ok(true) => {
                    vacated.rename_settled(&item.drivewsid, Instant::now());
                    vacated.read(path, &landed);
                    Some(Went::Done)
                }
                // Changed this moment: its bytes go, as any change.
                Ok(false) => {
                    vacated.rename_settled(&item.drivewsid, Instant::now());
                    None
                }
                // Not to be opened just now: looked at again shortly.
                Err(_) => Some(Went::AwaitsSave),
            }
        }
    }
}

/// A conflicted copy sent from a file here, which that file has still to become: Apple's id and
/// name for it, and the file's stamp when it went. Written down in `staging` (by the file's
/// path) before anything else is done, so a step that has to wait — Word holding the file,
/// which lets no one rename it while it is open — or a restart never loses it.
///
/// Lost, the file went on naming Apple's version it was read at, so every next look found that
/// changed elsewhere again and sent the file as one more conflicted copy: ten copies of one
/// Word document at once (#497), one each time the file changed during a send, or every 25
/// seconds while Word held it.
#[derive(serde::Serialize, serde::Deserialize)]
struct Owed {
    item: DriveItem,
    sent: Stamp,
}

impl Owed {
    /// Where the copy owed by the file at `path` is written down: Windows names ignore case.
    fn receipt(staging: &Path, path: &Path) -> PathBuf {
        let lower = PathBuf::from(path.to_string_lossy().to_lowercase());
        staging.join(format!("copy-{:016x}", key_of(&lower)))
    }

    fn find(staging: &Path, path: &Path) -> Option<Owed> {
        let bytes = std::fs::read(Self::receipt(staging, path)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn write_down(&self, staging: &Path, path: &Path) {
        let written = std::fs::create_dir_all(staging)
            .and_then(|()| {
                serde_json::to_vec(self)
                    .map_err(std::io::Error::other)
                    .and_then(|b| std::fs::write(Self::receipt(staging, path), b))
            })
            .map_err(|e| e.to_string());
        if let Err(e) = written {
            // Still made the copy now, if nothing has to wait.
            crate::note_about(
                &format!("writing down a conflicted copy: {e}"),
                &path.display().to_string(),
            );
        }
    }

    fn settled(staging: &Path, path: &Path) {
        let _ = std::fs::remove_file(Self::receipt(staging, path));
    }
}

/// The file at `path` made the conflicted copy it was sent as: Apple's id for the copy first,
/// then the copy's name (Apple's file comes down at the old name with the next listing). Its
/// identity goes first so the rename is the copy's own: never taken for a rename of Apple's
/// file, nor its old name for a save going into it. Unchanged since it went, it is in sync;
/// saved again since, that save goes next, into the copy — never into Apple's file, and never
/// as another copy. Held open by a program that lets no one change it (Word), it is
/// tried again shortly, sending nothing meanwhile.
async fn become_copy(
    remote: &dyn Remote,
    staging: &Path,
    path: &Path,
    owed: Owed,
    vacated: &Vacated,
) -> Result<Went, crate::Failed> {
    let copy = &owed.item;
    let state = placeholder_state(path);
    let ours = identity_of(path).is_some_and(|i| i.drivewsid == copy.drivewsid);
    if matches!(&state, Some((s, _)) if *s == CF_IN_SYNC_STATE_IN_SYNC) && !ours {
        // Another file in sync at the name (Apple's, come down since the copy was made): the
        // copy is a file of its own already, and this one is looked at as any other.
        Owed::settled(staging, path);
        return Box::pin(sync_path(
            remote,
            staging,
            path,
            false,
            vacated,
            &Again::default(),
        ))
        .await;
    }
    if state.is_none() {
        // A save that replaced the file while the copy waited (Word's dance): it is the copy's
        // next version, and the Apple file its placeholder stood for is left as it is — never
        // deleted or renamed for the delete or rename that save made.
        let _ = vacated.take(path, Instant::now());
    }
    if !ours && remember_sent(path, copy, state.is_some()).is_err() {
        return Ok(Went::Held);
    }
    let here = path.with_file_name(copy.display_name());
    if !same_place(path, &here) && std::fs::rename(path, &here).is_err() {
        return Ok(Went::Held);
    }
    Owed::settled(staging, path);
    if stamp(&here) == Some(owed.sent) {
        update(&here, copy).map_err(|e| e.to_string())?;
        vacated.read(&here, copy);
        return Ok(Went::Done);
    }
    Ok(Went::BecameCopy(here))
}

/// The Apple file a plain file at `path` is the next version of, when no delete or rename was
/// told of: the one last read here (`Vacated::read`), so long as Apple's file of that id is
/// still in this folder under this name. Renamed or moved elsewhere since, it is another file
/// now, never written over; gone, the new file is new (`send` finds nothing to replace).
async fn read_here(
    remote: &dyn Remote,
    folder: &DriveItem,
    path: &Path,
    name: &str,
    vacated: &Vacated,
) -> Result<Option<DriveItem>, String> {
    let Some(read) = vacated.last_read(path) else {
        return Ok(None);
    };
    let now = remote.list(&folder.drivewsid).await?;
    Ok(now
        .iter()
        .find(|i| i.drivewsid == read.id && crate::writes::same_name(i, name))
        .map(|i| read.of(i)))
}

/// Whether the placeholder a replacing save renamed away still stands for the Apple file the
/// save goes into: where it went (`Left::moved_to`), if it is still there as that file.
fn moved_still_claims(left: &Left) -> Option<&Path> {
    let moved = left.moved_to.as_deref()?;
    identity_of(moved)
        .is_some_and(|i| i.drivewsid == left.item.drivewsid)
        .then_some(moved)
}

/// The placeholder a replacing save renamed away (Word's ~WRL copy, a backup kept beside the
/// save) brought here whole before the save goes over the Apple file it stands for: its bytes
/// are that file's version before the save, which Apple no longer serves once it has gone.
async fn keep_moved_whole(left: &Left) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    let Some(moved) = moved_still_claims(left) else {
        return Ok(());
    };
    let whole = std::fs::metadata(moved).is_ok_and(|m| m.file_attributes() & NOT_ALL_HERE == 0);
    if whole {
        return Ok(());
    }
    let file = moved.to_path_buf();
    // Fetched through Skykeep's own requests: waited on off the runtime's threads (keep_or_free).
    match tokio::task::spawn_blocking(move || hydrate(&file)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!("keeping the copy a save set aside: {e}")),
        Err(e) => Err(e.to_string()),
    }
}

/// Once a save has gone into the Apple file, the placeholder it renamed away no longer stands
/// for that file: two files here never stand for one at Apple. It becomes a plain file, and goes
/// to Apple as a file of its own (a scratch copy, never sent, just stays here). Nothing at Apple
/// is deleted or renamed for it.
async fn let_go_of_moved(
    remote: &dyn Remote,
    staging: &Path,
    left: &Left,
    add_only: bool,
    vacated: &Vacated,
) {
    let Some(moved) = moved_still_claims(left) else {
        return;
    };
    let said = moved.display().to_string();
    if let Err(e) = revert(moved) {
        // Left standing for the Apple file: deleting it later deletes nothing at Apple while
        // the saved file stands for it (cloud::held_elsewhere).
        crate::note_about(
            &format!("letting go of a copy a save set aside: {e}"),
            &said,
        );
        return;
    }
    if let Err(e) = Box::pin(sync_path(
        remote,
        staging,
        moved,
        add_only,
        vacated,
        &Again::default(),
    ))
    .await
    {
        crate::note_about(&format!("sending a copy a save set aside: {e}"), &said);
    }
}

/// A photo saved over here (edited in Paint, say): sent to iCloud as a new photo, and the one
/// it was saved over put back to iCloud's own copy. iCloud has no way to replace a photo from a
/// computer (Apple's iCloud for Windows keeps such an edit on the PC only and tells people to
/// upload it as a new photo); this does that for them, and loses neither.
///
/// Sent once per save: a receipt in `staging` (the save's own stamp) stops a second upload when
/// putting the original back has to wait, for a program still holding the file or a restart. A
/// save made meanwhile is never thrown away: the original goes back only if the file is still
/// exactly what was sent, checked while it is held alone; otherwise the newer save goes too.
async fn save_as_new_photo(
    remote: &dyn Remote,
    staging: &Path,
    path: &Path,
    name: &str,
    folder: &DriveItem,
) -> Result<(), crate::Failed> {
    let Some(original) = identity_of(path) else {
        return Ok(());
    };
    let before = stamp(path).ok_or("the file went away")?;
    let receipt = staging.join(format!("sent-{:016x}-{}", key_of(path), stamp_key(&before)));
    if !receipt.exists() {
        let dir = staging.join(format!("{}-{}", std::process::id(), stamp_key(&before)));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let staged = dir.join(name);
        let copied = std::fs::copy(path, &staged).map_err(|e| e.to_string());
        let sent = match copied {
            Ok(_) => remote.upload(folder, &staged).await.map(|_| ()),
            Err(e) => Err(e.into()),
        };
        let _ = std::fs::remove_dir_all(&dir);
        sent?;
        std::fs::write(&receipt, b"").map_err(|e| e.to_string())?;
    }
    let back = renew_unless_changed(path, &original, || stamp(path) == Some(before))
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&receipt);
    if back {
        Ok(())
    } else {
        Err("saved again while sending; sending the newer one".into())
    }
}

/// A short name for a path, for the receipts above: FNV-1a, the same in every version of
/// Skykeep, so a receipt left before an update is still found after it.
fn key_of(path: &Path) -> u64 {
    path.as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        })
}

fn stamp_key(s: &Stamp) -> String {
    format!("{:x}{:x}", s.0, s.1)
}

fn open_for_update(path: &Path) -> windows::core::Result<crate::cloud::Handle> {
    use windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS;
    use windows::Win32::Storage::FileSystem::*;
    // SAFETY: a path string alive for the call.
    unsafe {
        CreateFileW(
            &crate::cloud::long_path(path),
            (FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES).0 | GENERIC_ACCESS_RIGHTS(0x4000_0000).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map(crate::cloud::Handle)
}

/// A file or folder of ours from now on: a placeholder for `item`, in sync (`None`: one that
/// stays here, marked in sync so Explorer never shows it waiting).
fn convert(path: &Path, item: Option<&DriveItem>) -> windows::core::Result<()> {
    let handle = open_for_update(path)?;
    let identity = item
        .map(|i| serde_json::to_vec(i).unwrap_or_default())
        .unwrap_or_default();
    // SAFETY: the identity is alive for the call; the handle is ours.
    unsafe {
        CfConvertToPlaceholder(
            handle.0,
            (!identity.is_empty()).then(|| identity.as_ptr().cast()),
            identity.len() as u32,
            CF_CONVERT_FLAG_MARK_IN_SYNC,
            None,
            None,
        )
    }
}

/// `path` named as `item` (the version just sent from it) but left waiting, not in sync: it
/// changed again while that version went, so it goes again — over `item`, which is ours.
/// A file new to the folder becomes a placeholder here; one already one has its identity moved.
fn remember_sent(path: &Path, item: &DriveItem, placeholder: bool) -> windows::core::Result<()> {
    let handle = open_for_update(path)?;
    let identity = serde_json::to_vec(item).unwrap_or_default();
    // SAFETY: as in convert.
    unsafe {
        if placeholder {
            CfUpdatePlaceholder(
                handle.0,
                None,
                Some(identity.as_ptr().cast()),
                identity.len() as u32,
                None,
                CF_UPDATE_FLAG_CLEAR_IN_SYNC,
                None,
                None,
            )
        } else {
            CfConvertToPlaceholder(
                handle.0,
                Some(identity.as_ptr().cast()),
                identity.len() as u32,
                CF_CONVERT_FLAG_NONE,
                None,
                None,
            )
        }
    }
}

/// A placeholder now standing for `item` (its new version at Apple), in sync.
fn update(path: &Path, item: &DriveItem) -> windows::core::Result<()> {
    let handle = open_for_update(path)?;
    let identity = serde_json::to_vec(item).unwrap_or_default();
    // SAFETY: as in convert.
    unsafe {
        CfUpdatePlaceholder(
            handle.0,
            None,
            Some(identity.as_ptr().cast()),
            identity.len() as u32,
            None,
            CF_UPDATE_FLAG_MARK_IN_SYNC,
            None,
            None,
        )
    }
}

fn mark_in_sync(path: &Path) -> windows::core::Result<()> {
    let handle = open_for_update(path)?;
    // SAFETY: our handle.
    unsafe {
        CfSetInSyncState(
            handle.0,
            CF_IN_SYNC_STATE_IN_SYNC,
            CF_SET_IN_SYNC_FLAG_NONE,
            None,
        )
    }
}

/// A placeholder made a plain file again, its bytes kept (it must be whole).
fn revert(path: &Path) -> windows::core::Result<()> {
    let handle = open_for_update(path)?;
    // SAFETY: our handle.
    unsafe { CfRevertPlaceholder(handle.0, CF_REVERT_FLAG_NONE, None) }
}

const PINNED: u32 = 0x0008_0000;
const UNPINNED: u32 = 0x0010_0000;
const NOT_ALL_HERE: u32 = 0x0040_0000; // FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS

/// "Always keep on this device" (pinned): every byte fetched now and kept. "Free up space"
/// (unpinned): the bytes let go, the file still listed and in iCloud. Windows only marks the
/// file; doing it is ours (Microsoft's hydration-policy notes). A folder's choice is its files'
/// too, for the folders already listed in it; a file of a pinned folder made later is pinned
/// by Windows itself.
async fn keep_or_free(path: &Path) {
    use std::os::windows::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    let attrs = meta.file_attributes();
    if meta.is_dir() {
        if attrs & (PINNED | UNPINNED) == 0 {
            return;
        }
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            let child = entry.path();
            if entry
                .metadata()
                .is_ok_and(|m| !m.is_dir() || m.file_attributes() & 0x0004_0000 == 0)
            {
                Box::pin(keep_or_free(&child)).await;
            }
        }
        return;
    }
    let here = attrs & NOT_ALL_HERE == 0;
    if attrs & PINNED != 0 && !here {
        let file = path.to_path_buf();
        // Fetched through Skykeep's own requests: waited on off the runtime's threads, which
        // answer them.
        let fetched = tokio::task::spawn_blocking(move || hydrate(&file)).await;
        if let Ok(Err(e)) = fetched {
            crate::note_about(
                &format!("keeping a file on this device: {e}"),
                &path.display().to_string(),
            );
        }
    } else if attrs & UNPINNED != 0 && here && !crate::room::give_back(path) {
        // Open in a program now: freed once it is closed and touched again.
        crate::note_about(
            "freeing a file\u{2019}s space: it is open in a program",
            &path.display().to_string(),
        );
    }
}

pub(crate) fn hydrate(path: &Path) -> windows::core::Result<()> {
    let handle = crate::cloud::open_attributes(path)?;
    // SAFETY: our handle; the whole file (length -1).
    unsafe { CfHydratePlaceholder(handle.0, 0, -1, CF_HYDRATE_FLAG_NONE, None) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save made while the last one went goes after the usual settle, whether or not the
    /// watcher reports it again; a send Apple could not take waits 25 seconds, longer each time
    /// in a row, and from 25 seconds again once it went; Apple's last word is not tried again.
    #[test]
    fn a_save_made_while_sending_goes_after_the_usual_settle() {
        let now = Instant::now();
        let path = Path::new(r"C:\iCloud Drive\film.mov");
        let mut failing = Failing::default();
        let mut again = |went| again_at(&went, now, path, &mut failing);
        assert_eq!(again(Ok(Went::ChangedMeanwhile)), Some(now));
        assert_eq!(again(Ok(Went::Done)), None);
        assert_eq!(again(Ok(Went::Held)), Some(now + HELD));
        assert_eq!(
            again(Ok(Went::BecameCopy(PathBuf::from("copy")))),
            Some(now)
        );
        let secs = std::time::Duration::from_secs;
        assert_eq!(again(Err("Apple busy".into())), Some(now + secs(25)));
        assert_eq!(again(Err("Apple busy".into())), Some(now + secs(50)));
        assert!(again(Err("Apple busy".into())) >= Some(now + secs(100)));
        assert_eq!(again(Ok(Went::Done)), None);
        assert_eq!(again(Err("Apple busy".into())), Some(now + secs(25)));
        assert_eq!(again(Err(crate::Failed::settled("refused"))), None);
    }
}
