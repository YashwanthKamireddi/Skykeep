//! Clients for Apple's private iCloud web services, riding an authenticated session.
//!
//! These are reverse-engineered endpoints, not a published API. Every response is treated as
//! untrusted: a missing field or a malformed date returns an error, never a panic.

/// What went wrong in the background, never with anything of the person's in it — no names,
/// record ids, addresses or Apple's answers: on the terminal in a development build, and in the
/// diagnostics log while the person has it on (see [`quiet`]).
macro_rules! quiet {
    ($($t:tt)*) => {
        $crate::quiet(concat!(file!(), ":", line!()), format_args!($($t)*))
    };
}

/// Where `quiet!` lines go besides the terminal: the app's diagnostics log, which keeps them
/// only while it is on (src-tauri's diagnostics.rs sets it). Set once, at start.
static QUIET: std::sync::OnceLock<fn(&'static str, std::fmt::Arguments<'_>)> =
    std::sync::OnceLock::new();

/// Sends `quiet!` lines, this crate's and quince-sync's, to `sink`. Set once, at start.
pub fn set_quiet(sink: fn(&'static str, std::fmt::Arguments<'_>)) {
    let _ = QUIET.set(sink);
}

/// A `quiet!` line, said where in the code (`at`): on the terminal in a development build, and
/// to the app's diagnostics log. A release build said nothing, so a background loop failing
/// for days left nothing for a report (health audit #13).
#[doc(hidden)]
pub fn quiet(at: &'static str, line: std::fmt::Arguments<'_>) {
    if cfg!(debug_assertions) {
        eprintln!("{line}");
    }
    if let Some(sink) = QUIET.get() {
        sink(at, line);
    }
}

/// Where a note for the diagnostics log goes, when the person turned the log on (src-tauri's
/// diagnostics.rs sets it). Set once, at start.
static NOTES: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// Sends the engine's notes to `sink`. Set once, at start.
pub fn set_notes(sink: fn(&str)) {
    let _ = NOTES.set(sink);
}

/// A line for the diagnostics log: what happened, in counts and Apple's codes only, never a
/// name, an id or anything of the person's (the log's promise).
pub(crate) fn note(public: &str) {
    if let Some(sink) = NOTES.get() {
        sink(public);
    }
}

pub mod bounded;
pub mod caldav;
pub mod calendar;
pub mod calendar_feeds;
pub mod ckdocument;
pub mod cloudkit;
pub mod contacts;
pub mod courier;
pub mod download;
pub mod drive;
pub mod drive_changes;
pub mod drive_parts;
pub mod ical_edit;
pub mod markdown;
pub mod mergeable;
pub mod nextcloud;
pub mod note_media;
pub mod note_style;
pub mod notes;
pub mod occasions;
pub mod photos;
pub mod photos_upload;
pub mod push;
pub mod reminders;
pub mod rrule;
pub mod shared_albums;
pub mod shared_collections;
pub mod sync;
pub mod table;
pub mod topotext;
pub mod upload;
mod upload_probe;
pub mod vcard;
pub mod vtodo;
pub mod zones;

use quince_core::problem::{Kind, Problem};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Said in words, never with the address: an address carries the account's id and this
    /// install's client id, and was shown on screen whole.
    #[error("{}", network_words(.0))]
    Network(#[from] reqwest::Error),
    #[error("iCloud sent back something unexpected: {0}")]
    Protocol(String),
    #[error("this needs a fresh sign-in")]
    ReauthRequired,
    /// Advanced Data Protection holds this service's keys on the person's devices, and Apple
    /// releases them to a session only once it is approved on one of them (see
    /// `quince_auth::pcs`). Not a fault: the approval is asked for, and the service is read
    /// again once it is given.
    #[error("{APPROVAL_WORDS}")]
    NeedsDeviceApproval,
    #[error("this changed on another device first — refresh and try again")]
    Conflict,
    /// The zone was mid-write for someone else and the change was not applied; it is sent
    /// again (cloudkit's modify), and only reaches a person as Refused if it stays busy.
    ///
    /// Carries the wait Apple asked for, when it said one. A throttled CloudKit asks for
    /// 1200–2100 seconds (steilerDev/icloud-photos-sync#1221, icloudpd#1255): said as "a
    /// minute", the next refresh asked again within one and kept the account throttled.
    #[error("{}", busy_words(*.0))]
    Busy(Option<std::time::Duration>),
    /// Apple turned a request down, said in words a person can act on. What Apple actually
    /// sent goes to the log, not the screen: a path and a JSON body told nobody anything.
    #[error("{0}")]
    Refused(String),
    /// Apple has no such record — it was deleted elsewhere, or never kept.
    #[error("that is no longer in iCloud")]
    NotFound,
    /// The person's iCloud storage is full (CloudKit's `QUOTA_EXCEEDED`): nothing was saved.
    /// Not tried again by itself, as a quota does not clear in a minute; kept for Try Again.
    #[error("Your iCloud storage is full, so this wasn’t saved in iCloud.")]
    QuotaFull,
    /// CloudKit would not read the cursor we held. Handled where the walk happens by starting
    /// over, so this should never reach a person.
    #[error("iCloud no longer recognises where we had got to")]
    StaleCursor,
    /// A file's bytes stopped going to Apple part way, or Apple had them all and never
    /// answered (see [`upload`]): the line went. Nothing was filed; it is sent again.
    #[error("The connection to iCloud stopped part way through sending. Nothing was saved there — Skykeep sends it again.")]
    Stalled,
    #[error(transparent)]
    Storage(#[from] quince_core::Error),
    #[error("couldn't write the file: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// The kind of this error, for the window to say in the reader's language
    /// (`quince_core::problem`). Drive's busy and shared-item refusals are its own sentences,
    /// matched whole: they are said as the kind they are.
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self {
            Error::Network(_) | Error::Stalled => Kind::Offline,
            Error::Busy(_) => Kind::Busy,
            Error::ReauthRequired => Kind::SignInAgain,
            Error::NeedsDeviceApproval => Kind::Paused,
            Error::Conflict => Kind::Conflict,
            Error::NotFound => Kind::NotFound,
            Error::QuotaFull => Kind::QuotaFull,
            Error::Refused(why) if why == drive::BUSY => Kind::Busy,
            Error::Refused(why) if why == quince_core::drive::SHARED_READ_ONLY => Kind::ReadOnly,
            Error::Refused(why) if why == quince_core::drive::CHANGED_SINCE_DELETED => {
                Kind::Conflict
            }
            Error::Refused(_) => Kind::Refused,
            Error::Storage(e) => quince_core::problem::of_storage(e),
            Error::Io(e) => quince_core::problem::of_io(e),
            Error::Protocol(_) | Error::StaleCursor => Kind::Unknown,
        }
    }

    /// This error as it crosses to the window: its kind, what the kind's sentence fills in, and
    /// the English sentence as the detail.
    #[must_use]
    pub fn problem(&self) -> Problem {
        let problem = Problem::new(self.kind(), self.to_string());
        match self {
            Error::Busy(Some(wait)) if wait.as_secs().div_ceil(60) > 1 => {
                problem.with("minutes", wait.as_secs().div_ceil(60))
            }
            Error::Refused(why) if problem.kind == Kind::Refused => {
                problem.with("reason", why.as_str())
            }
            _ => problem,
        }
    }
}

/// What [`Error::Busy`] says: the wait Apple asked for, in whole minutes, once it is longer
/// than a minute. Every CloudKit request waits it out (`cloudkit`'s hold), and the app's own
/// timers, pushes and queue ask again on their own after it, so "tries again" is true.
fn busy_words(wait: Option<std::time::Duration>) -> String {
    match wait.map(|w| w.as_secs().div_ceil(60)) {
        Some(minutes) if minutes > 1 => format!(
            "iCloud asked Skykeep to wait about {minutes} minutes before asking again. Nothing was changed — Skykeep tries again then."
        ),
        _ => "iCloud is busy right now. Nothing was changed — try again in a minute.".into(),
    }
}

/// What [`Error::NeedsDeviceApproval`] says to the person.
pub const APPROVAL_WORDS: &str =
    "Approve Skykeep on your iPhone, iPad or Mac to open this. Advanced Data Protection keeps it end-to-end encrypted.";

/// Whether Apple turned a request down only because Advanced Data Protection is keeping the
/// service's keys from this session — the two answers it gives, measured on an account with
/// it on and "Access iCloud Data on the Web" allowed:
///
///   * iCloud Drive: `423 {"errorReason":"Missing PCS cookies from the request","errorCode":423}`
///   * CloudKit (Notes, Reminders, Photos): `403 {"serverErrorCode":"ACCESS_DENIED",
///     "reason":"private db access disabled for this account"}`, the same inside a zone's
///     own result at 200.
///
/// The words are matched, never the status alone: Apple also answers 423 when it is rate
/// limiting, and 403 ACCESS_DENIED for an endpoint it retired (`push`, `courier`).
#[must_use]
pub fn locked_by_data_protection(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("missing pcs cookies")
        || (lower.contains("access_denied") && lower.contains("private db access disabled"))
}

/// Where Apple's refusals are told when the person has turned diagnostics on (see the app's
/// `diagnostics`): what was asked (`context`), the status, and Apple's answer — which the sink
/// boils down to its error codes before anything is written. Unset, nothing is told.
pub type DiagnosticsSink = fn(context: &str, status: u16, body: &str);
static DIAGNOSTICS: std::sync::OnceLock<DiagnosticsSink> = std::sync::OnceLock::new();

/// Turn diagnostics on for this crate's requests. Once per run; later calls change nothing.
pub fn set_diagnostics(sink: DiagnosticsSink) {
    let _ = DIAGNOSTICS.set(sink);
}

pub(crate) fn told(context: &str, status: reqwest::StatusCode, body: &str) {
    if let Some(sink) = DIAGNOSTICS.get() {
        sink(context, status.as_u16(), body);
    }
}

/// [`Error::NeedsDeviceApproval`] for an answer [`locked_by_data_protection`] recognises.
/// Every refusal passes through here on its way to an error, so it is also where one is told
/// to diagnostics.
/// Whether Apple answered that this session's web cookies have lapsed and it must be renewed:
/// 450 ("re-authenticate for this service") or 421 ("Missing X-APPLE-WEBAUTH-TOKEN" or
/// "-USER cookie", #14, #234). Every service call asks this one question, so no reader can
/// answer it differently again: Drive's listings took only 450, and a 421 showed as an
/// unexpected error that no renewal followed, leaving the account unable to sync.
///
/// Safe to ask before [`approval_needed`]: Advanced Data Protection refuses with 423 or 403
/// (measured, see [`locked_by_data_protection`]), never 421 or 450. A 401 is not here; the
/// readers that take it as lapsed say so where they read it.
pub(crate) fn session_lapsed(status: impl Into<u16>) -> bool {
    matches!(status.into(), 421 | 450)
}

pub(crate) fn approval_needed(status: reqwest::StatusCode, body: &str) -> Result<()> {
    told("refused", status, body);
    if locked_by_data_protection(body) {
        quiet!("icloud: waiting for Advanced Data Protection approval ({status})");
        return Err(Error::NeedsDeviceApproval);
    }
    Ok(())
}

/// What went wrong reaching Apple, in words a person can act on — the address left out. A
/// connection that never opened says which step failed (#374: "Apple didn't answer" on every
/// service, with nothing to tell a name not found from a refused certificate): those three are
/// different fixes, and the only clue a report carries.
fn network_words(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "iCloud took too long to answer. Check your connection and try again.".into()
    } else if e.is_connect() {
        match connect_step(e) {
            Connect::Name => "Couldn't find iCloud's server: this network's DNS didn't answer for it. Check your connection, Private DNS or any ad blocker, and try again.".into(),
            Connect::Secure => "Couldn't make a secure connection to iCloud: something on this network answered in its place. Check for a VPN, proxy or filter, and try again.".into(),
            Connect::Other => "Couldn't reach iCloud. Check your connection and try again.".into(),
        }
    } else if e.is_body() || e.is_decode() {
        "iCloud's answer was cut off. Try again.".into()
    } else {
        "The connection to iCloud dropped. Try again.".into()
    }
}

/// Which step of opening a connection failed.
#[derive(Debug, PartialEq, Eq)]
enum Connect {
    /// The server's name was not found (DNS, or the client's own Apple-only resolver).
    Name,
    /// The TLS handshake failed: a certificate not Apple's, or not TLS at all.
    Secure,
    /// Anything else: refused, reset, unreachable.
    Other,
}

/// The step a connection error failed at, from the words of its causes (hyper's "dns error",
/// rustls's certificate and handshake errors): neither crate offers a kind to match on.
fn connect_step(e: &reqwest::Error) -> Connect {
    let mut chain = String::new();
    let mut cause: Option<&dyn std::error::Error> = Some(e);
    while let Some(c) = cause {
        chain.push_str(&c.to_string().to_ascii_lowercase());
        chain.push('\n');
        cause = c.source();
    }
    if chain.contains("dns error") || chain.contains("failed to lookup") {
        Connect::Name
    } else if ["certificate", "handshake", "tls", "corrupt message"]
        .iter()
        .any(|w| chain.contains(w))
    {
        Connect::Secure
    } else {
        Connect::Other
    }
}

#[cfg(test)]
mod connect_tests {
    use super::*;

    /// A resolver that finds nothing: as a network whose DNS doesn't answer for Apple.
    struct NoName;
    impl reqwest::dns::Resolve for NoName {
        fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
            Box::pin(async {
                let e: Box<dyn std::error::Error + Send + Sync> = "no such host".into();
                Err(e)
            })
        }
    }

    /// Each way a connection fails to open is said as its own (#374), never the address.
    #[tokio::test]
    async fn a_connection_that_never_opened_says_which_step_failed() {
        // The name not found.
        let http = reqwest::Client::builder()
            .dns_resolver(std::sync::Arc::new(NoName))
            .build()
            .unwrap();
        let e = http
            .get("https://p42-ckdatabasews.icloud.com/database/1/x?dsid=1")
            .send()
            .await
            .unwrap_err();
        assert_eq!(connect_step(&e), Connect::Name, "{e:?}");
        let words = Error::Network(e).to_string();
        assert!(words.contains("Couldn't find iCloud's server"), "{words}");
        assert!(!words.contains("p42") && !words.contains("dsid"), "{words}");

        // Something not TLS answering in Apple's place: the handshake fails.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        // It reads the client's hello first and keeps the connection open after answering, as a
        // real server does: closed at once with the hello unread, Windows resets the connection
        // (10054) before the client has read the answer, and that is a reset, not a handshake.
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut s, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut hello = [0u8; 512];
                    let _ = s.read(&mut hello).await;
                    let _ = s.write_all(b"HTTP/1.1 200 OK\r\n\r\nhello").await;
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                });
            }
        });
        let e = reqwest::Client::new()
            .get(format!("https://{at}/"))
            .send()
            .await
            .unwrap_err();
        assert_eq!(connect_step(&e), Connect::Secure, "{e:?}");
        assert!(Error::Network(e).to_string().contains("secure connection"));

        // Nothing listening: refused, said as before.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let e = reqwest::Client::new()
            .get(format!("https://127.0.0.1:{port}/"))
            .send()
            .await
            .unwrap_err();
        assert_eq!(connect_step(&e), Connect::Other, "{e:?}");
        assert!(Error::Network(e)
            .to_string()
            .starts_with("Couldn't reach iCloud."));
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;

    /// 421 and 450 are Apple's lapsed session, in any reader (#14, #234). Advanced Data
    /// Protection's refusals (403, 423) are not, or a renewal would run where an approval is
    /// asked for; nor is a 401, which the readers that take it say where they read it.
    #[test]
    fn only_421_and_450_say_the_session_lapsed() {
        for lapsed in [421u16, 450] {
            assert!(session_lapsed(lapsed), "{lapsed}");
            assert!(session_lapsed(
                reqwest::StatusCode::from_u16(lapsed).unwrap()
            ));
        }
        for not in [200u16, 401, 403, 404, 423, 429, 500, 503] {
            assert!(!session_lapsed(not), "{not}");
        }
    }

    #[test]
    fn the_two_answers_advanced_data_protection_gives_are_recognised() {
        // As issue #4 reported them, word for word.
        let drive = r#"{"errorReason":"Missing PCS cookies from the request","errorCode":423}"#;
        let cloudkit = r#"{ "serverErrorCode" : "ACCESS_DENIED", "reason" : "private db access disabled for this account" }"#;
        assert!(locked_by_data_protection(drive));
        assert!(locked_by_data_protection(cloudkit));
        // Inside a zone's own result, which CloudKit answers at 200.
        assert!(locked_by_data_protection(&format!(
            r#"{{"zones":[{cloudkit}]}}"#
        )));
        assert!(matches!(
            approval_needed(reqwest::StatusCode::LOCKED, drive),
            Err(Error::NeedsDeviceApproval)
        ));
        assert!(matches!(
            approval_needed(reqwest::StatusCode::FORBIDDEN, cloudkit),
            Err(Error::NeedsDeviceApproval)
        ));
        assert_eq!(Error::NeedsDeviceApproval.to_string(), APPROVAL_WORDS);
    }

    #[test]
    fn look_alikes_are_not_read_as_advanced_data_protection() {
        // 423 is also how Apple says "too many requests"; ACCESS_DENIED is also what a retired
        // endpoint answers.
        assert!(!locked_by_data_protection(""));
        assert!(!locked_by_data_protection(r#"{"error":"Locked"}"#));
        assert!(!locked_by_data_protection(
            r#"{"serverErrorCode":"ACCESS_DENIED","reason":"This endpoint is deprecated."}"#
        ));
        assert!(!locked_by_data_protection(
            "<html>Service Unavailable</html>"
        ));
        assert!(approval_needed(reqwest::StatusCode::LOCKED, "{}").is_ok());
    }
}

#[cfg(test)]
mod problem_tests {
    use super::*;
    use std::time::Duration;

    /// Each error reaches the window as the kind it is, with what its sentence needs; the
    /// English stays as the detail.
    #[test]
    fn each_error_crosses_as_its_kind() {
        let kind = |e: Error| e.problem().kind;
        assert_eq!(kind(Error::ReauthRequired), Kind::SignInAgain);
        assert_eq!(kind(Error::NeedsDeviceApproval), Kind::Paused);
        assert_eq!(kind(Error::Conflict), Kind::Conflict);
        assert_eq!(kind(Error::NotFound), Kind::NotFound);
        assert_eq!(kind(Error::QuotaFull), Kind::QuotaFull);
        assert_eq!(kind(Error::Stalled), Kind::Offline);
        assert_eq!(kind(Error::Protocol("odd".into())), Kind::Unknown);
        assert_eq!(kind(Error::Refused(drive::BUSY.into())), Kind::Busy);
        assert_eq!(
            kind(Error::Refused(quince_core::drive::SHARED_READ_ONLY.into())),
            Kind::ReadOnly
        );
        assert_eq!(
            kind(Error::Io(std::io::ErrorKind::StorageFull.into())),
            Kind::DiskFull
        );

        let refused = Error::Refused("That address is no longer on this card.".into()).problem();
        assert_eq!(refused.kind, Kind::Refused);
        assert_eq!(
            refused.params.get("reason"),
            Some(&"That address is no longer on this card.".into())
        );
        assert_eq!(refused.detail, "That address is no longer on this card.");
    }

    /// A wait Apple asked for is passed on in whole minutes once it is longer than one; a
    /// shorter one is plain busy, as the English says.
    #[test]
    fn a_long_wait_carries_its_minutes() {
        let long = Error::Busy(Some(Duration::from_secs(1_200))).problem();
        assert_eq!(long.kind, Kind::Busy);
        assert_eq!(long.params.get("minutes"), Some(&20.into()));
        assert!(Error::Busy(Some(Duration::from_secs(30)))
            .problem()
            .params
            .is_empty());
        assert!(Error::Busy(None).problem().params.is_empty());
    }
}
