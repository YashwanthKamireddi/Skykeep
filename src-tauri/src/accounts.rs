//! One library per Apple ID: claiming it for the account signed in, setting another account's
//! library aside and bringing it back, and refusing a write meant for another account.

use crate::commands::search::SEARCH_READER;
use crate::state::{state_dir, Auth, Data};
use crate::{account_tag, connections, library_lock, mount, photos, ACCOUNT_KEY};
use quince_auth::Client;
use quince_core::Library;
use std::time::Duration;
use tauri::Manager;

/// What of an account lives in the data folder beside the session: its library, and every
/// cache and queue made from it. Moved as one when another account signs in.
///
/// Calendar subscriptions (`subscriptions.json`, `subscriptions/`) are here too: the feeds
/// are public, but which ones a person follows (a team's rota, a school's term dates) says
/// something about them, and on a shared computer it was shown to whoever signed in next.
/// Reloaded whenever the account changes (`load_subscriptions`).
const ACCOUNT_FILES: [&str; 20] = [
    "library.db",
    "library.db-wal",
    "subscriptions.json",
    "subscriptions",
    "library.db-shm",
    "photos",
    "photos-folder-cache",
    "drive-cache",
    "drive-writes",
    "photos-folder-writes",
    "thumbnails",
    "note-files",
    "note-media",
    "faces",
    // A reminder's pictures: one account's, set aside and removed with the rest of it.
    "reminder-media",
    // An event's attachments, as opened: one account's files (contracts, tickets).
    "event-files",
    // The unfinished Drive downloads (`download_journal`): the account's file names and ids,
    // offered again to whoever signs in next if left here.
    "downloads",
    // The unfinished album and library downloads (`photos::photo_download_journal`): an album's
    // title and the folder it went into. Left here, the next account was offered them, and
    // resuming a whole-library one filled the last person's folder with the new account's photos.
    "photo-downloads",
    // Files saved into the Drive and Photos folders on Windows, copied here while they are
    // sent, and the receipts of photos already sent (mount::start).
    "drive-sending",
    "photos-sending",
];

/// Where the accounts not signed in are kept, each under its own tag.
const SET_ASIDE: &str = "accounts";

/// The library made the signed-in account's, before anything else can use the session: called
/// with the auth lock still held, so no sync, send or upload ever sees one account's session
/// beside another's library.
///
/// Someone else's library here — a sign-out kept a copy, then another Apple ID signed in — is
/// set aside whole under `accounts/`, never deleted and never mixed, and this account's own,
/// if it was set aside before, comes back where it was: its records, its caches, what it had
/// still to send. A library that names no owner but holds an account's records — whose they
/// are, nothing here can say — is set aside the same way, as unclaimed, rather than handed to
/// whoever signs in next; only an empty one is simply claimed.
pub(crate) async fn claim_library(app: &tauri::AppHandle, client: &Client) -> Result<(), String> {
    let Some(dsid) = client.session().dsid.as_deref() else {
        return Ok(());
    };
    let tag = account_tag(dsid);
    let data = app.state::<Data>();
    // Another account's library about to be set aside: whatever a connection waited on with
    // it is denied first (connections.rs).
    let known = data.0.read(|l| l.state(ACCOUNT_KEY)).await.ok().flatten();
    if known.as_deref().is_some_and(|k| k != tag) {
        connections::account_changing().await;
    }
    let result = {
        let mut library = data.0.lock().await;
        let dir = state_dir(app);
        claim_as(&mut library, &dir, &tag, &AppHandover(&data.0)).await
    };
    if result.is_ok() {
        connections::account_changed(app).await;
    }
    result
}

/// The waits between tries of a claim: a little over four seconds in all.
pub(crate) const CLAIM_WAITS: [Duration; 3] = [
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(3),
];

/// [`claim_library`], tried again a few times over a few seconds before its error is said: what
/// stops a claim is nearly always a moment (a screen's read still open on the file, the
/// database busy with a pass), and a later try finds it free.
pub(crate) async fn claim_retrying<F, Fut>(waits: &[Duration], mut claim: F) -> Result<(), String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let mut last = claim().await;
    for &wait in waits {
        if last.is_ok() {
            break;
        }
        tokio::time::sleep(wait).await;
        last = claim().await;
    }
    last
}

/// What goes on around a library changing hands, beyond its files: the folders the last
/// account's session served, the screens' readers of the file, the links to its pictures.
trait Handover {
    /// The Drive and Photos folders let go of.
    async fn release_folders(&self) -> Result<(), String>;
    /// The screens' read-only connections to the library file closed.
    fn forget_readers(&self);
    /// The window's links to the last library's pictures forgotten.
    fn forget_links(&self);
}

/// The running app's [`Handover`].
struct AppHandover<'a>(&'a library_lock::LibraryLock);

impl Handover for AppHandover<'_> {
    async fn release_folders(&self) -> Result<(), String> {
        tauri::async_runtime::spawn_blocking(|| mount::release_within(Duration::from_secs(3)))
            .await
            .map_err(|e| e.to_string())
    }
    fn forget_readers(&self) {
        self.0.forget_readers();
    }
    fn forget_links(&self) {
        photos::forget_links();
    }
}

/// [`claim_library`] for account `tag`, the library at `dir`.
async fn claim_as(
    library: &mut Library,
    dir: &std::path::Path,
    tag: &str,
    around: &impl Handover,
) -> Result<(), String> {
    // A switch before this one could not open the library again (a full disk) and left its
    // stand-in, which is in memory only: claimed, everything done after was gone at quit.
    if library.is_stand_in() {
        *library = Library::open(dir).map_err(|e| e.to_string())?;
    }
    let known = library.state(ACCOUNT_KEY).map_err(|e| e.to_string())?;
    if known.as_deref() == Some(tag) {
        return library.set_signed_out(false).map_err(|e| e.to_string());
    }
    let home = dir.join(SET_ASIDE).join(tag);
    if must_set_aside(library, known.as_deref(), home.exists())? {
        let now = jiff::Timestamp::now().as_second();
        let away = known.unwrap_or_else(|| format!("unclaimed-{now}"));
        // The folders the last account's session served go before its library does: left
        // mounted, they went on answering from the next account's library and session.
        around.release_folders().await?;
        // The screens' readers let go of the file before it moves.
        around.forget_readers();
        switch_library(library, dir, &away, &home)?;
        around.forget_links();
    }
    library
        .set_state(ACCOUNT_KEY, tag)
        .and_then(|()| library.set_signed_out(false))
        .map_err(|e| e.to_string())
}

/// Whether the library here must be set aside before `account` takes it: it is another
/// account's, `account`'s own is waiting to come back, or it names no owner but holds records
/// all the same (a library whose owner was lost) — never given to an account it may not be.
fn must_set_aside(
    library: &Library,
    owner: Option<&str>,
    home_waits: bool,
) -> Result<bool, String> {
    Ok(owner.is_some() || home_waits || library.holds_account().map_err(|e| e.to_string())?)
}

/// One account's library and caches set aside under `away`, and the ones at `home` (if any)
/// brought back in their place. The library is let go of while its files move and opened
/// again after, whatever happened; this computer's settings stay with the computer.
fn switch_library(
    library: &mut Library,
    dir: &std::path::Path,
    away: &str,
    home: &std::path::Path,
) -> Result<(), String> {
    let kept = library.computer_state().map_err(|e| e.to_string())?;
    let empty = !library.holds_account().map_err(|e| e.to_string())?;
    let shelf = dir.join(SET_ASIDE).join(away);
    *library = Library::in_memory().map_err(|e| e.to_string())?;
    let moved = move_account(dir, &shelf).and_then(|()| {
        if home.exists() {
            move_account(home, dir)?;
            std::fs::remove_dir(home)?;
        }
        Ok(())
    });
    *library = Library::open(dir).map_err(|e| e.to_string())?;
    for (key, value) in kept {
        library.set_state(&key, &value).map_err(|e| e.to_string())?;
    }
    moved.map_err(|e| format!("The last account's data could not be set aside: {e}"))?;
    // A library that held nothing — one emptied by a sign-out that kept nothing — is not kept.
    if empty && away.starts_with("unclaimed-") {
        let _ = std::fs::remove_dir_all(&shelf);
    }
    Ok(())
}

/// How the names of whole copies of a library begin (quince-core's lib.rs makes them).
const COPIES: [&str; 4] = [
    "library.corrupt-",
    "library.pre-v",
    "library.from-v",
    "library.restoring",
];

/// Every name in `dir` that is one account's: [`ACCOUNT_FILES`], and each damaged library
/// `Library::open_or_recover` set aside (`library.corrupt-<when>.db`, its log and index), each
/// kept from before an update (`library.pre-v<version>.db`) and each a newer Skykeep left
/// (`library.from-v<version>-<when>.db`) — whole copies of the account's records, as much its
/// data as the library itself. The last two stayed on the computer after "Remove copy".
fn account_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = ACCOUNT_FILES.iter().map(|n| (*n).to_string()).collect();
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut damaged: Vec<String> = entries
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| COPIES.iter().any(|c| n.starts_with(c)))
            .collect();
        damaged.sort();
        names.extend(damaged);
    }
    names
}

/// "Remove copy": every record and file of the account gone from this computer, not just its
/// rows. Deleted rows stay in SQLite's free pages and its log until they are written over, so
/// the library is let go of and its file, log and index deleted — with every damaged copy set
/// aside beside it and every cache — and a fresh library opened, this computer's own settings
/// carried over. A file that cannot be deleted (held open elsewhere, on Windows) is said; its
/// records are emptied all the same.
pub(crate) fn remove_account(library: &mut Library, dir: &std::path::Path) -> Result<(), String> {
    let kept = library.computer_state().map_err(|e| e.to_string())?;
    *library = Library::in_memory().map_err(|e| e.to_string())?;
    *SEARCH_READER.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let mut failed: Option<(String, std::io::Error)> = None;
    for name in account_names(dir) {
        let path = dir.join(&name);
        let gone = match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(e) => Err(e),
        };
        match gone {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                failed.get_or_insert((name, e));
            }
            _ => {}
        }
    }
    *library = Library::open(dir).map_err(|e| e.to_string())?;
    if failed.is_some() {
        library.forget_account().map_err(|e| e.to_string())?;
    }
    for (key, value) in kept {
        library.set_state(&key, &value).map_err(|e| e.to_string())?;
    }
    match failed {
        Some((name, e)) => Err(format!(
            "Signed out, but {name} could not be removed from this computer: {e}"
        )),
        None => Ok(()),
    }
}

/// An account's files moved from one folder to another, all or none: whatever had moved goes
/// back if one cannot, and nothing is moved over something already there.
fn move_account(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    let names = account_names(from);
    if let Some(taken) = names.iter().find(|n| to.join(n).exists()) {
        return Err(std::io::Error::other(format!("{taken} is already there")));
    }
    let mut done = Vec::new();
    for name in &names {
        if !from.join(name).exists() {
            continue;
        }
        if let Err(e) = std::fs::rename(from.join(name), to.join(name)) {
            for back in done {
                let _ = std::fs::rename(to.join(back), from.join(back));
            }
            return Err(e);
        }
        done.push(name);
    }
    Ok(())
}

/// Whether the session and the library are the same account's — asked by everything that sends
/// what the library holds to Apple, so that nothing of one account is ever sent with another's
/// session (a switch that failed half-way, a session left from a crash).
pub async fn same_account(app: &tauri::AppHandle) -> bool {
    let session = app
        .state::<Auth>()
        .client
        .lock()
        .await
        .session()
        .dsid
        .as_deref()
        .map(account_tag);
    let owner = app
        .state::<Data>()
        .0
        .lock()
        .await
        .state(ACCOUNT_KEY)
        .ok()
        .flatten();
    session.is_some() && session == owner
}

/// The account the session is signed in to now, as the library records its owner.
pub(crate) async fn account_now(auth: &Auth) -> Option<String> {
    auth.client
        .lock()
        .await
        .session()
        .dsid
        .as_deref()
        .map(account_tag)
}

/// Whether what was read with one account's session may be stored in this library: only in
/// the library that account owns. A pass after a write read with the session the write was
/// sent with; another Apple ID signing in meanwhile swapped the library under it, and that
/// pass stored the first account's notes, reminders and sync position in the second's. A
/// library that names no owner (signed out with nothing kept, or not yet claimed) is no
/// account's to fill, and a request that names no account is no account's to store.
pub(crate) fn owned_by(
    library: &quince_core::Library,
    asked_for: Option<&str>,
) -> Result<(), String> {
    let owner = library.state(ACCOUNT_KEY).ok().flatten();
    match (owner.as_deref(), asked_for) {
        (Some(owner), Some(asked)) if owner == asked => Ok(()),
        _ => Err(
            "Signed in to another account while this was on its way, so nothing was stored.".into(),
        ),
    }
}

#[cfg(test)]
mod account_write_tests {
    use super::*;
    use crate::asked_as;

    #[test]
    fn what_one_account_read_is_never_stored_in_anothers_library() {
        let mut lib = Library::in_memory().unwrap();
        let params = |dsid: &str| vec![("dsid".to_string(), dsid.to_string())];
        lib.set_state(ACCOUNT_KEY, &account_tag("111")).unwrap();
        let a = asked_as(&params("111"));
        let b = asked_as(&params("222"));
        assert!(owned_by(&lib, a.as_deref()).is_ok());
        assert!(
            owned_by(&lib, b.as_deref()).is_err(),
            "the other account's read is refused"
        );
        // A library that names no owner is no account's to fill, and a request that names no
        // account stores nothing.
        assert!(owned_by(&Library::in_memory().unwrap(), b.as_deref()).is_err());
        assert!(owned_by(&lib, None).is_err());
    }

    /// A library is handed to the account signing in only when it is that account's or holds
    /// nothing. One that names no owner but holds records — its owner lost — is set aside as
    /// unclaimed, never given to whoever signs in next; an empty one (a Remove Copy, a first
    /// run), only the id it made for itself as it opened, is simply claimed.
    #[test]
    fn a_library_with_no_owner_but_records_is_set_aside() {
        let mut lib = Library::in_memory().unwrap();
        lib.set_state("documents.writer", "W").unwrap();
        lib.set_state("settings.alerts.events", "0").unwrap();
        assert!(
            !must_set_aside(&lib, None, false).unwrap(),
            "empty: claimed"
        );
        assert!(
            must_set_aside(&lib, None, true).unwrap(),
            "the account's own waits to come back"
        );
        assert!(must_set_aside(&lib, Some("other"), false).unwrap());
        lib.outbox_push("reminders", "R1", "done", "{}").unwrap();
        assert!(
            must_set_aside(&lib, None, false).unwrap(),
            "a change waiting, whose nobody can say"
        );
    }
}

/// Whether the library still belongs to `account`, taken when a command began: a result that
/// came back after a sign-out, or another account's sign-in, is never stored over its data.
pub(crate) fn still_owned(
    library: &quince_core::Library,
    account: Option<&str>,
) -> Result<(), String> {
    let owner = library.state(ACCOUNT_KEY).ok().flatten();
    if account.is_some() && owner.as_deref() == account {
        Ok(())
    } else {
        Err("Signed out while this was on its way, so nothing was stored.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the folders and screens around a switch: what was done, in order, and
    /// whether the last account's library was still in place when its folders were let go of.
    struct Recorded {
        dir: std::path::PathBuf,
        away: &'static str,
        done: std::sync::Mutex<Vec<String>>,
    }

    impl Handover for Recorded {
        async fn release_folders(&self) -> Result<(), String> {
            let set_aside = self.dir.join(SET_ASIDE).join(self.away).exists();
            let held = self.dir.join("library.db").exists();
            self.done.lock().unwrap().push(format!(
                "folders released (library in place: {}, set aside yet: {set_aside})",
                held && !set_aside
            ));
            Ok(())
        }
        fn forget_readers(&self) {
            self.done.lock().unwrap().push("readers forgotten".into());
        }
        fn forget_links(&self) {
            self.done.lock().unwrap().push("links forgotten".into());
        }
    }

    /// Another Apple ID signing in: the Drive and Photos folders the last account's session
    /// served are let go of first — while its library is still the one in place — then the
    /// screens' readers, then the library moves; the same account again moves nothing and
    /// releases nothing.
    #[test]
    fn a_switch_releases_the_folders_before_the_library_moves() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut lib = Library::open(dir).unwrap();
        lib.set_state(ACCOUNT_KEY, "a").unwrap();
        lib.set_state("contacts.me", "A's card").unwrap();
        let around = Recorded {
            dir: dir.to_path_buf(),
            away: "a",
            done: std::sync::Mutex::new(Vec::new()),
        };
        tauri::async_runtime::block_on(claim_as(&mut lib, dir, "b", &around)).unwrap();
        assert_eq!(
            *around.done.lock().unwrap(),
            [
                "folders released (library in place: true, set aside yet: false)",
                "readers forgotten",
                "links forgotten"
            ]
        );
        assert!(dir.join(SET_ASIDE).join("a").join("library.db").exists());
        assert_eq!(lib.state(ACCOUNT_KEY).unwrap().as_deref(), Some("b"));
        assert_eq!(lib.state("contacts.me").unwrap(), None);

        // B again: nothing changes hands, nothing is let go of.
        around.done.lock().unwrap().clear();
        tauri::async_runtime::block_on(claim_as(&mut lib, dir, "b", &around)).unwrap();
        assert!(around.done.lock().unwrap().is_empty());
    }

    /// A claim stopped by a moment's hold is tried again until it goes through; one that never
    /// does says its own reason, after a bounded number of tries.
    #[test]
    fn a_claim_held_for_a_moment_goes_through_and_one_that_never_does_says_why() {
        let tries = std::cell::Cell::new(0);
        let waits = [Duration::ZERO; 3];
        let got = tauri::async_runtime::block_on(async {
            claim_retrying(&waits, || {
                tries.set(tries.get() + 1);
                let n = tries.get();
                async move {
                    if n < 3 {
                        Err("busy".to_string())
                    } else {
                        Ok(())
                    }
                }
            })
            .await
        });
        assert_eq!(got, Ok(()));
        assert_eq!(tries.get(), 3);

        tries.set(0);
        let got = tauri::async_runtime::block_on(async {
            claim_retrying(&waits, || {
                tries.set(tries.get() + 1);
                async { Err::<(), _>("held".to_string()) }
            })
            .await
        });
        assert_eq!(got, Err("held".into()));
        assert_eq!(tries.get(), 4, "tried, then three times again, then said");
    }

    /// A folder that would not let go stops the switch: the library stays the last
    /// account's, in place, rather than moving out from under a folder still serving it.
    #[test]
    fn a_switch_stops_when_the_folders_cannot_be_released() {
        struct Stuck;
        impl Handover for Stuck {
            async fn release_folders(&self) -> Result<(), String> {
                Err("stuck".into())
            }
            fn forget_readers(&self) {
                panic!("readers forgotten after a failed release");
            }
            fn forget_links(&self) {
                panic!("links forgotten after a failed release");
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut lib = Library::open(dir).unwrap();
        lib.set_state(ACCOUNT_KEY, "a").unwrap();
        assert!(tauri::async_runtime::block_on(claim_as(&mut lib, dir, "b", &Stuck)).is_err());
        assert_eq!(lib.state(ACCOUNT_KEY).unwrap().as_deref(), Some("a"));
        assert!(!dir.join(SET_ASIDE).join("a").exists());
    }

    /// Two Apple IDs on one computer: each one's library and caches set aside whole while the
    /// other is signed in, and back exactly as they were — never mixed, never deleted — with
    /// this computer's settings staying put through both switches.
    #[test]
    fn accounts_are_set_aside_and_brought_back_whole() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut lib = Library::open(dir).unwrap();
        lib.set_state(ACCOUNT_KEY, "a").unwrap();
        lib.set_state("contacts.me", "A's card").unwrap();
        lib.set_state("settings.alerts.events", "0").unwrap();
        std::fs::create_dir_all(dir.join("photos")).unwrap();
        std::fs::write(dir.join("photos").join("one"), b"A's photo").unwrap();

        // B signs in: A goes aside, B starts clean.
        switch_library(&mut lib, dir, "a", &dir.join(SET_ASIDE).join("b")).unwrap();
        assert_eq!(
            lib.state("contacts.me").unwrap(),
            None,
            "nothing of A's in B's library"
        );
        assert!(
            !dir.join("photos").join("one").exists(),
            "nor in its caches"
        );
        assert_eq!(
            lib.state("settings.alerts.events").unwrap().as_deref(),
            Some("0")
        );
        assert!(dir.join(SET_ASIDE).join("a").join("library.db").exists());
        lib.set_state(ACCOUNT_KEY, "b").unwrap();
        lib.set_state("contacts.me", "B's card").unwrap();
        lib.set_state("settings.alerts.events", "1").unwrap();

        // A again: B aside, A back as it was.
        switch_library(&mut lib, dir, "b", &dir.join(SET_ASIDE).join("a")).unwrap();
        assert_eq!(lib.state(ACCOUNT_KEY).unwrap().as_deref(), Some("a"));
        assert_eq!(
            lib.state("contacts.me").unwrap().as_deref(),
            Some("A's card")
        );
        assert_eq!(
            std::fs::read(dir.join("photos").join("one")).unwrap(),
            b"A's photo"
        );
        assert_eq!(
            lib.state("settings.alerts.events").unwrap().as_deref(),
            Some("1"),
            "the computer's latest setting, not the one A left"
        );
        assert!(
            !dir.join(SET_ASIDE).join("a").exists(),
            "its shelf put away"
        );
        assert!(dir.join(SET_ASIDE).join("b").join("library.db").exists());
    }

    /// A move that cannot finish undoes itself, and never lands over what is already there.
    #[test]
    fn a_move_is_all_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        std::fs::create_dir_all(from.join("photos")).unwrap();
        std::fs::create_dir_all(to.join("faces")).unwrap();
        std::fs::write(from.join("library.db"), b"mine").unwrap();
        assert!(move_account(&from, &to).is_err(), "something already there");
        assert!(
            from.join("library.db").exists() && from.join("photos").exists(),
            "nothing moved"
        );
    }

    /// Every file under `dir` that holds `marker`, anywhere in its bytes.
    fn holding(dir: &std::path::Path, marker: &[u8]) -> Vec<std::path::PathBuf> {
        let mut found = Vec::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(at) = todo.pop() {
            for entry in std::fs::read_dir(&at).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    todo.push(path);
                } else if std::fs::read(&path)
                    .unwrap()
                    .windows(marker.len())
                    .any(|w| w == marker)
                {
                    found.push(path);
                }
            }
        }
        found
    }

    /// "Remove copy" leaves nothing of the account on disk: not its rows in SQLite's free pages
    /// or log, not a damaged library set aside beside it, not a cache. Deleting the rows alone
    /// left the account's words readable in `library.db` and its `-wal`. This computer's own
    /// settings stay.
    #[test]
    fn removing_the_copy_leaves_no_trace_on_disk() {
        use quince_core::calendar::{Calendar, Event};
        const MARKER: &str = "zq-marker-7d1c";
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut lib = Library::open(dir).unwrap();
        lib.set_state(ACCOUNT_KEY, "a").unwrap();
        lib.set_state("contacts.me", MARKER).unwrap();
        lib.set_state("settings.alerts.events", "0").unwrap();
        lib.put_calendars(&[Calendar {
            guid: "work".into(),
            title: "Work".into(),
            ..Default::default()
        }])
        .unwrap();
        let events: Vec<Event> = (0..300)
            .map(|i| Event {
                guid: format!("E{i}"),
                calendar_guid: "work".into(),
                title: format!("{MARKER} {i}"),
                notes: Some(format!("{MARKER} notes {i}")),
                starts_at: 1_000_000 + i,
                ends_at: 1_003_600 + i,
                ..Default::default()
            })
            .collect();
        lib.put_events(&events).unwrap();
        // A damaged library set aside earlier, with its log, and a cached file.
        std::fs::write(dir.join("library.corrupt-1.db"), MARKER).unwrap();
        std::fs::write(dir.join("library.corrupt-1.db-wal"), MARKER).unwrap();
        // Kept from before an update, and left by a newer Skykeep.
        std::fs::write(dir.join("library.pre-v72.db"), MARKER).unwrap();
        std::fs::write(dir.join("library.from-v73-1.db"), MARKER).unwrap();
        std::fs::write(dir.join("library.from-v73-1.db-wal"), MARKER).unwrap();
        std::fs::create_dir_all(dir.join("drive-cache")).unwrap();
        std::fs::write(dir.join("drive-cache").join("f"), MARKER).unwrap();
        assert!(!holding(dir, MARKER.as_bytes()).is_empty());

        remove_account(&mut lib, dir).unwrap();
        assert_eq!(
            holding(dir, MARKER.as_bytes()),
            Vec::<std::path::PathBuf>::new(),
            "no file holds the account"
        );
        drop(lib);
        assert_eq!(
            holding(dir, MARKER.as_bytes()),
            Vec::<std::path::PathBuf>::new()
        );
        let lib = Library::open(dir).unwrap();
        assert!(!lib.holds_account().unwrap(), "a fresh, empty library");
        assert_eq!(
            lib.state("settings.alerts.events").unwrap().as_deref(),
            Some("0"),
            "this computer's settings kept"
        );
    }

    /// A damaged library set aside is the account's: it goes aside with it when another
    /// account signs in, and comes back with it.
    #[test]
    fn a_damaged_copy_moves_with_its_account() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut lib = Library::open(dir).unwrap();
        lib.set_state(ACCOUNT_KEY, "a").unwrap();
        std::fs::write(dir.join("library.corrupt-1.db"), b"A's").unwrap();
        switch_library(&mut lib, dir, "a", &dir.join(SET_ASIDE).join("b")).unwrap();
        assert!(!dir.join("library.corrupt-1.db").exists());
        assert!(dir
            .join(SET_ASIDE)
            .join("a")
            .join("library.corrupt-1.db")
            .exists());
        switch_library(&mut lib, dir, "b", &dir.join(SET_ASIDE).join("a")).unwrap();
        assert_eq!(
            std::fs::read(dir.join("library.corrupt-1.db")).unwrap(),
            b"A's"
        );
    }

    /// Every folder of one account's pictures goes with the account: a reminder's too, which
    /// stayed behind for the next person to sign in on this computer.
    #[test]
    fn an_accounts_reminder_pictures_go_with_it() {
        assert!(ACCOUNT_FILES.contains(&"reminder-media"));
    }

    /// An unfinished Drive or Photos download is the account's: the next account signed in is
    /// never offered it (its file names, its album and folder), it comes back with its own account, and Remove copy takes
    /// it — as it does what was being sent from the Drive and Photos folders.
    #[test]
    fn unfinished_downloads_and_sends_go_with_their_account() {
        use crate::folder_download::{Journal, Record};
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mut lib = Library::open(dir).unwrap();
        lib.set_state(ACCOUNT_KEY, "a").unwrap();
        let journal = || Journal::new(dir.join("downloads"));
        let record = Record {
            key: "0123456789abcdef0123456789abcdef".into(),
            title: "A's tax return.pdf".into(),
            items: Vec::new(),
            placed: Vec::new(),
            started_at: 1,
        };
        journal().save(&record).unwrap();
        let photo_journal =
            || quince_backup::photo_download::Journal::new(dir.join("photo-downloads"));
        let library_download = quince_backup::photo_download::Record {
            key: quince_backup::photo_download::Journal::key(None),
            title: "iCloud Photos".into(),
            album: None,
            into: dir.join("A's pictures"),
            folder: dir.join("A's pictures").join("iCloud Photos"),
            started_at: 1,
        };
        photo_journal().save(&library_download).unwrap();
        for sending in ["drive-sending", "photos-sending"] {
            std::fs::create_dir_all(dir.join(sending)).unwrap();
            std::fs::write(dir.join(sending).join("sent-1-2"), b"A's").unwrap();
        }

        // B signs in: nothing of A's downloads is offered, nothing of A's sends is here.
        switch_library(&mut lib, dir, "a", &dir.join(SET_ASIDE).join("b")).unwrap();
        assert!(
            journal().unfinished().is_empty(),
            "B is offered A's download"
        );
        assert!(
            photo_journal().unfinished().is_empty(),
            "B is offered A's photo download, into A's folder"
        );
        assert!(!dir.join("drive-sending").exists());
        assert!(!dir.join("photos-sending").exists());
        lib.set_state(ACCOUNT_KEY, "b").unwrap();

        // A again: its download is offered again, its sends back where they were.
        switch_library(&mut lib, dir, "b", &dir.join(SET_ASIDE).join("a")).unwrap();
        assert_eq!(journal().unfinished(), [record]);
        assert_eq!(photo_journal().unfinished(), [library_download]);
        assert!(dir.join("photos-sending").join("sent-1-2").exists());

        // Remove copy: gone from this computer.
        remove_account(&mut lib, dir).unwrap();
        assert!(journal().unfinished().is_empty());
        assert!(photo_journal().unfinished().is_empty());
        assert!(!dir.join("downloads").exists());
        assert!(!dir.join("photo-downloads").exists());
        assert!(!dir.join("drive-sending").exists());
        assert!(!dir.join("photos-sending").exists());
    }
}
