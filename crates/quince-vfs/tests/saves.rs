//! Saves as programs really make them (patterns/mod.rs), replayed call by call in the Linux
//! Drive folder (FUSE), against a stand-in for Apple that keeps every file's id and version and,
//! as Apple does, refuses a write over a version that is no longer the file's.
//!
//! For each program: the document stays one file at Apple, under its own id, written over in
//! place (never uploaded anew, deleted, renamed or put beside itself), with the last save's
//! bytes; nothing of the program's own (lock, swap, temporary, backup files) reaches iCloud; and
//! the folder here shows what Apple has, plus what the program keeps beside it on purpose. Only
//! when another device really saved the document in between is there a conflicted copy: exactly
//! one, with this computer's save, and the other device's left as it saved it.
//!
//! The library behind the folder is Apple's folder as last listed, as the app keeps it: a change
//! made on another device reaches this computer when something lists the folder, never at once.
//! Skipped where FUSE is not available.
#![cfg(target_os = "linux")]

mod patterns;

use patterns::apple::{Apple, Cloud, Library, DOC, OTHER, THEIRS};
use patterns::{Session, Step};
use quince_vfs::{fuse, Cache};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The Drive folder mounted over `Cloud`, taken down when dropped.
struct Folder {
    cloud: Arc<Cloud>,
    writes: Arc<quince_vfs::writes::Writes>,
    session: Option<fuser::BackgroundSession>,
    at: tempfile::TempDir,
    _cache: tempfile::TempDir,
    _staging: tempfile::TempDir,
    rt: Option<tokio::runtime::Runtime>,
}

impl Folder {
    /// Mounted, or `None` where this machine has no FUSE.
    fn mount(cloud: &Arc<Cloud>) -> Option<Folder> {
        if !Path::new("/dev/fuse").exists() {
            eprintln!("no FUSE here; skipped");
            return None;
        }
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (at, cache, staging) = (
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
            tempfile::tempdir().unwrap(),
        );
        let fs = fuse::DriveFs::new(
            Arc::new(Apple(Arc::clone(cloud))),
            Arc::new(Library(Arc::clone(cloud))),
            Arc::new(Cache::new(cache.path()).unwrap()),
            rt.handle().clone(),
        )
        .with_writes(staging.path())
        .unwrap();
        let writes = fs.writes().unwrap();
        let session = fuse::mount(fs, at.path()).expect("mounted");
        Some(Folder {
            cloud: Arc::clone(cloud),
            writes,
            session: Some(session),
            at,
            _cache: cache,
            _staging: staging,
            rt: Some(rt),
        })
    }

    fn path(&self) -> &Path {
        self.at.path()
    }

    /// What the folder lists, sorted.
    fn here(&self) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(self.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        n.sort();
        n
    }

    /// Until nothing waits to go and Apple has heard nothing new for a while (longer than a save
    /// takes to settle), or a minute passes.
    fn settle(&self) {
        let quiet = quince_vfs::writes::SETTLE + Duration::from_millis(1500);
        let start = Instant::now();
        let (mut heard, mut since) = (self.cloud.log().len(), Instant::now());
        while start.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(100));
            let now = self.cloud.log().len();
            if now != heard {
                (heard, since) = (now, Instant::now());
            }
            let w = self.writes.waiting();
            if w.files == 0 && w.sending == 0 && since.elapsed() >= quiet {
                return;
            }
        }
        panic!(
            "still not settled after a minute: {:?}, Apple heard {:?}",
            self.writes.waiting(),
            self.cloud.log()
        );
    }

    fn replay(&self, steps: &[Step]) {
        patterns::replay(self.path(), steps);
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        drop(self.session.take());
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    v.sort();
    v
}

/// How a session is played.
#[derive(Clone, Copy, Default)]
struct Play {
    /// Another device saves the document after the program opened it, before its first save.
    saved_elsewhere: bool,
    /// The pause between two saves.
    gap: Duration,
}

/// `s` played through the folder: opened, left open a while (longer than a save takes to
/// settle, so a lock or swap file made at the opening would have been sent by then), saved,
/// closed, and left to settle.
fn play(folder: &Folder, s: &Session, how: Play) {
    folder.replay(&s.open);
    std::thread::sleep(quince_vfs::writes::SETTLE + Duration::from_millis(500));
    if how.saved_elsewhere {
        // Brought down to this computer before the program saves (the app's own sync, then a
        // look at the folder): the folder shows the other device's version, which the program,
        // holding the one it opened, never read.
        folder.cloud.saved_elsewhere();
        folder.cloud.sync();
        let _ = folder.here();
        std::thread::sleep(Duration::from_millis(1100));
    }
    for (n, save) in s.saves.iter().enumerate() {
        if n > 0 {
            std::thread::sleep(how.gap);
        }
        folder.replay(save);
    }
    folder.replay(&s.close);
    folder.settle();
}

/// The document is still one file at Apple, its own id, written over in place with the last
/// save, and nothing else went to Apple.
fn one_file(folder: &Folder, s: &Session) {
    let cloud = &folder.cloud;
    let said = cloud.log();
    let what = format!(
        "{}: Apple heard {said:?}, refused {:?}; Apple has {:?}; here {:?}",
        s.app,
        cloud.refused.lock().unwrap(),
        cloud.names(),
        folder.here()
    );
    assert!(!said.is_empty(), "nothing reached Apple: {what}");
    assert!(
        said.iter().all(|l| *l == format!("replace {}", s.doc)),
        "only writes into the document itself, never an upload, rename or delete: {what}"
    );
    assert!(
        cloud.refused.lock().unwrap().is_empty(),
        "no write over a version that was not Apple's: {what}"
    );
    let mut want = vec![s.doc.to_string(), OTHER.to_string()];
    want.sort();
    assert_eq!(cloud.names(), want, "one file, nothing beside it: {what}");
    assert_eq!(
        cloud.file(s.doc).map(|f| f.drivewsid),
        Some(DOC.to_string()),
        "the same file at Apple: {what}"
    );
    let last = s.saved.last().unwrap();
    assert_eq!(
        cloud.bytes_of(s.doc).as_ref(),
        Some(last),
        "Apple has the last save: {what}"
    );
    want.extend(s.kept_here.iter().cloned());
    want.sort();
    assert_eq!(folder.here(), want, "here as at Apple: {what}");
    assert_eq!(
        &std::fs::read(folder.path().join(s.doc)).unwrap(),
        last,
        "{what}"
    );
}

/// A save over another device's: exactly one conflicted copy, holding this computer's save, the
/// other device's document left as it saved it, nothing deleted or renamed.
fn one_copy(folder: &Folder, s: &Session) {
    let cloud = &folder.cloud;
    let said = cloud.log();
    let what = format!(
        "{}: Apple heard {said:?}, refused {:?}; Apple has {:?}; here {:?}",
        s.app,
        cloud.refused.lock().unwrap(),
        cloud.names(),
        folder.here()
    );
    let (stem, ext) = s.doc.rsplit_once('.').unwrap();
    let copies: Vec<String> = cloud
        .names()
        .into_iter()
        .filter(|n| n.starts_with(&format!("{stem} (conflicted copy ")) && n.ends_with(ext))
        .collect();
    assert_eq!(copies.len(), 1, "exactly one conflicted copy: {what}");
    assert!(
        said.iter()
            .all(|l| l.starts_with("upload ") || l.starts_with("replace ")),
        "nothing deleted or renamed at Apple: {what}"
    );
    assert_eq!(
        said.iter().filter(|l| l.starts_with("upload ")).count(),
        1,
        "the copy uploaded once: {what}"
    );
    assert!(
        !said.iter().any(|l| *l == format!("replace {}", s.doc)),
        "the other device's document never written over: {what}"
    );
    assert_eq!(cloud.bytes_of(s.doc).as_deref(), Some(THEIRS), "{what}");
    assert_eq!(
        cloud.bytes_of(&copies[0]).as_ref(),
        s.saved.last(),
        "the copy holds this computer's save: {what}"
    );
    let mut want = vec![s.doc.to_string(), copies[0].clone(), OTHER.to_string()];
    want.sort();
    assert_eq!(cloud.names(), want, "{what}");
}

/// `name`'s session saved three times, 700 ms apart, over a document nobody else changed, while
/// each write to Apple takes 1.5 s: every save after the first lands while the last is still on
/// its way (#169).
fn saves_one_file(name: &str) {
    let s = patterns::session(name, 3);
    let cloud = Cloud::with(Some(s.doc));
    *cloud.slow.lock().unwrap() = Duration::from_millis(1500);
    let Some(folder) = Folder::mount(&cloud) else {
        return;
    };
    play(
        &folder,
        &s,
        Play {
            gap: Duration::from_millis(700),
            ..Play::default()
        },
    );
    one_file(&folder, &s);
}

/// `name`'s session saved once over a document another device saved after the program opened
/// it here.
fn conflict_is_one_copy(name: &str) {
    let s = patterns::session(name, 1);
    let cloud = Cloud::with(Some(s.doc));
    let Some(folder) = Folder::mount(&cloud) else {
        return;
    };
    play(
        &folder,
        &s,
        Play {
            saved_elsewhere: true,
            ..Play::default()
        },
    );
    one_copy(&folder, &s);
}

#[test]
fn obsidian() {
    saves_one_file("obsidian");
}

#[test]
fn vs_code() {
    saves_one_file("vscode");
}

#[test]
fn gedit() {
    saves_one_file("gedit");
}

#[test]
fn kate() {
    saves_one_file("kate");
}

#[test]
fn keepassxc() {
    saves_one_file("keepassxc");
}

#[test]
fn keepassxc_with_safe_saves_off() {
    saves_one_file("keepassxc-unsafe");
}

#[test]
fn keepass_2() {
    saves_one_file("keepass2");
}

#[test]
fn vim() {
    saves_one_file("vim");
}

#[test]
fn emacs() {
    saves_one_file("emacs");
}

#[test]
fn libreoffice() {
    saves_one_file("libreoffice");
}

#[test]
fn jetbrains_ides() {
    saves_one_file("jetbrains");
}

#[test]
fn microsoft_word() {
    saves_one_file("word");
}

#[test]
fn microsoft_excel() {
    saves_one_file("excel");
}

#[test]
fn obsidian_over_a_change_made_elsewhere() {
    conflict_is_one_copy("obsidian");
}

#[test]
fn libreoffice_over_a_change_made_elsewhere() {
    conflict_is_one_copy("libreoffice");
}

#[test]
fn microsoft_word_over_a_change_made_elsewhere() {
    conflict_is_one_copy("word");
}

#[test]
fn keepass_2_over_a_change_made_elsewhere() {
    conflict_is_one_copy("keepass2");
}

/// A change made on another device that the program read before saving (Obsidian reloads a note
/// that changed on disk) is no conflict: the save goes over it, as the program's next version.
#[test]
fn a_change_the_program_read_first_is_no_conflict() {
    let s = patterns::session("obsidian", 1);
    let cloud = Cloud::with(Some(s.doc));
    let Some(folder) = Folder::mount(&cloud) else {
        return;
    };
    folder.replay(&s.open);
    cloud.saved_elsewhere();
    // The app's own sync brings it down, the folder shows it, and the program reads it again.
    cloud.sync();
    let _ = folder.here();
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(std::fs::read(folder.path().join(s.doc)).unwrap(), THEIRS);
    folder.replay(&s.saves[0]);
    folder.settle();
    let said = cloud.log();
    assert_eq!(said, [format!("replace {}", s.doc)], "{said:?}");
    assert_eq!(cloud.bytes_of(s.doc).as_ref(), s.saved.last());
    assert_eq!(cloud.names(), sorted(&[s.doc, OTHER]));
}

/// Obsidian saving a note as it is typed in, every 700 ms, while each write to Apple takes
/// longer than that and Apple's listing lags its writes (#169, #593): still one file, written
/// over in place, with the last save; no conflicted copy, nothing refused.
#[test]
fn obsidian_saving_as_it_is_typed_in() {
    let s = patterns::session("obsidian", 20);
    let cloud = Cloud::with(Some(s.doc));
    *cloud.slow.lock().unwrap() = Duration::from_millis(2500);
    *cloud.lag.lock().unwrap() = Duration::from_secs(3);
    let Some(folder) = Folder::mount(&cloud) else {
        return;
    };
    play(
        &folder,
        &s,
        Play {
            gap: Duration::from_millis(700),
            ..Play::default()
        },
    );
    one_file(&folder, &s);
}

/// A new document saved again before its first save has reached Apple, by a program writing in
/// place (Obsidian) and by one renaming its temporary file over it (gedit): one upload, then
/// writes into that same file; nothing deleted, nothing uploaded twice.
#[test]
fn a_new_document_saved_again_while_it_uploads() {
    for name in ["obsidian", "gedit"] {
        let s = patterns::session(name, 3);
        let cloud = Cloud::with(None);
        *cloud.slow.lock().unwrap() = Duration::from_millis(2500);
        let Some(folder) = Folder::mount(&cloud) else {
            return;
        };
        for (n, save) in s.saves.iter().enumerate() {
            folder.replay(save);
            if n == 0 {
                // Until the first save is on its way to Apple.
                std::thread::sleep(quince_vfs::writes::SETTLE + Duration::from_millis(700));
            } else {
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        folder.settle();
        let said = cloud.log();
        let what = format!(
            "{}: Apple heard {said:?}; Apple has {:?}",
            s.app,
            cloud.names()
        );
        assert_eq!(
            said.iter().filter(|l| l.starts_with("upload ")).count(),
            1,
            "uploaded once: {what}"
        );
        assert!(
            said.iter()
                .all(|l| *l == format!("upload {}", s.doc) || *l == format!("replace {}", s.doc)),
            "nothing deleted, renamed or put beside it: {what}"
        );
        assert_eq!(cloud.names(), sorted(&[s.doc, OTHER]), "{what}");
        assert_eq!(cloud.bytes_of(s.doc).as_ref(), s.saved.last(), "{what}");
    }
}

/// `rsync -a` and `cp -p`: a file written, given its source's date, and (rsync) renamed into
/// place. The folder shows that date while it waits and sends it with the file, so Apple files
/// it under that date and the next rsync finds it unchanged. Before, the date was dropped:
/// every copy was dated "now" at Apple, and every rsync sent every file again.
#[test]
fn a_date_a_program_gives_a_file_is_kept_and_sent() {
    let cloud = Cloud::with(None);
    let Some(folder) = Folder::mount(&cloud) else {
        return;
    };
    let when = std::time::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    let scratch = folder.path().join(".copied.txt.Xq81b2");
    std::fs::write(&scratch, b"copied with its date").unwrap();
    std::fs::File::open(&scratch)
        .unwrap()
        .set_modified(when)
        .unwrap();
    let path = folder.path().join("copied.txt");
    std::fs::rename(&scratch, &path).unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        when,
        "shown at its date while it waits"
    );
    folder.settle();
    assert_eq!(
        cloud.file("copied.txt").and_then(|f| f.modified_at),
        Some(1_600_000_000),
        "filed at Apple under its date; Apple heard {:?}",
        cloud.log()
    );
}

/// A file read back right after its save reached Apple holds that save, while Apple's listing
/// still shows the version before it (#593): the folder never goes back to a version this
/// computer has written past. Before, it showed and served the old bytes until the listing
/// caught up, and a save made from them went over that old version, refused as a conflict.
#[test]
fn a_save_reads_back_while_apples_listing_is_behind() {
    let s = patterns::session("obsidian", 1);
    let cloud = Cloud::with(Some(s.doc));
    *cloud.lag.lock().unwrap() = Duration::from_secs(60);
    let Some(folder) = Folder::mount(&cloud) else {
        return;
    };
    folder.replay(&s.open);
    folder.replay(&s.saves[0]);
    folder.settle();
    assert_eq!(cloud.log(), [format!("replace {}", s.doc)]);
    // Listed again (the app's sync, a file manager): Apple's listing still has the old version.
    cloud.sync();
    *cloud.library.lock().unwrap() = cloud.listed();
    let _ = folder.here();
    std::thread::sleep(Duration::from_millis(1100));
    let path = folder.path().join(s.doc);
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        s.saved[0].len() as u64
    );
    assert_eq!(&std::fs::read(&path).unwrap(), &s.saved[0]);
}

/// A program saving again after its save went beside another device's as a conflicted copy,
/// without ever reading that device's version (Obsidian goes on with the note it has): every
/// later save goes into that one copy. Never over the other device's file, which keeps the
/// original name, and never beside it as one more copy per save.
#[test]
fn saving_again_after_a_conflict_goes_into_the_one_copy() {
    let s = patterns::session("obsidian", 3);
    let cloud = Cloud::with(Some(s.doc));
    let Some(folder) = Folder::mount(&cloud) else {
        return;
    };
    folder.replay(&s.open);
    cloud.saved_elsewhere();
    cloud.sync();
    let _ = folder.here();
    std::thread::sleep(Duration::from_millis(1100));
    for save in &s.saves {
        folder.replay(save);
        folder.settle();
    }
    let said = cloud.log();
    let what = format!(
        "Apple heard {said:?}; Apple has {:?}; here {:?}",
        cloud.names(),
        folder.here()
    );
    assert_eq!(cloud.bytes_of(s.doc).as_deref(), Some(THEIRS), "{what}");
    assert!(
        !said.iter().any(|l| *l == format!("replace {}", s.doc)),
        "the other device's file never written over: {what}"
    );
    let copies: Vec<String> = cloud
        .names()
        .into_iter()
        .filter(|n| n.contains("(conflicted copy "))
        .collect();
    assert_eq!(copies.len(), 1, "one conflict, one copy: {what}");
    assert_eq!(
        said.iter().filter(|l| l.starts_with("upload ")).count(),
        1,
        "{what}"
    );
    assert_eq!(
        cloud.bytes_of(&copies[0]).as_ref(),
        s.saved.last(),
        "the last save in it: {what}"
    );
    assert_eq!(
        folder.here(),
        sorted(&[s.doc, &copies[0], OTHER]),
        "here as at Apple: {what}"
    );
    assert_eq!(
        std::fs::read(folder.path().join(s.doc)).unwrap(),
        THEIRS,
        "the original name has the other device's version here too: {what}"
    );
}
