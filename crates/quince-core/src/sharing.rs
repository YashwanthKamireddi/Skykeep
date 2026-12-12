//! Who besides this account sees a reminder list, a calendar, a note or a Notes folder, as
//! Apple last said: what lets a change into one of the person's own, unshared places go ahead
//! at the level they chose, and one into a shared place say whom it reaches.
//!
//! Each place keeps the name of what shares it, `share`: NULL where no pass has read it since
//! Skykeep began keeping it (not known, so never taken as unshared), empty where Apple said
//! nothing shares it, else the share's name — a `cloudkit.share` record in Reminders and Notes,
//! and the calendar's own id for a calendar, whose sharing Apple keeps on the calendar itself.
//! Whom each share reaches is in `shares`, by service and name: a share changes (someone
//! invited, someone leaving) without the place it shares changing, so it is kept once, apart.
//!
//! "No share" is read from a field being absent, so it is trusted only while every share kept
//! for the service is named by a place it holds: a share no list, folder or note claims means
//! the field wasn't read as Apple writes it (or names a place this library doesn't keep, such
//! as a group of lists), and then nothing in that service is taken as the person's alone.

use crate::{Library, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Whom a place reaches besides this account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Sharing {
    /// No one: only this account sees it.
    Private,
    /// People invited to it (or, for a place someone shares with this account, its owner and
    /// whoever else they invited): how many besides this account, where Apple said.
    People { count: Option<u32> },
    /// Anyone with its link: a published calendar, a share open to anyone who has the link.
    Public,
}

impl Sharing {
    /// Shared with `count` people besides this account. A place that has a share is never
    /// private: no one counted is people, how many not known.
    #[must_use]
    pub fn people(count: Option<u32>) -> Self {
        Sharing::People {
            count: count.filter(|n| *n > 0),
        }
    }

    /// Whether anyone besides this account sees it.
    #[must_use]
    pub fn is_shared(self) -> bool {
        self != Sharing::Private
    }

    /// How `shares` keeps it: 0 no one, n people, -1 anyone with the link, -2 people, how
    /// many not said.
    fn code(self) -> i64 {
        match self {
            Sharing::Private => 0,
            Sharing::Public => -1,
            Sharing::People { count: None } => -2,
            Sharing::People { count: Some(n) } => i64::from(n),
        }
    }

    fn from_code(code: i64) -> Self {
        match code {
            0 => Sharing::Private,
            -1 => Sharing::Public,
            n => Sharing::People {
                count: u32::try_from(n).ok(),
            },
        }
    }
}

/// A kind of place a change can be written into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    ReminderList,
    Calendar,
    NoteFolder,
    Note,
}

impl Place {
    fn table(self) -> &'static str {
        match self {
            Place::ReminderList => "reminder_lists",
            Place::Calendar => "calendars",
            Place::NoteFolder => "note_folders",
            Place::Note => "notes",
        }
    }

    /// The service whose shares name it.
    fn service(self) -> &'static str {
        match self {
            Place::ReminderList => "reminders",
            Place::Calendar => "calendar",
            Place::NoteFolder | Place::Note => "notes",
        }
    }
}

/// Folders sit at most five deep in Notes; past this a chain is a loop, and not known.
const DEEPEST: usize = 16;

impl Library {
    /// What shares each place a pass read, by id: the share's name, `""` for none, or `None`
    /// where the pass couldn't tell (kept as not known). A place this library doesn't hold is
    /// passed over.
    pub fn set_shares(&mut self, place: Place, shares: &[(String, Option<String>)]) -> Result<()> {
        let tx = self.conn.savepoint()?;
        {
            // Stored as it was: nothing written, so no screen is told a list changed.
            let mut stmt = tx.prepare(&format!(
                "UPDATE {} SET share = ?2 WHERE guid = ?1 AND share IS NOT ?2",
                place.table()
            ))?;
            for (guid, share) in shares {
                stmt.execute(params![guid, share])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The shares a pass read of the service `of` belongs to (a note's and a folder's are
    /// one: Notes'), whom each reaches; `gone`, names it read deleted (a share's tombstone says
    /// nothing but its name). A `whole` pass read every share there is, so any other kept for
    /// the service is gone.
    pub fn put_shares(
        &mut self,
        of: Place,
        shares: &[(String, Sharing)],
        gone: &[String],
        whole: bool,
    ) -> Result<()> {
        let service = of.service();
        let tx = self.conn.savepoint()?;
        {
            let mut put = tx.prepare(
                "INSERT INTO shares (service, name, sharing) VALUES (?1, ?2, ?3)
                 ON CONFLICT(service, name) DO UPDATE SET sharing = excluded.sharing
                 WHERE shares.sharing IS NOT excluded.sharing",
            )?;
            for (name, sharing) in shares {
                put.execute(params![service, name, sharing.code()])?;
            }
            let mut forget = tx.prepare("DELETE FROM shares WHERE service = ?1 AND name = ?2")?;
            for name in gone {
                forget.execute(params![service, name])?;
            }
            if whole {
                let keep: Vec<&str> = shares.iter().map(|(n, _)| n.as_str()).collect();
                tx.execute(
                    "DELETE FROM shares WHERE service = ?1
                       AND name NOT IN (SELECT value FROM json_each(?2))",
                    params![service, crate::id_list(&keep)],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Whom `guid`, a place of the kind `place`, reaches besides this account; `None` when the
    /// library doesn't know — a place no pass has read since this was kept, or one it doesn't
    /// hold.
    ///
    /// A note or folder inside a shared folder is shared with it: Apple shares a folder with
    /// everything in it, and names the share only on the folder. A note or folder someone
    /// else shares with this account reaches them.
    pub fn sharing(&self, place: Place, guid: &str) -> Result<Option<Sharing>> {
        let service = place.service();
        let mut table = place.table();
        let mut at = guid.to_string();
        let mut known = true;
        for _ in 0..DEEPEST {
            if matches!(table, "notes" | "note_folders") && crate::notes::is_shared(&at) {
                return Ok(Some(Sharing::People { count: None }));
            }
            let (share, next): (Option<String>, Option<String>) = match table {
                "notes" => self.conn.query_row(
                    "SELECT share, folder_guid FROM notes WHERE guid = ?1",
                    params![at],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                ),
                "note_folders" => self.conn.query_row(
                    "SELECT share, parent_guid FROM note_folders WHERE guid = ?1",
                    params![at],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                ),
                other => self.conn.query_row(
                    &format!("SELECT share, NULL FROM {other} WHERE guid = ?1"),
                    params![at],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                ),
            }
            .optional()?
            .unwrap_or((None, None));
            match share.as_deref() {
                None => known = false,
                Some("") => {}
                Some(name) => return self.share_named(service, name).map(Some),
            }
            // A note is in its folder, a folder in its parent; a list or a calendar in nothing.
            match (table, next) {
                ("notes" | "note_folders", Some(parent)) => {
                    table = "note_folders";
                    at = parent;
                }
                // A note filed nowhere: its folder wasn't read, so whom it reaches isn't known.
                ("notes", None) => return Ok(None),
                _ => {
                    let trusted =
                        known && (place == Place::Calendar || !self.unclaimed_share(service)?);
                    return Ok(trusted.then_some(Sharing::Private));
                }
            }
        }
        Ok(None)
    }

    /// Whether a share kept for `service` is named by no place this library holds.
    fn unclaimed_share(&self, service: &str) -> Result<bool> {
        let places: &[&str] = match service {
            "notes" => &["notes", "note_folders"],
            "reminders" => &["reminder_lists"],
            _ => &["calendars"],
        };
        let unclaimed = places
            .iter()
            .map(|t| format!("NOT EXISTS (SELECT 1 FROM {t} WHERE share = s.name)"))
            .collect::<Vec<_>>()
            .join(" AND ");
        Ok(self.conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM shares s WHERE s.service = ?1 AND {unclaimed})"),
            params![service],
            |r| r.get(0),
        )?)
    }

    /// Whom the share `name` reaches: as its record said, or people, how many not said, where
    /// its record wasn't read. Never private: a place with a share is shared.
    fn share_named(&self, service: &str, name: &str) -> Result<Sharing> {
        let code: Option<i64> = self
            .conn
            .query_row(
                "SELECT sharing FROM shares WHERE service = ?1 AND name = ?2",
                params![service, name],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match code.map(Sharing::from_code) {
            None | Some(Sharing::Private) => Sharing::People { count: None },
            Some(sharing) => sharing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::{Note, NoteFolder};

    fn folder(guid: &str, parent: Option<&str>) -> NoteFolder {
        NoteFolder {
            guid: guid.into(),
            title: guid.into(),
            sort_order: 0,
            parent_guid: parent.map(str::to_string),
            shared_by: None,
        }
    }

    fn note(guid: &str, folder: Option<&str>) -> Note {
        Note {
            guid: guid.into(),
            folder_guid: folder.map(str::to_string),
            title: guid.into(),
            snippet: None,
            body: Some("text".into()),
            locked: false,
            pinned: false,
            created_at: None,
            modified_at: None,
            editable: true,
            etag: None,
            runs: None,
            shared_by: None,
        }
    }

    fn set(lib: &mut Library, place: Place, pairs: &[(&str, &str)]) {
        let pairs: Vec<(String, Option<String>)> = pairs
            .iter()
            .map(|(g, s)| ((*g).to_string(), Some((*s).to_string())))
            .collect();
        lib.set_shares(place, &pairs).unwrap();
    }

    /// Not read is not known; read with no share is private; a share names whom it reaches,
    /// and a share whose record wasn't read is still shared.
    #[test]
    fn a_list_is_known_only_once_read() {
        let mut lib = Library::in_memory().unwrap();
        let list = |guid: &str| crate::reminders::ReminderList {
            guid: guid.into(),
            title: guid.into(),
            enabled: true,
            ..Default::default()
        };
        lib.put_reminder_lists(&[list("mine"), list("ours"), list("old"), list("theirs")])
            .unwrap();
        set(
            &mut lib,
            Place::ReminderList,
            &[("mine", ""), ("ours", "Share-1"), ("theirs", "Share-2")],
        );
        lib.put_shares(
            Place::ReminderList,
            &[("Share-1".into(), Sharing::people(Some(2)))],
            &[],
            true,
        )
        .unwrap();
        let of = |g| lib.sharing(Place::ReminderList, g).unwrap();
        assert_eq!(of("mine"), Some(Sharing::Private));
        assert_eq!(of("ours"), Some(Sharing::People { count: Some(2) }));
        assert_eq!(of("theirs"), Some(Sharing::People { count: None }));
        assert_eq!(of("old"), None, "never read since: not known");
        assert_eq!(of("nowhere"), None);
    }

    /// A note in a shared folder, at any depth, is shared; one in folders all read as private
    /// is private; one under a folder not read is not known; one someone else shares reaches
    /// them.
    #[test]
    fn a_note_is_shared_with_its_folder() {
        let mut lib = Library::in_memory().unwrap();
        lib.put_note_folders(&[
            folder("Trip", None),
            folder("Days", Some("Trip")),
            folder("Home", None),
            folder("Old", None),
        ])
        .unwrap();
        lib.put_notes(&[
            note("plan", Some("Days")),
            note("list", Some("Home")),
            note("own", Some("Home")),
            note("kept", Some("Old")),
            note("loose", None),
        ])
        .unwrap();
        set(
            &mut lib,
            Place::NoteFolder,
            &[("Trip", "Share-T"), ("Days", ""), ("Home", "")],
        );
        set(
            &mut lib,
            Place::Note,
            &[
                ("plan", ""),
                ("list", ""),
                ("own", "Share-N"),
                ("kept", ""),
                ("loose", ""),
            ],
        );
        lib.put_shares(
            Place::Note,
            &[
                ("Share-T".into(), Sharing::Public),
                ("Share-N".into(), Sharing::people(Some(1))),
            ],
            &[],
            false,
        )
        .unwrap();
        let note_of = |g| lib.sharing(Place::Note, g).unwrap();
        assert_eq!(note_of("plan"), Some(Sharing::Public), "two folders up");
        assert_eq!(note_of("list"), Some(Sharing::Private));
        assert_eq!(note_of("own"), Some(Sharing::People { count: Some(1) }));
        assert_eq!(note_of("kept"), None, "its folder not read since");
        assert_eq!(note_of("loose"), None, "filed nowhere known");
        assert_eq!(
            lib.sharing(Place::NoteFolder, "Days").unwrap(),
            Some(Sharing::Public)
        );
        assert_eq!(
            lib.sharing(Place::NoteFolder, "Home").unwrap(),
            Some(Sharing::Private)
        );
        assert_eq!(
            lib.sharing(Place::Note, "shared/ana/Notes/N1").unwrap(),
            Some(Sharing::People { count: None }),
            "someone else's"
        );
    }

    /// A share's tombstone forgets it; a whole pass forgets every share it didn't read; no
    /// one invited is private.
    #[test]
    fn shares_go_when_apple_says() {
        let mut lib = Library::in_memory().unwrap();
        let three = |n: &str| (n.to_string(), Sharing::people(Some(3)));
        lib.put_shares(
            Place::Note,
            &[three("A"), three("B"), three("C")],
            &[],
            false,
        )
        .unwrap();
        lib.put_shares(Place::NoteFolder, &[], &["A".into()], false)
            .unwrap();
        lib.put_shares(Place::Note, &[three("B")], &[], true)
            .unwrap();
        let names: Vec<String> = lib
            .conn
            .prepare("SELECT name FROM shares ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(names, ["B"]);
        assert_eq!(
            Sharing::people(Some(0)),
            Sharing::People { count: None },
            "a share no one is counted on is still a share"
        );
        for s in [
            Sharing::Private,
            Sharing::Public,
            Sharing::People { count: None },
            Sharing::People { count: Some(7) },
        ] {
            assert_eq!(Sharing::from_code(s.code()), s);
        }
    }

    /// "No share" is trusted only while every share kept is claimed by a place: a share no
    /// list names (its field read under another name, or a group of lists shared) makes every
    /// list not known; a share stored as reaching no one is still a share; a pass that
    /// couldn't tell leaves a list not known.
    #[test]
    fn no_share_is_trusted_only_while_every_share_is_claimed() {
        let mut lib = Library::in_memory().unwrap();
        let list = |guid: &str| crate::reminders::ReminderList {
            guid: guid.into(),
            title: guid.into(),
            enabled: true,
            ..Default::default()
        };
        lib.put_reminder_lists(&[list("mine"), list("ours"), list("unread")])
            .unwrap();
        set(
            &mut lib,
            Place::ReminderList,
            &[("mine", ""), ("ours", "S1")],
        );
        lib.set_shares(Place::ReminderList, &[("unread".into(), None)])
            .unwrap();
        lib.put_shares(
            Place::ReminderList,
            &[("S1".into(), Sharing::Private)],
            &[],
            false,
        )
        .unwrap();
        let of = |l: &Library, g| l.sharing(Place::ReminderList, g).unwrap();
        assert_eq!(of(&lib, "mine"), Some(Sharing::Private));
        assert_eq!(
            of(&lib, "ours"),
            Some(Sharing::People { count: None }),
            "a share is never private"
        );
        assert_eq!(of(&lib, "unread"), None);

        lib.put_shares(
            Place::ReminderList,
            &[("S-group".into(), Sharing::Public)],
            &[],
            false,
        )
        .unwrap();
        assert_eq!(
            of(&lib, "mine"),
            None,
            "a share no list claims: nothing is known alone"
        );
        assert_eq!(of(&lib, "ours"), Some(Sharing::People { count: None }));
        lib.put_shares(Place::ReminderList, &[], &["S-group".into()], false)
            .unwrap();
        assert_eq!(of(&lib, "mine"), Some(Sharing::Private), "claimed again");
    }
}
