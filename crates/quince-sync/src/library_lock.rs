//! The library as every command shares it: one connection that writes, behind one lock, and
//! read-only connections beside it for the screens.
//!
//! A sync pass stores what it fetched with the library held: a full Notes or Photos pass, or a
//! first sync, holds it for seconds. Every screen used to read through that same lock, so
//! Notes, Reminders and Contacts drew nothing — and an autosave queued — until the pass was in.
//! WAL lets a second connection read what was committed while the writer works, so a read
//! goes to one of those instead whenever only a pass stands in its way.
//!
//! Only a pass. A change made in the window (a note saved, a reminder ticked) still comes
//! first: while anything other than a pass holds the lock or waits for it, a read waits too,
//! in turn, exactly as it always did — so a read asked for after a save never shows the
//! library from before it. A pass is one transaction (`Library::atomically`), so a reader sees
//! all of it or none of it, never half.

use quince_core::Library;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, MutexGuard, OwnedMutexGuard};

/// The most read-only connections kept open between reads. More are opened when more reads
/// run at once; past this they are closed after use rather than kept.
const KEPT_READERS: usize = 4;

/// How long [`LibraryLock::forget_readers`] waits for reads still running on a reader to end.
/// A read is a few milliseconds; this only bounds a read that never ends, so that letting go
/// of the library can never hang on one. A file still open past it is what the caller already
/// handles: a claim tries again, a removal says which file stayed.
const READS_END_WITHIN: Duration = Duration::from_secs(3);

/// The shared library: the connection that writes, and the readers beside it.
pub struct LibraryLock {
    library: Arc<Mutex<Library>>,
    /// Holders of the lock, and those waiting for it, that are not a sync pass: while there is
    /// one, a read waits its turn on the lock rather than reading beside it.
    others: AtomicUsize,
    /// Where the library's file is; `None` (an in-memory library, in tests) reads through the
    /// lock alone.
    dir: Option<PathBuf>,
    readers: std::sync::Mutex<Readers>,
    /// Told each time the last reader lent out comes back, for [`Self::forget_readers`].
    returned: std::sync::Condvar,
    /// The library is open: `false` while [`Opening`] still holds it (see
    /// [`LibraryLock::opening`]).
    open: AtomicBool,
}

/// The readers: the ones kept open between reads, and how many are out on a read now.
///
/// Windows cannot rename or delete a file any connection still has open, so before an
/// account's library is set aside or removed every reader has to be closed, the ones in the
/// middle of a read included. Each reader lent out is counted until it comes back, and comes
/// back with the era it was lent in: one lent before the readers were let go of is closed when
/// it returns, never kept on the file about to move.
#[derive(Default)]
struct Readers {
    kept: Vec<Reader>,
    lent: usize,
    era: u64,
    /// How many readers were ever opened, for the tests to tell a kept one reused.
    #[cfg(test)]
    opened: usize,
}

/// A read-only connection, and which file it was opened on: an account's library set aside
/// for another's moves the file under it, and a reader on the old one is not reused.
pub struct Reader {
    id: (u64, u64),
    library: Library,
}

impl Reader {
    /// A read-only connection on the library under `dir`, if it can be had.
    pub fn open(dir: &Path) -> Option<Self> {
        let id = identity(dir)?;
        let library = Library::open_reader(dir).ok()?;
        Some(Self { id, library })
    }

    /// Still on the file that is the library now.
    pub fn current(&self, dir: &Path) -> bool {
        identity(dir) == Some(self.id)
    }

    pub fn library(&self) -> &Library {
        &self.library
    }

    /// A number that moves each time another connection commits a change to the library, and
    /// only then (SQLite's `data_version`): what this reader last read is still what is there
    /// for as long as it stands.
    pub fn data_version(&self) -> Option<i64> {
        self.library
            .conn()
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .ok()
    }
}

fn identity(dir: &Path) -> Option<(u64, u64)> {
    let file = dir.join("library.db");
    std::fs::metadata(&file).ok().map(|m| file_identity(&m))
}

/// The library held, as `tokio::sync::MutexGuard` holds it; counted, while it is held or
/// waited for, as something a read has to wait behind.
pub struct Held<'a> {
    guard: MutexGuard<'a, Library>,
    _turn: Turn<'a>,
}

impl Deref for Held<'_> {
    type Target = Library;
    fn deref(&self) -> &Library {
        &self.guard
    }
}

impl DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut Library {
        &mut self.guard
    }
}

/// One holder or waiter counted for as long as it lives, however it ends — dropped while still
/// waiting (its task cancelled) included.
struct Turn<'a>(&'a AtomicUsize);

impl<'a> Turn<'a> {
    fn take(count: &'a AtomicUsize) -> Self {
        count.fetch_add(1, Ordering::AcqRel);
        Self(count)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl LibraryLock {
    pub fn new(library: Library, dir: Option<PathBuf>) -> Self {
        Self {
            library: Arc::new(Mutex::new(library)),
            others: AtomicUsize::new(0),
            dir,
            readers: std::sync::Mutex::new(Readers::default()),
            returned: std::sync::Condvar::new(),
            open: AtomicBool::new(true),
        }
    }

    /// The library under `dir`, to be opened elsewhere and handed over with
    /// [`Opening::open`]; usable by everyone at once, every use waiting until then.
    ///
    /// Opening a library can take long: its migrations run, and a schema change first copies
    /// the whole library aside. Done before anything else at startup, it held Skykeep's window
    /// back for all of it, and a second launch was handed to a Skykeep that showed nothing. Made
    /// this way, the window comes first and whatever needs the library waits its turn: the
    /// lock is held by the [`Opening`] from the start, so every `lock`, `read` and pass queues
    /// behind it as behind any other holder, and no reader opens the file beside it (it counts
    /// as a change of the window's, which reads wait behind) before the migrations are in.
    pub fn opening(dir: PathBuf) -> quince_core::Result<(Self, Opening)> {
        let library = Arc::new(Mutex::new(Library::in_memory()?));
        let held = Arc::clone(&library)
            .try_lock_owned()
            .expect("a lock made a line above has no other holder");
        let lock = Self {
            library,
            // The opening, counted as a holder that reads wait behind.
            others: AtomicUsize::new(1),
            dir: Some(dir),
            readers: std::sync::Mutex::new(Readers::default()),
            returned: std::sync::Condvar::new(),
            open: AtomicBool::new(false),
        };
        Ok((lock, Opening { held: Some(held) }))
    }

    /// Whether the library is open (not still being opened, see [`Self::opening`]): what a
    /// caller that reads the file on a connection of its own asks before opening one.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    fn readers(&self) -> std::sync::MutexGuard<'_, Readers> {
        self.readers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The library, to change it or to read it in turn with changes.
    pub async fn lock(&self) -> Held<'_> {
        let turn = Turn::take(&self.others);
        let guard = self.library.lock().await;
        Held { guard, _turn: turn }
    }

    /// [`Self::lock`], from a thread that is not one of the runtime's (a folder's own threads).
    pub fn blocking_lock(&self) -> Held<'_> {
        let turn = Turn::take(&self.others);
        let guard = self.library.blocking_lock();
        Held { guard, _turn: turn }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn try_lock(&self) -> Result<Held<'_>, tokio::sync::TryLockError> {
        let turn = Turn::take(&self.others);
        let guard = self.library.try_lock()?;
        Ok(Held { guard, _turn: turn })
    }

    /// The library, for a sync pass to store what it fetched as one transaction: reads carry on
    /// beside it on their own connections, seeing the library as it was until the pass is in.
    /// Only for a store made through `Library::atomically`, so no reader sees half of one.
    pub async fn lock_for_pass(&self) -> MutexGuard<'_, Library> {
        self.library.lock().await
    }

    /// Read the library: beside a pass on a read-only connection, or — while a change of the
    /// window's is held or waiting, or no reader can be had — through the lock, in turn.
    ///
    /// A read that fails on a reader is asked again through the lock, so a reader never makes
    /// a read fail that would not have failed before.
    pub async fn read<T>(
        &self,
        read: impl Fn(&Library) -> quince_core::Result<T>,
    ) -> quince_core::Result<T> {
        if let Some(Ok(found)) = self.beside(&read) {
            return Ok(found);
        }
        read(&*self.lock().await)
    }

    /// [`Self::read`], from a thread that is not one of the runtime's.
    pub fn blocking_read<T>(
        &self,
        read: impl Fn(&Library) -> quince_core::Result<T>,
    ) -> quince_core::Result<T> {
        if let Some(Ok(found)) = self.beside(&read) {
            return Ok(found);
        }
        read(&self.blocking_lock())
    }

    /// The read on a reader, when nothing but a pass stands in its way; `None` when it has to
    /// wait its turn.
    fn beside<T>(
        &self,
        read: &impl Fn(&Library) -> quince_core::Result<T>,
    ) -> Option<quince_core::Result<T>> {
        if self.others.load(Ordering::Acquire) != 0 {
            return None;
        }
        let dir = self.dir.as_deref()?;
        let lent = self.lend(dir)?;
        Some(read(lent.reader.as_ref()?.library()))
    }

    /// A reader for one read: a kept one still on the library's file, or one opened now.
    /// Counted as lent from before it is opened until it is given back (on drop, however the
    /// read ends), so [`Self::forget_readers`] waits for it.
    fn lend(&self, dir: &Path) -> Option<Lent<'_>> {
        let (kept, era) = {
            let mut readers = self.readers();
            readers.lent += 1;
            (readers.kept.pop(), readers.era)
        };
        let mut lent = Lent {
            lock: self,
            reader: None,
            era,
        };
        lent.reader = match kept {
            Some(r) if r.current(dir) => Some(r),
            // On a file that is not the library any more: let go, and a fresh one opened.
            _ => {
                #[cfg(test)]
                {
                    self.readers().opened += 1;
                }
                Reader::open(dir)
            }
        };
        lent.reader.is_some().then_some(lent)
    }

    fn give_back(&self, reader: Option<Reader>, era: u64) {
        let mut readers = self.readers();
        readers.lent -= 1;
        // Kept only if the readers have not been let go of since it was lent: one lent before
        // would hold open the file that is being moved.
        if let Some(reader) = reader {
            if era == readers.era && readers.kept.len() < KEPT_READERS {
                readers.kept.push(reader);
            }
        }
        if readers.lent == 0 {
            self.returned.notify_all();
        }
    }

    /// Close every reader before the library's files are moved or deleted: the kept ones at
    /// once, and each one out on a read as soon as that read ends, which this waits for (up to
    /// [`READS_END_WITHIN`]). Windows refuses to move a file a connection holds open.
    ///
    /// Called with the library held through [`Self::lock`], so no new read takes a reader
    /// meanwhile; a read that had already decided to read beside it is waited for here, and
    /// its reader closed rather than kept.
    pub fn forget_readers(&self) {
        let mut readers = self.readers();
        readers.era += 1;
        readers.kept.clear();
        let _ = self
            .returned
            .wait_timeout_while(readers, READS_END_WITHIN, |r| r.lent > 0)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }

    /// How many readers are open now, kept or out on a read.
    #[cfg(test)]
    fn open_readers(&self) -> usize {
        let readers = self.readers();
        readers.kept.len() + readers.lent
    }
}

/// A reader out on one read; given back when dropped, the read panicking included.
struct Lent<'a> {
    lock: &'a LibraryLock,
    reader: Option<Reader>,
    era: u64,
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        self.lock.give_back(self.reader.take(), self.era);
    }
}

/// The library being opened, held until it is: see [`LibraryLock::opening`].
pub struct Opening {
    held: Option<OwnedMutexGuard<Library>>,
}

impl Opening {
    /// Hand the opened `library` over to `lock`, the one this opening was made with: every use
    /// waiting on it goes ahead, in the order it came.
    pub fn open(mut self, lock: &LibraryLock, library: Library) {
        let Some(mut held) = self.held.take() else {
            return;
        };
        assert!(
            Arc::ptr_eq(OwnedMutexGuard::mutex(&held), &lock.library),
            "a library handed to a lock it was not opened for"
        );
        *held = library;
        lock.open.store(true, Ordering::Release);
        drop(held);
        lock.others.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Drop for Opening {
    /// Given up without a library (the library could not be opened and Skykeep is ending, or
    /// the code opening it panicked): the lock is never let go of. Let go, everything waiting
    /// would go ahead on the empty stand-in held meanwhile, and what it wrote would be lost.
    fn drop(&mut self) {
        if let Some(held) = self.held.take() {
            std::mem::forget(held);
        }
    }
}

/// Which file this is, so one moved into its place is told from it.
pub fn file_identity(m: &std::fs::Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino())
    }
    #[cfg(not(unix))]
    {
        let born = m
            .created()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        (born, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn library(dir: &Path) -> LibraryLock {
        LibraryLock::new(Library::open(dir).unwrap(), Some(dir.to_path_buf()))
    }

    fn state(l: &Library) -> quince_core::Result<Option<String>> {
        l.state("k")
    }

    /// A read while a pass holds the library answers at once, with the library as it was
    /// before the pass — never waiting for it, and never half of it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_read_never_waits_on_a_pass() {
        let dir = tempfile::tempdir().unwrap();
        let shared = Arc::new(library(dir.path()));
        shared.lock().await.set_state("k", "before").unwrap();

        let mut pass = shared.lock_for_pass().await;
        pass.conn().execute_batch("SAVEPOINT p").unwrap();
        pass.set_state("k", "during").unwrap();

        let read = tokio::time::timeout(Duration::from_secs(2), shared.read(state))
            .await
            .expect("the read waited for the pass")
            .unwrap();
        assert_eq!(read.as_deref(), Some("before"));

        pass.conn().execute_batch("RELEASE p").unwrap();
        drop(pass);
        assert_eq!(shared.read(state).await.unwrap().as_deref(), Some("during"));
    }

    /// A change of the window's waiting behind a pass keeps its turn: a read asked for after
    /// it waits too, and sees it, as it did when everything read through the lock.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_read_after_a_change_sees_the_change() {
        let dir = tempfile::tempdir().unwrap();
        let shared = Arc::new(library(dir.path()));
        shared.lock().await.set_state("k", "before").unwrap();

        let pass = shared.lock_for_pass().await;
        let writer = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                shared.lock().await.set_state("k", "saved").unwrap();
            })
        };
        // The change is queued behind the pass.
        while shared.others.load(Ordering::Acquire) == 0 {
            tokio::task::yield_now().await;
        }
        let reader = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move { shared.read(state).await.unwrap() })
        };
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!reader.is_finished(), "the read went ahead of the change");
        drop(pass);
        writer.await.unwrap();
        assert_eq!(reader.await.unwrap().as_deref(), Some("saved"));
    }

    /// A reader on a file that is no longer the library (an account's set aside, another's put
    /// in its place) is not used: the read is of the library that is there now.
    #[tokio::test]
    async fn a_reader_follows_the_library_to_a_new_file() {
        let dir = tempfile::tempdir().unwrap();
        let shared = library(dir.path());
        shared.lock().await.set_state("k", "first").unwrap();
        assert_eq!(shared.read(state).await.unwrap().as_deref(), Some("first"));

        let elsewhere = tempfile::tempdir().unwrap();
        {
            let mut held = shared.lock().await;
            *held = Library::in_memory().unwrap();
            for name in ["library.db", "library.db-wal", "library.db-shm"] {
                let _ = std::fs::rename(dir.path().join(name), elsewhere.path().join(name));
            }
            *held = Library::open(dir.path()).unwrap();
            held.set_state("k", "second").unwrap();
        }
        assert_eq!(shared.read(state).await.unwrap().as_deref(), Some("second"));
    }

    /// A library still being opened is waited for by every use — a change, a read, a pass —
    /// and none of them sees the empty stand-in held meanwhile or opens a reader on the file
    /// before its migrations are in; once it is open each goes ahead and sees it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn uses_wait_for_the_library_to_open() {
        let dir = tempfile::tempdir().unwrap();
        Library::open(dir.path())
            .unwrap()
            .set_state("k", "kept")
            .unwrap();
        let (lock, opening) = LibraryLock::opening(dir.path().to_path_buf()).unwrap();
        let shared = Arc::new(lock);
        assert!(!shared.is_open());
        assert!(shared.try_lock().is_err(), "busy while it opens");

        let read = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move { shared.read(state).await.unwrap() })
        };
        let changed = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move { shared.lock().await.set_state("j", "new").unwrap() })
        };
        let passed = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move { shared.lock_for_pass().await.state("k").unwrap() })
        };
        let blocking = {
            let shared = Arc::clone(&shared);
            std::thread::spawn(move || shared.blocking_read(state).unwrap())
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!read.is_finished(), "a read went ahead of the opening");
        assert!(!changed.is_finished(), "a change went ahead of the opening");
        assert!(!passed.is_finished(), "a pass went ahead of the opening");
        assert!(
            !blocking.is_finished(),
            "a blocking read went ahead of the opening"
        );
        assert!(shared.open_readers() == 0, "no reader opened");

        opening.open(&shared, Library::open(dir.path()).unwrap());
        assert!(shared.is_open());
        assert_eq!(read.await.unwrap().as_deref(), Some("kept"));
        changed.await.unwrap();
        assert_eq!(passed.await.unwrap().as_deref(), Some("kept"));
        assert_eq!(blocking.join().unwrap().as_deref(), Some("kept"));
        assert_eq!(
            shared.others.load(Ordering::Acquire),
            0,
            "reads go beside again"
        );
        assert_eq!(
            shared.read(|l| l.state("j")).await.unwrap().as_deref(),
            Some("new"),
            "the change went into the library opened, not the stand-in"
        );
    }

    /// An opening given up (the library could not be opened, or opening it panicked) never
    /// lets the empty stand-in be used: everything goes on waiting rather than write into it.
    #[tokio::test]
    async fn an_opening_given_up_never_hands_over_the_stand_in() {
        let dir = tempfile::tempdir().unwrap();
        let (lock, opening) = LibraryLock::opening(dir.path().to_path_buf()).unwrap();
        drop(opening);
        assert!(!lock.is_open());
        assert!(lock.try_lock().is_err());
        assert!(
            tokio::time::timeout(Duration::from_millis(100), lock.lock())
                .await
                .is_err(),
            "the stand-in was handed over"
        );
    }

    /// Two reads in a row read on the same connection, kept open between them, on every
    /// system. Windows used to open a new connection for every read, because a kept one would
    /// have stopped an account's library from being set aside.
    #[tokio::test]
    async fn reads_in_a_row_reuse_one_reader() {
        let dir = tempfile::tempdir().unwrap();
        let shared = library(dir.path());
        shared.lock().await.set_state("k", "v").unwrap();
        for _ in 0..3 {
            assert_eq!(shared.read(state).await.unwrap().as_deref(), Some("v"));
        }
        assert_eq!(shared.readers().opened, 1, "one reader, reused");
        assert_eq!(shared.open_readers(), 1, "and kept");
    }

    /// Letting go of the readers before the library moves closes the kept ones, waits for a
    /// read still running on one, and closes that one too when it ends instead of keeping it:
    /// nothing is left holding the file open, which on Windows would stop the move. The
    /// library moved, the next read opens a reader on the file now in its place.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn letting_go_of_the_readers_waits_for_a_read_and_keeps_nothing_open() {
        let dir = tempfile::tempdir().unwrap();
        let shared = Arc::new(library(dir.path()));
        shared.lock().await.set_state("k", "first").unwrap();
        assert_eq!(shared.read(state).await.unwrap().as_deref(), Some("first"));
        assert_eq!(shared.open_readers(), 1, "one kept");

        // A read already on a reader when the library is about to move.
        let (started, on_reader) = std::sync::mpsc::channel();
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let read = {
            let (shared, ended) = (Arc::clone(&shared), Arc::clone(&ended));
            std::thread::spawn(move || {
                shared
                    .blocking_read(|l| {
                        started.send(()).unwrap();
                        std::thread::sleep(Duration::from_millis(200));
                        ended.store(true, Ordering::SeqCst);
                        l.state("k")
                    })
                    .unwrap()
            })
        };
        on_reader.recv().unwrap();

        let elsewhere = tempfile::tempdir().unwrap();
        {
            let mut held = shared.lock().await;
            tokio::task::block_in_place(|| shared.forget_readers());
            assert!(
                ended.load(Ordering::SeqCst),
                "the running read was waited for"
            );
            assert_eq!(shared.open_readers(), 0, "no reader left open on the file");
            *held = Library::in_memory().unwrap();
            for name in ["library.db", "library.db-wal", "library.db-shm"] {
                let _ = std::fs::rename(dir.path().join(name), elsewhere.path().join(name));
            }
            *held = Library::open(dir.path()).unwrap();
            held.set_state("k", "second").unwrap();
        }
        assert_eq!(read.join().unwrap().as_deref(), Some("first"));
        assert_eq!(shared.read(state).await.unwrap().as_deref(), Some("second"));
        assert_eq!(shared.open_readers(), 1, "a reader on the new file, kept");
    }

    /// The reader's version moves when the writer commits, and stands while it does not: the
    /// Drive folder keeps a listing for exactly as long as it stands.
    #[test]
    fn a_readers_version_moves_with_each_commit_and_only_then() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = Library::open(dir.path()).unwrap();
        let reader = Reader::open(dir.path()).unwrap();
        let first = reader.data_version().unwrap();
        assert_eq!(reader.data_version(), Some(first), "nothing committed");
        writer.set_state("k", "v").unwrap();
        let second = reader.data_version().unwrap();
        assert_ne!(second, first, "a commit moves it");
        assert_eq!(reader.data_version(), Some(second));
        // A pass's whole transaction moves it once it is in, not before.
        writer
            .atomically(|l| {
                l.set_state("k", "w")?;
                assert_eq!(reader.data_version(), Some(second), "not while it is open");
                Ok::<_, quince_core::Error>(())
            })
            .unwrap();
        assert_ne!(reader.data_version(), Some(second));
    }

    use std::time::Duration;
}

/// The one Skykeep that has this library, as long as it runs: an exclusive lock on
/// `skykeep.lock` beside it (`flock` on Linux, a file opened shared with nobody on Windows), let
/// go of by the system however the process ends.
///
/// The single-instance plugin finds a running Skykeep on the session bus, and with no session
/// bus (over SSH, after `su`, some kiosks) it found none and a second one ran: both sending
/// what waits for Apple — the same change twice — both mounting the folders, and each one's
/// writes failing on the other's lock. `None`: another Skykeep holds it.
pub fn hold(dir: &Path) -> std::io::Result<Option<std::fs::File>> {
    std::fs::create_dir_all(dir)?;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).write(true);
    // Windows: opened shared with nobody, which is the lock — a second open is refused with a
    // sharing violation until this handle closes.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let file = match options.open(dir.join("skykeep.lock")) {
        Ok(file) => file,
        #[cfg(windows)]
        Err(e) if e.raw_os_error() == Some(32) => return Ok(None),
        Err(e) => return Err(e),
    };
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        // SAFETY: flock on a descriptor this function owns; nothing else is touched.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = std::io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
                Ok(None)
            } else {
                Err(e)
            };
        }
    }
    Ok(Some(file))
}

/// What keeps a second Skykeep off this library for as long as this one runs.
#[derive(Debug)]
pub enum Hold {
    /// The lock on `skykeep.lock` ([`hold`]): held by being kept open, never read.
    Locked(#[allow(dead_code)] std::fs::File),
    /// Where no lock can be taken: `skykeep.pid`, made only if no other file of that name is
    /// there ([`mark`]).
    Marked(PathBuf),
}

/// [`hold`], and where the folder's disk refuses locks (a network share without them),
/// [`mark`] instead: never a Skykeep running beside another on one library because neither
/// could tell. `Ok(None)`: another Skykeep has it. `Err`: neither could be had, said in words
/// to show before quitting.
pub fn hold_or_mark(dir: &Path) -> Result<Option<Hold>, String> {
    match hold(dir) {
        Ok(Some(lock)) => Ok(Some(Hold::Locked(lock))),
        Ok(None) => Ok(None),
        Err(why) => mark(dir).map_err(|e| {
            format!(
                "Skykeep could not make sure it is the only copy using {}: the disk refused a \
                 lock ({why}), and the file that stands in for one could not be made ({e}).",
                dir.display()
            )
        }),
    }
}

/// `skykeep.pid` beside the library, created only if no file of that name exists, holding this
/// process's id: the lock where the disk takes none. One left by a Skykeep that ended without
/// letting go — its process gone, or another program's now — is taken over; one a running
/// Skykeep made answers `None`.
pub fn mark(dir: &Path) -> std::io::Result<Option<Hold>> {
    mark_as(dir, std::process::id(), is_skykeep)
}

/// How many times [`mark_as`] looks again before it gives up: each look waits a little longer,
/// a few seconds in all — long past the moment another Skykeep takes to write its mark.
const MARK_TRIES: u32 = 40;

/// A mark with nothing readable in it is one being made at this instant (created, its id not
/// written yet), never one left behind, until it is this old.
const MARK_MAKING: std::time::Duration = std::time::Duration::from_secs(5);

/// How long one Skykeep's turn to clear a mark is waited on: clearing takes no time, so a turn
/// still there after this was left by one that ended while it had it.
const MARK_TURN: std::time::Duration = std::time::Duration::from_secs(1);

/// How long a mark just made stands before it is counted as held (see [`mark_as`]).
const MARK_SETTLE: std::time::Duration = std::time::Duration::from_millis(100);

/// [`mark`] as process `me`, a process taken as a running Skykeep where `running` says so.
///
/// Two Skykeeps starting at the same instant must not both run. So a mark only ever appears
/// whole: written to a file of this process's own and linked into place, which the system
/// does at once or refuses because one is there (where the disk has no links, created only
/// if absent and written — and one found empty is waited for, not cleared). A mark left
/// behind is cleared by one Skykeep at a time, and only if it is still the one judged left
/// behind ([`clear_left_behind`]); then the mark is made again, as any other. Whoever made the
/// mark that stands is the one that runs.
fn mark_as(dir: &Path, me: u32, running: impl Fn(u32) -> bool) -> std::io::Result<Option<Hold>> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join("skykeep.pid");
    // Another's turn to clear, and since when it has been the same one.
    let mut turn: Option<(Vec<u8>, std::time::Instant)> = None;
    for attempt in 0..MARK_TRIES {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(
                5 * u64::from(attempt.min(20)),
            ));
        }
        if place_mark(dir, &path, me)? {
            // Ours once it has stood a moment: the one still there after it is the one that runs,
            // even where another took a turn to clear for one left behind.
            std::thread::sleep(MARK_SETTLE);
            if marked_by(&path) == Some(me) {
                return Ok(Some(Hold::Marked(path)));
            }
            continue;
        }
        // One is there: whose, as it stands now.
        let Ok(found) = std::fs::read(&path) else {
            continue; // gone since: look again
        };
        let by = std::str::from_utf8(&found)
            .ok()
            .and_then(|t| t.trim().parse::<u32>().ok());
        match by {
            Some(pid) if pid == me => return Ok(Some(Hold::Marked(path))),
            Some(pid) if running(pid) => return Ok(None),
            // Where whose it is cannot be asked, it is the person's to say.
            Some(_) if !cfg!(target_os = "linux") => {
                return Err(std::io::Error::other(format!(
                    "{} is there. If no other Skykeep is running, remove it and open \
                     Skykeep again",
                    path.display()
                )))
            }
            Some(_) => clear_left_behind(dir, &path, me, &found, &mut turn)?,
            // Being made: wait for it, unless it has stood empty far longer than that takes.
            None => {
                let age = std::fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok());
                if age.is_some_and(|a| a > MARK_MAKING) {
                    clear_left_behind(dir, &path, me, &found, &mut turn)?;
                }
            }
        }
    }
    Err(std::io::Error::other(
        "skykeep.pid kept changing while Skykeep looked at it",
    ))
}

/// Put this process's mark in place if none is there: `true` if it is now ours.
fn place_mark(dir: &Path, path: &Path, me: u32) -> std::io::Result<bool> {
    use std::io::Write;
    let own = dir.join(format!("skykeep.pid.{me}"));
    // Its turn to clear is made this way too, and never under the same name at once: one
    // process makes one thing at a time.
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&own)?;
        file.write_all(me.to_string().as_bytes())?;
        file.sync_all()
    })();
    let linked = written.and_then(|()| std::fs::hard_link(&own, path));
    let _ = std::fs::remove_file(&own);
    match linked {
        Ok(()) => return Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        // No links on this disk: made only if absent, and written.
        Err(_) => {}
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(me.to_string().as_bytes())?;
            file.sync_all()?;
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// Clear a mark judged left behind, holding `judged`, in this process's turn: one Skykeep clears
/// at a time (`skykeep.pid.clearing`, made as a mark is), and looks at the mark again once it is
/// its turn. So a mark another has made since is never touched. Moved aside to be looked at and
/// put back, as it was, a third Skykeep could make its own in between, and two ran on one library.
///
/// Another's turn is left to it; `turn` remembers which and since when, and one that outlasts
/// [`MARK_TURN`] is let go of.
fn clear_left_behind(
    dir: &Path,
    path: &Path,
    me: u32,
    judged: &[u8],
    turn: &mut Option<(Vec<u8>, std::time::Instant)>,
) -> std::io::Result<()> {
    let clearing = dir.join("skykeep.pid.clearing");
    if !place_mark(dir, &clearing, me)? {
        let theirs = std::fs::read(&clearing).unwrap_or_default();
        match turn {
            Some((whose, since)) if *whose == theirs => {
                if since.elapsed() > MARK_TURN {
                    let _ = std::fs::remove_file(&clearing);
                    *turn = None;
                }
            }
            _ => *turn = Some((theirs, std::time::Instant::now())),
        }
        return Ok(());
    }
    *turn = None;
    let cleared = if std::fs::read(path).ok().as_deref() == Some(judged) {
        std::fs::remove_file(path)
    } else {
        Ok(())
    };
    let _ = std::fs::remove_file(&clearing);
    cleared
}

fn marked_by(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Whether process `pid` is running and is a Skykeep: the same program as this one. Asked of
/// Linux's `/proc`; elsewhere it cannot be told, and `false` leaves it to [`mark`] to ask.
/// Its program file, or (one updated while it ran, its file replaced) its name.
fn is_skykeep(pid: u32) -> bool {
    let exe = |p: &str| std::fs::read_link(format!("/proc/{p}/exe")).ok();
    let name = |p: &str| std::fs::read_to_string(format!("/proc/{p}/comm")).ok();
    let theirs = pid.to_string();
    let same_file = matches!((exe(&theirs), exe("self")), (Some(a), Some(b)) if a == b);
    let same_name = matches!((name(&theirs), name("self")), (Some(a), Some(b)) if a == b);
    same_file || same_name
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Hold::Marked(path) = self {
            if marked_by(path) == Some(std::process::id()) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;

    /// Where the disk takes no lock: the mark stands in. Made by this Skykeep, a second is
    /// told one is running; left by one that ended (its process gone), it is taken over; let
    /// go of, it is gone.
    #[cfg(target_os = "linux")]
    #[test]
    fn where_no_lock_can_be_taken_a_mark_stands_in() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("skykeep.pid");
        // A running Skykeep's mark (this test's own process stands in for one).
        let parent = std::os::unix::process::parent_id();
        std::fs::write(&pid, std::process::id().to_string()).unwrap();
        // Ours: taken again as ours.
        let held = mark(dir.path()).unwrap();
        assert!(matches!(held, Some(Hold::Marked(_))));
        drop(held);
        assert!(!pid.exists(), "let go of with the process");

        // Another running process of this same program: refused. A process that is not
        // this program (the test's parent, a shell or cargo), or none at all: taken over.
        // SAFETY: the child only sleeps and exits, both safe after fork in a threaded process.
        let other = unsafe { libc::fork() };
        if other == 0 {
            unsafe {
                libc::sleep(30);
                libc::_exit(0);
            }
        }
        assert!(other > 0);
        std::fs::write(&pid, other.to_string()).unwrap();
        let refused = mark(dir.path()).unwrap();
        // SAFETY: signals and reaps the child made above, nothing else.
        unsafe {
            libc::kill(other, libc::SIGKILL);
            libc::waitpid(other, std::ptr::null_mut(), 0);
        }
        assert!(refused.is_none(), "another Skykeep has it");
        std::fs::write(&pid, parent.to_string()).unwrap();
        assert!(
            mark(dir.path()).unwrap().is_some(),
            "another program's id: left behind"
        );
        std::fs::write(&pid, "4194999").unwrap();
        assert!(mark(dir.path()).unwrap().is_some(), "a process long gone");
    }

    /// Many Skykeeps starting at the same instant on a disk without locks — over no mark, and
    /// over one left behind that each of them would clear — and exactly one runs, the one
    /// whose id the mark holds. Before, two clearing the same mark, or one finding another's
    /// mark not yet written, could both run.
    #[test]
    fn marks_made_at_the_same_instant_let_only_one_run() {
        const STARTING: u32 = 12;
        for round in 0..30 {
            // A mark left behind is taken over only where whose it is can be asked (Linux's
            // /proc); elsewhere `mark` refuses and asks the person (see `mark_as`), so those
            // rounds hold on Linux only. Starting together over no mark holds everywhere.
            let left_behind = round % 2 == 1;
            if left_behind && !cfg!(target_os = "linux") {
                continue;
            }
            let dir = tempfile::tempdir().unwrap();
            if left_behind {
                std::fs::write(dir.path().join("skykeep.pid"), "4194999").unwrap();
            }
            let all = std::sync::Arc::new(std::sync::Barrier::new(STARTING as usize));
            let held: Vec<(u32, bool)> = std::thread::scope(|s| {
                let starts: Vec<_> = (0..STARTING)
                    .map(|i| {
                        let (all, dir) = (all.clone(), dir.path());
                        s.spawn(move || {
                            let me = 1000 + i;
                            all.wait();
                            let hold =
                                mark_as(dir, me, |pid| (1000..1000 + STARTING).contains(&pid))
                                    .unwrap();
                            let ours = hold.is_some();
                            // Held until every start has looked.
                            std::mem::forget(hold);
                            (me, ours)
                        })
                    })
                    .collect();
                starts.into_iter().map(|t| t.join().unwrap()).collect()
            });
            let running: Vec<u32> = held.iter().filter(|(_, h)| *h).map(|(me, _)| *me).collect();
            assert_eq!(running.len(), 1, "round {round}: {running:?} all run");
            assert_eq!(
                marked_by(&dir.path().join("skykeep.pid")),
                Some(running[0]),
                "round {round}: the one that runs is the one marked"
            );
            let left: Vec<_> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            assert_eq!(left.len(), 1, "round {round}: nothing else left: {left:?}");
        }
    }

    /// One held up between judging a mark left behind and clearing it, while another cleared it
    /// and made its own: the mark that now stands is never moved, not even for a moment. Moved
    /// aside and put back, a third could make its own in between, and two ran on one library.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_late_start_never_moves_the_mark_that_stands() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skykeep.pid");
        std::fs::write(&path, "4194999").unwrap();
        std::thread::scope(|s| {
            let late = s.spawn(|| {
                mark_as(dir.path(), 1, |pid| {
                    if pid == 4_194_999 {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                    pid == 2
                })
                .unwrap()
            });
            std::thread::sleep(std::time::Duration::from_millis(50));
            let held = mark_as(dir.path(), 2, |_| false).unwrap();
            assert!(held.is_some());
            // Renaming or linking a file changes this, whatever name it ends under.
            let stood = |m: std::fs::Metadata| (m.ino(), m.ctime(), m.ctime_nsec());
            let before = stood(std::fs::metadata(&path).unwrap());
            assert!(late.join().unwrap().is_none(), "another Skykeep has it");
            assert_eq!(
                stood(std::fs::metadata(&path).unwrap()),
                before,
                "left alone"
            );
            drop(held);
        });
    }

    /// A Skykeep that ended while clearing left its turn behind: the next start gets past it.
    #[test]
    fn a_turn_to_clear_left_behind_does_not_keep_skykeep_out() {
        if !cfg!(target_os = "linux") {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("skykeep.pid"), "4194999").unwrap();
        std::fs::write(dir.path().join("skykeep.pid.clearing"), "4194998").unwrap();
        let held = mark_as(dir.path(), 7, |_| false).unwrap();
        assert!(held.is_some());
        assert!(!dir.path().join("skykeep.pid.clearing").exists());
    }

    /// A mark with nothing in it yet is another Skykeep's, made a moment ago and about to say
    /// whose: it is waited for, never cleared as one left behind.
    #[test]
    fn a_mark_being_made_is_waited_for_not_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("skykeep.pid");
        std::fs::write(&path, "").unwrap();
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(150));
                std::fs::write(&path, "77").unwrap();
            })
        };
        let hold = mark_as(dir.path(), 5, |pid| pid == 77).unwrap();
        writer.join().unwrap();
        assert!(hold.is_none(), "the other Skykeep runs");
        assert_eq!(marked_by(&path), Some(77), "its mark stands");
    }

    #[test]
    fn only_one_holds_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let first = hold(dir.path()).unwrap().expect("the first holds it");
        assert!(
            hold(dir.path()).unwrap().is_none(),
            "a second is turned away"
        );
        drop(first);
        assert!(
            hold(dir.path()).unwrap().is_some(),
            "free again once the first is gone"
        );
    }
}
