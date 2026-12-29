//! The start: the process made ready, the data folder kept private, the session read from the
//! keyring and the library opened.

use crate::state::{Auth, Data, SessionFacts};
use crate::{crash, hour_cycle, library_lock, rollback, timing};
use quince_auth::Client;
use quince_core::Library;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::Manager;

/// Everything Quince keeps — the library, every photo, the session's cookies — in a folder only
/// its owner can open. Made with the system's usual permissions it was readable by every user
/// of the computer, and the cookies are a signed-in iCloud session. Everything inside is covered
/// at once: nothing in a folder can be reached without opening the folder.
///
/// What is directly inside is made the owner's alone too — the library and its journal, each
/// folder of photos, notes' files, faces — so a copy or a restore that loses the outer folder's
/// mode does not leave them open to everyone. Called again once the library is open, for the
/// files the database makes as it opens.
pub(crate) fn keep_private(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            // Never through a link: its target is not this folder's to change.
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let mode = if kind.is_dir() {
                0o700
            } else if kind.is_file() {
                0o600
            } else {
                continue;
            };
            let path = entry.path();
            if std::fs::symlink_metadata(&path)
                .is_ok_and(|m| m.permissions().mode() & 0o777 != mode)
            {
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
            }
        }
    }
}

/// The library could not be opened: said in a window of its own, with where it is, and the app
/// ends — never a panic. A release build on Windows has no console, so a launch that failed
/// here showed nothing at all, every time.
pub(crate) fn cannot_start(dir: &std::path::Path, why: &str) -> ! {
    let text = format!(
        "{why}\n\nNothing in it has been changed or removed. Your library is in:\n{}",
        dir.display()
    );
    eprintln!("Skykeep couldn’t start: {text}");
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Skykeep couldn’t open your library")
        .set_description(&text)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
    std::process::exit(1)
}

/// The session read from the keyring, on a thread of its own, into the client the app holds
/// (`reading`, its lock taken before anyone could see it): until then everything that asks for
/// the session waits on that lock, and `session_facts` waits for it rather than answer from the
/// facts of a session not read yet. Counted as part of the start (`crash::start_work`): it
/// failing is a start that failed, and the start comes up only once it is done.
pub(crate) fn read_session(
    app: tauri::AppHandle,
    dir: PathBuf,
    mut reading: tokio::sync::OwnedMutexGuard<Client>,
) {
    let work = crash::start_work();
    let spawned = std::thread::Builder::new()
        .name(crash::start_thread("session"))
        .spawn(move || {
            // A panic here is written down by the crash hook as a failed start; the start then
            // ends, as it did when this ran in setup — with the client still held, so nothing
            // ever runs on the stand-in.
            let read = std::panic::catch_unwind(|| Client::new(&dir))
                .unwrap_or_else(|_| std::process::exit(101));
            let client = match read {
                Ok(client) => client,
                Err(quince_auth::Error::Io(e)) => {
                    rollback::ended();
                    cannot_start(&dir, &folder_problem(&e))
                }
                Err(e) => cannot_start(&dir, &e.to_string()),
            };
            *reading = client;
            let auth = app.state::<Auth>();
            *auth
                .known
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = SessionFacts::of(&reading);
            auth.read.store(true, Ordering::Release);
            let signed_in = reading.has_stored_session();
            drop(reading);
            timing::mark("session read");
            rollback::session_read(signed_in);
            work.done();
        });
    if let Err(e) = spawned {
        cannot_start(&PathBuf::new(), &e.to_string());
    }
}

/// The library opened on a thread of its own — its migrations run, a damaged one set aside and
/// made again — and handed to the shared lock, which `opening` holds until then: every command,
/// read and pass waits on it meanwhile, as behind any other holder. Counted as part of the
/// start, as [`read_session`] is.
pub(crate) fn open_library(app: tauri::AppHandle, dir: PathBuf, opening: library_lock::Opening) {
    let work = crash::start_work();
    let spawned = std::thread::Builder::new()
        .name(crash::start_thread("library"))
        .spawn(move || {
            // A panic: written down as a failed start, and the start ends; `opening` dropped
            // unopened never hands the empty stand-in to anything waiting (library_lock).
            let opened = std::panic::catch_unwind(|| Library::open_or_recover(&dir))
                .unwrap_or_else(|_| std::process::exit(101));
            let opened = match opened {
                Ok(opened) => opened,
                Err(e) => {
                    // A full or read-only disk is this computer's: never held against an update
                    // on trial, which was refused for good after a few such starts.
                    if e.trouble().is_some() {
                        rollback::ended();
                    }
                    cannot_start(&dir, &library_problem(&e))
                }
            };
            if let Some(aside) = &opened.set_aside {
                quiet!(
                    "the library was damaged: set aside at {} and made again ({} rows kept, {} refused)",
                    aside.display(),
                    opened.salvaged,
                    opened.refused
                );
            }
            let mut library = opened.library;
            // Settings' Time Format, for the alerts this side writes: before the library is
            // handed over, so no alert is written before it is known.
            hour_cycle::remember(
                library
                    .state(hour_cycle::CHOSEN_KEY)
                    .ok()
                    .flatten()
                    .as_deref(),
            );
            keep_private(&dir);
            // The note writer's id, set before anything can write a note.
            adopt_writer(&mut library);
            opening.open(&app.state::<Data>().0, library);
            timing::mark("library open");
            rollback::library_open();
            work.done();
        });
    if let Err(e) = spawned {
        cannot_start(&PathBuf::new(), &e.to_string());
    }
}

/// Why the library would not open, as a person can act on it.
pub(crate) fn library_problem(e: &quince_core::Error) -> String {
    e.trouble().map_or_else(|| e.to_string(), trouble_words)
}

/// [`library_problem`] for the folder itself.
pub(crate) fn folder_problem(e: &std::io::Error) -> String {
    quince_core::io_trouble(e).map_or_else(
        || format!("Skykeep’s folder couldn’t be used: {e}"),
        trouble_words,
    )
}

fn trouble_words(t: quince_core::Trouble) -> String {
    match t {
        quince_core::Trouble::Full => "The disk is full. Free some space, then open Skykeep again.",
        quince_core::Trouble::ReadOnly => {
            "Skykeep can’t write to its folder. Check that the folder below, and the disk it is \
             on, can be written to, then open Skykeep again."
        }
        quince_core::Trouble::Busy => {
            "Another program is holding the library — most likely another Skykeep still \
             closing. Wait a moment, then open Skykeep again."
        }
    }
    .to_string()
}

/// Where this installation's writer id is kept.
const WRITER_KEY: &str = "documents.writer";

/// Give note and reminder edits this installation's own writer id.
///
/// Apple's devices merge a note by who wrote which characters, so every edit made here is
/// signed. The same id every run keeps a note's list of writers from growing by one each time
/// the app starts; a different id on every computer keeps two of them from numbering
/// characters the same way. If it cannot be stored, a fresh one for this run is still correct.
fn adopt_writer(library: &mut Library) {
    let stored = library
        .state(WRITER_KEY)
        .ok()
        .flatten()
        .and_then(|s| uuid::Uuid::parse_str(&s).ok());
    let id = stored.unwrap_or_else(|| {
        let fresh = uuid::Uuid::new_v4();
        let _ = library.set_state(WRITER_KEY, &fresh.to_string());
        fresh
    });
    quince_icloud::topotext::set_writer(*id.as_bytes());
}

/// Memory freed after work goes back to the system instead of staying with the process.
///
/// glibc gives each busy thread its own arena and keeps whatever an arena ever held. Preparing
/// photos decodes each on a blocking thread, and a decoded photo is about 23 MB, so every one of
/// the twelve threads on a 12-core machine kept one photo's worth after the work ended: measured
/// (issue #11), the engine stood at 408 MB with 33 MB of it in use, and never came down.
/// `malloc_trim` won't fix that after the fact: it gave back 19 of the 280 MB. Prevented instead:
///
/// - two arenas, so freed memory is reused rather than spread over a dozen;
/// - anything of 4 MB or more (a decoded photo, a resize buffer) mapped on its own and given back
///   the moment it is freed, never left in an arena; glibc's own threshold rises to 32 MB after
///   the first such free, which put every later photo in an arena;
/// - the top of the heap returned once 8 MB of it is free.
///
/// The same photo work then held 195 MB, and prepared 302 photos in two minutes against 275:
/// the decode buffers a thread waited on before are mapped fresh, which is cheaper than it was.
/// Set first in `main`, before any thread exists, since arenas are made as threads first
/// allocate. A `MALLOC_*` setting of the person's own (glibc reads those before `main`) wins.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub(crate) fn return_freed_memory() {
    let mine = |name: &str| std::env::var_os(name).is_some();
    // SAFETY: mallopt only adjusts glibc's allocator settings; called before any other thread.
    unsafe {
        if !mine("MALLOC_ARENA_MAX") {
            libc::mallopt(libc::M_ARENA_MAX, 2);
        }
        if !mine("MALLOC_MMAP_THRESHOLD_") {
            libc::mallopt(libc::M_MMAP_THRESHOLD, 4 << 20);
        }
        if !mine("MALLOC_TRIM_THRESHOLD_") {
            libc::mallopt(libc::M_TRIM_THRESHOLD, 8 << 20);
        }
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub(crate) fn return_freed_memory() {}

/// Room for every file and connection a busy moment needs. A desktop session starts a program
/// with a soft limit of 1024 open files (systemd's default, kept for programs that still use
/// select()); the hard limit is far higher and the process may raise its own soft limit to it,
/// as browsers do. Skykeep never uses select(): GLib, WebKit and tokio wait with poll and
/// epoll. Out of descriptors, GTK3 on Wayland could not make a frame's shared-memory buffer
/// and crashed on the NULL it got back (issue #17; crate::fetching bounds the cause).
#[cfg(unix)]
pub(crate) fn enough_open_files() {
    // SAFETY: reads and sets this process's own limit; called before any other thread.
    unsafe {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
            return;
        }
        // Up to the hard limit, and no further than a generous ceiling.
        let wanted = limit.rlim_max.min(1 << 16);
        if limit.rlim_cur < wanted {
            limit.rlim_cur = wanted;
            libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn enough_open_files() {}

#[cfg(test)]
mod tests {
    use super::*;

    /// rfd 0.16.0 (and 0.17.x up to at least 0.17.2) hands a message dialog's text to GTK as a
    /// printf format, so a `%s` or `%n` in it garbles or crashes the dialog. Both Skykeep's
    /// dialogs carry text that isn't ours: the library path in `cannot_start`, and a file name in
    /// Send to iPhone's question (through tauri-plugin-dialog). 0.16.1 passes it through `"%s"`
    /// (PolyMeilex/rfd#353). Any other rfd fails here until its GTK message dialog is checked.
    /// By hand: Send to iPhone a big file named `100%s%n.jpg`; the question shows the name as is.
    #[test]
    fn rfd_passes_dialog_text_as_text_not_a_format() {
        let lock = include_str!("../../Cargo.lock").replace("\r\n", "\n");
        let rfds: Vec<&str> = lock
            .split("[[package]]")
            .filter(|p| p.contains("\nname = \"rfd\"\n"))
            .collect();
        assert!(!rfds.is_empty(), "rfd in Cargo.lock");
        for entry in rfds {
            assert!(
                entry.contains("\nversion = \"0.16.1\"\n"),
                "rfd moved: check its gtk3 message_dialog.rs formats the text with \"%s\" \
                 (PolyMeilex/rfd#353), then allow the version here"
            );
        }
    }

    /// Everything directly in the data folder is its owner's alone, whatever it was made with.
    #[cfg(unix)]
    #[test]
    fn the_library_and_its_folders_are_the_owners_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir_all(data.join("photos").join("thumb")).unwrap();
        std::fs::create_dir_all(data.join("note-media")).unwrap();
        for f in ["library.db", "library.db-wal", "library.db-shm"] {
            std::fs::write(data.join(f), b"x").unwrap();
            std::fs::set_permissions(data.join(f), std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        std::fs::set_permissions(data.join("photos"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        // A link inside is left alone, and so is what it leads to.
        let outside = dir.path().join("outside.txt");
        std::fs::write(&outside, b"y").unwrap();
        std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&outside, data.join("link")).unwrap();
        super::keep_private(&data);
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data), 0o700);
        for f in ["library.db", "library.db-wal", "library.db-shm"] {
            assert_eq!(mode(&data.join(f)), 0o600, "{f}");
        }
        assert_eq!(mode(&data.join("photos")), 0o700);
        assert_eq!(mode(&data.join("note-media")), 0o700);
        assert_eq!(mode(&outside), 0o644);
    }

    #[test]
    fn a_library_that_will_not_open_is_explained() {
        let io = std::io::Error::from(std::io::ErrorKind::ReadOnlyFilesystem);
        assert!(folder_problem(&io).contains("can’t write to its folder"));
        let full = quince_core::Error::Io(std::io::ErrorKind::StorageFull.into());
        assert!(library_problem(&full).starts_with("The disk is full"));
        let newer = quince_core::Error::Newer {
            found: 99,
            known: 48,
        };
        assert!(library_problem(&newer).contains("newer version of Skykeep"));
    }

    /// The packages say what the binary needs, so an older system is refused at install with
    /// the package manager's message, not at launch with `GLIBC_2.39 not found`.
    #[test]
    fn the_packages_declare_the_floor_they_are_built_for() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let depends = |kind: &str| -> Vec<String> {
            conf["bundle"]["linux"][kind]["depends"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d.as_str().unwrap().to_string())
                .collect()
        };
        let deb = depends("deb");
        assert!(deb.contains(&"libc6 (>= 2.39)".to_string()), "{deb:?}");
        assert!(deb.contains(&"libheif1 (>= 1.17)".to_string()), "{deb:?}");
        let rpm = depends("rpm");
        // In parentheses, a versioned rich dependency: bare, the bundler wrote a package literally
        // named "glibc >= 2.39", which nothing provides, and Fedora and openSUSE refused it.
        assert!(rpm.contains(&"(glibc >= 2.39)".to_string()), "{rpm:?}");
        assert!(rpm.iter().any(|d| d.contains("libheif >= 1.17")), "{rpm:?}");
    }
}
