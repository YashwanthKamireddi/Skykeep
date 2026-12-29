//! The queue of changes made here: each recorded and shown at once, sent behind, oldest first.
//! A change Apple can't be reached for waits, and everything after it with it, in order; one
//! Apple refuses is held as refused and said; one sent comes off the queue. Shared by the
//! desktop's worker and the phone's engine.

use crate::library_lock::LibraryLock;
use futures_util::FutureExt;
use quince_core::outbox::Pending;
use quince_core::problem::{Kind, Problem};
use quince_core::Library;
use quince_icloud::Error;
use serde::Serialize;
use tokio::sync::Mutex;

/// Where the library names whose it is: the Apple Account it was made for.
pub const ACCOUNT_KEY: &str = "account";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing was waiting: the pass sent nothing and changed nothing.
    Idle,
    Clear,
    Later,
}

/// How many faults a change meets before it is held as refused: an answer this app does not
/// understand, a conflict a merge did not settle, or this computer failing to read or save
/// what the change needs (an attachment's file, the library). A fault that never clears held
/// every change queued after it for ever, each shown as made. Counted apart from its tries
/// (`Pending::faults`): a change that waited offline for hours had dozens of those.
pub const FAULT_TRIES: i64 = 5;

/// Whether to keep the change queued and try it again — Apple could not be reached, or a fault
/// still has tries left — rather than hold it as refused. `faults` counts those met before
/// this one.
pub fn transient(e: &Error, faults: i64) -> bool {
    match e {
        Error::Network(_)
        | Error::Stalled
        | Error::ReauthRequired
        | Error::StaleCursor
        | Error::Busy(_)
        | Error::NeedsDeviceApproval => true,
        // A file that is not there, or not what it should be, will not be there next time.
        Error::Io(io) if settled(io) => false,
        _ if fault(e) => faults + 1 < FAULT_TRIES,
        _ => false,
    }
}

/// A failure that counts toward [`FAULT_TRIES`]: anything kept for another try that is not
/// Apple out of reach.
pub fn fault(e: &Error) -> bool {
    matches!(
        e,
        Error::Protocol(_) | Error::Conflict | Error::Io(_) | Error::Storage(_)
    )
}

/// A disk's answer that trying again cannot change.
fn settled(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{InvalidData, InvalidInput, NotFound};
    matches!(e.kind(), NotFound | InvalidData | InvalidInput)
}

/// Why a change is held as refused, said to the person: Apple's own words, or — when this
/// computer could not read or save what it needed — that nothing reached iCloud and the change
/// is kept for Try Again. With its kind, for the window to say in the reader's language.
fn refused_words(e: &Error) -> Problem {
    match e {
        Error::Io(_) | Error::Storage(_) => Problem::new(e.kind(), format!(
            "This computer couldn\u{2019}t read or save what this change needs ({e}), so nothing was changed in iCloud. Your change is kept here: Try Again once that is fixed."
        )),
        _ => e.problem(),
    }
}

impl Outcome {
    pub fn is_clear(&self) -> bool {
        matches!(self, Outcome::Clear)
    }
}

/// What one pass over the queue came to.
pub struct Report {
    pub outcome: Outcome,
    pub sent: bool,
    /// Each refused change: its record and Apple's reason.
    pub refused: Vec<(String, String)>,
}

/// [`drain_as`] without asking whose the library is: the tests' pretend Apple.
pub async fn drain<F, Fut>(
    library: &LibraryLock,
    service: &str,
    pass: &Mutex<()>,
    send: F,
) -> Report
where
    F: Fn(Pending) -> Fut,
    Fut: std::future::Future<Output = Result<(), Error>>,
{
    drain_checked(library, service, pass, None, send).await
}

/// Send `service`'s queue with the session of `account` (as the library names accounts), for
/// as long as the library is still that account's: asked as each change is taken, under the
/// same lock, so a sign-in of another account while the queue was going — which swaps the
/// library under it — never has its changes sent with the session captured before.
pub async fn drain_as<F, Fut>(
    library: &LibraryLock,
    service: &str,
    pass: &Mutex<()>,
    account: &str,
    send: F,
) -> Report
where
    F: Fn(Pending) -> Fut,
    Fut: std::future::Future<Output = Result<(), Error>>,
{
    drain_checked(library, service, pass, Some(account), send).await
}

/// Send what is waiting for `service`, oldest first, with `send`. Stops at the first change
/// Apple can't be reached for, leaving it and everything after it queued, in order — and,
/// given an `account`, at the first change taken once the library is no longer its.
pub async fn drain_checked<F, Fut>(
    library: &LibraryLock,
    service: &str,
    pass: &Mutex<()>,
    account: Option<&str>,
    send: F,
) -> Report
where
    F: Fn(Pending) -> Fut,
    Fut: std::future::Future<Output = Result<(), Error>>,
{
    let mut report = Report {
        outcome: Outcome::Clear,
        sent: false,
        refused: Vec::new(),
    };
    loop {
        // No sync pass between sending and taking it off the queue: one fetched just before
        // the write and stored just after would put the old state back with nothing waiting
        // to lay over it.
        let _pass = pass.lock().await;
        let next = {
            let mut l = library.lock().await;
            let theirs =
                account.is_none_or(|a| l.state(ACCOUNT_KEY).ok().flatten().as_deref() == Some(a));
            // Switched off in Settings (crate::switch): what is left waits, in order, until it
            // is turned back on. Asked under the same lock as each take, so a switch turned off
            // while the queue was going stops it at the next change.
            if !crate::switch::on(&l, service) {
                report.outcome = Outcome::Later;
                return report;
            }
            if theirs {
                l.outbox_take(service)
            } else {
                // Another account's library now: what is left waits for its own session.
                report.outcome = Outcome::Later;
                return report;
            }
        };
        let p = match next {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(_) => {
                report.outcome = Outcome::Later;
                return report;
            }
        };
        let (id, faults, record) = (p.id, p.faults, p.record.clone());
        // What waits with it if it is refused: everything for an item iCloud never took; for a
        // note's text, the text typed after it, which was typed over it. Sent without it, the
        // words only it added read as taken out on another device, and were taken out here.
        let holds = match p.kind.as_str() {
            "create" => Some(None),
            "save" if service == crate::notes::NOTES => Some(Some("save")),
            _ => None,
        };
        let shown_undone = undone_by_reading(service, &p.kind);
        // A panic while sending one change is that change refused, said with the rest — never
        // the whole queue stopped behind it, retried for ever, its edit laid back over the
        // screen each time (an empty note's formatting once did this).
        let sent = match std::panic::AssertUnwindSafe(send(p)).catch_unwind().await {
            Ok(sent) => sent,
            Err(_) => {
                crate::quiet!("outbox: sending a {service} change panicked; held as refused");
                Err(Error::Refused(
                    "Skykeep hit a problem sending this change, so nothing was changed in iCloud. Your text is safe here."
                        .into(),
                ))
            }
        };
        match sent {
            Ok(()) => {
                report.sent = true;
                // Apple has it: off the queue now, or it is sent again next pass. A library
                // that won't take the delete at once (a busy disk) is asked again briefly; if
                // it still won't, the queue stops here rather than sending anything twice.
                let mut done = library.lock().await.outbox_done(id);
                for wait in [100u64, 500, 2_000] {
                    if done.is_ok() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
                    done = library.lock().await.outbox_done(id);
                }
                if let Err(why) = done {
                    crate::quiet!("outbox: a sent {service} change stayed queued ({why})");
                    report.outcome = Outcome::Later;
                    return report;
                }
            }
            // Waits, and everything of the service behind it: sent in order once it goes.
            Err(e) if transient(&e, faults) => {
                if let Err(why) = library
                    .lock()
                    .await
                    .outbox_retry(id, &e.to_string(), fault(&e))
                {
                    crate::quiet!("outbox: a {service} change's fault was not counted ({why})");
                }
                report.outcome = Outcome::Later;
                return report;
            }
            // Held as refused, kept for Try Again, and out of the way of what follows it.
            Err(e) => {
                let why = refused_words(&e);
                if let Err(e) = library.lock().await.outbox_refuse(id, why.clone()) {
                    // Not held: still first in the queue, it is tried again next pass.
                    crate::quiet!("outbox: a refused {service} change was not held ({e})");
                    report.outcome = Outcome::Later;
                    return report;
                }
                // An item iCloud didn't take: what is queued for it after waits with it, never
                // sent to a record that isn't there. Other refused changes stay on their own
                // (a photo's Favorite and Hidden are separate asks).
                if let Some(kind) = holds {
                    if let Err(e) = library.lock().await.outbox_hold_after(
                        id,
                        kind,
                        Problem::new(Kind::Held, HELD_WITH_EARLIER),
                    ) {
                        crate::quiet!(
                            "outbox: changes after a refused {service} item were not held ({e})"
                        );
                    }
                }
                if shown_undone {
                    let _ = library.lock().await.read_whole_next(service);
                }
                report.refused.push((record, why.detail));
            }
        }
    }
    report
}

/// Whether a refused change is taken back off the screen by reading all of the service again.
/// Apple's side never changed, so a read of only what changed leaves a reminder ticked, or a
/// note deleted, that is neither there. Not what the person wrote: a refused note's words, and an
/// item made here, stay where they were typed.
#[must_use]
pub fn undone_by_reading(service: &str, kind: &str) -> bool {
    match service {
        crate::reminders::REMINDERS => kind != "create",
        crate::notes::NOTES => !matches!(kind, "create" | "save"),
        _ => false,
    }
}

/// A refused change of `service` was let go of: Apple's version stands, and the next pass reads
/// all of it, or what was let go of would stay on the screen.
pub fn let_go(library: &Library, service: Option<&str>) -> quince_core::Result<()> {
    match service {
        Some(s) if s == crate::reminders::REMINDERS || s == crate::notes::NOTES => {
            library.read_whole_next(s)
        }
        _ => Ok(()),
    }
}

/// Why a change waits with an earlier one to the same item that iCloud turned down.
pub const HELD_WITH_EARLIER: &str =
    "Waiting for an earlier change to this item that iCloud didn't take. Try that one again to send both.";

/// A queued change's record missing from the library: gone — deleted here, or on another
/// device, and a pass has said so — once the library has had a pass of `service`. Before its
/// first (a library made again after damage, its records not yet brought back) the record is
/// not known yet, not gone: the change waits for that pass, rather than being dropped as done
/// or refused as deleted elsewhere.
pub async fn known_gone(library: &LibraryLock, service: &str) -> Result<(), Error> {
    if library.lock().await.last_synced(service)?.is_some() {
        Ok(())
    } else {
        Err(Error::Busy(None))
    }
}

pub fn unreadable(e: &serde_json::Error) -> Error {
    Error::Refused(format!("A queued change could not be read: {e}"))
}

pub fn json<T: Serialize>(v: &T) -> quince_core::Result<String> {
    serde_json::to_string(v)
        .map_err(|e| quince_core::Error::Io(std::io::Error::other(e.to_string())))
}

/// The newest change waiting for `record` in `service`, if it is still the last word on that
/// record (nothing of another kind queued after it) and of `kind`.
pub fn last_word(
    library: &Library,
    service: &str,
    record: &str,
    kind: &str,
) -> quince_core::Result<Option<Pending>> {
    Ok(library
        .outbox_last_for(service, record)?
        .filter(|p| p.kind == kind))
}

/// An account as the library names it.
pub fn account_tag(dsid: &str) -> String {
    use sha2::Digest;
    format!(
        "{:x}",
        sha2::Sha256::digest(format!("quince-account:{dsid}"))
    )
}

/// The account a request's parameters ask as (its `dsid`), as the library names accounts.
pub fn asked_as(params: &[(String, String)]) -> Option<String> {
    params
        .iter()
        .find(|(k, _)| k == "dsid")
        .map(|(_, dsid)| account_tag(dsid))
}

/// The words a queued change held, for a person deciding what to do with it: the note's text,
/// the reminder's title, the event's title, the person's or list's name.
pub fn content_of(p: &Pending) -> String {
    use crate::calendar::{service_shown, CALENDAR};
    use crate::contacts::{CARD_LISTS, CONTACTS, LIST_DELETE, LIST_SAVE};
    use crate::notes::NOTES;
    use crate::reminders::REMINDERS;
    let v: serde_json::Value = serde_json::from_str(&p.payload).unwrap_or_default();
    let s = |ptr: &str| v.pointer(ptr).and_then(|x| x.as_str()).map(str::to_string);
    match (service_shown(&p.service), p.kind.as_str()) {
        (NOTES, "delete") => s("/title"),
        (NOTES, "create" | "save") => s("/body"),
        (REMINDERS, "create") => s("/title"),
        (REMINDERS, "edit") => s("/title").or_else(|| s("/notes")),
        (REMINDERS, "delete") => s("/reminder/title"),
        (CALENDAR, _) => s("/event/title"),
        (CONTACTS, "address" | CARD_LISTS | LIST_SAVE | LIST_DELETE) => s("/name"),
        (CONTACTS, _) => {
            let name: Vec<String> = [
                "/contact/firstName",
                "/contact/lastName",
                "/contact/company",
            ]
            .iter()
            .filter_map(|ptr| s(ptr))
            .filter(|x| !x.trim().is_empty())
            .collect();
            Some(name.join(" "))
        }
        _ => None,
    }
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use quince_core::Library;

    /// A change this computer keeps failing to send — its attachment gone from the disk, the
    /// library refusing a write — was retried for ever, and every change of the service queued
    /// after it waited behind it, each shown as made. Now it is held as refused with why, its
    /// content kept for Try Again, and what follows it goes; a change that waited offline for
    /// many tries still has all its fault tries.
    #[tokio::test]
    async fn a_change_failing_on_this_computer_is_held_and_the_rest_go() {
        let mut l = Library::in_memory().unwrap();
        for (record, payload) in [("A", "gone"), ("B", "busy"), ("C", "fine")] {
            l.outbox_append("reminders", record, "edit", payload)
                .unwrap();
        }
        let lib = LibraryLock::new(l, None);
        let pass = Mutex::new(());
        let offline = std::sync::atomic::AtomicBool::new(true);
        let send = |p: Pending| {
            let offline = offline.load(std::sync::atomic::Ordering::SeqCst);
            async move {
                match p.payload.as_str() {
                    _ if offline => Err(Error::Stalled),
                    "gone" => Err(Error::Io(std::io::ErrorKind::NotFound.into())),
                    "busy" => Err(Error::Storage(quince_core::Error::Io(
                        std::io::Error::other("disk I/O error"),
                    ))),
                    _ => Ok(()),
                }
            }
        };
        // Offline for a long while: waits, in order, whatever its tries.
        for _ in 0..FAULT_TRIES * 2 {
            let report = drain(&lib, "reminders", &pass, send).await;
            assert_eq!(report.outcome, Outcome::Later);
            assert!(report.refused.is_empty());
        }
        offline.store(false, std::sync::atomic::Ordering::SeqCst);
        // Back online: the missing file can never be sent, so it is held at once; the failing
        // write gets its tries, holding the rest in order meanwhile, then is held too.
        let mut passes = 0;
        let report = loop {
            passes += 1;
            let report = drain(&lib, "reminders", &pass, send).await;
            if report.outcome != Outcome::Later {
                break report;
            }
            assert!(passes < FAULT_TRIES, "retried past its fault tries");
            let waiting = lib.lock().await.outbox_pending("reminders").unwrap();
            assert_eq!(waiting.len(), 2, "C waits behind B: {waiting:?}");
        };
        assert_eq!(passes, FAULT_TRIES);
        assert!(report.sent, "C went");
        let l = lib.lock().await;
        assert!(l.outbox_pending("reminders").unwrap().is_empty());
        let held = l.outbox_refused().unwrap();
        let held: Vec<(&str, &str)> = held
            .iter()
            .map(|r| (r.change.record.as_str(), r.change.payload.as_str()))
            .collect();
        assert_eq!(
            held,
            [("A", "gone"), ("B", "busy")],
            "kept, with what they hold"
        );
        for r in l.outbox_refused().unwrap() {
            assert!(
                r.reason.contains("nothing was changed in iCloud"),
                "{}",
                r.reason
            );
        }
    }

    /// An app switched off in Settings' Apps Using iCloud: its pass asks Apple nothing and says
    /// it is off, and its changes stay queued, in order, unsent — another app's still go. Turned
    /// back on, the pass runs and the changes go.
    #[tokio::test]
    async fn a_switched_off_app_is_not_read_and_its_changes_wait() {
        let mut l = Library::in_memory().unwrap();
        l.outbox_append("notes", "N1", "edit", "one").unwrap();
        l.outbox_append("notes", "N2", "edit", "two").unwrap();
        l.outbox_append("reminders", "R1", "edit", "r").unwrap();
        l.mark_synced("notes", None).unwrap();
        crate::switch::set(&mut l, "notes", false).unwrap();
        let lib = LibraryLock::new(l, None);
        let pass = Mutex::new(());
        let sent = std::sync::Mutex::new(Vec::new());
        let send = |p: Pending| {
            sent.lock().unwrap().push(p.record.clone());
            async { Ok(()) }
        };

        let off = crate::pass::switched_off("notes", &lib)
            .await
            .expect("not read while off");
        assert_eq!(off.outcome, crate::pass::Outcome::Off);
        assert!(off.last_synced_at.is_some(), "says when it last synced");
        assert!(crate::pass::switched_off("reminders", &lib).await.is_none());

        let report = drain(&lib, "notes", &pass, send).await;
        assert_eq!(report.outcome, Outcome::Later);
        assert!(!report.sent);
        assert!(drain(&lib, "reminders", &pass, send).await.sent);
        assert_eq!(*sent.lock().unwrap(), ["R1"], "only the app still on");
        assert_eq!(lib.lock().await.outbox_pending("notes").unwrap().len(), 2);

        crate::switch::set(&mut *lib.lock().await, "notes", true).unwrap();
        assert!(crate::pass::switched_off("notes", &lib).await.is_none());
        let report = drain(&lib, "notes", &pass, send).await;
        assert!(report.sent && report.outcome.is_clear());
        assert_eq!(*sent.lock().unwrap(), ["R1", "N1", "N2"], "in order");
    }

    /// A session that lapsed while changes waited: CloudKit (Notes, Reminders, Photos) and
    /// Calendar answer 401. Each change stays queued, in order, however many passes meet it —
    /// never held as refused, never "read-only" — and goes once the person has signed in again.
    #[tokio::test]
    async fn a_lapsed_session_keeps_changes_queued_until_sign_in() {
        use quince_icloud::calendar::CalendarClient;
        use quince_icloud::cloudkit::ZoneClient;
        use wiremock::matchers::{method, path_regex};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        let lapsed = || ResponseTemplate::new(401).set_body_string("{}");
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/modify"))
            .respond_with(lapsed())
            .up_to_n_times((FAULT_TRIES * 2) as u64)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/ca/events/.*"))
            .respond_with(lapsed())
            .up_to_n_times((FAULT_TRIES * 2) as u64)
            .mount(&server)
            .await;
        // Signed in again: Apple takes both.
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/modify"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "records": [{ "recordName": "N1", "deleted": true }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/ca/events/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
            .mount(&server)
            .await;

        let mut l = Library::in_memory().unwrap();
        l.outbox_append("notes", "N1", "delete", "").unwrap();
        l.outbox_append("calendar", "E1", "delete", "").unwrap();
        let lib = LibraryLock::new(l, None);
        let pass = Mutex::new(());
        let http = reqwest::Client::new();
        let root = server.uri();
        let send = |p: Pending| {
            let (http, root) = (&http, root.clone());
            async move {
                if p.service == "notes" {
                    ZoneClient::new(http, &root, "com.apple.notes", vec![])
                        .delete_record("Notes", &p.record)
                        .await
                } else {
                    let event = quince_core::calendar::Event {
                        guid: p.record.clone(),
                        calendar_guid: "home".into(),
                        title: "Dentist".into(),
                        location: None,
                        starts_at: 1_767_268_800,
                        ends_at: 1_767_272_400,
                        all_day: false,
                        timezone: Some("UTC".into()),
                        url: None,
                        notes: None,
                        etag: Some("v1".into()),
                    };
                    CalendarClient::new(http, &root, vec![])
                        .delete_event(&event, None)
                        .await
                }
            }
        };

        for service in ["notes", "calendar"] {
            for _ in 0..FAULT_TRIES * 2 {
                let report = drain(&lib, service, &pass, send).await;
                assert_eq!(report.outcome, Outcome::Later, "{service} waits");
                assert!(report.refused.is_empty(), "{service}: {:?}", report.refused);
            }
            let l = lib.lock().await;
            assert_eq!(l.outbox_pending(service).unwrap().len(), 1, "{service}");
            assert!(l.outbox_refused().unwrap().is_empty());
        }

        for service in ["notes", "calendar"] {
            let report = drain(&lib, service, &pass, send).await;
            assert!(report.sent && report.outcome.is_clear(), "{service} went");
            assert!(lib.lock().await.outbox_pending(service).unwrap().is_empty());
        }
    }
}
