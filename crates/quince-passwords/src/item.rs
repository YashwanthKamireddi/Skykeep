//! What the Passwords app lists: a saved password, a passkey, or a verification code alone.
//!
//! Every kind has the same header Apple's Passwords shows above the secret part: a title, the
//! websites it is used on, the user name and notes. Times are Unix seconds, as everywhere else in
//! the library.

use crate::{Secret, Totp};
use serde::{Deserialize, Serialize};

/// An item's own name, made on the computer that made the item and never changed after.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemId(String);

impl ItemId {
    /// A new, random name for an item made here.
    #[must_use]
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string().to_uppercase())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for ItemId {
    fn default() -> Self {
        Self::new()
    }
}

impl From<&str> for ItemId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

/// A passkey, shown and never changed: its private key lives on the person's Apple devices and
/// in their iCloud Keychain, never on this computer, so nothing here can sign in with it, copy
/// it, or make it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passkey {
    /// The site it signs in to, as the site named itself ("github.com").
    pub relying_party: String,
    /// The credential's ID, as the site knows it (base64url). Not secret; shown so two passkeys
    /// for one site can be told apart.
    pub credential_id: String,
}

/// What kind of item it is, and its secret part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Kind {
    /// A saved password, perhaps with a verification code set up beside it, as Apple's
    /// Passwords keeps both on the one account.
    Password {
        password: Secret,
        code: Option<Totp>,
    },
    /// A passkey: read-only (see [`Passkey`]).
    Passkey(Passkey),
    /// A verification code with no password saved for it.
    Code(Totp),
    /// A Wi-Fi network's password, saved when one of the person's Apple devices joined it. The
    /// item's title is the network's name. Read-only, like passkeys: whether a change made here
    /// would reach the devices that join the network is not known yet.
    #[serde(rename = "wifi")]
    WiFi { password: Secret },
}

impl Kind {
    /// The verification code it carries, if any.
    #[must_use]
    pub fn code(&self) -> Option<&Totp> {
        match self {
            Kind::Password { code, .. } => code.as_ref(),
            Kind::Code(code) => Some(code),
            Kind::Passkey(_) | Kind::WiFi { .. } => None,
        }
    }

    /// Whether it is shown and never changed here (see [`Passkey`] and [`Kind::WiFi`]).
    #[must_use]
    pub fn is_read_only(&self) -> bool {
        matches!(self, Kind::Passkey(_) | Kind::WiFi { .. })
    }
}

/// One item in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    /// The person's own title, or empty: the list then names it by its website.
    pub title: String,
    /// Where it is used, as typed or saved ("https://accounts.example.com/login").
    pub websites: Vec<String>,
    pub username: String,
    /// Notes are secret too: recovery codes and security answers end up in them.
    pub notes: Secret,
    pub kind: Kind,
    pub created: i64,
    pub modified: i64,
    /// When it went to Recently Deleted; `None` while it is in the list.
    pub deleted_at: Option<i64>,
    /// The person chose to hide its security recommendations, as Apple's app lets them.
    #[serde(default)]
    pub hide_warnings: bool,
}

impl Item {
    /// The name the list shows: the title, else the first website's host, else the user name.
    #[must_use]
    pub fn display_title(&self) -> String {
        let title = self.title.trim();
        if !title.is_empty() {
            return title.to_owned();
        }
        if let Some(host) = self.hosts().next() {
            return host.to_owned();
        }
        self.username.clone()
    }

    /// The hosts of its websites, as the list and search read them.
    pub fn hosts(&self) -> impl Iterator<Item = &str> {
        self.websites
            .iter()
            .map(|w| host(w))
            .filter(|h| !h.is_empty())
    }

    /// The sites its websites belong to ([`crate::site::site`]).
    pub fn sites(&self) -> impl Iterator<Item = String> + '_ {
        self.hosts().map(crate::site::site)
    }

    #[must_use]
    pub fn is_deleted(&self) -> bool {
        self.deleted_at.is_some()
    }
}

/// What a person types into the New and Edit sheets: everything but the bookkeeping.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fields {
    pub title: String,
    pub websites: Vec<String>,
    pub username: String,
    pub notes: Secret,
}

/// The host of a website as a person reads it: no scheme, path, port, user or leading "www.".
/// "https://www.example.com:443/login?x" is "example.com".
#[must_use]
pub fn host(website: &str) -> &str {
    let rest = website.trim();
    let rest = rest.split_once("://").map_or(rest, |(_, after)| after);
    let rest = rest.split(['/', '?', '#']).next().unwrap_or("");
    let rest = rest.rsplit_once('@').map_or(rest, |(_, after)| after);
    let rest = if let Some(v6) = rest.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        rest.split(':').next().unwrap_or("")
    };
    let rest = rest.trim_end_matches('.');
    // Hosts are case-blind, and nearly every one saved is already lower case; one that isn't
    // is compared lower-cased by search, so returning it as written loses nothing here.
    rest.strip_prefix("www.")
        .or_else(|| rest.strip_prefix("WWW."))
        .unwrap_or(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str, websites: &[&str], username: &str) -> Item {
        Item {
            id: ItemId::new(),
            title: title.into(),
            websites: websites.iter().map(|w| (*w).to_owned()).collect(),
            username: username.into(),
            notes: Secret::default(),
            kind: Kind::Password {
                password: "pw".into(),
                code: None,
            },
            created: 0,
            modified: 0,
            deleted_at: None,
            hide_warnings: false,
        }
    }

    #[test]
    fn hosts_are_read_the_way_a_person_reads_them() {
        assert_eq!(host("https://www.example.com:443/login?x=1"), "example.com");
        assert_eq!(host("accounts.google.com"), "accounts.google.com");
        assert_eq!(host("http://user:pw@intranet.local/"), "intranet.local");
        assert_eq!(host("https://[::1]:8080/"), "::1");
        assert_eq!(host("example.org."), "example.org");
        assert_eq!(host("  "), "");
    }

    #[test]
    fn the_list_names_an_untitled_item_by_its_website() {
        assert_eq!(item("Bank", &["bank.com"], "me").display_title(), "Bank");
        assert_eq!(
            item("  ", &["https://www.bank.com/"], "me").display_title(),
            "bank.com"
        );
        assert_eq!(item("", &[], "me@mail").display_title(), "me@mail");
    }

    #[test]
    fn an_item_saved_before_hidden_warnings_existed_still_reads() {
        let it = item("Bank", &["bank.com"], "me");
        let mut json: serde_json::Value = serde_json::to_value(&it).unwrap();
        json.as_object_mut().unwrap().remove("hide_warnings");
        assert_eq!(serde_json::from_value::<Item>(json).unwrap(), it);
    }

    #[test]
    fn sites_group_subdomains() {
        let it = item(
            "",
            &["https://mail.google.com/", "accounts.google.com", "x.org"],
            "",
        );
        assert_eq!(
            it.sites().collect::<Vec<_>>(),
            ["google.com", "google.com", "x.org"]
        );
    }

    #[test]
    fn new_ids_differ() {
        assert_ne!(ItemId::new(), ItemId::new());
    }

    #[test]
    fn an_item_reads_back_as_written() {
        let mut it = item("Bank", &["bank.com"], "me");
        it.notes = "recovery: 1234".into();
        let json = serde_json::to_string(&it).unwrap();
        assert_eq!(serde_json::from_str::<Item>(&json).unwrap(), it);
        // ...and printing it never shows its secrets.
        let shown = format!("{it:?}");
        assert!(!shown.contains("recovery") && !shown.contains("\"pw\""));
    }
}
