//! The local library: SQLite, and the only thing the UI ever reads.
//!
//! iCloud.com is slow because every scroll is a network round trip. Quince never renders
//! from the network — the sync engine reconciles into this database, and the interface reads
//! it. That is the whole reason the app can be instant and work offline.

pub mod alarms;
pub mod backup;
pub mod calendar;
pub mod changes;
pub mod connections;
pub mod contacts;
pub mod dav;
pub mod dav_cards;
pub mod drive;
pub mod export;
pub mod files;
pub mod fold;
pub mod free_up;
pub mod health;
pub mod notes;
pub mod outbox;
pub mod photos;
pub mod problem;
pub mod reminders;
pub mod schema;
pub mod search;
pub mod shared;
pub mod sharing;
pub mod smart_rules;

use rusqlite::Connection;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Any SQLite error, on opening or on any read or write after: "couldn't be opened" was
    /// said for a full disk on a write and for a broken constraint alike, and misled.
    #[error("the local library couldn't be read or saved: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The library was last opened by a newer Skykeep, whose schema this one does not know:
    /// written to by this one, its tables and triggers could break for both.
    #[error(
        "this library was made by a newer version of Skykeep (library version {found}; this \
         version knows up to {known}). Install the newer version again to open it"
    )]
    Newer { found: u32, known: u32 },
}

/// What stands in the way of a library that will not open, where it is the computer's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// No space left on the disk.
    Full,
    /// The folder, or the disk it is on, cannot be written to.
    ReadOnly,
    /// Another program holds the library's lock.
    Busy,
}

impl Error {
    /// The computer's part in this error, if it is one a person can fix there.
    #[must_use]
    pub fn trouble(&self) -> Option<Trouble> {
        use rusqlite::ErrorCode;
        match self {
            Error::Sqlite(rusqlite::Error::SqliteFailure(f, _)) => match f.code {
                ErrorCode::DiskFull => Some(Trouble::Full),
                ErrorCode::ReadOnly | ErrorCode::PermissionDenied | ErrorCode::CannotOpen => {
                    Some(Trouble::ReadOnly)
                }
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Some(Trouble::Busy),
                _ => None,
            },
            Error::Io(e) => io_trouble(e),
            Error::Sqlite(_) | Error::Newer { .. } => None,
        }
    }

    /// The library file is damaged or not a database at all: set aside and made again
    /// ([`Library::open_or_recover`]), never written over.
    #[must_use]
    pub fn is_corrupt(&self) -> bool {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        matches!(
            self,
            Error::Sqlite(rusqlite::Error::SqliteFailure(e, _))
                if matches!(e.code, DatabaseCorrupt | NotADatabase)
        )
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// The `app_state` keys that are this computer's, not an account's. The photo cache's size is
/// chosen for this computer's disk, in Settings, as the others are.
const COMPUTER_KEYS: &str = "key LIKE 'settings.%' OR key IN \
     ('drive_folder_on', 'drive_folder_path', 'photos_folder_on', 'photos_folder_path', \
      'photos.cacheCap')";

/// Which account a library holds (the app's `ACCOUNT_KEY`): carried over with what waits to be
/// sent when a damaged library is made again, so those changes stay that account's alone.
const ACCOUNT_KEY: &str = "account";

/// `app_state` keys a library makes for itself the moment it opens, whoever it is for: the
/// id this installation signs note edits with (the app's `documents.writer`). Not a sign that
/// any account's records are here.
const MADE_ON_OPEN: &str = "key IN ('documents.writer')";

/// Every table holding what an account brought: all but `app_state`, which is sorted key by key,
/// the search index's, which are not rows to delete one by one (`forget_account` empties it),
/// and the photo counts (migration 50), which are the photos' own triggers' to keep: one row a
/// view, always there, counted down to nothing as the photos go.
fn account_tables(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'table'
         AND name NOT LIKE 'sqlite_%' AND name != 'app_state'
         AND name != 'photo_view_counts'
         AND name NOT LIKE 'search\\_%' ESCAPE '\\'",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Ids as one JSON array, for `x NOT IN (SELECT value FROM json_each(?))`: one parameter
/// however many there are. A parameter each passed SQLite's limit of 32,766 on a Drive folder
/// or an address book that large, and its store failed on every pass.
pub(crate) fn id_list(ids: &[&str]) -> String {
    serde_json::to_string(ids).unwrap_or_else(|_| "[]".into())
}

/// A migration's part that SQL cannot do, run in the same transaction as the migration whose
/// number it carries.
pub type Fixup = (u32, fn(&rusqlite::Transaction<'_>) -> Result<()>);

/// Run every migration past the library's version, each with its version bump as one
/// transaction: a migration that fails part way, or a crash in the middle of one, leaves the
/// library at the version before it with none of it applied — never half a schema change
/// that the next open would try to make again over itself, nor a change made whose version
/// was never written.
fn migrate_with(conn: &mut Connection, migrations: &[&str], fixups: &[Fixup]) -> Result<()> {
    let current: u32 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let known = u32::try_from(migrations.len()).unwrap_or(u32::MAX);
    if current > known {
        return Err(Error::Newer {
            found: current,
            known,
        });
    }
    // A library about to change shape is copied first, as it is, so the Skykeep it came from can
    // still open it if this one is put back (`open_or_recover`, `Error::Newer`). A new library
    // (version 0) has nothing to keep.
    if current > 0 && current < known {
        snapshot(conn, current);
    }
    for (version, sql) in migrations.iter().enumerate() {
        let target = u32::try_from(version).unwrap_or(u32::MAX) + 1;
        if current < target {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            for (_, fixup) in fixups.iter().filter(|(at, _)| *at == target) {
                fixup(&tx)?;
            }
            // `user_version` lives in the database header, written inside the transaction.
            tx.pragma_update(None, "user_version", i64::from(target))?;
            tx.commit()?;
        }
    }
    Ok(())
}

/// Snapshots kept beside the library: the two newest schema versions.
const SNAPSHOTS_KEPT: usize = 2;

/// `library.pre-v<version>.db` beside the library: a whole, consistent copy (`VACUUM INTO`
/// reads one snapshot of the database, its log included; a copy of the file alone would miss
/// the log). Best effort: a copy that can't be made (a full disk) leaves the update to go ahead
/// as before, never a library that won't open.
fn snapshot(conn: &Connection, version: u32) {
    let Some(db) = conn.path().filter(|p| !p.is_empty()).map(Path::new) else {
        return;
    };
    let Some(dir) = db.parent() else { return };
    let to = dir.join(format!("library.pre-v{version}.db"));
    let _ = std::fs::remove_file(&to);
    if conn
        .execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .is_err()
    {
        let _ = std::fs::remove_file(&to);
        return;
    }
    let mut kept: Vec<(u32, std::path::PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let v = name
                .strip_prefix("library.pre-v")?
                .strip_suffix(".db")?
                .parse()
                .ok()?;
            Some((v, e.path()))
        })
        .collect();
    kept.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, old) in kept.into_iter().skip(SNAPSHOTS_KEPT) {
        let _ = std::fs::remove_file(old);
    }
}

/// [`Error::trouble`] for a failure of the file system itself.
#[must_use]
pub fn io_trouble(e: &std::io::Error) -> Option<Trouble> {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Some(Trouble::Full),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Some(Trouble::ReadOnly),
        _ => None,
    }
}

/// Fold a library's log into the library itself, so the one file holds every commit: before
/// the file is moved. Answers whether that was done in full.
#[must_use]
pub fn checkpoint(db: &Path) -> bool {
    let Ok(conn) = Connection::open(db) else {
        return false;
    };
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
        r.get::<_, i64>(0)
    })
    .is_ok_and(|busy| busy == 0)
}

/// A library opened by [`Library::open_or_recover`]: where a damaged one was set aside, how
/// many of its rows were carried over, and how many could be read but not kept (damaged rows
/// this library's tables refuse; they stay in the one set aside).
pub struct Opened {
    pub library: Library,
    pub set_aside: Option<std::path::PathBuf>,
    pub salvaged: usize,
    pub refused: usize,
}

/// Names the library set aside whose waiting changes are still to be carried over. Written
/// before that library is moved and removed once everything in it is safe in the new one, so a
/// recovery cut short (the disk full, a crash) is finished at the next start. Without it, that
/// start found a sound, empty library and the changes stayed in the old one for good.
const SALVAGE_OWED: &str = "library.salvage-owed";

/// How the name of a library set aside for a newer Skykeep's begins.
const FROM_NEWER: &str = "library.from-v";

/// The older Skykeep's copy of the library, made ready to take the newer one's place.
const RESTORING: &str = "library.restoring.db";

/// A name nothing has yet for `library.db` set aside: `library.<why>-<time>.db`.
fn aside_name(dir: &Path, why: &str) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut name = format!("library.{why}-{stamp}.db");
    let mut n = 1;
    while dir.join(&name).exists() {
        name = format!("library.{why}-{stamp}-{n}.db");
        n += 1;
    }
    name
}

/// Move `library.db`, and its `-wal` and `-shm` beside it, to `name`: out of the way of a new
/// one, and kept for whatever can be got out of it.
fn set_aside(dir: &Path, name: &str) -> Result<()> {
    // The log and its index first: a database moved without them would be read, under its
    // old name, by the next open as a new library's.
    for suffix in ["-wal", "-shm"] {
        let from = dir.join(format!("library.db{suffix}"));
        if from.exists() {
            std::fs::rename(&from, dir.join(format!("{name}{suffix}")))?;
        }
    }
    std::fs::rename(dir.join("library.db"), dir.join(name))?;
    files::sync_dir(dir)?;
    Ok(())
}

/// Write down, on the disk before anything moves, that `name` is still to be salvaged.
fn owe_salvage(dir: &Path, name: &str) -> Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create(dir.join(SALVAGE_OWED))?;
    file.write_all(name.as_bytes())?;
    file.sync_all()?;
    files::sync_dir(dir)?;
    Ok(())
}

/// The library still to be salvaged, if one is. A name not written whole was cut off before
/// anything moved, and matches nothing here (`Library::recover`).
fn salvage_owed(dir: &Path) -> Result<Option<String>> {
    match std::fs::read(dir.join(SALVAGE_OWED)) {
        Ok(name) => Ok(Some(String::from_utf8_lossy(&name).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Nothing is owed any more: gone from the disk too, or the next start would salvage again
/// over what has been changed and sent since.
fn salvage_settled(dir: &Path) -> Result<()> {
    std::fs::remove_file(dir.join(SALVAGE_OWED))?;
    files::sync_dir(dir)?;
    Ok(())
}

/// A failure reading a set-aside library that passes: worth another start, where damage is not.
fn passes(e: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseBusy, DatabaseLocked, DiskFull, OutOfMemory};
    matches!(
        e.sqlite_error_code(),
        Some(DatabaseBusy | DatabaseLocked | DiskFull | OutOfMemory)
    )
}

/// A handle to the local library.
pub struct Library {
    conn: Connection,
    /// The zone all-day and floating events are read and stored in: this computer's, asked
    /// each time (`None`), so a change of zone is seen at once — or one given, for tests.
    zone: Option<jiff::tz::TimeZone>,
    /// What a change being watched has written so far, row by row (`changing_items`).
    watch: changes::Watch,
    /// The Years and Months views' months, as last worked out, and the version of the library
    /// and the zone they were worked out for (see `photo_months`).
    months: std::sync::Mutex<Option<photos::MonthsKept>>,
}

/// Where a library says its account signed out ([`Library::signed_out`]).
const SIGNED_OUT_KEY: &str = "account_signed_out";

impl Library {
    /// Open (creating if needed) the library under `dir`, applying any pending migrations.
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        Self::from_connection(Connection::open(dir.join("library.db"))?)
    }

    /// [`Library::open`], and when the file is damaged — a power cut on a cheap disk, a bad
    /// sector, a sync tool that touched the folder — set it aside under a new name (kept,
    /// never deleted), make the library again, and carry over what exists nowhere else: the
    /// changes waiting for Apple, the uploads waiting to go, and this computer's settings, as
    /// far as they can still be read. Everything else is Apple's and comes back with the next
    /// pass. Any other failure — a full disk, a folder that can't be written, a library from
    /// a newer Skykeep — is returned as it is, for the person to be told.
    pub fn open_or_recover(dir: &Path) -> Result<Opened> {
        if let Some(name) = salvage_owed(dir)? {
            return Self::recover(dir, &name);
        }
        match Self::open(dir) {
            Ok(library) => Ok(Opened {
                library,
                set_aside: None,
                salvaged: 0,
                refused: 0,
            }),
            Err(e) if e.is_corrupt() => {
                let name = aside_name(dir, "corrupt");
                owe_salvage(dir, &name)?;
                set_aside(dir, &name)?;
                Self::recover(dir, &name)
            }
            // A newer Skykeep changed the library, and this older one was put back (the newer
            // one wouldn't start, say). The copy the newer one made of it as this version left
            // it is opened instead, and what only this computer holds and changed since — edits
            // waiting for Apple, uploads, settings — is carried over from the newer library,
            // which is kept aside, never deleted. Everything else Apple sends again.
            Err(Error::Newer { found, known }) => {
                let snapshot = dir.join(format!("library.pre-v{known}.db"));
                if !snapshot.exists() {
                    return Err(Error::Newer { found, known });
                }
                // The copy is made beside it first: a copy that fails (the disk full, the
                // snapshot unreadable) has moved nothing, and the newer library is still in
                // place. Made after the newer one was moved aside, a failed copy left no
                // library at all.
                let restoring = dir.join(RESTORING);
                let copied = std::fs::copy(&snapshot, &restoring).and_then(|_| {
                    std::fs::File::options()
                        .write(true)
                        .open(&restoring)?
                        .sync_all()
                });
                if let Err(e) = copied {
                    let _ = std::fs::remove_file(&restoring);
                    return Err(e.into());
                }
                let name = aside_name(dir, &format!("from-v{found}"));
                if let Err(e) = owe_salvage(dir, &name).and_then(|()| set_aside(dir, &name)) {
                    let _ = std::fs::remove_file(&restoring);
                    return Err(e);
                }
                Self::recover(dir, &name)
            }
            Err(e) => Err(e),
        }
    }

    /// The new library in place of the one set aside as `name`, with what only that one holds
    /// carried over: begun by [`Library::open_or_recover`], and gone on with from wherever it
    /// was cut short at the next start. Until it is finished no library is handed to the app,
    /// so nothing is edited or sent in between, and carrying the same rows over again (each
    /// under its own id) changes nothing.
    fn recover(dir: &Path, name: &str) -> Result<Opened> {
        let db = dir.join("library.db");
        let aside = dir.join(name);
        if !(name.starts_with("library.") && aside.is_file()) {
            // Never moved, or gone from the folder since: nothing to salvage. A library whose
            // log had been moved before it gets the log back, and is opened as it was.
            if name.starts_with("library.") && db.exists() {
                for suffix in ["-wal", "-shm"] {
                    let moved = dir.join(format!("{name}{suffix}"));
                    let back = dir.join(format!("library.db{suffix}"));
                    if moved.exists() && !back.exists() {
                        std::fs::rename(moved, back)?;
                    }
                }
            }
            salvage_settled(dir)?;
            return Self::open_or_recover(dir);
        }
        let newer = name.starts_with(FROM_NEWER);
        let restoring = dir.join(RESTORING);
        if newer && !db.exists() && restoring.exists() {
            std::fs::rename(&restoring, &db)?;
        }
        let mut library = match Self::open(dir) {
            // The new one damaged in its turn, before anything was carried into it.
            Err(e) if e.is_corrupt() => {
                set_aside(dir, &aside_name(dir, "corrupt"))?;
                Self::open(dir)?
            }
            opened => opened?,
        };
        let (salvaged, refused) = library.salvage(&aside, newer)?;
        salvage_settled(dir)?;
        Ok(Opened {
            library,
            set_aside: Some(aside),
            salvaged,
            refused,
        })
    }

    /// Copy what only this computer holds out of a set-aside library: every row that can
    /// still be read, stopping at the first that can't. Answers how many came over, and how
    /// many this library's tables refused. Which apps sync (`sync.*`) comes too: the changes
    /// waiting for an app turned off stay held. So does where the backup goes: without it,
    /// backup stopped with nothing said.
    ///
    /// All of it or none: a row that could not be saved (the disk full) fails the lot, to be
    /// done again. `instead`: this library's own queue is stale and goes first. It is a copy from
    /// before the newer Skykeep, and what it holds was sent or still waits in the newer library;
    /// kept, an edit sent since would be sent again.
    fn salvage(&mut self, from: &Path, instead: bool) -> Result<(usize, usize)> {
        use rusqlite::OpenFlags;
        let old = match Connection::open_with_flags(from, OpenFlags::SQLITE_OPEN_READ_ONLY) {
            Ok(old) => Some(old),
            Err(e) if passes(&e) => return Err(e.into()),
            Err(_) => None,
        };
        // The account's name goes with its changes: without it, a library holding one
        // account's changes named no owner, and was given to whoever signed in next.
        let computer =
            format!("SELECT * FROM app_state WHERE {COMPUTER_KEYS} OR key = '{ACCOUNT_KEY}' OR key LIKE 'sync.%' \
             OR key IN ('backup.folder', 'backup.hidden', 'backup.drive', 'backup.shared')");
        self.atomically(|library| {
            if instead {
                library
                    .conn
                    .execute_batch("DELETE FROM outbox; DELETE FROM photo_uploads;")?;
            }
            let (mut moved, mut refused) = (0, 0);
            for (table, select) in [
                ("outbox", "SELECT * FROM outbox ORDER BY id"),
                ("photo_uploads", "SELECT * FROM photo_uploads"),
                ("app_state", &computer),
            ] {
                let Some(old) = &old else { break };
                let (m, r) = library.carry_over(old, table, select)?;
                moved += m;
                refused += r;
            }
            Ok((moved, refused))
        })
    }

    /// Rows of `select` on `old` into this library's `table`, by the columns both have: how
    /// many went in, and how many the table refused.
    fn carry_over(
        &mut self,
        old: &Connection,
        table: &str,
        select: &str,
    ) -> Result<(usize, usize)> {
        let mut stmt = match old.prepare(select) {
            Ok(stmt) => stmt,
            Err(e) if passes(&e) => return Err(e.into()),
            Err(_) => return Ok((0, 0)),
        };
        let theirs: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        let ours: Vec<String> = self
            .conn
            .prepare(&format!("SELECT * FROM {table} LIMIT 0"))?
            .column_names()
            .map(str::to_owned)
            .collect();
        let shared: Vec<(usize, &String)> = theirs
            .iter()
            .enumerate()
            .filter(|(_, c)| ours.contains(c))
            .collect();
        if shared.is_empty() {
            return Ok((0, 0));
        }
        let names: Vec<&str> = shared.iter().map(|(_, c)| c.as_str()).collect();
        let marks = vec!["?"; names.len()].join(", ");
        let insert = format!(
            "INSERT OR REPLACE INTO {table} ({}) VALUES ({marks})",
            names.join(", ")
        );
        let mut rows = stmt.query([])?;
        let (mut moved, mut refused) = (0, 0);
        // Each row as it is read: a damaged page part way keeps every row before it.
        loop {
            let row = match rows.next() {
                Ok(Some(row)) => row,
                Err(e) if passes(&e) => return Err(e.into()),
                Ok(None) | Err(_) => break,
            };
            let values: rusqlite::Result<Vec<rusqlite::types::Value>> =
                shared.iter().map(|(i, _)| row.get(*i)).collect();
            let Ok(values) = values else { break };
            match self
                .conn
                .execute(&insert, rusqlite::params_from_iter(values))
            {
                Ok(_) => moved += 1,
                // The row's own damage (no value where there must be one, say): no later try
                // would take it, and failing on it would keep Skykeep from ever starting.
                Err(e)
                    if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) =>
                {
                    refused += 1;
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok((moved, refused))
    }

    /// A second, read-only handle on the library under `dir`, which must already be open (and
    /// migrated) through [`Library::open`]: WAL lets it read while the one that writes holds its
    /// lock through a sync pass, so a search never waits behind one. It sees what was
    /// committed, never half a pass.
    pub fn open_reader(dir: &Path) -> Result<Self> {
        use rusqlite::OpenFlags;
        let conn = Connection::open_with_flags(
            dir.join("library.db"),
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.pragma_update(None, "query_only", true)?;
        conn.busy_timeout(std::time::Duration::from_millis(250))?;
        Ok(Self {
            conn,
            zone: None,
            watch: changes::Watch::default(),
            months: std::sync::Mutex::new(None),
        })
    }

    /// An in-memory library. Tests, and nothing else.
    pub fn in_memory() -> Result<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(conn: Connection) -> Result<Self> {
        // Another handle holding the write lock — a reader checkpointing, a second Skykeep
        // starting as the first ends — is waited out rather than failed on at once: with no
        // wait, a launch that met it failed to open the library at all.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // WAL lets the sync engine write while the interface reads, which is the normal
        // state of this app. FULL, not NORMAL: most of the library is a cache Apple can give
        // again, but the outbox and the uploads waiting are changes made here that exist
        // nowhere else, and under NORMAL the last commits before a power cut can be rolled
        // back. In WAL, FULL is one sync per commit — nothing at the pace edits are made.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let mut library = Self {
            conn,
            zone: None,
            watch: changes::Watch::default(),
            months: std::sync::Mutex::new(None),
        };
        library.migrate()?;
        changes::register(&library.conn, &library.watch)?;
        Ok(library)
    }

    /// Bring the schema up to date. Idempotent, and safe to call on every open.
    fn migrate(&mut self) -> Result<()> {
        migrate_with(&mut self.conn, schema::MIGRATIONS, schema::FIXUPS)
    }

    /// Run `apply` as one change to the library: everything it stores lands, or — if it
    /// fails, or the process dies part way — none of it does, and the library is as it was.
    ///
    /// A sync pass stores a service's records, tombstones, order and position in many calls;
    /// each was its own transaction, so a failure or a crash between them left half a pass —
    /// rows pruned and their replacements never stored, or records stored under a position
    /// that said they were not. Nests: every write in this crate is a savepoint, so one call
    /// inside another is part of the outer one.
    pub fn atomically<T, E>(
        &mut self,
        apply: impl FnOnce(&mut Self) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E>
    where
        E: From<Error>,
    {
        const NAME: &str = "quince_atomically";
        self.conn
            .execute_batch(&format!("SAVEPOINT {NAME}"))
            .map_err(|e| E::from(Error::from(e)))?;
        let undo = |conn: &Connection| {
            let _ = conn.execute_batch(&format!("ROLLBACK TO {NAME}; RELEASE {NAME}"));
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apply(&mut *self)));
        match outcome {
            Ok(Ok(value)) => match self.conn.execute_batch(&format!("RELEASE {NAME}")) {
                Ok(()) => Ok(value),
                Err(e) => {
                    undo(&self.conn);
                    Err(E::from(Error::from(e)))
                }
            },
            Ok(Err(e)) => {
                undo(&self.conn);
                Err(e)
            }
            // Left open, every later write would sit inside this savepoint and never commit.
            Err(panic) => {
                undo(&self.conn);
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// Run `apply`, and say whether it changed any row outside the tables in `besides` — the
    /// bookkeeping a pass writes every time (where it got to, and when), whatever came back.
    ///
    /// A pass that brought nothing new still stores its position, so "rows were written" is
    /// true of every pass; "rows other than the position were written" is what tells a screen
    /// it has something to read again. Errs one way only: a change it cannot place is counted
    /// as a change.
    pub fn changing<T>(
        &mut self,
        besides: &'static [&'static str],
        apply: impl FnOnce(&mut Self) -> T,
    ) -> (T, bool) {
        use std::sync::atomic::{AtomicU64, Ordering};
        let aside = std::sync::Arc::new(AtomicU64::new(0));
        let counted = std::sync::Arc::clone(&aside);
        // A hook that could not be set counts nothing aside, so every row written counts as
        // a change: the one way this may err.
        let _ = self.conn.update_hook(Some(
            move |_: rusqlite::hooks::Action, _: &str, table: &str, _: i64| {
                if besides.contains(&table) {
                    counted.fetch_add(1, Ordering::Relaxed);
                }
            },
        ));
        let before = self.conn.total_changes();
        // Not borrowed across `apply`: it takes the library whole. The hook comes off however
        // `apply` ends, a panic included; one left on would only go on counting into `aside`.
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apply(self)));
        let _ = self
            .conn
            .update_hook(None::<fn(rusqlite::hooks::Action, &str, &str, i64)>);
        let out = match out {
            Ok(out) => out,
            Err(panic) => std::panic::resume_unwind(panic),
        };
        let written = self.conn.total_changes().saturating_sub(before);
        (out, written > aside.load(Ordering::Relaxed))
    }

    /// [`Library::changing`], saying besides which of each app's items the change really
    /// touched — added, changed, removed — once rows stored again as they were cancel out
    /// (`changes`). A screen redraws those rows rather than reading its whole list again.
    pub fn changing_items<T>(
        &mut self,
        besides: &'static [&'static str],
        apply: impl FnOnce(&mut Self) -> T,
    ) -> (T, changes::Changed) {
        /// The watch ended however `apply` ends, a panic included.
        struct Unwatch(changes::Watch);
        impl Drop for Unwatch {
            fn drop(&mut self) {
                self.0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
            }
        }
        // Made where missing on each change, so a table made since (a walk's own) is watched
        // too. A library whose triggers cannot be made places nothing, and is read whole.
        let watching = changes::install(&self.conn).is_ok();
        if watching {
            *self
                .watch
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(changes::Tally::default());
        }
        let unwatch = Unwatch(std::sync::Arc::clone(&self.watch));
        let (out, written) = self.changing(besides, apply);
        let tally = unwatch
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let changed = match tally {
            Some(tally) => changes::place(tally, written),
            None => changes::Changed {
                written,
                items: None,
                arranged: std::collections::BTreeSet::new(),
            },
        };
        (out, changed)
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

impl Library {
    /// Remember something learned from the account, by name.
    pub fn set_state(&mut self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO app_state (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )?;
        Ok(())
    }

    /// Everything learned from an account let go of — every reminder, note, event, contact,
    /// file and photo, every sync position — for another account to start clean. Kept: this
    /// computer's own choices (`settings.*`, which folders are on and where).
    ///
    /// Signed out and back in as someone else, the last account's data stayed and the new
    /// one's was laid over it, from the old account's sync positions.
    pub fn forget_account(&mut self) -> Result<()> {
        let tx = self.conn.savepoint()?;
        for table in account_tables(&tx)? {
            tx.execute(&format!("DELETE FROM \"{table}\""), [])?;
        }
        // The search index (migration 45) is not a table of records but words: its triggers
        // emptied it with the records, and this makes sure of it without reading it row by row.
        tx.execute_batch(
            "INSERT INTO search_text (search_text) VALUES ('delete-all'); DELETE FROM search_docs;",
        )?;
        tx.execute(
            &format!("DELETE FROM app_state WHERE NOT ({COMPUTER_KEYS})"),
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Whether its account has signed out, its copy kept here for when it signs in again: nothing
    /// outside Skykeep's own windows (the desktop's search, the command line) shows it then. Kept
    /// with the library, so it is known before the session is read.
    #[must_use]
    pub fn signed_out(&self) -> bool {
        matches!(self.state(SIGNED_OUT_KEY), Ok(Some(v)) if v == "1")
    }

    /// Its account signed out, or in.
    pub fn set_signed_out(&mut self, out: bool) -> Result<()> {
        if self.signed_out() != out {
            self.set_state(SIGNED_OUT_KEY, if out { "1" } else { "0" })?;
        }
        Ok(())
    }

    /// Whether it is only in memory: a stand-in while its file is moved, never the account's.
    #[must_use]
    pub fn is_stand_in(&self) -> bool {
        self.conn.path().is_none_or(str::is_empty)
    }

    /// This computer's own choices, which go with the computer, never with an account: carried
    /// over when one account's library is set aside for another's.
    pub fn computer_state(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT key, value FROM app_state WHERE {COMPUTER_KEYS}"
        ))?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Whether anything of an account is here at all — a record, a sync position, a fact.
    pub fn holds_account(&self) -> Result<bool> {
        for table in account_tables(&self.conn)? {
            let any: bool = self.conn.query_row(
                &format!("SELECT EXISTS (SELECT 1 FROM \"{table}\")"),
                [],
                |r| r.get(0),
            )?;
            if any {
                return Ok(true);
            }
        }
        Ok(self.conn.query_row(
            &format!(
                "SELECT EXISTS (SELECT 1 FROM app_state \
                 WHERE NOT ({COMPUTER_KEYS}) AND NOT ({MADE_ON_OPEN}))"
            ),
            [],
            |r| r.get(0),
        )?)
    }

    /// What was remembered under that name, if anything.
    pub fn state(&self, key: &str) -> Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM app_state WHERE key = ?1")?;
        let mut rows = stmt.query(rusqlite::params![key])?;
        match rows.next()? {
            Some(row) => Ok(Some(row.get(0)?)),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A damaged library is set aside — kept — and made again, with the changes still
    /// waiting for Apple and this computer's settings carried over. It used to stop the app
    /// at launch with no word at all.
    #[test]
    fn a_damaged_library_is_set_aside_and_its_waiting_changes_kept() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut lib = Library::open(dir.path()).unwrap();
            lib.outbox_push("reminders", "R1", "done", r#"{"done":true,"at":1}"#)
                .unwrap();
            lib.set_state("settings.alerts", "on").unwrap();
            lib.set_state("account", "someone").unwrap();
        }
        // Damaged after the header: SQLite's first read of the schema fails.
        let db = dir.path().join("library.db");
        let mut bytes = std::fs::read(&db).unwrap();
        let page = 4096.min(bytes.len());
        for b in &mut bytes[100..page] {
            *b = 0xA5;
        }
        std::fs::write(&db, &bytes).unwrap();
        assert!(Library::open(dir.path())
            .err()
            .is_some_and(|e| e.is_corrupt()));

        let opened = Library::open_or_recover(dir.path()).unwrap();
        let aside = opened.set_aside.expect("set aside");
        assert!(aside.exists(), "the damaged library is kept");
        assert_eq!(std::fs::read(&aside).unwrap(), bytes, "exactly as it was");
        let mut lib = opened.library;
        // Damage to the schema page leaves nothing readable here; what could be read is kept
        // (below). Either way the new library opens and works.
        lib.outbox_push("reminders", "R2", "done", "{}").unwrap();
    }

    #[test]
    fn what_can_still_be_read_is_carried_over() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.db");
        {
            let mut lib = Library::from_connection(Connection::open(&old).unwrap()).unwrap();
            lib.outbox_push("reminders", "R1", "done", r#"{"done":true,"at":1}"#)
                .unwrap();
            lib.set_state("settings.alerts", "on").unwrap();
            lib.set_state("account", "someone").unwrap();
            lib.set_state("backup.folder", "/mnt/backup").unwrap();
            lib.conn
                .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
                .unwrap();
        }
        let mut fresh = Library::in_memory().unwrap();
        assert_eq!(
            fresh.salvage(&old, false).unwrap(),
            (4, 0),
            "the change waiting, the settings and whose they are"
        );
        assert_eq!(
            fresh.state("backup.folder").unwrap().as_deref(),
            Some("/mnt/backup"),
            "backup carries on"
        );
        assert_eq!(fresh.outbox_count().unwrap(), 1);
        assert_eq!(
            fresh.state("settings.alerts").unwrap().as_deref(),
            Some("on")
        );
        assert_eq!(
            fresh.state("account").unwrap().as_deref(),
            Some("someone"),
            "the change stays the account's that made it"
        );
    }

    /// A recovery cut short after the old library was set aside is finished at the next start,
    /// and one cut short after everything came over, before that was written down, brings
    /// nothing over twice. The new, empty library used to be taken as it was, the edits waiting
    /// in the old one never sent.
    #[test]
    fn a_recovery_cut_short_is_finished_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut lib = Library::open(dir.path()).unwrap();
            lib.outbox_push("reminders", "R1", "done", "{}").unwrap();
            lib.set_state("settings.alerts", "on").unwrap();
        }
        let name = aside_name(dir.path(), "corrupt");
        owe_salvage(dir.path(), &name).unwrap();
        set_aside(dir.path(), &name).unwrap();
        // The new library made, and the app gone before anything was carried over.
        drop(Library::open(dir.path()).unwrap());
        for _ in 0..2 {
            let opened = Library::open_or_recover(dir.path()).unwrap();
            assert_eq!(opened.set_aside, Some(dir.path().join(&name)));
            assert_eq!((opened.salvaged, opened.refused), (2, 0));
            assert_eq!(opened.library.outbox_count().unwrap(), 1);
            assert_eq!(
                opened.library.state("settings.alerts").unwrap().as_deref(),
                Some("on")
            );
            assert!(salvage_owed(dir.path()).unwrap().is_none(), "settled");
            // As if stopped just before that was written down.
            owe_salvage(dir.path(), &name).unwrap();
        }
        // The one set aside gone from the folder: the library here is opened as it is.
        std::fs::remove_file(dir.path().join(&name)).unwrap();
        let opened = Library::open_or_recover(dir.path()).unwrap();
        assert!(opened.set_aside.is_none());
        assert_eq!(opened.library.outbox_count().unwrap(), 1);
        assert!(salvage_owed(dir.path()).unwrap().is_none());
    }

    /// Cut short between the log and the library itself being moved: the log goes back, so an
    /// edit only it holds is still there.
    #[test]
    fn a_library_whose_log_alone_was_moved_gets_it_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path()).unwrap();
        lib.outbox_push("reminders", "R1", "done", "{}").unwrap();
        // Copied while open, as a crash leaves them: the edit is in the log only.
        let crashed = tempfile::tempdir().unwrap();
        std::fs::copy(
            dir.path().join("library.db"),
            crashed.path().join("library.db"),
        )
        .unwrap();
        let name = aside_name(crashed.path(), "corrupt");
        std::fs::copy(
            dir.path().join("library.db-wal"),
            crashed.path().join(format!("{name}-wal")),
        )
        .unwrap();
        owe_salvage(crashed.path(), &name).unwrap();
        let opened = Library::open_or_recover(crashed.path()).unwrap();
        assert_eq!(opened.library.outbox_count().unwrap(), 1);
    }

    /// A row that cannot be saved fails the salvage whole, to be done again; one the table will
    /// never take is counted, and the rest come over.
    #[test]
    fn a_failed_insert_is_never_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old.db");
        let conn = Connection::open(&old).unwrap();
        conn.execute_batch(
            "CREATE TABLE app_state (key TEXT, value TEXT);
             INSERT INTO app_state VALUES ('settings.a', 'on'), ('settings.b', NULL);",
        )
        .unwrap();
        let mut fresh = Library::in_memory().unwrap();
        assert_eq!(fresh.salvage(&old, false).unwrap(), (1, 1));

        conn.execute(
            "UPDATE app_state SET value = ?1 WHERE key = 'settings.b'",
            ["x".repeat(1 << 20)],
        )
        .unwrap();
        let mut full = Library::in_memory().unwrap();
        let pages: i64 = full
            .conn
            .query_row("PRAGMA page_count", [], |r| r.get(0))
            .unwrap();
        full.conn
            .query_row(&format!("PRAGMA max_page_count = {}", pages + 4), [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        let err = full.salvage(&old, false).unwrap_err();
        assert_eq!(err.trouble(), Some(Trouble::Full));
        assert_eq!(full.state("settings.a").unwrap(), None, "all or nothing");
    }

    /// A library from a newer Skykeep is refused, untouched, rather than written to by a
    /// version that does not know its tables.
    #[test]
    fn a_library_is_copied_as_it_was_before_it_changes_shape() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("library.db");
        let mut conn = Connection::open(&db).unwrap();
        migrate_with(&mut conn, &["CREATE TABLE a (x);"], &[]).unwrap();
        // A new library has nothing to keep.
        assert!(!dir.path().join("library.pre-v0.db").exists());
        migrate_with(
            &mut conn,
            &["CREATE TABLE a (x);", "CREATE TABLE b (x);"],
            &[],
        )
        .unwrap();
        let copy = Connection::open(dir.path().join("library.pre-v1.db")).unwrap();
        let version: u32 = copy
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1);
        let tables: Vec<String> = copy
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(tables, ["a"]);
    }

    #[test]
    fn an_older_skykeep_put_back_opens_its_own_copy_and_keeps_the_newer_queue() {
        let dir = tempfile::tempdir().unwrap();
        let known = u32::try_from(schema::MIGRATIONS.len()).unwrap();
        let add = |c: &Connection, id: i64, record: &str| {
            c.execute(
                "INSERT INTO outbox (id, service, record, kind, payload, made_at) \
                 VALUES (?1, 'notes', ?2, 'edit', '{}', 0)",
                rusqlite::params![id, record],
            )
            .unwrap();
        };
        {
            let library = Library::open(dir.path()).unwrap();
            // Waiting when the newer Skykeep took over, and sent by it since.
            add(&library.conn, 1, "sent-by-the-newer");
            snapshot(&library.conn, known);
            library.conn.execute("DELETE FROM outbox", []).unwrap();
            // Made under the newer Skykeep, not sent yet.
            add(&library.conn, 2, "made-since");
            library
                .conn
                .pragma_update(None, "user_version", known + 1)
                .unwrap();
        }
        let opened = Library::open_or_recover(dir.path()).unwrap();
        let aside = opened.set_aside.expect("the newer library is kept aside");
        assert!(aside.exists());
        let version: u32 = opened
            .library
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, known);
        let queued: Vec<String> = opened
            .library
            .conn
            .prepare("SELECT record FROM outbox ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(queued, ["made-since"]);
    }

    #[test]
    fn a_snapshot_that_cannot_be_copied_leaves_the_newer_library_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let known = u32::try_from(schema::MIGRATIONS.len()).unwrap();
        drop(Library::open(dir.path()).unwrap());
        Connection::open(dir.path().join("library.db"))
            .unwrap()
            .pragma_update(None, "user_version", known + 1)
            .unwrap();
        // A snapshot that cannot be copied: a folder under its name.
        std::fs::create_dir(dir.path().join(format!("library.pre-v{known}.db"))).unwrap();
        assert!(Library::open_or_recover(dir.path()).is_err());
        let still: u32 = Connection::open(dir.path().join("library.db"))
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(still, known + 1, "the newer library is where it was");
        assert!(!dir.path().join("library.restoring.db").exists());
    }

    #[test]
    fn a_library_from_a_newer_version_is_refused_untouched() {
        let dir = tempfile::tempdir().unwrap();
        drop(Library::open(dir.path()).unwrap());
        let newer = u32::try_from(schema::MIGRATIONS.len()).unwrap() + 2;
        Connection::open(dir.path().join("library.db"))
            .unwrap()
            .pragma_update(None, "user_version", newer)
            .unwrap();
        let err = Library::open_or_recover(dir.path()).err().unwrap();
        assert!(
            matches!(err, Error::Newer { found, .. } if found == newer),
            "{err}"
        );
        assert!(err.to_string().contains("newer version of Skykeep"));
        let still: u32 = Connection::open(dir.path().join("library.db"))
            .unwrap()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(still, newer);
    }

    #[test]
    fn a_full_disk_and_a_folder_that_cannot_be_written_are_named() {
        let code = |c| {
            Error::Sqlite(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(c),
                None,
            ))
        };
        assert_eq!(
            code(rusqlite::ffi::SQLITE_FULL).trouble(),
            Some(Trouble::Full)
        );
        assert_eq!(
            code(rusqlite::ffi::SQLITE_READONLY).trouble(),
            Some(Trouble::ReadOnly)
        );
        assert_eq!(
            code(rusqlite::ffi::SQLITE_BUSY).trouble(),
            Some(Trouble::Busy)
        );
        let io = Error::Io(std::io::ErrorKind::ReadOnlyFilesystem.into());
        assert_eq!(io.trouble(), Some(Trouble::ReadOnly));
        assert!(code(rusqlite::ffi::SQLITE_CORRUPT).is_corrupt());
    }

    /// The writer waits for a lock another handle holds, rather than failing at once; and
    /// commits are synced in full, for the changes that exist only here.
    #[test]
    fn the_writer_waits_for_the_lock_and_syncs_in_full() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let wait: i64 = lib
            .conn
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert!(wait >= 5_000, "{wait}");
        let sync: i64 = lib
            .conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .unwrap();
        assert_eq!(sync, 2, "FULL");
    }

    /// Another account signing in finds nothing of the last one's, and this computer's own
    /// choices still where they were.
    #[test]
    fn an_account_is_forgotten_whole() {
        let mut lib = Library::in_memory().unwrap();
        lib.put_drive_children(
            "root",
            &[crate::drive::DriveItem {
                drivewsid: "FILE::x::1".into(),
                parent_id: Some("root".into()),
                name: "Plan".into(),
                extension: Some("pdf".into()),
                kind: "FILE".into(),
                size: Some(1),
                child_count: None,
                created_at: None,
                modified_at: None,
                etag: None,
                share: None,
            }],
        )
        .unwrap();
        lib.set_state("contacts.me", "C1").unwrap();
        lib.set_state("settings.alerts.events", "1").unwrap();
        lib.set_state("drive_folder_on", "1").unwrap();
        // Apps Using iCloud is the account's: Photos turned off is not the next account's.
        lib.set_state("sync.photos", "off").unwrap();
        lib.mark_synced("drive", Some("token")).unwrap();
        assert!(lib.holds_account().unwrap());
        assert_eq!(
            lib.computer_state().unwrap().len(),
            2,
            "the settings and the folder, nothing of the account's"
        );
        lib.forget_account().unwrap();
        assert_eq!(
            lib.state("sync.photos").unwrap(),
            None,
            "every app on for the next account"
        );
        assert!(!lib.holds_account().unwrap(), "nothing left to set aside");
        // The id a library makes for itself as it opens is no account's records.
        lib.set_state("documents.writer", "W").unwrap();
        lib.set_state("photos.cacheCap", "1073741824").unwrap();
        assert!(
            !lib.holds_account().unwrap(),
            "a fresh library is not taken for one"
        );
        assert!(
            lib.drive_children("root").unwrap().is_empty(),
            "the files gone"
        );
        assert_eq!(
            lib.state("contacts.me").unwrap(),
            None,
            "the account's own facts gone"
        );
        assert_eq!(
            lib.sync_token("drive").unwrap(),
            None,
            "and where its sync had got to"
        );
        assert_eq!(
            lib.state("settings.alerts.events").unwrap().as_deref(),
            Some("1"),
            "this computer's settings kept"
        );
        assert_eq!(lib.state("drive_folder_on").unwrap().as_deref(), Some("1"));
    }

    /// A migration that fails part way leaves nothing of itself and the version where it was;
    /// the ones before it stay applied. Run again (fixed), it applies whole.
    #[test]
    fn a_failed_migration_leaves_the_library_at_the_version_before_it() {
        let mut conn = Connection::open_in_memory().unwrap();
        let good = "CREATE TABLE a (x INTEGER);";
        // The first statement would succeed on its own; the second fails.
        let bad = "CREATE TABLE b (x INTEGER); INSERT INTO nowhere VALUES (1);";
        assert!(migrate_with(&mut conn, &[good, bad], &[]).is_err());
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1, "the version bump went with the migration");
        let has = |conn: &Connection, t: &str| -> bool {
            conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?1)",
                [t],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert!(has(&conn, "a"), "the migration before it stays");
        assert!(!has(&conn, "b"), "nothing of the failed one persists");
        let fixed = "CREATE TABLE b (x INTEGER);";
        migrate_with(&mut conn, &[good, fixed], &[]).unwrap();
        assert!(has(&conn, "b"));
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 2);
    }

    /// The same on disk, through a real file: what a crash mid-migration would find on reopen.
    #[test]
    fn a_failed_migration_is_not_on_disk_either() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            let _ = migrate_with(
                &mut conn,
                &[
                    "CREATE TABLE a (x INTEGER);",
                    "ALTER TABLE a ADD COLUMN y INTEGER; SELECT RAISE(ABORT, 'boom');",
                ],
                &[],
            );
        }
        let conn = Connection::open(&path).unwrap();
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1);
        let columns: i64 = conn
            .query_row("SELECT count(*) FROM pragma_table_info('a')", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            columns, 1,
            "the column of the failed migration is not there"
        );
    }

    /// One change made of many core writes — each its own savepoint — is all or nothing.
    #[test]
    fn an_atomic_change_that_fails_leaves_nothing_behind() {
        let mut lib = Library::in_memory().unwrap();
        lib.set_state("kept", "before").unwrap();
        let failed: std::result::Result<(), Error> = lib.atomically(|l| {
            l.set_state("kept", "after")?;
            l.mark_synced("notes", Some("new-token"))?;
            l.forget_account()?;
            // A failure after all of that: none of it may persist.
            Err(Error::Sqlite(rusqlite::Error::InvalidQuery))
        });
        assert!(failed.is_err());
        assert_eq!(lib.state("kept").unwrap().as_deref(), Some("before"));
        assert_eq!(lib.sync_token("notes").unwrap(), None);
        assert!(lib.conn().is_autocommit(), "nothing left open");

        lib.atomically(|l| -> Result<()> {
            l.set_state("kept", "after")?;
            // Nested: part of the outer change.
            l.atomically(|l| l.set_state("inner", "1"))
        })
        .unwrap();
        assert_eq!(lib.state("kept").unwrap().as_deref(), Some("after"));
        assert_eq!(lib.state("inner").unwrap().as_deref(), Some("1"));

        // A nested change that fails takes only itself back when the outer one carries on.
        lib.atomically(|l| -> Result<()> {
            l.set_state("outer", "1")?;
            let _ = l.atomically(|l| -> Result<()> {
                l.set_state("inner", "2")?;
                Err(Error::Sqlite(rusqlite::Error::InvalidQuery))
            });
            Ok(())
        })
        .unwrap();
        assert_eq!(lib.state("outer").unwrap().as_deref(), Some("1"));
        assert_eq!(lib.state("inner").unwrap().as_deref(), Some("1"));
    }

    /// A panic part way rolls back and leaves the connection usable, not stuck inside a
    /// savepoint that would swallow every later write.
    #[test]
    fn a_panic_in_an_atomic_change_rolls_it_back() {
        let mut lib = Library::in_memory().unwrap();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _: Result<()> = lib.atomically(|l| {
                l.set_state("k", "v").unwrap();
                panic!("mid-apply");
            });
        }));
        assert!(caught.is_err());
        assert!(lib.conn().is_autocommit());
        assert_eq!(lib.state("k").unwrap(), None);
    }

    #[test]
    fn a_new_library_is_migrated_to_the_latest_schema() {
        let library = Library::in_memory().unwrap();
        assert_eq!(
            library.schema_version().unwrap() as usize,
            schema::MIGRATIONS.len()
        );
    }

    /// A library from before lists kept their look reads every list again once, or lists no
    /// one had touched would never get their colour and group. Only Reminders is reset.
    #[test]
    fn an_upgraded_library_reads_its_reminders_lists_whole() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = rusqlite::Connection::open(dir.path().join("library.db")).unwrap();
            for migration in &schema::MIGRATIONS[..21] {
                conn.execute_batch(migration).unwrap();
            }
            conn.pragma_update(None, "user_version", 21).unwrap();
            conn.execute_batch(
                "INSERT INTO sync_state (service, token) VALUES ('reminders', 'old'), ('notes', 'kept');",
            )
            .unwrap();
        }
        let library = Library::open(dir.path()).unwrap();
        assert_eq!(library.sync_token("reminders").unwrap(), None);
        // Notes is read from the start once too, by a later migration of its own: every note
        // has to have its formatting read, and only a full pass reaches the untouched ones.
        assert_eq!(library.sync_token("notes").unwrap(), None);
    }

    #[test]
    fn opening_twice_does_not_re_run_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let first = Library::open(dir.path()).unwrap();
        let version = first.schema_version().unwrap();
        drop(first);

        // A second open must be a no-op, not an error and not a reset.
        let second = Library::open(dir.path()).unwrap();
        assert_eq!(second.schema_version().unwrap(), version);
    }

    #[test]
    fn deleting_a_calendar_takes_its_events_with_it() {
        let library = Library::in_memory().unwrap();
        let conn = library.conn();
        conn.execute(
            "INSERT INTO calendars (guid, title, updated_at) VALUES ('cal-1', 'Work', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO events (guid, calendar_guid, title, starts_at, ends_at, updated_at)
             VALUES ('ev-1', 'cal-1', 'Standup', 100, 200, 0)",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM calendars WHERE guid = 'cal-1'", [])
            .unwrap();

        let orphans: i64 = conn
            .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(orphans, 0, "events must not outlive their calendar");
    }

    /// Re-syncing the same event must update it, not duplicate it.
    #[test]
    fn upserting_an_event_replaces_it() {
        let library = Library::in_memory().unwrap();
        let conn = library.conn();
        conn.execute(
            "INSERT INTO calendars (guid, title, updated_at) VALUES ('cal-1', 'Work', 0)",
            [],
        )
        .unwrap();

        for title in ["Standup", "Standup (moved)"] {
            conn.execute(
                "INSERT INTO events (guid, calendar_guid, title, starts_at, ends_at, updated_at)
                 VALUES ('ev-1', 'cal-1', ?1, 100, 200, 0)
                 ON CONFLICT(guid) DO UPDATE SET title = excluded.title",
                [title],
            )
            .unwrap();
        }

        let (count, title): (i64, String) = conn
            .query_row("SELECT count(*), max(title) FROM events", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(count, 1, "a re-sync must not duplicate rows");
        assert_eq!(title, "Standup (moved)");
    }

    /// A pass that only moved its position changed nothing a screen shows; one that stored a
    /// record did. Rolled back or not, a change it cannot place counts as one.
    #[test]
    fn only_rows_beyond_the_bookkeeping_count_as_a_change() {
        let mut library = Library::in_memory().unwrap();
        let ((), changed) = library.changing(&["sync_state"], |l| {
            l.mark_synced("notes", Some("token-2")).unwrap();
            l.mark_full_sync("notes").unwrap();
        });
        assert!(!changed, "a new position alone is not a change");

        let ((), changed) = library.changing(&["sync_state"], |l| {
            l.mark_synced("notes", Some("token-3")).unwrap();
            l.set_state("k", "v").unwrap();
        });
        assert!(changed, "a row stored is a change");

        // The hook is gone afterwards: nothing it counted leaks into the next call.
        let ((), changed) = library.changing(&[], |l| l.set_state("k", "w").unwrap());
        assert!(changed);
        let ((), changed) = library.changing(&["sync_state"], |_| {});
        assert!(!changed);
    }
}

#[cfg(test)]
mod sync_switch_tests {
    /// 0.4.0 kept Apps Using iCloud's switches as this computer's (`settings.sync.*`): opened
    /// by this version, each becomes the account's own (`sync.*`), as it was set.
    #[test]
    fn a_switch_from_0_4_0_moves_to_the_account() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        // As 0.4.0 left it: before migration 74, whatever has come since.
        let before = 73;
        crate::migrate_with(
            &mut conn,
            &crate::schema::MIGRATIONS[..before],
            crate::schema::FIXUPS,
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO app_state (key, value) VALUES ('settings.sync.photos', 'off'),
                                                      ('settings.alerts.events', '1');",
        )
        .unwrap();
        crate::migrate_with(&mut conn, crate::schema::MIGRATIONS, crate::schema::FIXUPS).unwrap();
        let value = |k: &str| {
            conn.query_row("SELECT value FROM app_state WHERE key = ?1", [k], |r| {
                r.get::<_, String>(0)
            })
            .ok()
        };
        assert_eq!(value("sync.photos").as_deref(), Some("off"));
        assert_eq!(value("settings.sync.photos"), None);
        assert_eq!(
            value("settings.alerts.events").as_deref(),
            Some("1"),
            "other settings untouched"
        );
    }
}
