//! A file's own bytes written through the folder, as programs write them: a new file, an
//! append, an editor's save (a temporary file renamed over the old), a file changed on
//! another device meanwhile, a scratch file, and a restart before the send. Each checked
//! against what Apple ends up holding. Skipped where FUSE is not available.
#![cfg(target_os = "linux")]

use quince_core::drive::DriveItem;
use quince_vfs::{fuse, Cache, Fut, Remote, Store, ROOT};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct World {
    folders: Mutex<HashMap<String, Vec<DriveItem>>>,
    bytes: Mutex<HashMap<String, Vec<u8>>>,
    uploads: Mutex<Vec<String>>,
    /// Files whose contents were written in place, by id.
    replaced: Mutex<Vec<String>>,
    /// Apple refusing every change, as when it is down.
    refuse: Mutex<bool>,
    /// Apple turning every file down for good (a photo it can't take, a name it won't).
    refuse_for_good: Mutex<bool>,
    /// How long each step at "Apple" takes: slow, as on a real connection.
    slow: Mutex<Duration>,
    deleted: Mutex<Vec<String>>,
    next: Mutex<u32>,
}

impl World {
    fn file(&self, folder: &str, name: &str, bytes: &[u8]) -> DriveItem {
        let mut n = self.next.lock().unwrap();
        *n += 1;
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_string())),
            _ => (name.to_string(), None),
        };
        let item = DriveItem {
            drivewsid: format!("FILE::z::{n}"),
            parent_id: Some(folder.into()),
            name: stem,
            extension: ext,
            kind: "FILE".into(),
            size: Some(bytes.len() as i64),
            child_count: None,
            created_at: Some(1_700_000_000),
            modified_at: Some(1_700_000_000 + i64::from(*n)),
            etag: Some(format!("v{n}")),
            share: None,
        };
        self.bytes
            .lock()
            .unwrap()
            .insert(item.drivewsid.clone(), bytes.to_vec());
        self.folders
            .lock()
            .unwrap()
            .entry(folder.into())
            .or_default()
            .push(item.clone());
        item
    }
    fn names(&self, folder: &str) -> Vec<String> {
        let mut n: Vec<String> = self
            .folders
            .lock()
            .unwrap()
            .get(folder)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(DriveItem::display_name)
            .collect();
        n.sort();
        n
    }
    fn bytes_of(&self, folder: &str, name: &str) -> Option<Vec<u8>> {
        let f = self.folders.lock().unwrap();
        let id = f
            .get(folder)?
            .iter()
            .find(|i| i.display_name() == name)?
            .drivewsid
            .clone();
        self.bytes.lock().unwrap().get(&id).cloned()
    }
}

struct Apple(Arc<World>);
struct Library(Arc<World>);
impl Store for Library {
    fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
        Some(
            self.0
                .folders
                .lock()
                .unwrap()
                .get(folder)
                .cloned()
                .unwrap_or_default(),
        )
    }
}
impl Remote for Apple {
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let out = self
            .0
            .folders
            .lock()
            .unwrap()
            .get(folder)
            .cloned()
            .unwrap_or_default();
        Box::pin(async move { Ok(out) })
    }
    fn read(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
        let b = self.0.bytes.lock().unwrap()[&item.drivewsid]
            [offset as usize..(offset + len) as usize]
            .to_vec();
        Box::pin(async move { Ok(b) })
    }
    fn upload(&self, folder: &DriveItem, path: &Path) -> quince_vfs::Sends<DriveItem> {
        if *self.0.refuse_for_good.lock().unwrap() {
            self.0.uploads.lock().unwrap().push("refused".into());
            return Box::pin(async {
                Err(quince_vfs::Failed::settled("iCloud won't take this file"))
            });
        }
        if *self.0.refuse.lock().unwrap() {
            return quince_vfs::sends(async { Err("iCloud is busy right now".to_string()) });
        }
        let bytes = std::fs::read(path).unwrap();
        let mut name = path.file_name().unwrap().to_str().unwrap().to_string();
        // A name already taken is filed as "name 2", as Apple files it.
        if self.0.names(&folder.drivewsid).contains(&name) {
            name = match name.rsplit_once('.') {
                Some((s, e)) => format!("{s} 2.{e}"),
                None => format!("{name} 2"),
            };
        }
        self.0.uploads.lock().unwrap().push(name.clone());
        let slow = *self.0.slow.lock().unwrap();
        let (world, folder) = (Arc::clone(&self.0), folder.drivewsid.clone());
        quince_vfs::sends(async move {
            tokio::time::sleep(slow).await;
            Ok(world.file(&folder, &name, &bytes))
        })
    }
    /// New contents into the same file, refused when it is no longer the version named — as
    /// Apple's `modify_file` with its etag (probe `drive_modify_in_place`).
    fn replace(&self, it: &DriveItem, path: &Path) -> quince_vfs::Sends<Option<DriveItem>> {
        if *self.0.refuse.lock().unwrap() {
            return quince_vfs::sends(async { Err("iCloud is busy right now".to_string()) });
        }
        let bytes = std::fs::read(path).unwrap();
        self.0.replaced.lock().unwrap().push(it.drivewsid.clone());
        let slow = *self.0.slow.lock().unwrap();
        let (world, it) = (Arc::clone(&self.0), it.clone());
        quince_vfs::sends(async move {
            tokio::time::sleep(slow).await;
            let mut n = world.next.lock().unwrap();
            *n += 1;
            let mut folders = world.folders.lock().unwrap();
            let Some(now) = folders
                .values_mut()
                .flat_map(|l| l.iter_mut())
                .find(|x| x.drivewsid == it.drivewsid)
            else {
                return Err("no such file".to_string());
            };
            if now.etag != it.etag {
                return Ok(None);
            }
            now.etag = Some(format!("v{n}"));
            now.size = Some(bytes.len() as i64);
            let now = now.clone();
            world
                .bytes
                .lock()
                .unwrap()
                .insert(now.drivewsid.clone(), bytes);
            Ok(Some(now))
        })
    }
    fn rename(&self, it: &DriveItem, name: &str) -> Fut<()> {
        // A name already taken is refused, as Apple refuses it.
        let folder = it.parent_id.clone().unwrap_or_default();
        if self.0.names(&folder).iter().any(|n| n == name) {
            return Box::pin(async { Err("name taken".to_string()) });
        }
        for list in self.0.folders.lock().unwrap().values_mut() {
            for x in list.iter_mut().filter(|x| x.drivewsid == it.drivewsid) {
                let (s, e) = name
                    .rsplit_once('.')
                    .map_or((name, None), |(s, e)| (s, Some(e)));
                x.name = s.into();
                x.extension = e.map(Into::into);
                x.etag = Some(format!("{}r", x.etag.clone().unwrap_or_default()));
            }
        }
        Box::pin(async { Ok(()) })
    }
    fn delete(&self, it: &DriveItem) -> Fut<()> {
        if *self.0.refuse.lock().unwrap() {
            return Box::pin(async { Err("iCloud is busy right now".to_string()) });
        }
        let slow = *self.0.slow.lock().unwrap() / 5;
        let (world, id) = (Arc::clone(&self.0), it.drivewsid.clone());
        Box::pin(async move {
            tokio::time::sleep(slow).await;
            for list in world.folders.lock().unwrap().values_mut() {
                list.retain(|x| x.drivewsid != id);
            }
            world.deleted.lock().unwrap().push(id);
            Ok(())
        })
    }
}

fn mount(
    world: &Arc<World>,
    rt: &tokio::runtime::Runtime,
    at: &Path,
    cache: &Path,
    staging: &Path,
) -> fuser::BackgroundSession {
    let fs = fuse::DriveFs::new(
        Arc::new(Apple(Arc::clone(world))),
        Arc::new(Library(Arc::clone(world))),
        Arc::new(Cache::new(cache).unwrap()),
        rt.handle().clone(),
    )
    .with_writes(staging)
    .unwrap();
    fuse::mount(fs, at).expect("mounted")
}

/// Until Apple holds `want` under `name`, or a few seconds pass.
fn settled(world: &World, name: &str, want: &[u8]) -> bool {
    for _ in 0..80 {
        if world.bytes_of(ROOT, name).as_deref() == Some(want) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// A connection reads a file as the folder shows it: from Apple once, then from here; and once
/// saved here, the save, though Apple doesn't have it yet.
#[test]
fn the_keeper_reads_a_file_as_the_folder_has_it() {
    if !Path::new("/dev/fuse").exists() {
        eprintln!("no FUSE here; skipped");
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let notes = world.file(ROOT, "Notes.txt", b"first line\n");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let fs = fuse::DriveFs::new(
        Arc::new(Apple(Arc::clone(&world))),
        Arc::new(Library(Arc::clone(&world))),
        Arc::new(Cache::new(cache.path()).unwrap()),
        rt.handle().clone(),
    )
    .with_writes(staging.path())
    .unwrap();
    let keeper = fs.keeper();
    let _session = fuse::mount(fs, at.path()).expect("mounted");
    assert!(!keeper.here(&notes));
    let read = |most| rt.block_on(keeper.read(&notes, most)).unwrap();
    assert_eq!(read(100), b"first line\n");
    assert!(keeper.here(&notes), "kept once read");
    assert_eq!(read(5), b"first");
    std::fs::write(at.path().join("Notes.txt"), b"saved here\n").unwrap();
    // Closed, as the folder hears of it: a moment after the program's own close.
    let saved = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(10));
        read(100) == b"saved here\n"
    });
    assert!(saved, "the save, before Apple has it");
}

#[test]
fn writes_reach_apple_safely() {
    if !Path::new("/dev/fuse").exists() {
        eprintln!("no FUSE here; skipped");
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let notes = world.file(ROOT, "Notes.txt", b"first line\n");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());

    // A new file, as a shell writes one: there at once, at Apple once left alone.
    std::fs::write(root.join("Hello.txt"), b"hello\n").unwrap();
    assert_eq!(
        std::fs::read(root.join("Hello.txt")).unwrap(),
        b"hello\n",
        "reads back at once, before Apple has it"
    );
    assert!(
        settled(&world, "Hello.txt", b"hello\n"),
        "at Apple: {:?}",
        world.names(ROOT)
    );
    let listed: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(
        listed.iter().filter(|n| *n == "Hello.txt").count(),
        1,
        "listed once, not twice: {listed:?}"
    );

    // An append: Apple ends with the whole of it written into the same file (#24) — its id
    // kept, nothing in Recently Deleted, nothing named "Notes 2.txt" left behind.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(root.join("Notes.txt"))
        .unwrap();
    f.write_all(b"second line\n").unwrap();
    drop(f);
    assert!(
        settled(&world, "Notes.txt", b"first line\nsecond line\n"),
        "appended at Apple: {:?}",
        world.names(ROOT)
    );
    assert_eq!(world.names(ROOT), ["Hello.txt", "Notes.txt"]);
    assert!(
        world.deleted.lock().unwrap().is_empty(),
        "nothing into Recently Deleted"
    );
    let id_now = |world: &World| {
        world.folders.lock().unwrap()[ROOT]
            .iter()
            .find(|i| i.display_name() == "Notes.txt")
            .map(|i| i.drivewsid.clone())
    };
    assert_eq!(
        id_now(&world),
        Some(notes.drivewsid.clone()),
        "the same file at Apple"
    );

    // An editor's save: a temporary file written, then renamed over the old one.
    std::fs::write(root.join(".goutputstream-AB12"), b"rewritten\n").unwrap();
    std::fs::rename(root.join(".goutputstream-AB12"), root.join("Notes.txt")).unwrap();
    assert!(
        settled(&world, "Notes.txt", b"rewritten\n"),
        "saved at Apple: {:?}",
        world.names(ROOT)
    );
    assert!(
        !world
            .uploads
            .lock()
            .unwrap()
            .iter()
            .any(|n| n.starts_with(".goutputstream")),
        "the temporary never went to Apple"
    );
    assert_eq!(world.names(ROOT), ["Hello.txt", "Notes.txt"]);
    // KeePass, LibreOffice and most editors save this way: still the same file at Apple.
    assert_eq!(
        id_now(&world),
        Some(notes.drivewsid.clone()),
        "an editor's save keeps the file"
    );

    // Changed on another device while open here: both kept, theirs untouched.
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(root.join("Hello.txt"))
        .unwrap();
    {
        let mut folders = world.folders.lock().unwrap();
        let theirs = folders
            .get_mut(ROOT)
            .unwrap()
            .iter_mut()
            .find(|i| i.display_name() == "Hello.txt")
            .unwrap();
        theirs.etag = Some("changed-on-the-phone".into());
        world
            .bytes
            .lock()
            .unwrap()
            .insert(theirs.drivewsid.clone(), b"from the phone\n".to_vec());
        theirs.size = Some(15);
    }
    f.write_all(b"from this computer\n").unwrap();
    drop(f);
    let mut copy = None;
    for _ in 0..80 {
        copy = world
            .names(ROOT)
            .into_iter()
            .find(|n| n.contains("conflicted copy"));
        if copy.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let copy = copy.expect("a conflicted copy");
    assert_eq!(
        world.bytes_of(ROOT, &copy).as_deref(),
        Some(&b"from this computer\n"[..])
    );
    assert_eq!(
        world.bytes_of(ROOT, "Hello.txt").as_deref(),
        Some(&b"from the phone\n"[..]),
        "the phone's never overwritten"
    );

    // A scratch file never leaves this computer, and goes without a word to Apple.
    let uploads_before = world.uploads.lock().unwrap().len();
    std::fs::write(root.join(".Notes.txt.swp"), b"vim").unwrap();
    std::thread::sleep(Duration::from_millis(2600));
    std::fs::remove_file(root.join(".Notes.txt.swp")).unwrap();
    assert_eq!(
        world.uploads.lock().unwrap().len(),
        uploads_before,
        "never sent"
    );

    // Written, then the folder gone before it was sent: sent when it comes back.
    std::fs::write(root.join("Late.txt"), b"late\n").unwrap();
    // The close reaches the folder a moment after the program's own returns.
    std::thread::sleep(Duration::from_millis(200));
    drop(session);
    assert!(
        world.bytes_of(ROOT, "Late.txt").is_none(),
        "not sent before the folder went"
    );
    let again = mount(&world, &rt, root, cache.path(), staging.path());
    assert!(
        settled(&world, "Late.txt", b"late\n"),
        "sent after the restart: {:?}",
        world.names(ROOT)
    );
    drop(again);
}

/// A save arriving while the last save of the same file is still on its way (Apple slow):
/// it waits its turn, and Apple ends with one file under the name holding the newest bytes —
/// never "name 2" left beside it (measured live before the fix).
#[test]
fn a_save_during_a_send_waits_its_turn() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    world.file(ROOT, "Note.txt", b"one\n");
    // As slow as Apple was when this was measured: a send longer than the settle time.
    *world.slow.lock().unwrap() = Duration::from_millis(3000);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(root.join("Note.txt"))
        .unwrap();
    f.write_all(b"two\n").unwrap();
    drop(f);
    // Until the first send has begun at Apple…
    for _ in 0..60 {
        if !world.uploads.lock().unwrap().is_empty() || !world.replaced.lock().unwrap().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // …then an editor saves over it.
    std::fs::write(root.join(".goutputstream-Z9"), b"three\n").unwrap();
    std::fs::rename(root.join(".goutputstream-Z9"), root.join("Note.txt")).unwrap();
    assert!(
        settled(&world, "Note.txt", b"three\n"),
        "{:?}",
        world.names(ROOT)
    );
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        world.names(ROOT),
        ["Note.txt"],
        "one file under the name, nothing left beside it"
    );
    assert_eq!(
        world.bytes_of(ROOT, "Note.txt").as_deref(),
        Some(&b"three\n"[..])
    );
    drop(session);
}

/// A real conflict written again while its conflicted copy is on its way (#497): exactly one
/// copy, the later writes go into that copy, and the other device's file is left as it saved
/// it. Before, the next send went into the copy and then renamed it to the file's own name,
/// which Apple refuses while the other file has it; tried again, it found the copy changed and
/// put another copy beside it.
#[test]
fn a_conflict_written_again_while_it_goes_is_still_one_copy() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = slow_world();
    world.file(ROOT, "Hello.txt", b"hello\n");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(root.join("Hello.txt"))
        .unwrap();
    {
        let mut folders = world.folders.lock().unwrap();
        let theirs = folders.get_mut(ROOT).unwrap().first_mut().unwrap();
        theirs.etag = Some("changed-on-the-phone".into());
        theirs.size = Some(15);
        world
            .bytes
            .lock()
            .unwrap()
            .insert(theirs.drivewsid.clone(), b"from the phone\n".to_vec());
    }
    f.write_all(b"one\n").unwrap();
    drop(f);
    upload_started(&world);
    // Written again while the copy goes.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(root.join("Hello.txt"))
        .unwrap();
    f.write_all(b"two\n").unwrap();
    drop(f);
    let ours = b"hello\none\ntwo\n";
    let mut copy = None;
    for _ in 0..200 {
        copy = world
            .names(ROOT)
            .into_iter()
            .find(|n| n.contains("conflicted copy"))
            .filter(|n| world.bytes_of(ROOT, n).as_deref() == Some(&ours[..]));
        if copy.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Given time for anything more to go wrong.
    std::thread::sleep(Duration::from_secs(8));
    let names = world.names(ROOT);
    let uploads = world.uploads.lock().unwrap().clone();
    assert!(
        copy.is_some(),
        "the later write reached the copy: {names:?}"
    );
    assert_eq!(uploads.len(), 1, "one copy uploaded: {uploads:?}");
    assert_eq!(names.len(), 2, "theirs and one copy: {names:?}");
    assert_eq!(
        world.bytes_of(ROOT, "Hello.txt").as_deref(),
        Some(&b"from the phone\n"[..]),
        "the phone's never overwritten"
    );
    let copy = copy.unwrap();
    assert_eq!(
        std::fs::read(root.join(&copy)).unwrap(),
        ours,
        "the file written here is the copy: {:?}",
        std::fs::read_dir(root).unwrap().collect::<Vec<_>>()
    );
    drop(session);
}

/// What is waiting is told as it is: one file on its way while Apple is slow, nothing once it
/// is there, and Apple's reason while it refuses — so nothing ever waits unseen.
#[test]
fn what_is_waiting_is_told() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    *world.slow.lock().unwrap() = Duration::from_millis(1500);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let fs = fuse::DriveFs::new(
        Arc::new(Apple(Arc::clone(&world))),
        Arc::new(Library(Arc::clone(&world))),
        Arc::new(Cache::new(cache.path()).unwrap()),
        rt.handle().clone(),
    )
    .with_writes(staging.path())
    .unwrap();
    let writes = fs.writes().unwrap();
    let session = fuse::mount(fs, at.path()).unwrap();
    std::fs::write(at.path().join("a.txt"), b"a").unwrap();
    std::fs::write(at.path().join(".a.txt.swp"), b"vim").unwrap();
    assert_eq!(
        writes.waiting().files,
        1,
        "one waiting; the scratch file is not counted"
    );
    let mut seen_sending = false;
    for _ in 0..60 {
        let w = writes.waiting();
        seen_sending |= w.sending == 1;
        if w.files == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(seen_sending, "told while on its way");
    assert_eq!(
        writes.waiting().files,
        0,
        "nothing waiting once Apple has it"
    );
    *world.refuse.lock().unwrap() = true;
    *world.slow.lock().unwrap() = Duration::ZERO;
    std::fs::write(at.path().join("b.txt"), b"b").unwrap();
    let mut why = None;
    for _ in 0..60 {
        why = writes.waiting().failure;
        if why.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        why.as_deref(),
        Some("iCloud is busy right now"),
        "Apple's reason, while it refuses"
    );
    assert_eq!(
        writes.waiting().files,
        1,
        "and the file still waiting, not lost"
    );
    drop(session);
}

/// A file Apple turns down for good is sent once and then left: not tried again every few
/// minutes, not counted as on its way (no restart waits for it), its reason still told. Written
/// again, it is new bytes and goes afresh (health audit, 25 Nov).
#[test]
fn a_file_refused_for_good_is_not_sent_again_until_it_changes() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    *world.refuse_for_good.lock().unwrap() = true;
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let fs = fuse::DriveFs::new(
        Arc::new(Apple(Arc::clone(&world))),
        Arc::new(Library(Arc::clone(&world))),
        Arc::new(Cache::new(cache.path()).unwrap()),
        rt.handle().clone(),
    )
    .with_writes(staging.path())
    .unwrap();
    let writes = fs.writes().unwrap();
    let session = fuse::mount(fs, at.path()).unwrap();
    std::fs::write(at.path().join("clip.avi"), b"not a video Apple takes").unwrap();
    // Long enough for the first try and several retries, had there been any (5 s, doubling).
    std::thread::sleep(Duration::from_secs(14));
    let tries = world
        .uploads
        .lock()
        .unwrap()
        .iter()
        .filter(|u| *u == "refused")
        .count();
    assert_eq!(
        tries,
        1,
        "sent once, never again: {:?}",
        world.uploads.lock().unwrap()
    );
    let w = writes.waiting();
    assert_eq!(
        (w.files, w.settled),
        (1, 1),
        "still here, but not on its way"
    );
    assert_eq!(w.failure.as_deref(), Some("iCloud won't take this file"));
    // Written again: new bytes, tried afresh.
    std::fs::write(at.path().join("clip.avi"), b"other bytes").unwrap();
    std::thread::sleep(Duration::from_secs(6));
    let tries = world
        .uploads
        .lock()
        .unwrap()
        .iter()
        .filter(|u| *u == "refused")
        .count();
    assert_eq!(tries, 2, "the new bytes went once");
    drop(session);
}

/// Starts a mount over a world whose Apple is slow, as `a_save_during_a_send_waits_its_turn`.
fn slow_world() -> Arc<World> {
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    *world.slow.lock().unwrap() = Duration::from_millis(2500);
    world
}

fn upload_started(world: &World) {
    for _ in 0..80 {
        if !world.uploads.lock().unwrap().is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A file opened to write while its last save is on its way, and first written once that save
/// has landed: the write is taken and goes to Apple. The copy was let go of with the send, and
/// the write failed. Opened and closed with nothing written, it is not sent again.
#[test]
fn a_file_opened_while_it_goes_can_still_be_written_after() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = slow_world();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    let note = root.join("Note.txt");
    let sends = || world.uploads.lock().unwrap().len() + world.replaced.lock().unwrap().len();
    std::fs::write(&note, b"one\n").unwrap();
    upload_started(&world);
    let open = || {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&note)
            .unwrap()
    };
    let mut f = open();
    assert!(settled(&world, "Note.txt", b"one\n"));
    // The send's own end, just after Apple has the bytes.
    std::thread::sleep(Duration::from_millis(1000));
    f.write_all(b"two\n").unwrap();
    drop(f);
    assert!(settled(&world, "Note.txt", b"one\ntwo\n"));
    assert_eq!(sends(), 2);

    // Again, and nothing written this time.
    let mut f = open();
    f.write_all(b"three\n").unwrap();
    drop(f);
    assert!(within(10, || sends() == 3), "on its way");
    let f = open();
    assert!(settled(&world, "Note.txt", b"one\ntwo\nthree\n"));
    std::thread::sleep(Duration::from_millis(1000));
    drop(f);
    std::thread::sleep(quince_vfs::writes::SETTLE + Duration::from_millis(1500));
    assert_eq!(sends(), 3, "an unchanged file is not sent again");
    assert_eq!(world.names(ROOT), ["Note.txt"]);
    assert_eq!(std::fs::read(&note).unwrap(), b"one\ntwo\nthree\n");
    let copies = std::fs::read_dir(staging.path())
        .unwrap()
        .filter(|e| e.as_ref().unwrap().path().is_dir())
        .count();
    assert_eq!(copies, 0, "its copy here let go of");
    drop(session);
}

/// A file deleted while it is on its way to Apple stays deleted: what arrives goes straight
/// to Recently Deleted (kept, it came back after `rm` had said it was gone).
#[test]
fn a_file_deleted_while_sending_stays_deleted() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = slow_world();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    std::fs::write(root.join("Big.mov"), b"frames\n").unwrap();
    upload_started(&world);
    std::fs::remove_file(root.join("Big.mov")).unwrap();
    std::thread::sleep(Duration::from_millis(5000));
    assert!(
        !world.names(ROOT).iter().any(|n| n == "Big.mov"),
        "deleted while sending, yet at Apple: {:?}",
        world.names(ROOT)
    );
    drop(session);
}

/// A file renamed while it is on its way to Apple ends under its new name only.
#[test]
fn a_file_renamed_while_sending_ends_under_its_new_name() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = slow_world();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    std::fs::write(root.join("a.txt"), b"words\n").unwrap();
    upload_started(&world);
    std::fs::rename(root.join("a.txt"), root.join("b.txt")).unwrap();
    assert!(
        settled(&world, "b.txt", b"words\n"),
        "{:?}",
        world.names(ROOT)
    );
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(world.names(ROOT), ["b.txt"], "only the new name");
    drop(session);
}

/// Written, the app stopped before the send, and the folder set up again the way the app
/// does it — thumbnails configured after what was waiting is taken back — mounts and sends.
/// Before the fix, taking it back started its sender at once, and configuring the thumbnails
/// next panicked ("configured before it is mounted"): the folder never came up (#253).
#[test]
fn a_folder_with_files_waiting_mounts_and_sends_them() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at, thumbs) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    // Apple refusing, so the file is still waiting when the app stops (its own runtime,
    // gone with it: no sender of that run is left to send it).
    *world.refuse.lock().unwrap() = true;
    let before = tokio::runtime::Runtime::new().unwrap();
    let session = mount(&world, &before, at.path(), cache.path(), staging.path());
    std::fs::write(at.path().join("Late.txt"), b"late\n").unwrap();
    drop(session);
    before.shutdown_background();
    *world.refuse.lock().unwrap() = false;

    let fs = fuse::DriveFs::new(
        Arc::new(Apple(Arc::clone(&world))),
        Arc::new(Library(Arc::clone(&world))),
        Arc::new(Cache::new(cache.path()).unwrap()),
        rt.handle().clone(),
    )
    .with_writes(staging.path())
    .unwrap()
    .with_thumbnails(at.path().to_path_buf(), thumbs.path().to_path_buf());
    let writes = fs.writes().unwrap();
    assert_eq!(writes.waiting().files, 1, "still waiting before the mount");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(
        world.bytes_of(ROOT, "Late.txt").is_none(),
        "nothing sent before the folder is mounted"
    );
    let again = fuse::mount(fs, at.path()).expect("mounted");
    assert!(
        settled(&world, "Late.txt", b"late\n"),
        "sent once mounted: {:?}",
        world.names(ROOT)
    );
    drop(again);
}

/// Vim and Emacs save by moving the file to a backup ("Notes.txt~") and writing it anew. The
/// backup never reaches Apple, and the save goes into the same file there: its id kept, nothing
/// into Recently Deleted. Before the fix the rename was made at Apple — the backup showed on
/// every device — and the save went up as another file, the original deleted with the backup.
#[test]
fn an_editors_backup_stays_here_and_the_save_keeps_the_file() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let notes = world.file(ROOT, "Notes.txt", b"first\n");
    let todo = world.file(ROOT, "Todo.txt", b"milk\n");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    let id_of = |name: &str| {
        world.folders.lock().unwrap()[ROOT]
            .iter()
            .find(|i| i.display_name() == name)
            .map(|i| i.drivewsid.clone())
    };

    // Vim (writebackup, backupcopy=auto): backup by rename, written anew, backup deleted.
    assert_eq!(std::fs::read(root.join("Notes.txt")).unwrap(), b"first\n");
    std::fs::rename(root.join("Notes.txt"), root.join("Notes.txt~")).unwrap();
    assert_eq!(
        world.names(ROOT),
        ["Notes.txt", "Todo.txt"],
        "the backup is not made at Apple"
    );
    std::fs::write(root.join("Notes.txt"), b"second\n").unwrap();
    std::fs::remove_file(root.join("Notes.txt~")).unwrap();
    assert!(
        settled(&world, "Notes.txt", b"second\n"),
        "saved at Apple: {:?}",
        world.names(ROOT)
    );
    assert_eq!(
        id_of("Notes.txt"),
        Some(notes.drivewsid.clone()),
        "the same file"
    );

    // Emacs: backup by rename, kept beside the file it was saved from.
    assert_eq!(std::fs::read(root.join("Todo.txt")).unwrap(), b"milk\n");
    std::fs::rename(root.join("Todo.txt"), root.join("Todo.txt~")).unwrap();
    std::fs::write(root.join("Todo.txt"), b"milk\neggs\n").unwrap();
    assert!(
        settled(&world, "Todo.txt", b"milk\neggs\n"),
        "saved at Apple: {:?}",
        world.names(ROOT)
    );
    assert_eq!(
        id_of("Todo.txt"),
        Some(todo.drivewsid.clone()),
        "the same file"
    );
    assert_eq!(
        std::fs::read(root.join("Todo.txt~")).unwrap(),
        b"milk\n",
        "the backup is here, as it was"
    );
    std::thread::sleep(Duration::from_millis(2600));
    assert_eq!(
        world.names(ROOT),
        ["Notes.txt", "Todo.txt"],
        "no backup at Apple"
    );
    assert!(
        world.deleted.lock().unwrap().is_empty(),
        "nothing into Recently Deleted"
    );
    assert!(
        world.uploads.lock().unwrap().is_empty(),
        "nothing sent anew"
    );

    // The backup deleted: nothing goes at Apple.
    std::fs::remove_file(root.join("Todo.txt~")).unwrap();
    assert_eq!(world.names(ROOT), ["Notes.txt", "Todo.txt"]);

    // Vim's write failing: the backup renamed back. Apple's file is there as it was.
    std::fs::rename(root.join("Notes.txt"), root.join("Notes.txt~")).unwrap();
    std::fs::rename(root.join("Notes.txt~"), root.join("Notes.txt")).unwrap();
    assert_eq!(std::fs::read(root.join("Notes.txt")).unwrap(), b"second\n");
    std::thread::sleep(Duration::from_millis(2600));
    assert_eq!(world.names(ROOT), ["Notes.txt", "Todo.txt"]);
    assert!(world.deleted.lock().unwrap().is_empty());
    assert!(world.uploads.lock().unwrap().is_empty());
    drop(session);
}

/// The app killed part way through copying a large file in: at the next start the half that
/// was written is kept and shown, read without being sent, and never put at Apple as the file.
/// Copied again, it goes. Before the fix the journal named it as finished from the moment it
/// was made, and the half was uploaded at the next start.
#[test]
fn a_file_cut_off_by_a_stop_is_kept_and_not_sent() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    // As the journal stood when the app was killed during the copy.
    {
        let w = quince_vfs::writes::Writes::new(staging.path()).unwrap();
        let staged = w.staging(9, "Big.iso");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(&staged, b"the first half").unwrap();
        w.hold(9, |_| quince_vfs::writes::Pending {
            folder: ROOT.into(),
            name: "Big.iso".into(),
            replaces: None,
            open: 0,
            dirty: true,
            generation: 1,
            modified: std::time::SystemTime::now(),
            sender: false,
            quiet_since: None,
            sending: false,
            settled: false,
            failure: None,
            failure_kind: None,
            writing: true,
        });
    }
    let session = mount(&world, &rt, at.path(), cache.path(), staging.path());
    let file = at.path().join("Big.iso");
    assert_eq!(
        std::fs::read(&file).unwrap(),
        b"the first half",
        "kept and shown"
    );
    std::thread::sleep(Duration::from_millis(3500));
    assert!(
        world.uploads.lock().unwrap().is_empty(),
        "never sent as finished"
    );
    std::fs::write(&file, b"the whole of it").unwrap();
    assert!(
        settled(&world, "Big.iso", b"the whole of it"),
        "copied again, it goes: {:?}",
        world.names(ROOT)
    );
    drop(session);
}

/// A new file Apple already took, its answer lost (the connection cut, Skykeep stopped before it
/// heard), is sent again: found there byte for byte the same, it is that file, never a conflicted
/// copy of itself beside it. A file of the name that differs at all is someone else's: kept apart.
#[test]
fn a_new_file_apple_took_without_answering_is_never_a_copy_of_itself() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = DriveItem {
        drivewsid: ROOT.into(),
        parent_id: None,
        name: String::new(),
        extension: None,
        kind: "FOLDER".into(),
        size: None,
        child_count: None,
        created_at: None,
        modified_at: None,
        etag: None,
        share: None,
    };
    for (there, copied) in [
        (&b"the same words"[..], false),
        (&b"other words!!!"[..], true),
    ] {
        let world = Arc::new(World::default());
        world.file(ROOT, "Report.txt", there);
        let staged = dir.path().join("Report.txt");
        std::fs::write(&staged, b"the same words").unwrap();
        let apple = Apple(Arc::clone(&world));
        let sent = rt
            .block_on(quince_vfs::writes::send(&apple, &root, &staged, None, None))
            .unwrap();
        assert_eq!(sent.conflicted, copied, "{there:?}");
        assert_eq!(
            world.uploads.lock().unwrap().len(),
            usize::from(copied),
            "uploaded only when it is someone else's"
        );
    }
}

/// What the folder lists, sorted.
fn listed(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Until `done` holds, or `secs` pass.
fn within(secs: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..secs * 10 {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    done()
}

/// A file deleted while Apple is out of reach, and Skykeep quit before it came back: still
/// deleted. Written down before `rm` returned, never shown again here, tried past every try
/// that fails (the quit's own included), and made at Apple once it can be, after the restart.
/// Held only in memory, it was lost at the quit and the file came back.
#[test]
fn a_delete_apple_could_not_take_survives_a_restart() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let notes = world.file(ROOT, "Notes.txt", b"words\n");
    world.file(ROOT, "Other.txt", b"other\n");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    *world.refuse.lock().unwrap() = true;
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    std::fs::remove_file(root.join("Notes.txt")).unwrap();
    assert_eq!(
        quince_vfs::ops::Ops::count_in(staging.path()),
        1,
        "written down before rm returned"
    );
    assert_eq!(listed(root), ["Other.txt"]);
    // Past the settle and a failed try.
    std::thread::sleep(Duration::from_millis(3000));
    drop(session);
    assert_eq!(
        quince_vfs::ops::Ops::count_in(staging.path()),
        1,
        "still waiting after the quit"
    );
    assert!(world.names(ROOT).contains(&"Notes.txt".to_string()));

    // Started again, Apple still out of reach for a while: not shown, still tried.
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    assert_eq!(listed(root), ["Other.txt"], "never back here meanwhile");
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(quince_vfs::ops::Ops::count_in(staging.path()), 1);
    *world.refuse.lock().unwrap() = false;
    assert!(
        within(15, || world
            .deleted
            .lock()
            .unwrap()
            .contains(&notes.drivewsid)),
        "deleted at Apple once it could be: {:?}",
        world.names(ROOT)
    );
    assert!(within(5, || quince_vfs::ops::Ops::count_in(staging.path()) == 0));
    assert_eq!(world.names(ROOT), ["Other.txt"]);
    assert_eq!(listed(root), ["Other.txt"]);
    drop(session);
}

/// Skykeep killed after a delete was written down and before Apple was asked: the next start
/// sends it, and the file is never shown in between.
#[test]
fn a_delete_written_down_before_a_crash_goes_at_the_next_start() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let notes = world.file(ROOT, "Notes.txt", b"words\n");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    // What the killed run left: the delete on the list, nothing sent.
    quince_vfs::ops::Ops::open(staging.path()).record(quince_vfs::ops::Op::delete(
        notes.clone(),
        ROOT,
        "Notes.txt",
    ));
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    assert!(listed(root).is_empty(), "not shown while it goes");
    assert!(
        within(10, || world
            .deleted
            .lock()
            .unwrap()
            .contains(&notes.drivewsid)),
        "deleted at Apple"
    );
    assert!(within(5, || quince_vfs::ops::Ops::count_in(staging.path()) == 0));
    drop(session);
}

/// A save that deletes the file and renames its new version in (KeePass 2's), with the delete
/// now written down: the new version still goes into the same Apple file, nothing is deleted,
/// and nothing is left on the list to delete it later.
#[test]
fn a_delete_settles_into_the_save_that_takes_its_name() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let db = world.file(ROOT, "Vault.kdbx", b"old\n");
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    assert_eq!(std::fs::read(root.join("Vault.kdbx")).unwrap(), b"old\n");
    std::fs::write(root.join("Vault.kdbx.tmp"), b"new\n").unwrap();
    std::fs::remove_file(root.join("Vault.kdbx")).unwrap();
    std::fs::rename(root.join("Vault.kdbx.tmp"), root.join("Vault.kdbx")).unwrap();
    assert!(
        settled(&world, "Vault.kdbx", b"new\n"),
        "{:?}",
        world.names(ROOT)
    );
    std::thread::sleep(Duration::from_millis(3000));
    assert_eq!(world.names(ROOT), ["Vault.kdbx"]);
    assert!(world.deleted.lock().unwrap().is_empty(), "nothing deleted");
    assert!(
        world.replaced.lock().unwrap().contains(&db.drivewsid),
        "written into the same file"
    );
    assert_eq!(quince_vfs::ops::Ops::count_in(staging.path()), 0);
    drop(session);
}

/// A file made here and deleted before it was ever sent: nothing goes to Apple and nothing is
/// written down to delete.
#[test]
fn a_file_made_and_deleted_before_it_went_leaves_nothing() {
    if !Path::new("/dev/fuse").exists() {
        return;
    }
    let world = Arc::new(World::default());
    world
        .folders
        .lock()
        .unwrap()
        .insert(ROOT.into(), Vec::new());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (cache, staging, at) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let root = at.path();
    let session = mount(&world, &rt, root, cache.path(), staging.path());
    std::fs::write(root.join("scratch.txt"), b"x\n").unwrap();
    std::fs::remove_file(root.join("scratch.txt")).unwrap();
    assert_eq!(quince_vfs::ops::Ops::count_in(staging.path()), 0);
    std::thread::sleep(Duration::from_millis(3000));
    assert!(world.uploads.lock().unwrap().is_empty());
    assert!(world.deleted.lock().unwrap().is_empty());
    drop(session);
}
