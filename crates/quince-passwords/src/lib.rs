//! Passwords: a person's own saved passwords, passkeys and verification codes, on computers and
//! phones Apple makes no Passwords app for.
//!
//! This crate is the offline core only. It knows what an item is ([`item`]), where items are
//! kept on this computer ([`store`], [`vault`]), how the list is searched and sorted
//! ([`search`]), which site a website belongs to ([`site`]), the security recommendations
//! ([`security`]), verification codes ([`code`]), when a copied password leaves the clipboard
//! ([`clipboard`]), when the passwords lock ([`lock`]), and the one rule that keeps a bug from
//! deleting everything: a delete goes to Recently Deleted first ([`vault`]). It never touches
//! the network. How the items get here from the person's iCloud Keychain is not
//! designed yet (docs/passwords-design.md, "Open question").
//!
//! Every secret is held as a [`Secret`]: wiped from memory when dropped and never printed by
//! `Debug`, so a log line or a panic message can't carry a password out.

pub mod clipboard;
pub mod code;
pub mod item;
pub mod lock;
pub mod search;
pub mod security;
pub mod site;
pub mod store;
pub mod vault;

pub use code::{Algorithm, Link, Totp};
pub use item::{Fields, Item, ItemId, Kind, Passkey};
pub use search::{Direction, Order, Sort, View};
pub use security::Warning;
pub use store::{MemoryStore, Store};
pub use vault::{Change, ChangeKind, Draft, Vault};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// The system's secret store is locked, or the person declined to unlock it.
    #[error("the passwords are locked")]
    Locked,
    /// The system's secret store could not be reached or refused a write. The reason is the
    /// store's own words, never the bytes that were being read or written.
    #[error("this computer's secret store couldn't be read or saved: {0}")]
    Store(String),
    /// A kept item that does not read back. Deliberately without the parser's message: serde's
    /// errors quote the input they choked on, and that input is a password.
    #[error("a saved item couldn't be read: it is damaged, or from a newer Skykeep")]
    Damaged,
    #[error("that item isn't here any more")]
    Missing,
    /// Passkeys and Wi-Fi networks are shown, never changed: a passkey's private key stays on
    /// Apple's devices, so one lost here could not be made again from here.
    #[error("passkeys and Wi-Fi networks can be looked at here, not changed")]
    ReadOnly,
    #[error("that item is in Recently Deleted: recover it first")]
    InRecentlyDeleted,
    #[error("only an item in Recently Deleted can be deleted for good")]
    NotInRecentlyDeleted,
    #[error("that setup key isn't one: it should be letters A to Z and digits 2 to 7")]
    BadSetupKey,
    /// A verification code of a kind this can't make, refused when added rather than saved to
    /// show wrong codes.
    #[error("Passwords can't make {0}")]
    Unsupported(&'static str),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// A secret held in memory: a password, a note, a setup key, a code.
///
/// Wiped when dropped, so it does not linger in freed memory for a crash dump to find, and
/// shown by `Debug` as a placeholder, so `{:?}` on an item is safe to log. There is no
/// `Display`: reading one takes a deliberate [`Secret::expose`]. Copies the program made on the
/// way in (a reallocation, the text field it was typed into) are beyond its reach; this keeps
/// the ones it owns.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(Zeroizing::new(text.into()))
    }

    /// The secret itself, for the one place that needs it: the clipboard, the field shown, the
    /// sealed store.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for Secret {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

// By hand rather than zeroize's own serde support: that would be a new feature, and a new
// dependency edge, for two short functions.
impl Serialize for Secret {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.expose())
    }
}

impl<'de> Deserialize<'de> for Secret {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d).map(Self::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_shows_the_secret() {
        let s = Secret::new("hunter2");
        assert_eq!(format!("{s:?}"), "Secret(hidden)");
        assert!(!format!("{:?}", Some(&s)).contains("hunter2"));
        assert_eq!(s.expose(), "hunter2");
    }

    #[test]
    fn round_trips_as_a_plain_string() {
        let s = Secret::new("p@ss");
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(json, "\"p@ss\"");
        assert_eq!(serde_json::from_str::<Secret>(&json).unwrap(), s);
    }
}
