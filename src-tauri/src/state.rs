//! What every command shares: the session, the library, the passes that keep a service's reads in
//! turn, and the few small helpers more than one service uses.

use crate::{account_tag, crash, library_lock, refresh};
use quince_auth::Client;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{Manager, State};
use tokio::sync::Mutex;

pub(crate) struct Auth {
    pub(crate) client: Arc<Mutex<Client>>,
    /// A sign-in is in flight. The mutex would serialise a second click rather than reject
    /// it, so it would run a whole second SRP exchange and trigger another code push.
    pub(crate) signing_in: AtomicBool,
    /// What `auth_status` last read of the session, for a window that opens while the session
    /// is busy — being taken up, or checked by the timer — behind its lock: read from here it
    /// opens at once, never waiting out a round trip to Apple first.
    pub(crate) known: std::sync::Mutex<SessionFacts>,
    /// The session has been read from the keyring (see `read_session`): before then the
    /// client is a stand-in held by the reader, and `known` says nothing yet.
    pub(crate) read: AtomicBool,
}

/// What a window asks of the session as it opens.
#[derive(Clone, Default)]
pub(crate) struct SessionFacts {
    pub(crate) has_stored_session: bool,
    pub(crate) signed_in: bool,
    /// The account it is (`account_tag`).
    pub(crate) account: Option<String>,
    /// The apps the sidebar shows, those whose service Apple offers it (`account_services`).
    pub(crate) services: Vec<String>,
    /// Who it is, as Apple names them (`account_info`).
    pub(crate) name: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) web_access_allowed: Option<bool>,
    pub(crate) data_protection: Option<bool>,
    /// Apple has new iCloud terms, or wants the account finished, at icloud.com first.
    pub(crate) terms_update_needed: bool,
    pub(crate) repair_needed: bool,
    /// Signed in, but no keyring would keep the session: it lasts as long as Skykeep runs.
    pub(crate) unsaved: bool,
    /// The person's choice that the password is remembered, and whether it is.
    pub(crate) remember_password: bool,
    pub(crate) password_kept: bool,
    /// What they signed in with, so signing in again asks for the password alone.
    pub(crate) apple_id: Option<String>,
}

impl SessionFacts {
    pub(crate) fn of(client: &Client) -> Self {
        let s = client.session();
        SessionFacts {
            has_stored_session: client.has_stored_session(),
            signed_in: s.webservices.is_some(),
            account: s.dsid.as_deref().map(account_tag),
            // The apps the sidebar shows: each where the service its data comes from is offered.
            services: refresh::apps_offered(
                &s.webservices
                    .as_ref()
                    .and_then(|w| w.as_object())
                    .map(|o| o.keys().cloned().collect::<Vec<_>>())
                    .unwrap_or_default(),
            ),
            name: s.account_name.clone(),
            email: s.account_email.clone().or_else(|| s.apple_id.clone()),
            web_access_allowed: s.gate.web_access_allowed(),
            data_protection: s.data_protection,
            terms_update_needed: s.gate.terms_update_needed(),
            repair_needed: s.gate.repair_needed(),
            unsaved: client.unsaved().is_some(),
            remember_password: client.remembers_password(),
            password_kept: s.password_kept || s.password.is_some(),
            apple_id: s.apple_id.clone(),
        }
    }
}

/// The session's facts now: read from the client when nothing holds it, and kept; what was
/// last kept when something does — a resume, a sign-in, the heartbeat at the start of every
/// sync — rather than a wait behind a round trip to Apple. The sidebar and the account card
/// ask as the window opens, and waiting here left a launch on "Loading…" until Apple answered.
///
/// Before the keyring has been read at the start, there is nothing to answer from: the facts
/// are waited for, behind the lock the reader holds, rather than a window told there is no
/// session and showing sign-in to someone who has one.
pub(crate) async fn session_facts(auth: &Auth) -> SessionFacts {
    if !auth.read.load(Ordering::Acquire) {
        let client = auth.client.lock().await;
        let facts = SessionFacts::of(&client);
        *auth
            .known
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = facts.clone();
        return facts;
    }
    let fresh = auth
        .client
        .try_lock()
        .ok()
        .map(|client| SessionFacts::of(&client));
    let mut kept = auth
        .known
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match fresh {
        Some(facts) => {
            *kept = facts.clone();
            facts
        }
        None => kept.clone(),
    }
}

pub(crate) struct Data(pub(crate) library_lock::LibraryLock);

/// Errors cross to the UI as plain sentences a person can act on.
pub(crate) type UiResult<T> = Result<T, String>;

/// Ask Apple what changed in Reminders and store it — without holding the library while
/// Apple answers.
///
/// Every screen reads that library. A refresh that held it across the network made every
/// screen wait on Apple: when CloudKit was slow or overloaded (503, retry in 10s), Reminders,
/// Notes and the rest drew nothing at all until it gave up. The fetch runs unlocked; the
/// library is held only to store what came back.
/// One reminders pass at a time, for the reason [`NOTES_PASS`] gives: an older pass storing
/// after a newer write put the reminder back as it was before the write.
pub static REMINDERS_PASS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One calendar pass or write at a time. A refresh that read Apple before a save and stored
/// after it pruned the new event, put an edited one back with its old etag — so the next
/// edit failed as a conflict — and brought a just-deleted one back.
pub static CALENDAR_PASS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One contacts pass or write at a time, for the reason [`CALENDAR_PASS`] gives: a refresh
/// that read Apple before a save and stored after it put the old card back, and the next
/// edit, made from it, was refused as a conflict.
pub static CONTACTS_PASS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// One fetch and store of a Drive folder at a time, per folder. A folder opened just before a
/// rename is fetched with the old name; finishing after the rename's own re-read, it stored
/// that old listing last and the rename looked undone. Held from fetch to store, the re-read
/// after a write — which starts only once the write is made — always lands last.
///
/// Per folder, not one for all of Drive: one folder's slow answer held up every other folder
/// opened, the window's ten-second look and the Drive folder's listings behind it. The race
/// is a folder's own. A move touches two, and every move re-reads the folder it left before
/// the one it went to — each re-read waiting out an older look at its own folder — so the
/// destination's, which files the item where it now is, is still the last stored.
pub fn drive_pass(folder: &str) -> Arc<tokio::sync::Mutex<()>> {
    static PASSES: std::sync::Mutex<
        Option<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    > = std::sync::Mutex::new(None);
    let mut passes = PASSES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let passes = passes.get_or_insert_with(std::collections::HashMap::new);
    // Those nobody holds or waits for are let go: the map is as large as what is in use.
    passes.retain(|_, pass| Arc::strong_count(pass) > 1);
    Arc::clone(passes.entry(folder.to_string()).or_default())
}

/// One Photos pass at a time, from reading its sync position through storing what came back.
pub static PHOTOS_PASS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The same for Notes.
/// One notes pass at a time, held from reading the sync position through storing the answer.
///
/// Passes fetch without holding the library, so two could overlap — the timer's and the one
/// after a save — and the slower, older one would store last: text from before the save put
/// back over it, and a note just made here pruned as unknown. This is not the library's lock;
/// every other screen keeps reading while a pass is out.
pub static NOTES_PASS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) async fn cloudkit_context(
    auth: &State<'_, Auth>,
) -> Result<(reqwest::Client, String, Vec<(String, String)>), String> {
    let client = auth.client.lock().await;
    let root = client
        .session()
        .service_url("ckdatabasews")
        .ok_or("Apple hasn't offered CloudKit for this account.")?;
    Ok((client.http().clone(), root, client.service_params()))
}

pub(crate) fn state_dir(app: &tauri::AppHandle) -> PathBuf {
    let roaming = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from(".").join("quince"));
    // Windows: Local app data, once the library has moved there (migrate::to_local); still
    // Roaming while a move could not be made.
    #[cfg(windows)]
    if let Ok(local) = app.path().app_local_data_dir() {
        if local.join("library.db").exists() || !roaming.join("library.db").exists() {
            return local;
        }
    }
    roaming
}

/// A refresh after a write that reached Apple. Failing, it is not the write failing: the
/// change is made, and saying otherwise had people retry it — a second folder, a second
/// upload. It is noted, and the next refresh brings the screen up to date.
pub(crate) fn settle(refreshed: Result<(), String>) -> Result<(), String> {
    if let Err(e) = refreshed {
        quiet!("refresh after a write: {e}");
    }
    Ok(())
}

/// The event a finished refresh emits, so every open screen re-reads at once.
pub(crate) const SYNCED: &str = "quince://synced";

/// Write `bytes` to `path` whole or not at all: to a file of its own beside it, then renamed
/// over it. Written in place, a crash or a full disk part way left a cut-off picture that was
/// served from then on — the read side only asks whether the file is there.
pub(crate) async fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = path.with_file_name(format!(
        ".{}.{}.part",
        path.file_name().unwrap_or_default().to_string_lossy(),
        uuid::Uuid::new_v4().simple()
    ));
    let written = async {
        tokio::fs::write(&part, bytes).await?;
        tokio::fs::rename(&part, path).await
    }
    .await;
    if written.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    written
}

/// The Downloads folder: the system's, or where it names none (crash.rs `downloads_fallback`),
/// the one in the home folder.
pub fn downloads(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .download_dir()
        .ok()
        .or_else(crash::downloads_fallback)
        .ok_or_else(|| "Couldn't find your Downloads folder.".to_string())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    /// The sidebar's services and the account's name are answered while the session is busy —
    /// taken up again, or checked at the start of a sync — from what was kept, never a wait.
    #[test]
    fn account_facts_answer_while_the_session_is_busy() {
        use super::session_facts;
        use super::Auth;
        use super::SessionFacts;
        let dir = tempfile::tempdir().unwrap();
        let client = quince_auth::Client::new(dir.path()).unwrap();
        let auth = Auth {
            client: std::sync::Arc::new(tokio::sync::Mutex::new(client)),
            signing_in: std::sync::atomic::AtomicBool::new(false),
            known: std::sync::Mutex::new(SessionFacts {
                services: vec!["notes".into(), "reminders".into()],
                name: Some("Kept Name".into()),
                ..SessionFacts::default()
            }),
            read: std::sync::atomic::AtomicBool::new(true),
        };
        tauri::async_runtime::block_on(async {
            let busy = auth.client.try_lock().unwrap();
            let facts = session_facts(&auth).await;
            assert_eq!(facts.services, ["notes", "reminders"]);
            assert_eq!(facts.name.as_deref(), Some("Kept Name"));
            drop(busy);
            // Free, it is read from the session itself (signed out here: nothing) and kept.
            assert!(session_facts(&auth).await.services.is_empty());
            assert!(auth.known.lock().unwrap().services.is_empty());
        });
    }

    /// While the keyring is still being read at the start, a window asking about the session
    /// waits for it: never answered from the facts of a session not read yet, which said "no
    /// session" and showed sign-in to someone who has one.
    #[test]
    fn session_facts_wait_for_the_keyring_to_be_read() {
        use super::session_facts;
        use super::Auth;
        use super::SessionFacts;
        use std::sync::atomic::Ordering;
        let dir = tempfile::tempdir().unwrap();
        let client = std::sync::Arc::new(tokio::sync::Mutex::new(
            quince_auth::Client::unread(dir.path()).unwrap(),
        ));
        let mut reading = std::sync::Arc::clone(&client).try_lock_owned().unwrap();
        let auth = std::sync::Arc::new(Auth {
            client,
            signing_in: std::sync::atomic::AtomicBool::new(false),
            // What a stand-in's facts would say, were they answered from.
            known: std::sync::Mutex::new(SessionFacts::default()),
            read: std::sync::atomic::AtomicBool::new(false),
        });
        tauri::async_runtime::block_on(async {
            let asking = {
                let auth = std::sync::Arc::clone(&auth);
                tokio::spawn(async move { session_facts(&auth).await })
            };
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(
                !asking.is_finished(),
                "answered before the keyring was read"
            );
            // The keyring read: a session is kept (a sealed cookie jar beside it says so).
            std::fs::write(dir.path().join("cookies.json"), b"sealed").unwrap();
            *reading = quince_auth::Client::unread(dir.path()).unwrap();
            auth.read.store(true, Ordering::Release);
            drop(reading);
            assert!(asking.await.unwrap().has_stored_session);
        });
    }

    /// One folder's pass waits only for that folder's: another folder is read meanwhile, and
    /// a second look at the same folder waits its turn.
    #[tokio::test]
    async fn drive_folders_are_fetched_side_by_side() {
        let a = super::drive_pass("FOLDER::a");
        let held = a.lock().await;
        let b = super::drive_pass("FOLDER::b");
        assert!(b.try_lock().is_ok(), "another folder is not held up");
        let again = super::drive_pass("FOLDER::a");
        assert!(
            again.try_lock().is_err(),
            "the same folder still takes turns"
        );
        drop(held);
        assert!(again.try_lock().is_ok());
    }
}
