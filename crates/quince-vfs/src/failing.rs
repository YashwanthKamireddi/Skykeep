//! How long a file saved in the Windows folder waits before it is sent again, after Apple
//! could not take it.
//!
//! Every try sends the whole file. Tried again every 25 seconds for as long as it kept failing,
//! a large file that broke off part way (a connection that drops on long uploads, a file Apple
//! takes too long to accept) went up in full every 25 seconds, all day, using the person's
//! bandwidth and data for nothing. Each try in a row now waits twice as long as the one before,
//! up to an hour. Saving the file again starts it over: that is new work the person is waiting
//! on, and the network may well be back.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The wait after the first try Apple could not take.
pub const FIRST: Duration = Duration::from_secs(25);

/// The longest wait: a file still failing after many tries is tried hourly, never given up on.
pub const LONGEST: Duration = Duration::from_secs(60 * 60);

/// The paths whose last send failed, each with how many tries in a row have.
#[derive(Debug, Default)]
pub struct Failing {
    times: HashMap<PathBuf, u32>,
}

impl Failing {
    /// One more try at `path` that Apple could not take: how long until the next.
    pub fn failed(&mut self, path: &Path) -> Duration {
        let times = self.times.entry(path.to_path_buf()).or_insert(0);
        *times = times.saturating_add(1);
        wait(*times)
    }

    /// `path` went, Apple settled it, or it was saved again: the next failure waits the
    /// shortest time again.
    pub fn forget(&mut self, path: &Path) {
        self.times.remove(path);
    }
}

/// The wait after `times` failures in a row: 25 seconds, doubling, at most an hour.
fn wait(times: u32) -> Duration {
    let doublings = times.saturating_sub(1).min(16);
    FIRST.saturating_mul(1 << doublings).min(LONGEST)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that keeps failing waits longer each time, up to an hour; saved again, it starts
    /// over at 25 seconds. Another file's failures are its own.
    #[test]
    fn a_file_that_keeps_failing_waits_longer_each_time() {
        let mut failing = Failing::default();
        let big = Path::new(r"C:\iCloud Drive\film.mov");
        assert_eq!(failing.failed(big), FIRST);
        assert_eq!(failing.failed(big), FIRST * 2);
        assert!(
            failing.failed(big) >= Duration::from_secs(100),
            "the third failure in a row waits at least 100 seconds"
        );
        for _ in 0..40 {
            assert!(failing.failed(big) <= LONGEST);
        }
        assert_eq!(failing.failed(big), LONGEST, "never more than an hour");

        let other = Path::new(r"C:\iCloud Drive\notes.txt");
        assert_eq!(failing.failed(other), FIRST, "each file counts its own");

        failing.forget(big);
        assert_eq!(failing.failed(big), FIRST, "saved again: 25 seconds again");
    }
}
