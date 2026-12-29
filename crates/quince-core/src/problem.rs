//! What went wrong, as a kind the window can say in the person's language.
//!
//! Every error in the engine is an English sentence, and the window showed it as it came, so a
//! German or Chinese reader met English at exactly the moment something went wrong. The engine
//! now names the kind of trouble with a stable code, plus what the words need (Apple's reason,
//! a wait in minutes); the window picks the sentence in the reader's language from that. The
//! English sentence still goes with it, as the detail: for Report a Problem and the log, and
//! as the words a window says for a kind it does not know.
//!
//! Only the edges that reach a screen carry one: a pass's report, a change Apple refused, a
//! sign-in step, a file in the Drive folder. Everything inside still speaks in strings.

use serde::Serialize;
use std::collections::BTreeMap;

/// The kind of trouble, sent to the window as its code (`"sign-in-again"`). A code once sent is
/// never renamed: a library keeps it beside a refused change, and the window's table is keyed
/// on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Apple could not be reached: no network, or the connection dropped.
    Offline,
    /// Apple is busy or asked for a wait (`minutes`, when it said one longer than a minute).
    Busy,
    /// The session lapsed; signing in again is the only way on.
    SignInAgain,
    /// Apple turned the change down, for the reason it gave (`reason`).
    Refused,
    /// The person's iCloud storage is full.
    QuotaFull,
    /// It is no longer in iCloud: deleted on another device.
    NotFound,
    /// It is shared with the person to view only.
    ReadOnly,
    /// This computer's disk is full.
    DiskFull,
    /// Apple is still preparing the library (Photos, just turned on).
    Preparing,
    /// Advanced Data Protection keeps it until the person approves on one of their devices.
    Paused,
    /// It changed on another device first.
    Conflict,
    /// It waits on an earlier change to the same item that Apple refused.
    Held,
    /// Apple didn't accept the Apple Account or password.
    BadCredentials,
    /// Apple locked the Apple Account.
    AccountLocked,
    /// The two-factor code didn't match.
    BadCode,
    /// Too many tries; another is taken after `seconds`.
    CoolingDown,
    /// Apple's sign-in service isn't answering (`stage`: the step that met it, in English).
    SignInDown,
    /// Apple asked for a longer wait before another sign-in (`seconds`).
    SignInWait,
    /// The system keyring wouldn't open.
    Keyring,
    /// Apple wants something finished on the account first.
    AccountStep,
    /// None of the above: the detail is all there is to say.
    Unknown,
}

impl Kind {
    /// Every kind, for the round trip through the library.
    pub const ALL: [Kind; 21] = [
        Kind::Offline,
        Kind::Busy,
        Kind::SignInAgain,
        Kind::Refused,
        Kind::QuotaFull,
        Kind::NotFound,
        Kind::ReadOnly,
        Kind::DiskFull,
        Kind::Preparing,
        Kind::Paused,
        Kind::Conflict,
        Kind::Held,
        Kind::BadCredentials,
        Kind::AccountLocked,
        Kind::BadCode,
        Kind::CoolingDown,
        Kind::SignInDown,
        Kind::SignInWait,
        Kind::Keyring,
        Kind::AccountStep,
        Kind::Unknown,
    ];

    /// The code the window and the library know it by, as serde writes it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Kind::Offline => "offline",
            Kind::Busy => "busy",
            Kind::SignInAgain => "sign-in-again",
            Kind::Refused => "refused",
            Kind::QuotaFull => "quota-full",
            Kind::NotFound => "not-found",
            Kind::ReadOnly => "read-only",
            Kind::DiskFull => "disk-full",
            Kind::Preparing => "preparing",
            Kind::Paused => "paused",
            Kind::Conflict => "conflict",
            Kind::Held => "held",
            Kind::BadCredentials => "bad-credentials",
            Kind::AccountLocked => "account-locked",
            Kind::BadCode => "bad-code",
            Kind::CoolingDown => "cooling-down",
            Kind::SignInDown => "sign-in-down",
            Kind::SignInWait => "sign-in-wait",
            Kind::Keyring => "keyring",
            Kind::AccountStep => "account-step",
            Kind::Unknown => "unknown",
        }
    }

    /// The kind a code names; `None` for one this version does not know (kept by a newer one).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.code() == code)
    }
}

/// What the window's sentence for a kind fills in: Apple's reason, a wait.
pub type Params = BTreeMap<&'static str, serde_json::Value>;

/// One problem as it crosses to the window: the kind, what its sentence needs, and the English
/// sentence as the detail.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub kind: Kind,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: Params,
    pub detail: String,
}

impl Problem {
    #[must_use]
    pub fn new(kind: Kind, detail: impl Into<String>) -> Problem {
        Problem {
            kind,
            params: Params::new(),
            detail: detail.into(),
        }
    }

    /// With one thing its sentence fills in.
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<serde_json::Value>) -> Problem {
        self.params.insert(name, value.into());
        self
    }
}

/// A sentence with no kind behind it: said as it is, in English, as before.
impl From<String> for Problem {
    fn from(detail: String) -> Problem {
        Problem::new(Kind::Unknown, detail)
    }
}

impl From<&str> for Problem {
    fn from(detail: &str) -> Problem {
        Problem::new(Kind::Unknown, detail)
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

/// The kind for a failure of this computer's own disk: full, or nothing to say.
#[must_use]
pub fn of_storage(e: &crate::Error) -> Kind {
    match e.trouble() {
        Some(crate::Trouble::Full) => Kind::DiskFull,
        _ => Kind::Unknown,
    }
}

/// [`of_storage`] for the file system's own error.
#[must_use]
pub fn of_io(e: &std::io::Error) -> Kind {
    match crate::io_trouble(e) {
        Some(crate::Trouble::Full) => Kind::DiskFull,
        _ => Kind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A code is what the library keeps and the window looks up: each one reads back as the
    /// kind that wrote it, and is the very string serde sends.
    #[test]
    fn every_kind_round_trips_through_its_code() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_code(kind.code()), Some(kind));
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                serde_json::Value::from(kind.code())
            );
        }
        assert_eq!(Kind::from_code("from-a-newer-version"), None);
    }

    /// The window reads `{kind, params?, detail}`; params are left out when there are none.
    #[test]
    fn a_problem_crosses_as_kind_params_and_detail() {
        let busy = Problem::new(Kind::Busy, "wait").with("minutes", 20);
        assert_eq!(
            serde_json::to_value(&busy).unwrap(),
            serde_json::json!({"kind": "busy", "params": {"minutes": 20}, "detail": "wait"})
        );
        assert_eq!(
            serde_json::to_value(Problem::from("odd")).unwrap(),
            serde_json::json!({"kind": "unknown", "detail": "odd"})
        );
    }

    /// A full disk is said as one, whichever layer met it; anything else has no kind.
    #[test]
    fn a_full_disk_is_its_own_kind() {
        let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
        assert_eq!(of_io(&full), Kind::DiskFull);
        assert_eq!(of_storage(&crate::Error::Io(full)), Kind::DiskFull);
        assert_eq!(
            of_io(&std::io::Error::from(std::io::ErrorKind::NotFound)),
            Kind::Unknown
        );
    }
}
