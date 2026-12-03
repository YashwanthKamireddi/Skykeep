//! What the system wrote down when Skykeep ended without a panic report on Linux: a crash in
//! WebKitGTK, GStreamer, libheif or any native code ends the process beyond Rust's panic hook
//! (crash.rs). Where systemd-coredump catches crashes, it records each in the journal with the
//! program, the signal and a short stack trace, in the crashed user's own journal, which that
//! user may read without root.
//!
//! On the start after a run that ended without quitting (crash.rs `unclean_since_start`), the
//! journal from that run's start, two days at most, is read through libsystemd's sd-journal API — loaded when it is there, so Skykeep
//! needs no libsystemd to start — for Skykeep's own core-dump records, each kept once as a crash
//! note in the crashes folder. Without such a record, the last lines Skykeep itself wrote to the
//! journal before the unclean end are kept instead. In Flatpak and Snap, or on a system without
//! systemd, the journal is not there to read, and nothing is noted.

/// The program names a core dump of Skykeep carries: the packages' and a source build's.
const PROGRAMS: [&str; 2] = ["skykeep", "quince-app"];

/// systemd-coredump's message ID for "process dumped core".
#[cfg(target_os = "linux")]
const COREDUMP: &str = "MESSAGE_ID=fc2e22bc6ee647b6b90729ab34a250b1";

/// How far back to look.
#[cfg(target_os = "linux")]
const LOOK_BACK_USEC: u64 = 2 * 24 * 60 * 60 * 1_000_000;

/// The most lines of a stack trace, or of Skykeep's own journal, a note keeps.
const MOST_LINES: usize = 24;

/// One core dump as systemd-coredump recorded it.
#[derive(Debug, PartialEq, Eq)]
pub struct Dump {
    /// When, in microseconds since 1970.
    pub usec: u64,
    pub exe: String,
    pub signal: String,
    /// The crashing thread's frames, from the record's message.
    pub trace: Vec<String>,
}

impl Dump {
    pub fn note(&self) -> String {
        let when = jiff::Timestamp::from_microsecond(i64::try_from(self.usec).unwrap_or(0))
            .map_or_else(|_| "unknown".into(), |t| t.to_string());
        format!(
            "Skykeep ended without a panic report; systemd-coredump recorded it\nWhen: {when}\n\
             Program: {}\nSignal: {}\n\nStack trace of the thread that crashed:\n{}\n",
            self.exe,
            self.signal,
            self.trace.join("\n")
        )
    }

    /// Named so it sorts with panic reports by time; the same dump always gets the same name.
    pub fn file_name(&self) -> String {
        format!(
            "crash-{}-{:09}.txt",
            self.usec / 1_000_000,
            (self.usec % 1_000_000) * 1000
        )
    }
}

/// Whether a core dump's program is Skykeep.
fn ours(exe: &str) -> bool {
    let name = exe.rsplit('/').next().unwrap_or(exe);
    PROGRAMS.contains(&name)
}

/// The crashing thread's frames from systemd-coredump's message: the lines after the first
/// "Stack trace of thread" up to the next blank line, trimmed, at most `MOST_LINES`.
fn first_trace(message: &str) -> Vec<String> {
    message
        .lines()
        .skip_while(|l| !l.trim_start().starts_with("Stack trace of thread"))
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .take(MOST_LINES)
        .map(|l| l.trim().to_string())
        .collect()
}

/// Skykeep's records in the journal: its core dumps of the last two days, newest first, or,
/// with none, what it wrote to the journal last.
#[cfg(target_os = "linux")]
pub enum Found {
    Dumps(Vec<Dump>),
    Lines { usec: u64, lines: Vec<String> },
    Nothing,
}

#[cfg(target_os = "linux")]
pub fn read(since_run: i64) -> Found {
    let Some(journal) = sd::Journal::open() else {
        return Found::Nothing;
    };
    // SAFETY: getuid has no failure and touches nothing.
    let uid = unsafe { libc::getuid() };
    let since = now_usec().saturating_sub(LOOK_BACK_USEC).max(
        u64::try_from(since_run)
            .unwrap_or(0)
            .saturating_mul(1_000_000),
    );
    let mut dumps = Vec::new();
    if journal.matches(&[COREDUMP, &format!("COREDUMP_UID={uid}")]) {
        journal.each_newest_first(since, 50, |entry| {
            let exe = entry("COREDUMP_EXE").unwrap_or_default();
            if !ours(&exe) {
                return;
            }
            dumps.push(Dump {
                usec: entry("__REALTIME")
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(0),
                exe: exe.rsplit('/').next().unwrap_or(&exe).to_string(),
                signal: entry("COREDUMP_SIGNAL_NAME")
                    .or_else(|| entry("COREDUMP_SIGNAL"))
                    .unwrap_or_default(),
                trace: first_trace(&entry("MESSAGE").unwrap_or_default()),
            });
        });
    }
    if !dumps.is_empty() {
        return Found::Dumps(dumps);
    }
    let mut lines = Vec::new();
    let mut newest = 0;
    for program in PROGRAMS {
        if !journal.matches(&[&format!("_COMM={program}"), &format!("_UID={uid}")]) {
            continue;
        }
        journal.each_newest_first(since, MOST_LINES, |entry| {
            let usec: u64 = entry("__REALTIME")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0);
            newest = newest.max(usec);
            if let Some(m) = entry("MESSAGE") {
                lines.push(m);
            }
        });
        if !lines.is_empty() {
            break;
        }
    }
    lines.reverse();
    if lines.is_empty() {
        Found::Nothing
    } else {
        Found::Lines {
            usec: newest,
            lines,
        }
    }
}

#[cfg(target_os = "linux")]
fn now_usec() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX))
}

/// After a run that ended without quitting, started at `since` (seconds; `0` when not known):
/// the journal's records from then on kept as crash notes in `dir`, each once. On a thread of
/// its own; a large journal takes a moment.
#[cfg(target_os = "linux")]
pub fn note_after_unclean(dir: std::path::PathBuf, since: i64) {
    let _ = std::thread::Builder::new()
        .name("crash-journal".into())
        .spawn(move || {
            let write = |name: String, text: String| {
                let path = dir.join(name);
                if !path.exists() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(&path, text);
                }
            };
            match read(since) {
                Found::Dumps(dumps) => {
                    for d in dumps {
                        write(d.file_name(), d.note());
                    }
                }
                Found::Lines { usec, lines } => write(
                    format!("crash-{}-999999999.txt", usec / 1_000_000),
                    format!(
                        "Skykeep ended without a panic report, and no core dump was recorded.\n\
                         Its last lines in the journal:\n{}\n",
                        lines.join("\n")
                    ),
                ),
                Found::Nothing => {}
            }
        });
}

/// libsystemd's journal reader, loaded at run time: the few calls this needs.
#[cfg(target_os = "linux")]
mod sd {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};

    type Open = unsafe extern "C" fn(*mut *mut c_void, c_int) -> c_int;
    type Close = unsafe extern "C" fn(*mut c_void);
    type AddMatch = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> c_int;
    type Flush = unsafe extern "C" fn(*mut c_void);
    type Seek = unsafe extern "C" fn(*mut c_void) -> c_int;
    type Step = unsafe extern "C" fn(*mut c_void) -> c_int;
    type GetData =
        unsafe extern "C" fn(*mut c_void, *const c_char, *mut *const c_void, *mut usize) -> c_int;
    type Realtime = unsafe extern "C" fn(*mut c_void, *mut u64) -> c_int;

    pub struct Journal {
        j: *mut c_void,
        close: Close,
        add_match: AddMatch,
        flush: Flush,
        seek_tail: Seek,
        previous: Step,
        get_data: GetData,
        realtime: Realtime,
    }

    /// Looks up one symbol of the loaded library, as the function type it is.
    ///
    /// # Safety
    /// `T` must be the symbol's real function type.
    unsafe fn symbol<T: Copy>(lib: *mut c_void, name: &CStr) -> Option<T> {
        // SAFETY: a handle dlopen gave and a NUL-terminated name.
        let p = unsafe { libc::dlsym(lib, name.as_ptr()) };
        // SAFETY: a non-null symbol of the type the caller names (the function's own size).
        (!p.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, T>(&p) })
    }

    impl Journal {
        /// The journals this user may read, or `None` without libsystemd or a journal.
        pub fn open() -> Option<Self> {
            // SAFETY: a NUL-terminated name; the library stays loaded for the process.
            let lib = unsafe {
                libc::dlopen(
                    c"libsystemd.so.0".as_ptr(),
                    libc::RTLD_NOW | libc::RTLD_LOCAL,
                )
            };
            if lib.is_null() {
                return None;
            }
            // SAFETY: each type is the symbol's C signature in sd-journal.h.
            let (open, close, add_match, flush, seek_tail, previous, get_data, realtime) = unsafe {
                (
                    symbol::<Open>(lib, c"sd_journal_open")?,
                    symbol::<Close>(lib, c"sd_journal_close")?,
                    symbol::<AddMatch>(lib, c"sd_journal_add_match")?,
                    symbol::<Flush>(lib, c"sd_journal_flush_matches")?,
                    symbol::<Seek>(lib, c"sd_journal_seek_tail")?,
                    symbol::<Step>(lib, c"sd_journal_previous")?,
                    symbol::<GetData>(lib, c"sd_journal_get_data")?,
                    symbol::<Realtime>(lib, c"sd_journal_get_realtime_usec")?,
                )
            };
            let mut j = std::ptr::null_mut();
            // SAFETY: an out pointer for the journal; flags 0 opens every journal this user may
            // read (their own, and the system's when they are in its group).
            if unsafe { open(&mut j, 0) } < 0 || j.is_null() {
                return None;
            }
            Some(Self {
                j,
                close,
                add_match,
                flush,
                seek_tail,
                previous,
                get_data,
                realtime,
            })
        }

        /// Only entries with every one of `fields` (`NAME=value`), replacing earlier matches.
        pub fn matches(&self, fields: &[&str]) -> bool {
            // SAFETY: the open journal.
            unsafe { (self.flush)(self.j) };
            fields.iter().all(|f| {
                // SAFETY: the field's bytes and length, alive for the call (sd-journal copies them).
                unsafe { (self.add_match)(self.j, f.as_ptr().cast(), f.len()) >= 0 }
            })
        }

        /// Each matching entry from the newest back to `since`, at most `most`, read through
        /// `entry(field)`; `__REALTIME` is the entry's time.
        pub fn each_newest_first(
            &self,
            since: u64,
            most: usize,
            mut each: impl FnMut(&dyn Fn(&str) -> Option<String>),
        ) {
            // SAFETY: the open journal.
            if unsafe { (self.seek_tail)(self.j) } < 0 {
                return;
            }
            for _ in 0..most {
                // SAFETY: the open journal.
                if unsafe { (self.previous)(self.j) } <= 0 {
                    break;
                }
                let mut at = 0u64;
                // SAFETY: an out value for the current entry's time.
                if unsafe { (self.realtime)(self.j, &mut at) } < 0 || at < since {
                    break;
                }
                let read = |field: &str| -> Option<String> {
                    if field == "__REALTIME" {
                        return Some(at.to_string());
                    }
                    let name = CString::new(field).ok()?;
                    let mut data = std::ptr::null();
                    let mut len = 0usize;
                    // SAFETY: the current entry; sd-journal points `data` at "FIELD=value",
                    // valid until the next call on this journal.
                    if unsafe { (self.get_data)(self.j, name.as_ptr(), &mut data, &mut len) } < 0
                        || data.is_null()
                    {
                        return None;
                    }
                    // SAFETY: `len` bytes at `data`, as sd-journal said.
                    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len) };
                    let value = bytes.get(field.len() + 1..)?;
                    Some(String::from_utf8_lossy(value).into_owned())
                };
                each(&read);
            }
        }
    }

    impl Drop for Journal {
        fn drop(&mut self) {
            // SAFETY: the journal opened in `open`, closed once.
            unsafe { (self.close)(self.j) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_skykeeps_own_dumps_count() {
        assert!(ours("/usr/bin/skykeep"));
        assert!(ours("/home/x/skykeep/target/debug/quince-app"));
        assert!(!ours("/usr/lib/xdg-desktop-portal-hyprland"));
        assert!(!ours("/usr/bin/skykeeper"));
    }

    #[test]
    fn the_crashing_threads_frames_are_kept() {
        let message = "Process 4242 (skykeep) of user 1000 dumped core.\n\n\
            Module libheif.so.1 from rpm libheif-1.19.5-1.fc41.x86_64\n\
            Stack trace of thread 4250:\n\
            #0  0x00007f3a1c2b4c3c heif_decode_image (libheif.so.1 + 0x5ac3c)\n\
            #1  0x000055d4c3a2b1f0 n/a (/usr/bin/skykeep + 0x22b1f0)\n\n\
            Stack trace of thread 4242:\n#0  0x0 poll (libc.so.6 + 0x10)\n";
        assert_eq!(
            first_trace(message),
            [
                "#0  0x00007f3a1c2b4c3c heif_decode_image (libheif.so.1 + 0x5ac3c)",
                "#1  0x000055d4c3a2b1f0 n/a (/usr/bin/skykeep + 0x22b1f0)"
            ]
        );
        assert!(first_trace("no trace here").is_empty());
    }

    #[test]
    fn a_dump_is_named_by_its_time_and_says_what_happened() {
        let d = Dump {
            usec: 1_796_234_651_571_338,
            exe: "skykeep".into(),
            signal: "SIGSEGV".into(),
            trace: vec!["#0 heif_decode_image".into()],
        };
        assert_eq!(d.file_name(), "crash-1796234651-571338000.txt");
        let note = d.note();
        assert!(note.contains("Signal: SIGSEGV"));
        assert!(note.contains("#0 heif_decode_image"));
    }

    /// The real journal of the machine running the tests, read without root: it never fails,
    /// whatever is or isn't there (a CI container has no journal at all).
    #[cfg(target_os = "linux")]
    #[test]
    fn reading_the_journal_never_fails() {
        match read(0) {
            Found::Dumps(d) => assert!(d.iter().all(|d| ours(&d.exe))),
            Found::Lines { lines, .. } => assert!(lines.len() <= MOST_LINES),
            Found::Nothing => {}
        }
    }

    /// Any program's core dumps on the machine running the tests, read through the same calls:
    /// every record read has its program and time, so the fields are read, not guessed. A
    /// machine with none (or no journal) checks nothing.
    #[cfg(target_os = "linux")]
    #[test]
    fn every_core_dump_record_read_has_its_program_and_time() {
        let Some(journal) = sd::Journal::open() else {
            return;
        };
        // SAFETY: getuid has no failure and touches nothing.
        let uid = unsafe { libc::getuid() };
        assert!(journal.matches(&[COREDUMP, &format!("COREDUMP_UID={uid}")]));
        let mut read = Vec::new();
        journal.each_newest_first(0, 5, |entry| {
            read.push((
                entry("COREDUMP_EXE"),
                entry("__REALTIME").and_then(|t| t.parse::<u64>().ok()),
                entry("MESSAGE").map(|m| first_trace(&m).len()),
            ));
        });
        println!("core dumps read: {read:?}");
        for (exe, at, _) in &read {
            assert!(
                exe.as_deref().is_some_and(|e| e.starts_with('/')),
                "{read:?}"
            );
            assert!(at.is_some_and(|t| t > 1_600_000_000_000_000), "{read:?}");
        }
    }
}
