//! An update that won't start on this PC is put back by itself: Skykeep installed with the
//! Windows installer (.exe) or the .msi.
//!
//! 0.1.55 to 0.1.58 ended in a stack overflow at the first sync on some PCs (#434, #444, #512,
//! #513). Every launch crashed the same way, and nothing could bring back the version that had
//! worked the day before: people reinstalled the same broken version, or gave up, until 0.1.59
//! reached them. The 0.1.57 safe mode didn't help: the crash was native.
//!
//! **A version proves itself.** A start has come up once a window's page has drawn, the library
//! is open and the session read, it has stayed up [`UP_AFTER`], and — signed in — a sync has
//! finished with none still running, where #512 struck (or [`PASS_WAIT`] has gone by). The
//! version is then this PC's good one (one small write, once per version), and a copy of its
//! program is kept in Local app data (`rollback\previous`), once per version, at background
//! priority. A start of a version already good here reads one small file and writes nothing.
//!
//! **A new version is on trial.** However it came — the in-app updater, a downloaded installer,
//! winget — its starts are counted: each start notes that it began, coming up ends the trial, and
//! a start that ended without coming up or quitting (a crash, a hang ended in Task Manager) is
//! counted by the next one. A launch handed to a Skykeep already running is no start, and
//! quitting is never a failure.
//!
//! **Going back.** After [`FAILED_STARTS`] starts in a row that never came up, the next launch
//! says so and opens the kept copy instead; every launch after it goes straight there, until a
//! newer version replaces the one that failed. The updater never offers that one here again
//! (updates.rs). Every launch still starts the installed program first (shortcuts, the jump
//! list and Open at Login point at it), which hands over at once. The kept copy started any
//! other way hands back to the installed program, which decides.
//!
//! **The library.** A version that changes the library's shape first copies it as the version
//! before knew it (`library.pre-v<n>.db`, quince-core, #450). The kept copy finds the newer
//! library, opens that copy instead, carries over what only this PC holds (changes not yet in
//! iCloud, uploads, this computer's settings) and sets the newer one aside, never deleting it;
//! everything else comes back from iCloud. So what a version writes must stay readable by the
//! version before: a stored setting never changes shape (a new one is added instead), and a
//! schema change is always a new migration.
//!
//! **Where it ends.** The first version to carry this has nothing kept to go back to: it keeps
//! itself once it has come up, so the update after it is the first one covered. A crash before
//! `main` (a DLL the program can't load) never reaches the hand-over; windows.yml's smoke test
//! starts every build on a clean Windows for that. The Microsoft Store's package is Windows' to
//! replace, never this program's: the Store's own gradual rollout covers it.
//!
//! Nothing is sent anywhere: the trial, its count and the copy are files on this PC.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Starts in a row that never came up before a version is given up on here. One can be bad
/// luck (a power cut mid-start); two in a row of the same new version is the update.
#[cfg_attr(not(windows), allow(dead_code))]
pub const FAILED_STARTS: u32 = 2;

/// How long a start stays up, past its first drawn page, library and session, before it has
/// come up: as long as crash.rs gives one before it stops counting it as failing.
const UP_AFTER: Duration = Duration::from_secs(15);

/// How long a signed-in start then waits for its first sync to finish before it counts as come
/// up anyway: a sync that is slow is not a version that can't start.
const PASS_WAIT: Duration = Duration::from_secs(3 * 60);

/// Skykeep's identifier: its folder in Local app data, and what the single-instance plugin's
/// window is named after (tauri.conf.json; a test holds the two together).
const IDENTIFIER: &str = "io.github.yashwanthkamireddi.Skykeep";

/// Set on the kept copy by the launch that hands over to it, naming the version it runs instead
/// of: the kept copy started without it hands back to the installed program.
#[cfg_attr(not(windows), allow(dead_code))]
const INSTEAD_OF: &str = "SKYKEEP_INSTEAD_OF";

/// The kept copy's version, written into its folder as the last thing kept.
const VERSION_FILE: &str = "version.txt";

/// What the installers put beside the program, which the kept copy needs too: everything in
/// packaging/windows/bundle-windows.json's resources (a test holds the two together). The
/// uninstaller and anything else in the folder are left out.
const KEPT_FILES: &[&str] = &["quince_thumbs.dll"];
const KEPT_FOLDERS: &[&str] = &["icons"];

/// This program's version: the same as tauri.conf.json's, which the updater compares (a test
/// holds the two together).
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What this PC knows of each version's starts, in `rollback\state.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    /// The newest version to have come up here.
    pub good: Option<String>,
    /// A version on trial, until it comes up.
    pub trial: Option<Trial>,
    /// Versions this PC went back from: never run again, never offered again.
    pub refused: Vec<String>,
    /// The installed program, as the last version to come up ran it: where the kept copy,
    /// started any other way than by a launch of it, hands back to.
    pub installed: Option<PathBuf>,
}

/// A version's starts while it is on trial.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trial {
    pub version: String,
    /// Its starts that never came up, each counted by the start after it.
    #[serde(default)]
    pub failed: u32,
    /// A start of it is under way: neither come up nor quit yet.
    #[serde(default)]
    pub running: bool,
}

/// Which program this is.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum This {
    /// The installed program, which every shortcut starts.
    Installed,
    /// The kept copy: started by a launch of the installed program (`handed`), or some other way.
    Kept { handed: bool },
}

/// What a launch does.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    /// Start this program, writing the state first when it changed.
    Start(Option<State>),
    /// Open the kept copy instead, saying why first when `tell` (the launch that gives up).
    Kept { tell: bool, state: Option<State> },
    /// The kept copy, not started by the installed program: hand back to it.
    Installed(PathBuf),
}

/// One launch decided. `me`: this program's version; `kept`: the kept copy's, when there is
/// one; `another`: a Skykeep is running already, so this launch is handed to it (migrate.rs)
/// and is no start at all.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn launch(state: &State, me: &str, kept: Option<&str>, this: This, another: bool) -> Launch {
    let back = kept.is_some_and(|k| k != me);
    if this == This::Installed && state.refused.iter().any(|r| r == me) {
        // Gone back from here: the kept copy, at once, until a newer version replaces this
        // one — even while another launch is under way (the one still showing why it went
        // back), so a second click never runs the version that can't start. With no copy left
        // (the folder removed), this one runs: there is nothing else.
        return if back {
            Launch::Kept {
                tell: false,
                state: None,
            }
        } else {
            Launch::Start(None)
        };
    }
    if another {
        return Launch::Start(None);
    }
    match this {
        This::Kept { handed: true } => return Launch::Start(None),
        This::Kept { handed: false } => {
            return state
                .installed
                .clone()
                .map_or(Launch::Start(None), Launch::Installed);
        }
        This::Installed => {}
    }
    if state.good.as_deref() == Some(me) {
        return Launch::Start(None);
    }
    let failed = match &state.trial {
        Some(t) if t.version == me => t.failed + u32::from(t.running),
        _ => 0,
    };
    let mut next = state.clone();
    if failed >= FAILED_STARTS && back {
        next.trial = None;
        next.refused.push(me.to_string());
        return Launch::Kept {
            tell: true,
            state: Some(next),
        };
    }
    next.trial = Some(Trial {
        version: me.to_string(),
        failed,
        running: true,
    });
    Launch::Start(Some(next))
}

/// This start came up: `me` is good here, run from `installed`. The state to write, when that
/// changes it — never for a version already good here.
pub fn came_up(state: &State, me: &str, installed: &Path) -> Option<State> {
    let on_trial = state.trial.as_ref().is_some_and(|t| t.version == me);
    if state.good.as_deref() == Some(me)
        && !on_trial
        && state.installed.as_deref() == Some(installed)
    {
        return None;
    }
    let mut next = state.clone();
    next.good = Some(me.to_string());
    if on_trial {
        next.trial = None;
    }
    // A version at or below this one can't come back by itself: nothing left to refuse.
    next.refused.retain(|r| newer(r, me));
    next.installed = Some(installed.to_path_buf());
    Some(next)
}

/// Quit, or ended by the system or an update as Quit ends it: not a start that failed.
pub fn quit(state: &State, me: &str) -> Option<State> {
    match &state.trial {
        Some(t) if t.version == me && t.running => {
            let mut next = state.clone();
            next.trial = Some(Trial {
                running: false,
                ..t.clone()
            });
            Some(next)
        }
        _ => None,
    }
}

/// Whether `a` is a newer version than `b`; never, when either isn't one.
fn newer(a: &str, b: &str) -> bool {
    match (semver::Version::parse(a), semver::Version::parse(b)) {
        (Ok(a), Ok(b)) => a > b,
        _ => false,
    }
}

/// Whether this PC went back from `version`: the updater never offers it here again.
pub fn refused_here(version: &str) -> bool {
    place().is_some_and(|p| read(&p.state).refused.iter().any(|r| r == version))
}

/// Whether a start whose first drawn page, library and session have been there for `waited`
/// has come up: signed in, only once a sync has finished with none still running (a window's
/// first, whether of everything or of its own app), or a long while has passed.
pub fn proven(signed_in: bool, synced: bool, waited: Duration) -> bool {
    waited >= UP_AFTER && (!signed_in || synced || waited >= UP_AFTER + PASS_WAIT)
}

/// Where this is kept: `rollback` in Skykeep's folder in Local app data, never Roaming (a
/// roaming profile would carry a program to every PC).
struct Place {
    state: PathBuf,
    previous: PathBuf,
}

fn place() -> Option<Place> {
    let base = std::env::var_os("LOCALAPPDATA").filter(|d| !d.is_empty())?;
    let base = PathBuf::from(base).join(IDENTIFIER).join("rollback");
    Some(Place {
        state: base.join("state.json"),
        previous: base.join("previous"),
    })
}

/// The state, or none when there is none yet (or it can't be read: it starts again, and a
/// version good here proves itself once more).
fn read(path: &Path) -> State {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Written whole or not at all: a crash mid-write leaves the state before.
fn write(path: &Path, state: &State) {
    let Ok(text) = serde_json::to_vec_pretty(state) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    let written = path
        .parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&tmp, text).is_ok()
        && std::fs::rename(&tmp, path).is_ok();
    if !written {
        let _ = std::fs::remove_file(&tmp);
        quiet!("rollback: the state could not be written");
    }
}

/// The kept copy's version, when a whole one is there.
fn kept_version(previous: &Path) -> Option<String> {
    std::fs::read_to_string(previous.join(VERSION_FILE))
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Whether `exe` is the kept copy's program.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_kept(exe: &Path, previous: &Path) -> bool {
    let folded = |p: &Path| p.to_string_lossy().replace('/', "\\").to_lowercase();
    exe.parent()
        .is_some_and(|dir| folded(dir) == folded(previous))
}

/// A copy of the program at `program` and what the installers put beside it, kept at `into`
/// as `version`. Made beside it first and swapped in whole, so a copy cut short (a full disk,
/// the PC turned off) leaves the one before in place.
pub fn keep(program: &Path, into: &Path, version: &str) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    let dir = program
        .parent()
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "no program folder"))?;
    let name = program
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "no program name"))?;
    let sibling = |end: &str| {
        let mut s = into.as_os_str().to_os_string();
        s.push(end);
        PathBuf::from(s)
    };
    let (part, old) = (sibling(".part"), sibling(".old"));
    // A swap cut short between its two renames: the copy before is put back first.
    if !into.exists() && old.exists() {
        std::fs::rename(&old, into)?;
    }
    let _ = std::fs::remove_dir_all(&part);
    if into.exists() {
        let _ = std::fs::remove_dir_all(&old);
        // In use (its DLL held by File Explorer): left as it is, and tried again at the next
        // start, before anything is copied.
        std::fs::rename(into, &old)?;
    }
    let copied = (|| {
        std::fs::create_dir_all(&part)?;
        std::fs::copy(program, part.join(name))?;
        for file in KEPT_FILES {
            let from = dir.join(file);
            if from.is_file() {
                std::fs::copy(&from, part.join(file))?;
            }
        }
        for folder in KEPT_FOLDERS {
            let from = dir.join(folder);
            if !from.is_dir() {
                continue;
            }
            std::fs::create_dir_all(part.join(folder))?;
            for entry in std::fs::read_dir(&from)? {
                let entry = entry?;
                if entry.file_type()?.is_file() {
                    std::fs::copy(entry.path(), part.join(folder).join(entry.file_name()))?;
                }
            }
        }
        std::fs::write(part.join(VERSION_FILE), version)?;
        std::fs::rename(&part, into)
    })();
    match copied {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&old);
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&part);
            if old.exists() {
                let _ = std::fs::rename(&old, into);
            }
            Err(e)
        }
    }
}

/// Watching this start until it comes up: set at launch for an installed copy that updates
/// itself on Windows, never anywhere else.
static ARMED: AtomicBool = AtomicBool::new(false);
static PAGE: AtomicBool = AtomicBool::new(false);
static LIBRARY: AtomicBool = AtomicBool::new(false);
/// 0 not read yet, 1 no account, 2 signed in.
static SESSION: AtomicU8 = AtomicU8::new(0);
/// A sync pass has finished in this run, and how many are running now.
static SYNCED: AtomicBool = AtomicBool::new(false);
static SYNCING: AtomicUsize = AtomicUsize::new(0);
static WATCHING: AtomicBool = AtomicBool::new(false);
/// Each change to the state, read and written in turn within this run.
static STATE: Mutex<()> = Mutex::new(());

/// Before anything else starts (main.rs, after the command-line reads): this launch decided —
/// it may open the kept copy instead and end here. Windows, a copy that updates itself; a no-op
/// anywhere else.
pub fn at_launch() {
    #[cfg(windows)]
    on_windows();
}

#[cfg(windows)]
fn on_windows() {
    if crate::updates::install_before_start() != crate::updates::Install::Here {
        return;
    }
    let (Some(place), Ok(exe)) = (place(), std::env::current_exe()) else {
        return;
    };
    let handed = std::env::var_os(INSTEAD_OF).is_some();
    if handed {
        // Not passed on to what this copy starts (an update's installer, a restart).
        std::env::remove_var(INSTEAD_OF);
    }
    let this = if is_kept(&exe, &place.previous) {
        This::Kept { handed }
    } else {
        This::Installed
    };
    let held = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let state = read(&place.state);
    // A version good here, started as installed: nothing more to read or write.
    let settled = this == This::Installed
        && state.good.as_deref() == Some(VERSION)
        && !state.refused.iter().any(|r| r == VERSION);
    if !settled {
        let kept = kept_version(&place.previous);
        let another = another_starting() || crate::migrate::running(IDENTIFIER);
        match launch(&state, VERSION, kept.as_deref(), this, another) {
            Launch::Start(next) => {
                if let Some(next) = next {
                    write(&place.state, &next);
                }
            }
            Launch::Kept { tell, state: next } => {
                if let Some(next) = next {
                    write(&place.state, &next);
                }
                drop(held);
                if tell {
                    crate::startup_guard::tell_info(&went_back(
                        VERSION,
                        kept.as_deref().unwrap_or("before"),
                    ));
                }
                start_instead(
                    &place.previous.join(exe.file_name().unwrap_or_default()),
                    true,
                );
                // It couldn't be started (removed, or held by an antivirus): this one runs.
                return;
            }
            // Only to the installed program itself: never to the kept copy (that would hand over
            // for good), nor to any other program a damaged state might name.
            Launch::Installed(installed)
                if installed.is_file()
                    && installed.file_name() == exe.file_name()
                    && !is_kept(&installed, &place.previous) =>
            {
                drop(held);
                start_instead(&installed, false);
                return;
            }
            Launch::Installed(_) => {}
        }
    }
    if this == This::Installed {
        ARMED.store(true, Ordering::SeqCst);
    }
}

/// Whether another Skykeep is starting or running: each holds a mark of its own from this
/// point for as long as it runs (Windows lets go of it when a process ends, a crash included).
/// Two launches a moment apart — a second click on an update slow to appear — are one start,
/// and the second never counts the first as failed. One running from before this mark existed
/// is found by its single-instance window (`migrate::running`).
#[cfg(windows)]
fn another_starting() -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attributes: *const c_void, owned: i32, name: *const u16) -> *mut c_void;
        fn GetLastError() -> u32;
    }
    const ERROR_ALREADY_EXISTS: u32 = 183;
    let name: Vec<u16> = format!("{IDENTIFIER}-starting")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: a NUL-terminated name that outlives the call. The handle stays open on purpose
    // for the life of the process; Windows closes it as the process ends.
    let mark = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    // SAFETY: no arguments; read at once after the call it reports on.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    !mark.is_null() && existed
}

/// What the launch that goes back says, once.
#[cfg_attr(not(windows), allow(dead_code))]
fn went_back(failed: &str, kept: &str) -> String {
    format!(
        "Skykeep {failed} couldn't start on this PC, so the version you had before, Skykeep \
         {kept}, is opening instead.\n\nEverything in your library is kept. Skykeep will offer \
         the next update when it's ready."
    )
}

/// `program` started with this launch's arguments, told whether it runs instead of this
/// version, and this launch ended. Returns only when it couldn't be started.
#[cfg(windows)]
fn start_instead(program: &Path, instead: bool) {
    let mut run = std::process::Command::new(program);
    run.args(std::env::args_os().skip(1));
    if instead {
        run.env(INSTEAD_OF, VERSION);
    } else {
        run.env_remove(INSTEAD_OF);
    }
    if run.spawn().is_ok() {
        std::process::exit(0);
    }
    quiet!("rollback: {} could not be started", program.display());
}

/// A window's page has drawn (main.rs `window_ready`): the first part of coming up.
pub fn page_drew() {
    PAGE.store(true, Ordering::SeqCst);
    #[cfg(feature = "crash-after-window")]
    proof::crash_soon();
    watch();
}

/// The library is open (main.rs `open_library`).
pub fn library_open() {
    LIBRARY.store(true, Ordering::SeqCst);
    watch();
}

/// The session is read (main.rs `read_session`): `signed_in`, a sync will follow at once.
pub fn session_read(signed_in: bool) {
    SESSION.store(if signed_in { 2 } else { 1 }, Ordering::SeqCst);
    watch();
}

/// A sync pass, counted while it runs (refresh.rs `run`): finished, whatever came of it, or
/// dropped, it no longer is.
pub struct Pass(());

impl Pass {
    pub fn begin() -> Self {
        SYNCING.fetch_add(1, Ordering::SeqCst);
        Pass(())
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        SYNCED.store(true, Ordering::SeqCst);
        SYNCING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Ending as Quit ends it (main.rs `wind_down`): a start on trial is not counted as failed.
pub fn ended() {
    if !ARMED.load(Ordering::SeqCst) {
        return;
    }
    let Some(place) = place() else { return };
    let _held = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(next) = quit(&read(&place.state), VERSION) {
        write(&place.state, &next);
    }
}

/// Once the page, the library and the session are all there: a thread of its own waits for the
/// start to come up, then settles it.
fn watch() {
    let ready = PAGE.load(Ordering::SeqCst)
        && LIBRARY.load(Ordering::SeqCst)
        && SESSION.load(Ordering::SeqCst) != 0;
    if !ARMED.load(Ordering::SeqCst) || !ready || WATCHING.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("start-proving".into())
        .spawn(|| {
            let from = Instant::now();
            loop {
                let signed_in = SESSION.load(Ordering::SeqCst) == 2;
                let synced = SYNCED.load(Ordering::SeqCst) && SYNCING.load(Ordering::SeqCst) == 0;
                if proven(signed_in, synced, from.elapsed()) {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            settle();
        });
    if spawned.is_err() {
        WATCHING.store(false, Ordering::SeqCst);
    }
}

/// This start came up: noted (once per version) and the program kept (once per version).
fn settle() {
    let (Some(place), Ok(exe)) = (place(), std::env::current_exe()) else {
        return;
    };
    {
        let _held = STATE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(next) = came_up(&read(&place.state), VERSION, &exe) {
            write(&place.state, &next);
        }
    }
    if kept_version(&place.previous).as_deref() == Some(VERSION) {
        return;
    }
    background();
    if let Err(e) = keep(&exe, &place.previous, VERSION) {
        quiet!("rollback: this version could not be kept: {e}");
    }
}

/// This thread's disk and processor work behind everything else's: the copy waits for the
/// person's own work.
#[cfg(windows)]
fn background() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn SetThreadPriority(thread: *mut std::ffi::c_void, priority: i32) -> i32;
    }
    const THREAD_MODE_BACKGROUND_BEGIN: i32 = 0x0001_0000;
    // SAFETY: the pseudo-handle for the calling thread, and a priority Windows documents for
    // exactly this; nothing is borrowed.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

#[cfg(not(windows))]
fn background() {}

/// The update windows.yml's rollback job proves this against, built with `crash-after-window`
/// and never anything else: a native crash a few seconds after the first page has drawn, a
/// stack overflow as #512's was, before the start can come up.
#[cfg(feature = "crash-after-window")]
mod proof {
    pub fn crash_soon() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let _ = std::thread::Builder::new()
                .name("crash-after-window".into())
                .spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    std::hint::black_box(deeper(0));
                });
        });
    }

    #[allow(unconditional_recursion)]
    fn deeper(depth: u64) -> u64 {
        let frame = std::hint::black_box([depth; 256]);
        deeper(depth + 1).wrapping_add(frame[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trial(version: &str, failed: u32, running: bool) -> Option<Trial> {
        Some(Trial {
            version: version.into(),
            failed,
            running,
        })
    }

    fn good(version: &str) -> State {
        State {
            good: Some(version.into()),
            ..State::default()
        }
    }

    const INSTALLED: This = This::Installed;

    /// The version good here starts with nothing read beyond the state and nothing written.
    #[test]
    fn a_good_version_starts_without_a_write() {
        assert_eq!(
            launch(&good("0.2.0"), "0.2.0", Some("0.2.0"), INSTALLED, false),
            Launch::Start(None)
        );
    }

    /// An update starts on trial; a start that never came up is counted by the next; after two
    /// the third launch says so and opens the kept copy, and the state says why.
    #[test]
    fn two_failed_starts_of_an_update_go_back_to_the_kept_copy() {
        let s = good("0.2.0");
        let Launch::Start(Some(s)) = launch(&s, "0.2.1", Some("0.2.0"), INSTALLED, false) else {
            panic!("the first start of an update is on trial");
        };
        assert_eq!(s.trial, trial("0.2.1", 0, true));
        // It crashed: the next start counts it.
        let Launch::Start(Some(s)) = launch(&s, "0.2.1", Some("0.2.0"), INSTALLED, false) else {
            panic!("one failed start is not enough");
        };
        assert_eq!(s.trial, trial("0.2.1", 1, true));
        // It crashed again: this launch goes back, and says so.
        let Launch::Kept {
            tell: true,
            state: Some(s),
        } = launch(&s, "0.2.1", Some("0.2.0"), INSTALLED, false)
        else {
            panic!("two failed starts go back");
        };
        assert_eq!(s.trial, None);
        assert_eq!(s.refused, ["0.2.1"]);
        assert_eq!(s.good.as_deref(), Some("0.2.0"));
        // Every launch after it goes straight to the kept copy, without a word or a write.
        assert_eq!(
            launch(&s, "0.2.1", Some("0.2.0"), INSTALLED, false),
            Launch::Kept {
                tell: false,
                state: None
            }
        );
        // The kept copy, handed this launch, starts as it is.
        assert_eq!(
            launch(
                &s,
                "0.2.0",
                Some("0.2.0"),
                This::Kept { handed: true },
                false
            ),
            Launch::Start(None)
        );
        // And the updater never offers it again.
        assert!(s.refused.iter().any(|r| r == "0.2.1"));
    }

    /// Quitting, by the person or as the system ends a session, is never a failed start.
    #[test]
    fn quitting_is_never_a_failed_start() {
        let s = State {
            trial: trial("0.2.1", 1, true),
            ..good("0.2.0")
        };
        let quit = quit(&s, "0.2.1").expect("the start under way ends cleanly");
        assert_eq!(quit.trial, trial("0.2.1", 1, false));
        let Launch::Start(Some(next)) = launch(&quit, "0.2.1", Some("0.2.0"), INSTALLED, false)
        else {
            panic!("still on trial");
        };
        assert_eq!(next.trial, trial("0.2.1", 1, true), "not counted");
        // Nothing to write for a version good here.
        assert_eq!(super::quit(&good("0.2.0"), "0.2.0"), None);
    }

    /// A launch handed to the Skykeep running (a Start menu entry, a file opened) is no start.
    #[test]
    fn a_second_launch_is_no_start() {
        let s = State {
            trial: trial("0.2.1", 1, true),
            ..good("0.2.0")
        };
        assert_eq!(
            launch(&s, "0.2.1", Some("0.2.0"), INSTALLED, true),
            Launch::Start(None)
        );
    }

    /// A launch while the one that went back is still saying why (or the kept copy is running)
    /// goes to the kept copy too: it never runs the version that can't start here.
    #[test]
    fn a_launch_beside_the_one_that_went_back_goes_back_too() {
        let s = State {
            refused: vec!["0.2.1".into()],
            ..good("0.2.0")
        };
        assert_eq!(
            launch(&s, "0.2.1", Some("0.2.0"), INSTALLED, true),
            Launch::Kept {
                tell: false,
                state: None
            }
        );
    }

    /// With no copy kept (the first version to carry this, or the folder removed), there is
    /// nothing to go back to: the update keeps starting, counted.
    #[test]
    fn with_nothing_kept_the_update_keeps_trying() {
        let s = State {
            trial: trial("0.2.1", 2, true),
            ..good("0.2.0")
        };
        let Launch::Start(Some(next)) = launch(&s, "0.2.1", None, INSTALLED, false) else {
            panic!("nothing to go back to");
        };
        assert_eq!(next.trial, trial("0.2.1", 3, true));
        // Nor is a copy of the same version anything to go back to.
        assert!(matches!(
            launch(&s, "0.2.1", Some("0.2.1"), INSTALLED, false),
            Launch::Start(Some(_))
        ));
    }

    /// Coming up ends the trial, notes the version, and lets go of what it went back from
    /// that is no newer; once settled, coming up again writes nothing.
    #[test]
    fn coming_up_settles_a_version_once() {
        let exe = Path::new(r"C:\Users\a\AppData\Local\Skykeep\skykeep.exe");
        let s = State {
            trial: trial("0.2.2", 1, true),
            refused: vec!["0.2.1".into(), "0.3.0".into()],
            ..good("0.2.0")
        };
        let next = came_up(&s, "0.2.2", exe).expect("the trial ends");
        assert_eq!(next.good.as_deref(), Some("0.2.2"));
        assert_eq!(next.trial, None);
        assert_eq!(next.refused, ["0.3.0"], "0.2.1 can't come back by itself");
        assert_eq!(next.installed.as_deref(), Some(exe));
        assert_eq!(came_up(&next, "0.2.2", exe), None, "no write once settled");
        // The kept copy coming up while gone back changes nothing.
        let back = State {
            refused: vec!["0.2.1".into()],
            installed: Some(exe.into()),
            ..good("0.2.0")
        };
        assert_eq!(came_up(&back, "0.2.0", exe), None);
    }

    /// A newer version after one this PC went back from is on trial as any other.
    #[test]
    fn a_newer_version_is_tried_again() {
        let s = State {
            refused: vec!["0.2.1".into()],
            ..good("0.2.0")
        };
        let Launch::Start(Some(next)) = launch(&s, "0.2.2", Some("0.2.0"), INSTALLED, false) else {
            panic!("on trial");
        };
        assert_eq!(next.trial, trial("0.2.2", 0, true));
    }

    /// The kept copy started some other way (a shortcut left from before) hands back to the
    /// installed program, which decides.
    #[test]
    fn the_kept_copy_started_by_itself_hands_back() {
        let exe = PathBuf::from(r"C:\Users\a\AppData\Local\Skykeep\skykeep.exe");
        let s = State {
            installed: Some(exe.clone()),
            ..good("0.2.0")
        };
        assert_eq!(
            launch(
                &s,
                "0.2.0",
                Some("0.2.0"),
                This::Kept { handed: false },
                false
            ),
            Launch::Installed(exe)
        );
        assert_eq!(
            launch(
                &good("0.2.0"),
                "0.2.0",
                None,
                This::Kept { handed: false },
                false
            ),
            Launch::Start(None),
            "nowhere to hand back to"
        );
    }

    /// Up only after the page, library and session have been there a while; signed in, once
    /// the first sync has finished too, or a long while has gone by.
    #[test]
    fn a_start_comes_up_after_its_first_sync() {
        assert!(!proven(false, false, Duration::from_secs(5)));
        assert!(proven(false, false, UP_AFTER));
        assert!(
            !proven(true, false, UP_AFTER),
            "the first sync is where #512 struck"
        );
        assert!(proven(true, true, UP_AFTER));
        assert!(
            !proven(true, true, Duration::from_secs(3)),
            "and not before"
        );
        assert!(proven(true, false, UP_AFTER + PASS_WAIT));
    }

    /// The state reads as written, and a file from a version that knew more (or less) still
    /// reads: what it doesn't know is left out, what's missing is as new.
    #[test]
    fn the_state_reads_across_versions() {
        let s = State {
            trial: trial("0.2.1", 1, true),
            refused: vec!["0.1.9".into()],
            installed: Some(PathBuf::from("C:/Skykeep/skykeep.exe")),
            ..good("0.2.0")
        };
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<State>(&text).unwrap(), s);
        let newer: State =
            serde_json::from_str(r#"{"good":"0.3.0","somethingNew":{"x":1}}"#).unwrap();
        assert_eq!(newer, good("0.3.0"));
        let older: State = serde_json::from_str(r#"{"trial":{"version":"0.2.1"}}"#).unwrap();
        assert_eq!(older.trial, trial("0.2.1", 0, false));
    }

    /// Kept whole and swapped in: the program, what the installers put beside it and its
    /// version, nothing else; a newer keep replaces it; a keep that fails leaves it.
    #[test]
    fn the_program_is_kept_whole() {
        let root = std::env::temp_dir().join(format!("skykeep-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let app = root.join("Skykeep");
        std::fs::create_dir_all(app.join("icons")).unwrap();
        std::fs::write(app.join("skykeep.exe"), b"v1").unwrap();
        std::fs::write(app.join("quince_thumbs.dll"), b"dll").unwrap();
        std::fs::write(app.join("icons").join("notes.ico"), b"ico").unwrap();
        std::fs::write(app.join("uninstall.exe"), b"no").unwrap();
        let into = root.join("rollback").join("previous");
        keep(&app.join("skykeep.exe"), &into, "0.2.0").unwrap();
        assert_eq!(std::fs::read(into.join("skykeep.exe")).unwrap(), b"v1");
        assert_eq!(
            std::fs::read(into.join("quince_thumbs.dll")).unwrap(),
            b"dll"
        );
        assert_eq!(
            std::fs::read(into.join("icons").join("notes.ico")).unwrap(),
            b"ico"
        );
        assert!(!into.join("uninstall.exe").exists(), "only what it needs");
        assert_eq!(kept_version(&into).as_deref(), Some("0.2.0"));
        assert!(is_kept(&into.join("skykeep.exe"), &into));
        assert!(!is_kept(&app.join("skykeep.exe"), &into));

        std::fs::write(app.join("skykeep.exe"), b"v2").unwrap();
        keep(&app.join("skykeep.exe"), &into, "0.2.1").unwrap();
        assert_eq!(std::fs::read(into.join("skykeep.exe")).unwrap(), b"v2");
        assert_eq!(kept_version(&into).as_deref(), Some("0.2.1"));
        assert!(!root.join("rollback").join("previous.old").exists());
        assert!(!root.join("rollback").join("previous.part").exists());

        // The program gone mid-update: nothing is kept, and the copy before stays.
        let missing = keep(&app.join("gone.exe"), &into, "0.2.2");
        assert!(missing.is_err());
        assert_eq!(kept_version(&into).as_deref(), Some("0.2.1"));
        assert_eq!(std::fs::read(into.join("skykeep.exe")).unwrap(), b"v2");

        // A swap cut short between its renames: the copy before comes back first.
        std::fs::rename(&into, root.join("rollback").join("previous.old")).unwrap();
        keep(&app.join("gone.exe"), &into, "0.2.2").unwrap_err();
        assert_eq!(kept_version(&into).as_deref(), Some("0.2.1"));
        std::fs::remove_dir_all(&root).ok();
    }

    /// Everything the installers put beside the program is in the kept copy too
    /// (packaging/windows/bundle-windows.json's resources).
    #[test]
    fn the_kept_copy_has_everything_the_installers_add() {
        let bundle: serde_json::Value =
            serde_json::from_str(include_str!("../../packaging/windows/bundle-windows.json"))
                .unwrap();
        let resources = bundle["bundle"]["resources"].as_object().unwrap();
        assert!(!resources.is_empty());
        for to in resources.values() {
            let to = to.as_str().unwrap();
            let kept = KEPT_FILES.contains(&to)
                || KEPT_FOLDERS
                    .iter()
                    .any(|f| to.strip_prefix(f).is_some_and(|r| r.starts_with('/')));
            assert!(kept, "{to} is installed beside the program but not kept");
        }
    }

    /// The folder, the single-instance window and the version are tauri.conf.json's.
    #[test]
    fn the_identifier_and_version_are_the_apps() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(conf["identifier"], IDENTIFIER);
        assert_eq!(conf["version"], VERSION);
    }

    /// Said plainly, with both versions.
    #[test]
    fn going_back_is_said_plainly() {
        let said = went_back("0.2.1", "0.2.0");
        assert!(
            said.starts_with("Skykeep 0.2.1 couldn't start on this PC"),
            "{said}"
        );
        assert!(said.contains("Skykeep 0.2.0, is opening instead"), "{said}");
        assert!(
            said.contains("Everything in your library is kept"),
            "{said}"
        );
    }

    #[test]
    fn versions_compare_as_versions() {
        assert!(newer("0.2.10", "0.2.9"));
        assert!(!newer("0.2.1", "0.2.1"));
        assert!(!newer("x", "0.2.1"));
    }
}
