//! A crash written down, where the person can find it and attach it to an issue.
//!
//! A release build prints nothing anyone sees: Windows gives a GUI program no console, and a
//! desktop launch on Linux or macOS sends stderr nowhere. A panic that ended Skykeep was a window
//! that closed by itself, and the report that followed said only that (#434, #444: "crashes upon
//! opening", the log field empty). Every panic now leaves `crashes/crash-<time>.txt` in the data
//! folder — Skykeep's version, the system, the thread, the message and the line it came from —
//! and one that ends a start on Windows before the window is up says so in a message box, with
//! where the report is. A panic in a run that hasn't come up also leaves a copy in the Skykeep
//! folder in Downloads, which the bug form points at for a Skykeep that won't open. Settings › Save Diagnostic Report carries the latest few.
//!
//! A run that ended without quitting, or never came up, is found by the next start, which keeps
//! what the system recorded of that end beside the reports (win_events.rs, coredumps.rs). Every
//! start is a full one: no reduced mode after a crash, which would only hide the cause.
//!
//! Nothing is sent anywhere. A panic's message can quote what it was working on (a file's name,
//! say): the report stays on this computer until the person reads it and chooses to post it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::OnceLock;

/// The folder's name in the data folder.
const FOLDER: &str = "crashes";

/// Reports kept: the newest, so a crash on every start never fills the disk.
const KEEP: usize = 10;

/// The data folder, once the start has settled which one it is (`settle`).
static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Whether the first window is up: before then, a panic on the main thread is a start that
/// failed, and on Windows it is said in a message box.
static STARTED: AtomicBool = AtomicBool::new(false);

/// The first window is up (`started`); the start comes up once the work it waits on is done too.
static WINDOW_UP: AtomicBool = AtomicBool::new(false);

/// A start's own work still running off the main thread (`start_work`): reading the session
/// from the keyring, opening the library.
static START_WORK: AtomicUsize = AtomicUsize::new(0);

/// What a start's own threads are named after (`start_thread`): a panic on one before the start
/// came up is a start that failed, as one on the main thread is.
const START_THREAD: &str = "starting-";

/// Starts in a row that never came up, kept in the crashes folder.
const STARTS: &str = "starts";

/// A start this long past its first window is a start that came up.
const UP_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

/// The folder in Downloads a report of a Skykeep that won't open goes to.
const DOWNLOADS_FOLDER: &str = "Skykeep";

/// Written as a run starts (the start's time, in seconds), removed as it quits (`ended`): found
/// by the next start, the run before ended without quitting: a crash beyond the panic hook, in
/// native code or WebView2, or the process killed.
const RUNNING: &str = "running";

/// When the run before this one started, when it ended without quitting (`begin`).
static UNCLEAN_SINCE: OnceLock<Option<i64>> = OnceLock::new();

/// Every panic written down from now on, each before whatever ran for panics until now (the
/// standard message on stderr, and anything set earlier).
pub fn install() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("unnamed");
        let message = message(info.payload());
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let text = report(thread, &message, &place);
        let saved = save(&text);
        // A start that failed — a panic on the main thread before the first window — is a
        // Skykeep that won't open: its report goes where the person will find it too (the bug
        // form says where). A panic elsewhere is caught (a command, a Drive folder request)
        // or ends its own thread, and Skykeep goes on: it is not one, and the copy that said
        // "Skykeep couldn't start" was untrue.
        let failed_start = is_start_thread(thread) && !STARTED.load(Ordering::SeqCst);
        let shown = if failed_start {
            save_to_downloads(&text)
        } else {
            None
        };
        before(info);
        if failed_start {
            startup_guard_said(&message, &place, shown.as_deref().or(saved.as_deref()));
        }
    }));
}

/// The data folder this run uses, known once the start has found it (main.rs `state_dir`).
pub fn settle(dir: &Path) {
    let _ = DIR.set(dir.to_path_buf());
}

/// This start counted, in the primary Skykeep only (a second launch handed to the running one
/// never reaches here): the next start can tell whether this one came up.
pub fn begin() {
    let Some(dir) = folder() else { return };
    let path = dir.join(STARTS);
    let before = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    let next = before.saturating_add(1);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&path, next.to_string());
    // The run before ended uncleanly if it never came up, or never quit.
    let running = dir.join(RUNNING);
    let since = std::fs::read_to_string(&running)
        .ok()
        .map(|s| s.trim().parse::<i64>().unwrap_or(0));
    let _ = UNCLEAN_SINCE.set(unclean_since(before, since));
    let _ = std::fs::write(&running, jiff::Timestamp::now().as_second().to_string());
    forget_safe_start();
}

/// The WebView2 folder 0.1.57 and 0.1.58 made for a start after two that failed, with the
/// graphics card off; Skykeep has no such start now, so the folder goes.
fn forget_safe_start() {
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = std::path::PathBuf::from(local)
            .join("io.github.yashwanthkamireddi.Skykeep")
            .join("EBWebView-safe");
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// When the run before started, if it ended uncleanly: it never came up (`failed` starts in a
/// row), or its `running` mark (holding its start's time, `0` when unreadable) was still there.
/// `Some(0)` when that time is not known.
fn unclean_since(failed: u32, running: Option<i64>) -> Option<i64> {
    match (failed, running) {
        (_, Some(at)) => Some(at),
        (0, None) => None,
        (_, None) => Some(0),
    }
}

/// When the run before this one started, if it ended without quitting: what the system recorded
/// of its end is read from then on (win_events.rs).
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn unclean_since_start() -> Option<i64> {
    UNCLEAN_SINCE.get().copied().flatten()
}

/// The crashes folder, where crash notes from the system's own records are kept beside panic
/// reports, and read with them (`recent`).
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn notes_folder() -> Option<PathBuf> {
    folder()
}

/// Skykeep quit, by the person or the system: the next start finds no `running` mark.
pub fn ended() {
    if let Some(dir) = folder() {
        let _ = std::fs::remove_file(dir.join(RUNNING));
    }
}

/// Whether a panic on `thread` before the start came up ends the start: the main thread, and
/// the threads doing the start's own work (`start_thread`).
fn is_start_thread(thread: &str) -> bool {
    thread == "main" || thread.starts_with(START_THREAD)
}

/// The name for a thread doing part of the start (`what`) away from the main thread.
pub fn start_thread(what: &str) -> String {
    format!("{START_THREAD}{what}")
}

/// Part of the start, done on a thread of its own: the start counts as come up only once every
/// part is done (`StartWork::done`) and the first window is up. The session and the library used
/// to be made on the main thread before any window; a failure in either was a failed start, and
/// still is, though the window now appears first.
pub fn start_work() -> StartWork {
    START_WORK.fetch_add(1, Ordering::SeqCst);
    StartWork(())
}

/// One part of the start still running (`start_work`). Never done (it panicked, or the start
/// ended), the start never comes up.
pub struct StartWork(());

impl StartWork {
    pub fn done(self) {
        START_WORK.fetch_sub(1, Ordering::SeqCst);
        come_up_if_ready();
    }
}

/// The first window is up: once the start's own work is done too, a panic from then on is not
/// a failed start, and once it has stayed up a little the start counts as one that came up.
pub fn started() {
    WINDOW_UP.store(true, Ordering::SeqCst);
    come_up_if_ready();
}

fn come_up_if_ready() {
    if !WINDOW_UP.load(Ordering::SeqCst) || START_WORK.load(Ordering::SeqCst) != 0 {
        return;
    }
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("start-came-up".into())
        .spawn(|| {
            std::thread::sleep(UP_AFTER);
            came_up();
        });
}

/// Skykeep quit by the person (or came up): no start in a row is failing.
pub fn came_up() {
    if let Some(dir) = folder() {
        let _ = std::fs::remove_file(dir.join(STARTS));
    }
}

/// The newest reports, newest first, at most `n`: their text, for the diagnostic report.
pub fn recent(n: usize) -> Vec<String> {
    let Some(dir) = folder() else {
        return Vec::new();
    };
    let mut files = reports(&dir);
    files.reverse();
    files
        .into_iter()
        .take(n)
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect()
}

/// A panic's message: what `panic!` was given, when it was text.
fn message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".into())
}

fn report(thread: &str, message: &str, place: &str) -> String {
    format!(
        "Skykeep {version} crashed\nSystem: {os} {arch}\nWhen: {when}\nThread: {thread}\n\
         Where: {place}\nWhat: {message}\n\nBacktrace:\n{trace}\n",
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        when = jiff::Timestamp::now(),
        trace = std::backtrace::Backtrace::force_capture(),
    )
}

/// Written, and the oldest past `KEEP` removed. Answers where. Never panics: it runs inside a
/// panic, where a second one ends the process at once.
fn save(text: &str) -> Option<PathBuf> {
    let dir = folder()?;
    std::fs::create_dir_all(&dir).ok()?;
    let at = jiff::Timestamp::now();
    // Seconds and the nanoseconds within them, so two panics in one second (two threads) are
    // two files, and the names sort as the crashes happened.
    let path = dir.join(format!(
        "crash-{}-{:09}.txt",
        at.as_second(),
        at.subsec_nanosecond()
    ));
    std::fs::write(&path, text).ok()?;
    trim(&dir);
    Some(path)
}

/// Downloads where the system names none: on Linux the folder is read from
/// `~/.config/user-dirs.dirs`, which a minimal desktop (Hyprland, sway without
/// xdg-user-dirs) never writes, and every save to Downloads failed there. A Snap's `$HOME` is
/// its own folder, so the person's real one (`SNAP_REAL_HOME`) is used. Made when it is used.
pub fn downloads_fallback() -> Option<PathBuf> {
    std::env::var_os("SNAP_REAL_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .map(|home| home.join("Downloads"))
}

/// A copy of a report in the Skykeep folder in Downloads, for a Skykeep that won't open: the one
/// file the bug form asks for then. The home folder and the user's name are taken out (plain
/// replacements: this runs inside a panic, where nothing may panic again); a file's name that the
/// panic's message quotes is not, so the file says to read it first. Answers where.
fn save_to_downloads(text: &str) -> Option<PathBuf> {
    let dir = dirs::download_dir()
        .or_else(downloads_fallback)?
        .join(DOWNLOADS_FOLDER);
    std::fs::create_dir_all(&dir).ok()?;
    let at = jiff::Timestamp::now();
    let path = dir.join(format!(
        "Skykeep crash {}.txt",
        at.strftime("%Y-%m-%d %H.%M.%S")
    ));
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .ok();
    let text = for_downloads(text, dirs::home_dir().as_deref(), user.as_deref());
    std::fs::write(&path, text).ok()?;
    Some(path)
}

/// A report as the Downloads copy has it: a line on reading it first, the home folder as `~`
/// and the user's name as `<user>` (only names of three letters or more: a shorter one would
/// take out parts of words).
fn for_downloads(text: &str, home: Option<&Path>, user: Option<&str>) -> String {
    let mut out = text.to_string();
    if let Some(home) = home.map(|h| h.to_string_lossy().into_owned()) {
        if home.len() > 1 {
            out = out.replace(&home, "~");
        }
    }
    if let Some(user) = user.filter(|u| u.chars().count() >= 3) {
        out = out.replace(user, "<user>");
    }
    format!(
        "Skykeep couldn't start. Attach this file to a bug report at \
         github.com/YashwanthKamireddi/Skykeep/issues; read it first and remove anything you'd \
         rather not share.\n\n{out}"
    )
}

/// The oldest reports past `KEEP` removed.
fn trim(dir: &Path) {
    let files = reports(dir);
    for old in files.iter().take(files.len().saturating_sub(KEEP)) {
        let _ = std::fs::remove_file(old);
    }
}

/// Every report in the folder, oldest first.
fn reports(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt"))
        })
        .collect();
    files.sort();
    files
}

/// `crashes` in the data folder: the settled one, or before then the one Tauri will choose
/// (Local app data on Windows, as main.rs `state_dir` prefers it; the XDG data folder on Linux,
/// Flatpak's included; Application Support on macOS).
fn folder() -> Option<PathBuf> {
    if let Some(dir) = DIR.get() {
        return Some(dir.join(FOLDER));
    }
    const ID: &str = "io.github.yashwanthkamireddi.Skykeep";
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    Some(base?.join(ID).join(FOLDER))
}

/// A start that ended in a panic, said where there is no console to say it.
fn startup_guard_said(message: &str, place: &str, saved: Option<&Path>) {
    let report = saved.map_or_else(
        || "No report could be saved.".to_string(),
        |p| format!("A report was saved to:\n{}", p.display()),
    );
    crate::startup_guard::crashed(&format!(
        "Skykeep couldn't start: {message} ({place})\n\n{report}\n\nPlease attach it to a report \
         at github.com/YashwanthKamireddi/Skykeep/issues."
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panic while the session is read or the library opened, on their own threads, ends
    /// the start as one on the main thread does; one on any other thread does not.
    #[test]
    fn the_starts_own_threads_fail_a_start_as_the_main_thread_does() {
        assert!(is_start_thread("main"));
        assert!(is_start_thread(&start_thread("library")));
        assert!(is_start_thread(&start_thread("session")));
        assert!(!is_start_thread("tokio-runtime-worker"));
        assert!(
            !is_start_thread("start-came-up"),
            "the thread that marks a start come up"
        );
    }

    #[test]
    fn a_report_names_the_version_the_thread_the_place_and_the_message() {
        let r = report("main", "boom", "src/main.rs:7");
        assert!(r.starts_with(&format!("Skykeep {} crashed", env!("CARGO_PKG_VERSION"))));
        assert!(r.contains("Thread: main\n"));
        assert!(r.contains("Where: src/main.rs:7\n"));
        assert!(r.contains("What: boom\n"));
    }

    #[test]
    fn the_message_is_read_from_either_kind_of_payload() {
        let text: Box<dyn std::any::Any + Send> = Box::new("plain");
        assert_eq!(message(text.as_ref()), "plain");
        let owned: Box<dyn std::any::Any + Send> = Box::new(String::from("formatted 3"));
        assert_eq!(message(owned.as_ref()), "formatted 3");
        let other: Box<dyn std::any::Any + Send> = Box::new(7_u8);
        assert_eq!(message(other.as_ref()), "a panic without a message");
    }

    #[test]
    fn a_run_that_never_quit_or_never_came_up_is_unclean() {
        assert_eq!(unclean_since(0, None), None, "quit cleanly");
        assert_eq!(
            unclean_since(0, Some(1_796_234_000)),
            Some(1_796_234_000),
            "never quit"
        );
        assert_eq!(unclean_since(1, None), Some(0), "never came up");
        assert_eq!(
            unclean_since(2, Some(0)),
            Some(0),
            "an unreadable mark is still a mark"
        );
    }

    #[test]
    fn the_downloads_copy_leaves_out_the_home_folder_and_the_user() {
        let text = "Skykeep 0.1.58 crashed\nWhat: no library at /home/alex/.local/share/x\nThread: alex-worker";
        let out = for_downloads(text, Some(Path::new("/home/alex")), Some("alex"));
        assert!(out.starts_with("Skykeep couldn't start. Attach this file"));
        assert!(
            out.contains("What: no library at ~/.local/share/x"),
            "{out}"
        );
        assert!(out.contains("Thread: <user>-worker"), "{out}");
        assert!(!out.contains("alex"), "{out}");
        // A two-letter name is left alone rather than taken out of every word.
        let short = for_downloads("Where: src/main.rs", None, Some("ma"));
        assert!(short.contains("src/main.rs"));
    }

    #[test]
    fn only_the_newest_reports_are_kept_oldest_first() {
        let dir = std::env::temp_dir().join(format!("skykeep-crashes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..(KEEP + 3) {
            std::fs::write(
                dir.join(format!("crash-{:010}-000000000.txt", 1000 + i)),
                "x",
            )
            .unwrap();
        }
        std::fs::write(dir.join("other.txt"), "not a report").unwrap();
        assert_eq!(reports(&dir).len(), KEEP + 3);
        trim(&dir);
        let left = reports(&dir);
        assert_eq!(left.len(), KEEP);
        assert!(left[0].ends_with("crash-0000001003-000000000.txt"));
        assert!(dir.join("other.txt").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
