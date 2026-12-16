//! Diagnostics, for a problem that only shows on one person's account — in a release build too,
//! and only when they turn it on: Settings › Report a Problem › Record while you reproduce it
//! turns it on while Skykeep runs, for at most 30 minutes, and Stop turns it off; nothing of it
//! lasts past a restart. Starting Skykeep with `SKYKEEP_LOG=1` turns it on for the whole run.
//!
//! It writes `diagnostics.log` in Skykeep's data folder: each request's host and path (ids put
//! as `…`, never the query), each answer's status and Apple's error codes, which cookies went
//! and came back by name, whether the jar kept each, and the account flags that explain a
//! session that will not work (new terms waiting, web access off). Never a cookie's value, a
//! token, a password, a name, an address or anything from the library — see
//! `quince_auth::diag`, which every line passes through. Nothing is sent anywhere: the person
//! reads it, and attaches it to an issue if they choose.

use serde::Serialize;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

/// The log's name in the data folder.
pub const FILE_NAME: &str = "diagnostics.log";

/// Past this, the log starts over: a run left on for days never fills the disk.
const MOST_BYTES: u64 = 4 * 1024 * 1024;

/// A recording asked for in Settings ends by itself after this long: forgotten, it would log
/// every request for the rest of the run.
pub const RECORD_FOR: Duration = Duration::from_secs(30 * 60);

static LOG: Mutex<Log> = Mutex::new(Log {
    path: None,
    file: None,
    switch: Switch::OFF,
});

/// Whether a line is written now: read before the lock, so a run with diagnostics off pays
/// one atomic load per line.
static ON: AtomicBool = AtomicBool::new(false);

/// The engine's sinks, set the first time diagnostics go on: each crate keeps the one it is
/// given for the run, and every line it sends comes through `line`, which drops it while off.
static SINKS: Once = Once::new();

struct Log {
    path: Option<PathBuf>,
    file: Option<std::fs::File>,
    switch: Switch,
}

/// Why diagnostics are on, if they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    /// `SKYKEEP_LOG=1`: the whole run.
    Environment,
    /// Settings' recording: until Stop, or `RECORD_FOR`.
    Recording,
}

/// On or off, and until when: the switch alone, apart from the file, so its rules are tested
/// without a clock or a disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Switch {
    by: Option<By>,
    until: Option<Instant>,
}

impl Switch {
    const OFF: Switch = Switch {
        by: None,
        until: None,
    };

    /// On at `now`, as `by` asks. A recording asked for while the environment has it on keeps
    /// it on for the run: nothing a recording ends turns off what the person started with.
    fn start(self, by: By, now: Instant) -> Switch {
        match (self.by, by) {
            (Some(By::Environment), _) | (_, By::Environment) => Switch {
                by: Some(By::Environment),
                until: None,
            },
            (_, By::Recording) => Switch {
                by: Some(By::Recording),
                until: Some(now + RECORD_FOR),
            },
        }
    }

    /// Off, whatever turned it on: Stop is the person's word.
    fn stop(self) -> Switch {
        Switch::OFF
    }

    /// The switch as it stands at `now`: a recording past its time is off.
    fn at(self, now: Instant) -> Switch {
        match self.until {
            Some(until) if now >= until => Switch::OFF,
            _ => self,
        }
    }

    fn on(self) -> bool {
        self.by.is_some()
    }
}

/// What Settings shows: whether it is on, why, and for how many more seconds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub on: bool,
    pub by: Option<By>,
    pub seconds_left: Option<u64>,
}

fn status_of(switch: Switch, now: Instant) -> Status {
    let switch = switch.at(now);
    Status {
        on: switch.on(),
        by: switch.by,
        seconds_left: switch
            .until
            .map(|u| u.saturating_duration_since(now).as_secs()),
    }
}

/// Whether the person asked for diagnostics this run.
fn asked() -> bool {
    std::env::var("SKYKEEP_LOG").is_ok_and(|v| {
        let v = v.trim().to_ascii_lowercase();
        v == "1" || v == "true" || v == "yes" || v == "on"
    })
}

fn lock() -> MutexGuard<'static, Log> {
    LOG.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A line in the log, when it is on; nothing otherwise.
pub fn note(text: &str) {
    line(text);
}

/// Where the log is written, from the start: the data folder. Turned on for the whole run when
/// the person started Skykeep with `SKYKEEP_LOG=1`.
pub fn start(dir: &Path) {
    let path = dir.join(FILE_NAME);
    lock().path = Some(path.clone());
    if asked() {
        turn_on(By::Environment);
        eprintln!("Skykeep diagnostics: {}", path.display());
    }
}

/// Settings' Record: on for `RECORD_FOR`, or until `record_stop`.
pub fn record_start() -> Status {
    turn_on(By::Recording)
}

/// Settings' Stop: off now.
pub fn record_stop() -> Status {
    let mut log = lock();
    if log.switch.on() {
        write(&mut log, "diagnostics off: stopped");
    }
    log.switch = log.switch.stop();
    log.file = None;
    set_on(false);
    status_of(log.switch, Instant::now())
}

/// Whether it is on now, and for how long.
pub fn status() -> Status {
    let mut log = lock();
    expire(&mut log, Instant::now());
    status_of(log.switch, Instant::now())
}

/// The log file, once the data folder is known: Report a Problem carries its end.
pub fn path() -> Option<PathBuf> {
    lock().path.clone()
}

fn turn_on(by: By) -> Status {
    let now = Instant::now();
    let mut log = lock();
    let Some(path) = log.path.clone() else {
        // Before the data folder is known there is nowhere to write.
        return status_of(log.switch, now);
    };
    let was = log.switch.at(now);
    // A recording for a report starts the log afresh: it carries this recording, never lines
    // from an earlier one or an earlier version (they were kept, up to 4 MB, and went into the
    // next report unasked).
    if !was.on() && matches!(by, By::Recording) {
        log.file = None;
        let _ = std::fs::remove_file(&path);
    }
    log.switch = was.start(by, now);
    if log.file.is_none() {
        log.file = open(&path);
    }
    if !was.on() {
        let why = match log.switch.by {
            Some(By::Recording) => "recording for a report",
            _ => "SKYKEEP_LOG",
        };
        let text = format!(
            "diagnostics on ({why}): Skykeep {} on {} {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        write(&mut log, &text);
    }
    set_on(true);
    SINKS.call_once(|| {
        quince_auth::diag::set_sink(line);
        quince_vfs::set_notes(line);
        quince_icloud::set_notes(line);
        quince_icloud::set_diagnostics(refused);
        quince_auth::diag::set_quiet(quiet_line);
        quince_icloud::set_quiet(quiet_line);
    });
    status_of(log.switch, now)
}

/// Ours and `quince_auth`'s switch, together: off, the engine skips building its lines.
fn set_on(on: bool) {
    ON.store(on, Ordering::SeqCst);
    quince_auth::diag::set_on(on);
}

/// A recording past its time turned off, said in the log.
fn expire(log: &mut Log, now: Instant) {
    if log.switch.on() && !log.switch.at(now).on() {
        write(log, "diagnostics off: 30 minutes passed");
        log.switch = Switch::OFF;
        log.file = None;
        set_on(false);
    }
}

fn open(path: &Path) -> Option<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Readable by this user alone, like everything else in the data folder.
        options.mode(0o600);
    }
    options.open(path).ok()
}

/// Write one line, with the time, when it is on.
fn line(text: &str) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let mut log = lock();
    expire(&mut log, Instant::now());
    if log.switch.on() {
        write(&mut log, text);
    }
}

fn write(log: &mut Log, text: &str) {
    let too_big = log
        .file
        .as_ref()
        .and_then(|f| f.metadata().ok())
        .is_some_and(|m| m.len() > MOST_BYTES);
    if too_big {
        if let Some(path) = &log.path {
            let _ = std::fs::write(path, b"");
            log.file = open(path);
        }
    }
    let at = jiff::Timestamp::now()
        .round(jiff::Unit::Second)
        .unwrap_or_else(|_| jiff::Timestamp::now());
    if let Some(file) = log.file.as_mut() {
        let _ = writeln!(file, "{at} {text}");
    }
}

/// The app's `quiet!`: on the terminal in a development build, and in the log while it is on.
pub fn quiet(at: &'static str, line: std::fmt::Arguments<'_>) {
    if cfg!(debug_assertions) {
        eprintln!("{line}");
    }
    quiet_line(at, line);
}

/// A background loop's line (`quiet!`, the app's and the engine's) in the log while it is on:
/// what failed and why, for a report. A few a minute from each place in the code at most, so a
/// loop failing every second never fills the log, and how many were left out is said with the
/// next one written. Each passes `quince_auth::diag::public` first: no address, id or query.
fn quiet_line(at: &'static str, line: std::fmt::Arguments<'_>) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let left_out = {
        let mut limit = LIMIT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(left_out) = limit
            .get_or_insert_with(HashMap::new)
            .entry(at)
            .or_default()
            .admit(Instant::now())
        else {
            return;
        };
        left_out
    };
    let text = quince_auth::diag::public(&line.to_string());
    if left_out == 0 {
        self::line(&format!("background: {text}"));
    } else {
        self::line(&format!(
            "background: {text} (and {left_out} more like it left out)"
        ));
    }
}

/// Lines from one place in the code that the log takes in a minute.
const PER_MINUTE: u32 = 3;

/// One place's lines this minute, and those left out since the last written.
#[derive(Default)]
struct Said {
    since: Option<Instant>,
    lines: u32,
    left_out: u32,
}

impl Said {
    /// Whether a line at `now` is written, with how many were left out before it.
    fn admit(&mut self, now: Instant) -> Option<u32> {
        if self
            .since
            .is_none_or(|s| now.duration_since(s) >= Duration::from_secs(60))
        {
            self.since = Some(now);
            self.lines = 0;
        }
        if self.lines >= PER_MINUTE {
            self.left_out += 1;
            return None;
        }
        self.lines += 1;
        Some(std::mem::take(&mut self.left_out))
    }
}

static LIMIT: Mutex<Option<HashMap<&'static str, Said>>> = Mutex::new(None);

/// A refusal from one of the iCloud services: its status and Apple's codes, nothing more.
fn refused(context: &str, status: u16, body: &str) {
    line(&format!(
        "  {context} {status}: {}",
        quince_auth::diag::codes(body)
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_unless_asked_for() {
        // The test runner never sets it; a build that logged unasked would write here.
        if std::env::var_os("SKYKEEP_LOG").is_none() {
            assert!(!asked());
        }
    }

    #[test]
    fn a_recording_ends_by_itself_after_thirty_minutes() {
        let t0 = Instant::now();
        let on = Switch::OFF.start(By::Recording, t0);
        assert!(on.at(t0 + RECORD_FOR - Duration::from_secs(1)).on());
        assert!(!on.at(t0 + RECORD_FOR).on());
        let s = status_of(on, t0 + Duration::from_secs(60));
        assert_eq!(s.by, Some(By::Recording));
        assert_eq!(s.seconds_left, Some(RECORD_FOR.as_secs() - 60));
        assert!(!status_of(on, t0 + RECORD_FOR).on);
    }

    #[test]
    fn stop_turns_it_off_whatever_turned_it_on() {
        let t0 = Instant::now();
        assert_eq!(Switch::OFF.start(By::Recording, t0).stop(), Switch::OFF);
        assert_eq!(Switch::OFF.start(By::Environment, t0).stop(), Switch::OFF);
    }

    #[test]
    fn a_recording_never_shortens_a_run_the_environment_turned_on() {
        let t0 = Instant::now();
        let env = Switch::OFF.start(By::Environment, t0);
        let both = env.start(By::Recording, t0);
        assert_eq!(both.by, Some(By::Environment));
        assert!(both.at(t0 + RECORD_FOR * 4).on());
        assert_eq!(status_of(both, t0).seconds_left, None);
        // Starting again restarts the 30 minutes.
        let later = Switch::OFF
            .start(By::Recording, t0)
            .start(By::Recording, t0 + Duration::from_secs(600));
        assert!(later.at(t0 + RECORD_FOR).on());
    }

    /// The whole path, once, on the process's one log: off writes nothing, Record writes what
    /// the engine says, Stop ends it, and a line after Stop is dropped.
    #[test]
    fn recording_writes_only_while_on() {
        let dir = tempfile::tempdir().unwrap();
        if asked() {
            return;
        }
        start(dir.path());
        let log = dir.path().join(FILE_NAME);
        note("before");
        assert!(!status().on);
        assert!(!quince_auth::diag::on());
        let s = record_start();
        assert!(s.on && s.by == Some(By::Recording));
        assert!(quince_auth::diag::on());
        quince_auth::diag::note("from the engine");
        note("during");
        let s = record_stop();
        assert!(!s.on);
        assert!(!quince_auth::diag::on());
        note("after");
        quince_auth::diag::note("engine after");
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(!text.contains("before"), "{text}");
        assert!(
            text.contains("diagnostics on (recording for a report)"),
            "{text}"
        );
        assert!(text.contains("from the engine"), "{text}");
        assert!(text.contains("during"), "{text}");
        assert!(text.contains("diagnostics off: stopped"), "{text}");
        assert!(!text.contains("after"), "{text}");
        // The next recording starts the log afresh: nothing of this one goes with it.
        record_start();
        note("second");
        record_stop();
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(!text.contains("during"), "{text}");
        assert!(text.contains("second"), "{text}");
    }
}
