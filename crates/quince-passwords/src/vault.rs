//! The items kept on this computer, and the changes a person makes to them.
//!
//! Every change is saved here first and answered with a [`Change`] for the library's ordered
//! outbox, which sends it on in the order it was made — the way every other app in Skykeep
//! writes. The change names the item and what was done to it and carries nothing secret: the
//! outbox lives in the library's SQLite file, which is not encrypted, so the item's contents are
//! read from the secret store at the moment one is sent, never copied into the queue.
//!
//! A delete is never final at first. It moves the item to Recently Deleted, where it stays for
//! thirty days as in Apple's own Passwords; only an item already there can be deleted for good.
//! So a bug that deleted every item would fill Recently Deleted, from where every one comes
//! back, rather than erase them on every device the person owns.

use crate::item::{Fields, Item, ItemId, Kind};
use crate::search::{arrange, Order, View};
use crate::store::Store;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// The outbox's name for this service.
pub const SERVICE: &str = "passwords";

/// How long an item stays in Recently Deleted: thirty days, as in Apple's Passwords.
pub const KEPT_DELETED: i64 = 30 * 24 * 60 * 60;

/// What every item's entry in the store is named before its ID, so the store can hold other
/// things without one ever being read as an item.
const PREFIX: &str = "item:";

/// The entry an unsaved edit is kept in while the passwords are locked.
const DRAFT: &str = "draft";

/// An edit not saved yet, kept through a lock: in the system's secret store like the items, so
/// locking neither keeps it in memory nor throws away what the person typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// The item being edited, or `None` for a new one.
    pub editing: Option<ItemId>,
    pub fields: Fields,
    pub kind: Kind,
}

/// What was done to an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// Made or edited: the item as it is now is sent.
    Save,
    /// Moved to Recently Deleted.
    Delete,
    /// Brought back from Recently Deleted.
    Recover,
    /// Deleted for good, from Recently Deleted.
    Erase,
}

/// A change for the outbox. Holds no secret, so it is safe in the library's plain SQLite file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub record: ItemId,
    pub kind: ChangeKind,
}

impl Change {
    /// The outbox's word for it.
    #[must_use]
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            ChangeKind::Save => "save",
            ChangeKind::Delete => "delete",
            ChangeKind::Recover => "recover",
            ChangeKind::Erase => "erase",
        }
    }

    /// The outbox's payload: the item's ID and nothing else.
    #[must_use]
    pub fn payload(&self) -> String {
        serde_json::json!({ "record": self.record.as_str() }).to_string()
    }
}

/// The items in a [`Store`].
pub struct Vault<S: Store> {
    store: S,
}

impl<S: Store> Vault<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }

    /// The store, given back: to lock it, or to close the vault.
    pub fn into_store(self) -> S {
        self.store
    }

    /// Every item, Recently Deleted too, in no particular order.
    pub fn items(&self) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        for name in self.store.names()? {
            if let Some(id) = name.strip_prefix(PREFIX) {
                items.push(self.get(&ItemId::from(id))?);
            }
        }
        Ok(items)
    }

    /// What one of the lists shows, found by `query` and sorted.
    pub fn list(&self, view: View, query: &str, order: Order) -> Result<Vec<Item>> {
        Ok(arrange(self.items()?, view, query, order))
    }

    pub fn get(&self, id: &ItemId) -> Result<Item> {
        let bytes = self.store.read(&name(id))?.ok_or(Error::Missing)?;
        serde_json::from_slice(&bytes).map_err(|_| Error::Damaged)
    }

    /// A new password or verification code. Passkeys and Wi-Fi networks come from Apple's
    /// devices, never from here.
    pub fn add(&mut self, fields: Fields, kind: Kind, now: i64) -> Result<(ItemId, Change)> {
        if kind.is_read_only() {
            return Err(Error::ReadOnly);
        }
        let item = Item {
            id: ItemId::new(),
            title: fields.title,
            websites: fields.websites,
            username: fields.username,
            notes: fields.notes,
            kind,
            created: now,
            modified: now,
            deleted_at: None,
            hide_warnings: false,
        };
        self.put(&item)?;
        Ok((item.id.clone(), change(&item.id, ChangeKind::Save)))
    }

    /// An item's fields and secret part, as edited. A passkey can't be edited, nor an item made
    /// into one; an item in Recently Deleted is recovered before it is edited, as in Apple's app.
    pub fn edit(&mut self, id: &ItemId, fields: Fields, kind: Kind, now: i64) -> Result<Change> {
        let mut item = self.get(id)?;
        if item.kind.is_read_only() || kind.is_read_only() {
            return Err(Error::ReadOnly);
        }
        if item.is_deleted() {
            return Err(Error::InRecentlyDeleted);
        }
        item.title = fields.title;
        item.websites = fields.websites;
        item.username = fields.username;
        item.notes = fields.notes;
        item.kind = kind;
        item.modified = now;
        self.put(&item)?;
        Ok(change(id, ChangeKind::Save))
    }

    /// Move an item to Recently Deleted. Passkeys and Wi-Fi networks stay as they are:
    /// read-only means not deleted from here either, since one lost could not be made again here.
    pub fn delete(&mut self, id: &ItemId, now: i64) -> Result<Change> {
        let mut item = self.get(id)?;
        if item.kind.is_read_only() {
            return Err(Error::ReadOnly);
        }
        if item.is_deleted() {
            return Err(Error::InRecentlyDeleted);
        }
        item.deleted_at = Some(now);
        self.put(&item)?;
        Ok(change(id, ChangeKind::Delete))
    }

    /// Bring an item back from Recently Deleted.
    pub fn recover(&mut self, id: &ItemId) -> Result<Change> {
        let mut item = self.get(id)?;
        if !item.is_deleted() {
            return Err(Error::NotInRecentlyDeleted);
        }
        item.deleted_at = None;
        self.put(&item)?;
        Ok(change(id, ChangeKind::Recover))
    }

    /// Delete an item for good. Only from Recently Deleted: there is no path from the list
    /// straight to gone.
    pub fn erase(&mut self, id: &ItemId) -> Result<Change> {
        if !self.get(id)?.is_deleted() {
            return Err(Error::NotInRecentlyDeleted);
        }
        self.store.remove(&name(id))?;
        Ok(change(id, ChangeKind::Erase))
    }

    /// The items whose thirty days in Recently Deleted are up at `now`. Said, not erased: what
    /// becomes of them is Apple's to decide, and this computer follows what Apple then says.
    pub fn expired(&self, now: i64) -> Result<Vec<ItemId>> {
        Ok(self
            .items()?
            .into_iter()
            .filter(|item| item.deleted_at.is_some_and(|at| now - at >= KEPT_DELETED))
            .map(|item| item.id)
            .collect())
    }

    /// Hide or show an item's security recommendations, as Apple's app lets a person do for a
    /// password they can't change.
    pub fn hide_warnings(&mut self, id: &ItemId, hide: bool) -> Result<Change> {
        let mut item = self.get(id)?;
        if item.is_deleted() {
            return Err(Error::InRecentlyDeleted);
        }
        item.hide_warnings = hide;
        self.put(&item)?;
        Ok(change(id, ChangeKind::Save))
    }

    /// Keep an unsaved edit while the passwords lock, replacing any kept before.
    pub fn stash(&mut self, draft: &Draft) -> Result<()> {
        self.write_json(DRAFT, draft)
    }

    /// The edit kept by [`Vault::stash`], taken out of the store: offered back once.
    pub fn unstash(&mut self) -> Result<Option<Draft>> {
        let Some(bytes) = self.store.read(DRAFT)? else {
            return Ok(None);
        };
        self.store.remove(DRAFT)?;
        // A draft that doesn't read is gone rather than an error: the item it was editing is
        // still as last saved.
        Ok(serde_json::from_slice(&bytes).ok())
    }

    fn put(&mut self, item: &Item) -> Result<()> {
        self.write_json(&name(&item.id), item)
    }

    fn write_json(&mut self, name: &str, value: &impl Serialize) -> Result<()> {
        // Into a buffer that is wiped when dropped, sized so it doesn't regrow and leave a copy
        // behind in freed memory for most items.
        let mut bytes = Zeroizing::new(Vec::with_capacity(4096));
        serde_json::to_writer(&mut *bytes, value).map_err(|_| Error::Damaged)?;
        self.store.write(name, &bytes)
    }
}

fn name(id: &ItemId) -> String {
    format!("{PREFIX}{}", id.as_str())
}

fn change(id: &ItemId, kind: ChangeKind) -> Change {
    Change {
        record: id.clone(),
        kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MemoryStore, Passkey, Secret, Store, Totp};

    const DAY: i64 = 24 * 60 * 60;

    fn fields(title: &str) -> Fields {
        Fields {
            title: title.into(),
            websites: vec![format!("https://{}.example", title.to_lowercase())],
            username: "me@mail.example".into(),
            notes: "backup codes: 1111 2222".into(),
        }
    }

    fn password(pw: &str) -> Kind {
        Kind::Password {
            password: Secret::new(pw),
            code: None,
        }
    }

    fn vault() -> Vault<MemoryStore> {
        Vault::new(MemoryStore::new())
    }

    #[test]
    fn add_and_edit_save_and_say_so() {
        let mut v = vault();
        let (id, made) = v.add(fields("Bank"), password("one"), 10).unwrap();
        assert_eq!(made, change(&id, ChangeKind::Save));
        let it = v.get(&id).unwrap();
        assert_eq!(
            (it.title.as_str(), it.created, it.modified),
            ("Bank", 10, 10)
        );

        let code = Totp::from_setup_key("MZXW6YTBOI").unwrap();
        let kind = Kind::Password {
            password: "two".into(),
            code: Some(code.clone()),
        };
        assert_eq!(
            v.edit(&id, fields("Bank"), kind, 20).unwrap().kind,
            ChangeKind::Save
        );
        let it = v.get(&id).unwrap();
        assert_eq!((it.created, it.modified), (10, 20));
        assert_eq!(it.kind.code(), Some(&code));
    }

    #[test]
    fn the_outbox_never_carries_a_secret() {
        let mut v = vault();
        let (id, made) = v.add(fields("Mail"), password("hunter2"), 1).unwrap();
        let deleted = v.delete(&id, 2).unwrap();
        for c in [made, deleted] {
            let payload = c.payload();
            assert!(!payload.contains("hunter2") && !payload.contains("backup codes"));
            let back: serde_json::Value = serde_json::from_str(&payload).unwrap();
            assert_eq!(back["record"], id.as_str());
        }
    }

    #[test]
    fn a_delete_goes_to_recently_deleted_first() {
        let mut v = vault();
        let (id, _) = v.add(fields("Shop"), password("pw"), 1).unwrap();
        assert_eq!(v.erase(&id), Err(Error::NotInRecentlyDeleted));
        assert!(v.get(&id).is_ok(), "nothing is lost by trying");

        assert_eq!(v.delete(&id, 5).unwrap().kind, ChangeKind::Delete);
        assert!(v.list(View::All, "", Order::default()).unwrap().is_empty());
        assert_eq!(
            v.list(View::RecentlyDeleted, "", Order::default())
                .unwrap()
                .len(),
            1
        );
        assert_eq!(v.delete(&id, 6), Err(Error::InRecentlyDeleted));
        assert_eq!(
            v.edit(&id, fields("Shop"), password("x"), 6),
            Err(Error::InRecentlyDeleted)
        );

        assert_eq!(v.recover(&id).unwrap().kind, ChangeKind::Recover);
        assert_eq!(v.recover(&id), Err(Error::NotInRecentlyDeleted));
        assert_eq!(v.list(View::All, "", Order::default()).unwrap().len(), 1);

        v.delete(&id, 7).unwrap();
        assert_eq!(v.erase(&id).unwrap().kind, ChangeKind::Erase);
        assert_eq!(v.get(&id), Err(Error::Missing));
    }

    #[test]
    fn deleting_everything_loses_nothing() {
        let mut v = vault();
        for t in ["A", "B", "C"] {
            v.add(fields(t), password("pw"), 1).unwrap();
        }
        for item in v.items().unwrap() {
            v.delete(&item.id, 2).unwrap();
        }
        for item in v.items().unwrap() {
            v.recover(&item.id).unwrap();
        }
        assert_eq!(v.list(View::All, "", Order::default()).unwrap().len(), 3);
    }

    #[test]
    fn thirty_days_in_recently_deleted_are_counted() {
        let mut v = vault();
        let (id, _) = v.add(fields("Old"), password("pw"), 0).unwrap();
        let (kept, _) = v.add(fields("Kept"), password("pw"), 0).unwrap();
        v.delete(&id, 100).unwrap();
        assert!(v.expired(100 + 30 * DAY - 1).unwrap().is_empty());
        assert_eq!(
            v.expired(100 + 30 * DAY).unwrap(),
            std::slice::from_ref(&id)
        );
        assert!(v.get(&id).is_ok(), "said, not erased");
        assert!(!v.expired(i64::MAX).unwrap().contains(&kept));
    }

    #[test]
    fn passkeys_are_read_only() {
        let passkey = Kind::Passkey(Passkey {
            relying_party: "github.com".into(),
            credential_id: "AbC".into(),
        });
        let mut v = vault();
        assert_eq!(
            v.add(fields("GitHub"), passkey.clone(), 1),
            Err(Error::ReadOnly)
        );

        // One arrived from iCloud (written to the store directly, as sync would).
        let item = Item {
            id: ItemId::from("PK"),
            title: String::new(),
            websites: vec!["https://github.com".into()],
            username: "me".into(),
            notes: Secret::default(),
            kind: passkey,
            created: 1,
            modified: 1,
            deleted_at: None,
            hide_warnings: false,
        };
        v.put(&item).unwrap();
        assert_eq!(
            v.edit(&item.id, fields("x"), password("x"), 2),
            Err(Error::ReadOnly)
        );
        assert_eq!(v.delete(&item.id, 2), Err(Error::ReadOnly));
        let (pw, _) = v.add(fields("Site"), password("x"), 1).unwrap();
        assert_eq!(
            v.edit(&pw, fields("Site"), item.kind.clone(), 2),
            Err(Error::ReadOnly)
        );
        assert_eq!(
            v.list(View::Passkeys, "git", Order::default()).unwrap(),
            [item]
        );
    }

    #[test]
    fn a_locked_store_is_said_and_a_damaged_item_named_without_its_bytes() {
        let mut v = vault();
        let (id, _) = v.add(fields("Bank"), password("pw"), 1).unwrap();
        let mut store = v.into_store();
        store.set_locked(true);
        let mut v = Vault::new(store);
        assert_eq!(v.items(), Err(Error::Locked));
        assert_eq!(v.add(fields("New"), password("pw"), 2), Err(Error::Locked));

        let mut store = v.into_store();
        store.set_locked(false);
        store
            .write(&name(&id), b"{\"password\":\"hunter2\"")
            .unwrap();
        let v = Vault::new(store);
        let err = v.get(&id).unwrap_err();
        assert_eq!(err, Error::Damaged);
        assert!(!err.to_string().contains("hunter2"));
    }

    #[test]
    fn an_edit_open_at_a_lock_comes_back_once() {
        let mut v = vault();
        let (id, _) = v.add(fields("Bank"), password("old"), 1).unwrap();
        let draft = Draft {
            editing: Some(id.clone()),
            fields: fields("Bank"),
            kind: password("half-typed new passw"),
        };
        v.stash(&draft).unwrap();
        assert_eq!(v.items().unwrap().len(), 1, "a draft is not an item");
        assert_eq!(v.unstash().unwrap(), Some(draft));
        assert_eq!(v.unstash().unwrap(), None);
        assert_eq!(
            v.get(&id).unwrap().kind,
            password("old"),
            "the item is untouched"
        );
    }

    #[test]
    fn warnings_can_be_hidden_and_shown() {
        let mut v = vault();
        let (id, _) = v.add(fields("Bank"), password("password"), 1).unwrap();
        assert_eq!(
            v.list(View::Security, "", Order::default()).unwrap().len(),
            1
        );
        assert_eq!(v.hide_warnings(&id, true).unwrap().kind, ChangeKind::Save);
        assert!(v
            .list(View::Security, "", Order::default())
            .unwrap()
            .is_empty());
        v.hide_warnings(&id, false).unwrap();
        assert_eq!(
            v.list(View::Security, "", Order::default()).unwrap().len(),
            1
        );
    }

    #[test]
    fn wifi_networks_are_read_only() {
        let wifi = Kind::WiFi {
            password: "home-wifi-pass".into(),
        };
        let mut v = vault();
        assert_eq!(v.add(fields("Home"), wifi, 1), Err(Error::ReadOnly));
    }

    #[test]
    fn other_entries_in_the_store_are_not_items() {
        let mut store = MemoryStore::new();
        store.write("key:sealing", b"not an item").unwrap();
        let mut v = Vault::new(store);
        v.add(fields("Only"), password("pw"), 1).unwrap();
        assert_eq!(v.items().unwrap().len(), 1);
    }
}
