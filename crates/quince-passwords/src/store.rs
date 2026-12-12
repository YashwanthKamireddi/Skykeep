//! Where items are kept on this computer: behind a trait, so the system's own secret store does
//! the keeping and the rest of the crate never knows which one it is.
//!
//! The real stores are the operating system's: the Secret Service (GNOME Keyring, KWallet) on
//! Linux, the Credential Manager (DPAPI) on Windows, the Android Keystore on Android. Each keeps
//! what it is given encrypted at rest and unlocked only with the person's login or their own
//! unlock, which is exactly the protection a saved password wants and nothing this app could do
//! better by hand. None is written yet; [`MemoryStore`] stands in for them in tests.
//!
//! What a store is given is already plain bytes of one item, so a store must never log, cache
//! to disk or otherwise copy what it is handed outside the system's secret store.

use crate::{Error, Result};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

/// A place that keeps named entries of bytes, encrypted at rest by the system.
pub trait Store {
    /// The names of every entry, in no particular order.
    fn names(&self) -> Result<Vec<String>>;
    /// One entry's bytes, or `None` when there is no entry by that name.
    fn read(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>>;
    /// Keep `bytes` under `name`, replacing what was there.
    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<()>;
    /// Remove the entry by that name; one already gone is no error.
    fn remove(&mut self, name: &str) -> Result<()>;
}

/// A store in memory, for tests: gone when dropped, and wiped as it goes. It can be locked, as
/// a real store is while the person has not unlocked it, so that path is tested too.
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: BTreeMap<String, Zeroizing<Vec<u8>>>,
    locked: bool,
}

impl MemoryStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lock or unlock it: while locked every call answers [`Error::Locked`].
    pub fn set_locked(&mut self, locked: bool) {
        self.locked = locked;
    }

    fn open(&self) -> Result<()> {
        if self.locked {
            Err(Error::Locked)
        } else {
            Ok(())
        }
    }
}

impl Store for MemoryStore {
    fn names(&self) -> Result<Vec<String>> {
        self.open()?;
        Ok(self.entries.keys().cloned().collect())
    }

    fn read(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        self.open()?;
        Ok(self.entries.get(name).cloned())
    }

    fn write(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        self.open()?;
        self.entries
            .insert(name.to_owned(), Zeroizing::new(bytes.to_vec()));
        Ok(())
    }

    fn remove(&mut self, name: &str) -> Result<()> {
        self.open()?;
        self.entries.remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_replaces_and_removes() {
        let mut s = MemoryStore::new();
        s.write("a", b"one").unwrap();
        s.write("a", b"two").unwrap();
        assert_eq!(s.read("a").unwrap().unwrap().as_slice(), b"two");
        assert_eq!(s.names().unwrap(), ["a"]);
        s.remove("a").unwrap();
        s.remove("a").unwrap();
        assert!(s.read("a").unwrap().is_none());
    }

    #[test]
    fn a_locked_store_answers_nothing() {
        let mut s = MemoryStore::new();
        s.write("a", b"one").unwrap();
        s.set_locked(true);
        assert_eq!(s.read("a"), Err(Error::Locked));
        assert_eq!(s.names(), Err(Error::Locked));
        assert_eq!(s.write("b", b"x"), Err(Error::Locked));
        s.set_locked(false);
        assert!(s.read("a").unwrap().is_some());
    }
}
