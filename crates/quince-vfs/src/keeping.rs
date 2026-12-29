//! Files kept on this computer: everything asked for (a folder, or all of iCloud Drive) brought
//! down and kept up, on every system the same way.
//!
//! One pass lists what is to be kept and fetches what is missing, a few files at a time. Before
//! each file the disk is asked: a pass never takes it below [`floor`], and stops there saying how
//! much more room it needs, rather than filling the disk and failing half way as other sync apps
//! do. What could not be done — a file Apple would not give, no room, no network — is tried again
//! by itself; what is here already is never fetched twice. The system's side only lists and
//! fetches ([`Holds`]): the Linux folder's cache (fuse.rs), File Explorer's files (cloud_keep.rs).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

const GIB: u64 = 1 << 30;

/// Files fetched at once: enough to fill a line with small files, few enough that a program
/// opening one is not kept waiting behind them.
const AT_ONCE: usize = 3;

/// This many files failing in a row is no file's own trouble (offline, Apple busy): the rest are
/// left for the next try.
const IN_A_ROW: u32 = 5;

/// How long before what could not be done is tried again.
const RETRY: Duration = Duration::from_secs(5 * 60);

/// The room always left on the disk: the smaller of a tenth of it and 10 GB.
#[must_use]
pub fn floor(total: u64) -> u64 {
    (total / 10).min(10 * GIB)
}

/// How far keeping has come, as Settings says it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Still finding out what there is to keep.
    pub listing: bool,
    pub files: u64,
    pub bytes: u64,
    pub done_files: u64,
    pub done_bytes: u64,
    /// Files that could not be fetched, tried again later.
    pub failed: u64,
    /// Stopped short of filling the disk: how many bytes more it needs.
    pub short: Option<u64>,
}

/// A file to keep: whether it is whole on this computer already.
pub struct Held<F> {
    pub file: F,
    pub size: u64,
    pub here: bool,
}

/// What a system's folder does for a pass.
pub trait Holds: Sync {
    type File: Send + Sync;
    /// Everything to keep, and whether that is all of it (a folder that could not be listed is
    /// not known, never empty).
    fn list(&self) -> (Vec<Held<Self::File>>, bool);
    /// The file is still to be kept: asked just before it is fetched.
    fn wanted(&self, file: &Self::File) -> bool;
    /// Every byte of it brought here.
    ///
    /// # Errors
    /// When Apple or the disk refuses.
    fn fetch(&self, file: &Self::File) -> Result<(), String>;
    /// The disk's free and total bytes; `None` when it cannot be asked.
    fn space(&self) -> Option<(u64, u64)>;
}

#[derive(Default)]
struct State {
    running: bool,
    again: bool,
    stopped: bool,
}

/// Passes run one at a time on a thread of their own, there only while there is something to do.
#[derive(Default)]
pub struct Runner {
    state: Mutex<State>,
    wake: Condvar,
    progress: Mutex<Progress>,
}

impl Runner {
    /// A pass asked for: now, or once more after the one under way. `pass` answers whether
    /// everything is kept; until it does, it is tried again every few minutes.
    pub fn ask(self: &Arc<Self>, pass: impl Fn(&Runner) -> bool + Send + 'static) {
        {
            let mut s = self.state();
            if s.stopped {
                return;
            }
            s.again = true;
            if s.running {
                self.wake.notify_all();
                return;
            }
            s.running = true;
        }
        let me = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("quince:keeping".into())
            .spawn(move || loop {
                me.state().again = false;
                let whole = pass(&me);
                let mut s = me.state();
                if !s.again && !s.stopped && !whole {
                    s = me
                        .wake
                        .wait_timeout_while(s, RETRY, |s| !s.again && !s.stopped)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                } else if !s.again {
                    s.running = false;
                    return;
                }
                if s.stopped {
                    s.running = false;
                    return;
                }
            });
        if started.is_err() {
            self.state().running = false;
        }
    }

    /// The folder is gone: a pass under way ends after the files it is fetching.
    pub fn stop(&self) {
        self.state().stopped = true;
        self.wake.notify_all();
    }

    #[must_use]
    pub fn progress(&self) -> Progress {
        self.progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn say(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.progress.lock().unwrap_or_else(PoisonError::into_inner));
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One pass over what `holds` keeps. Answers whether all of it is here.
    pub fn pass<H: Holds>(&self, holds: &H) -> bool {
        self.say(|p| p.listing = true);
        let (files, listed) = holds.list();
        let (mut done, mut missing) = (Progress::default(), Vec::new());
        for f in &files {
            done.files += 1;
            done.bytes += f.size;
            if f.here {
                done.done_files += 1;
                done.done_bytes += f.size;
            } else {
                missing.push(f);
            }
        }
        self.say(|p| *p = done);

        let (next, in_a_row, halt) = (
            AtomicUsize::new(0),
            AtomicU32::new(0),
            AtomicBool::new(false),
        );
        // Bytes on their way: room they will take that the disk does not know of yet.
        let (coming, landed) = (Mutex::new(0u64), Condvar::new());
        std::thread::scope(|s| {
            for _ in 0..AT_ONCE.min(missing.len()) {
                s.spawn(|| loop {
                    if halt.load(Ordering::SeqCst) || self.state().stopped {
                        return;
                    }
                    let Some(f) = missing.get(next.fetch_add(1, Ordering::SeqCst)) else {
                        return;
                    };
                    if !holds.wanted(&f.file) {
                        continue;
                    }
                    {
                        let mut on_its_way = coming.lock().unwrap_or_else(PoisonError::into_inner);
                        while let Some((free, total)) = holds.space() {
                            let room = free.saturating_sub(floor(total));
                            if room >= on_its_way.saturating_add(f.size) {
                                break;
                            }
                            // What is on its way is in part on the disk already, and counted
                            // twice: only with nothing coming is there truly no room.
                            if *on_its_way > 0 {
                                on_its_way = landed
                                    .wait(on_its_way)
                                    .unwrap_or_else(PoisonError::into_inner);
                                continue;
                            }
                            halt.store(true, Ordering::SeqCst);
                            self.say(|p| {
                                let left = p.bytes.saturating_sub(p.done_bytes);
                                p.short = Some(left.saturating_sub(room).max(1));
                            });
                            return;
                        }
                        *on_its_way += f.size;
                    }
                    let got = holds.fetch(&f.file);
                    match got {
                        Ok(()) => {
                            in_a_row.store(0, Ordering::SeqCst);
                            self.say(|p| {
                                p.done_files += 1;
                                p.done_bytes += f.size;
                            });
                        }
                        Err(e) => {
                            crate::note(&format!("a file to keep on this computer: {e}"));
                            self.say(|p| p.failed += 1);
                            if in_a_row.fetch_add(1, Ordering::SeqCst) + 1 >= IN_A_ROW {
                                halt.store(true, Ordering::SeqCst);
                            }
                        }
                    }
                    *coming.lock().unwrap_or_else(PoisonError::into_inner) -= f.size;
                    landed.notify_all();
                });
            }
        });
        let p = self.progress();
        listed && p.failed == 0 && !halt.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disk of 100 GB and a few files, each fetched taking its room from it.
    struct Disk {
        free: Mutex<u64>,
        files: Vec<u64>,
        here: Mutex<Vec<usize>>,
        refuses: Mutex<Vec<usize>>,
    }

    impl Disk {
        fn new(free: u64, files: &[u64]) -> Self {
            Self {
                free: Mutex::new(free * GIB),
                files: files.iter().map(|g| g * GIB).collect(),
                here: Mutex::default(),
                refuses: Mutex::default(),
            }
        }
    }

    impl Holds for Disk {
        type File = usize;
        fn list(&self) -> (Vec<Held<usize>>, bool) {
            let here = self.here.lock().unwrap();
            let files = self.files.iter().enumerate().map(|(i, &size)| Held {
                file: i,
                size,
                here: here.contains(&i),
            });
            (files.collect(), true)
        }
        fn wanted(&self, _: &usize) -> bool {
            true
        }
        fn fetch(&self, i: &usize) -> Result<(), String> {
            if self.refuses.lock().unwrap().contains(i) {
                return Err("Apple did not answer".into());
            }
            *self.free.lock().unwrap() -= self.files[*i];
            // On the disk, and still on its way to the others.
            std::thread::sleep(Duration::from_millis(20));
            self.here.lock().unwrap().push(*i);
            Ok(())
        }
        fn space(&self) -> Option<(u64, u64)> {
            Some((*self.free.lock().unwrap(), 100 * GIB))
        }
    }

    /// Keeping everything never fills the disk: it stops with 10 GB still free, says how much
    /// more it needs, and goes on from there once there is room.
    #[test]
    fn a_disk_too_small_is_never_filled() {
        let (runner, disk) = (Runner::default(), Disk::new(30, &[8, 8, 8, 8]));
        assert!(!runner.pass(&disk));
        assert_eq!(*disk.free.lock().unwrap(), 14 * GIB);
        let p = runner.progress();
        assert_eq!((p.done_files, p.files), (2, 4));
        assert_eq!(p.short, Some(12 * GIB));

        *disk.free.lock().unwrap() += 20 * GIB;
        assert!(runner.pass(&disk));
        let p = runner.progress();
        assert_eq!((p.done_files, p.short), (4, None));
        assert_eq!(disk.here.lock().unwrap().len(), 4, "none fetched twice");
    }

    /// One file Apple will not give holds up no other, and is counted and tried again.
    #[test]
    fn a_file_that_fails_holds_up_no_other() {
        let (runner, disk) = (Runner::default(), Disk::new(90, &[1, 1, 1, 1, 1]));
        disk.refuses.lock().unwrap().push(1);
        assert!(!runner.pass(&disk));
        assert_eq!(
            (runner.progress().done_files, runner.progress().failed),
            (4, 1)
        );
        disk.refuses.lock().unwrap().clear();
        assert!(runner.pass(&disk));
        assert_eq!(
            (runner.progress().done_files, runner.progress().failed),
            (5, 0)
        );
    }
}
