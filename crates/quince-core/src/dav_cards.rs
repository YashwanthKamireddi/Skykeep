//! The address books of an account other than iCloud (CardDAV: Nextcloud, Fastmail, any
//! server), as the library keeps them.
//!
//! Contacts reads `contacts`, as it does for iCloud, so search, the list, birthdays in Calendar
//! and the outbox need nothing else. A card of such a book has a guid that begins with the
//! book's, `quince:dav:<account>:<book>:<card>`. Beside them is what only this kind of account
//! has: where each book lives, and each card's vCard text as the server holds it.

use crate::contacts::{Card, PostalAddress};
use crate::dav::DavResource;
use crate::{Library, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// An address book of such an account.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DavBook {
    pub guid: String,
    pub account: String,
    pub title: String,
    #[serde(skip)]
    pub url: String,
    #[serde(skip)]
    pub ctag: Option<String>,
}

/// The book a card's guid is in: everything before its last part.
#[must_use]
pub fn book_of(card: &str) -> Option<&str> {
    crate::dav::is_dav(card).then(|| card.rsplit_once(':').map(|(b, _)| b))?
}

fn book_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DavBook> {
    Ok(DavBook {
        guid: row.get(0)?,
        account: row.get(1)?,
        title: row.get(2)?,
        url: row.get(3)?,
        ctag: row.get(4)?,
    })
}

fn card_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DavResource> {
    Ok(DavResource {
        guid: row.get(0)?,
        calendar: row.get(1)?,
        href: row.get(2)?,
        etag: row.get(3)?,
        ics: row.get(4)?,
    })
}

/// `guid` and every guid beneath it: what `substr` finds a book's cards by.
const UNDER: &str = "substr(guid, 1, length(?1) + 1) = ?1 || ':'";

impl Library {
    /// Every book of every account, or of one, in the order the server listed them.
    pub fn dav_books(&self, account: Option<&str>) -> Result<Vec<DavBook>> {
        let mut stmt = self.conn.prepare(
            "SELECT guid, account, title, url, ctag FROM dav_books
              WHERE ?1 IS NULL OR account = ?1 ORDER BY rowid",
        )?;
        let rows = stmt.query_map(params![account], book_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn dav_book(&self, guid: &str) -> Result<Option<DavBook>> {
        Ok(self
            .conn
            .query_row(
                "SELECT guid, account, title, url, ctag FROM dav_books WHERE guid = ?1",
                params![guid],
                book_row,
            )
            .optional()?)
    }

    /// The account's books as the server listed them. One no longer listed was deleted there:
    /// it goes, with its cards.
    pub fn put_dav_books(&mut self, account: &str, books: &[DavBook]) -> Result<()> {
        let tx = self.conn.savepoint()?;
        for b in books {
            tx.execute(
                "INSERT INTO dav_books (guid, account, title, url, ctag)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(guid) DO UPDATE SET
                   title = excluded.title, url = excluded.url, ctag = excluded.ctag",
                params![b.guid, account, b.title, b.url, b.ctag],
            )?;
        }
        let keep: Vec<&str> = books.iter().map(|b| b.guid.as_str()).collect();
        let gone: Vec<String> = {
            let mut stmt = tx.prepare(
                "SELECT guid FROM dav_books WHERE account = ?1
                    AND guid NOT IN (SELECT value FROM json_each(?2))",
            )?;
            let rows = stmt.query_map(params![account, crate::id_list(&keep)], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for book in &gone {
            tx.execute(
                &format!("DELETE FROM contacts WHERE {UNDER}"),
                params![book],
            )?;
            tx.execute("DELETE FROM dav_books WHERE guid = ?1", params![book])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every book of the account gone from this computer, with its cards: the account no
    /// longer shows contacts.
    pub fn forget_dav_books(&mut self, account: &str) -> Result<()> {
        self.put_dav_books(account, &[])
    }

    /// The account no longer shows contacts: its books and cards gone from this computer,
    /// what waited to be sent to them (`queue`) let go, nothing deleted on the server.
    pub fn stop_dav_contacts(&mut self, account: &str, queue: &str) -> Result<()> {
        self.atomically(|l| {
            l.forget_dav_books(account)?;
            l.conn
                .execute("DELETE FROM outbox WHERE service = ?1", params![queue])?;
            l.conn.execute(
                "UPDATE dav_accounts SET card_home = NULL WHERE id = ?1",
                params![account],
            )?;
            Ok(())
        })
    }

    /// Each card's text in a book.
    pub fn dav_cards(&self, book: &str) -> Result<Vec<DavResource>> {
        let mut stmt = self
            .conn
            .prepare("SELECT guid, book, href, etag, vcf FROM dav_cards WHERE book = ?1")?;
        let rows = stmt.query_map(params![book], card_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// One card's text, by its contact's guid.
    pub fn dav_card(&self, guid: &str) -> Result<Option<DavResource>> {
        Ok(self
            .conn
            .query_row(
                "SELECT guid, book, href, etag, vcf FROM dav_cards WHERE guid = ?1",
                params![guid],
                card_row,
            )
            .optional()?)
    }

    /// Each stored card's address and tag in a book: what a pass compares the server's list
    /// against.
    pub fn dav_card_etags(&self, book: &str) -> Result<HashMap<String, Option<String>>> {
        let mut stmt = self
            .conn
            .prepare("SELECT href, etag FROM dav_cards WHERE book = ?1")?;
        let rows = stmt.query_map(params![book], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A card's text as the server holds it. `calendar` is the book it is in.
    pub fn put_dav_card(&self, r: &DavResource) -> Result<()> {
        self.conn.execute(
            "INSERT INTO dav_cards (guid, book, href, etag, vcf)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(guid) DO UPDATE SET
               book = excluded.book, href = excluded.href,
               etag = excluded.etag, vcf = excluded.vcf",
            params![r.guid, r.calendar, r.href, r.etag, r.ics],
        )?;
        Ok(())
    }

    /// A card gone from the server. Its contact goes when its book is laid out again.
    pub fn forget_dav_card(&self, guid: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM dav_cards WHERE guid = ?1", params![guid])?;
        Ok(())
    }

    /// Everything laid out from one book's cards: these people, and no others of the book.
    pub fn replace_dav_book_contacts(
        &mut self,
        book: &str,
        cards: &[(Card, Vec<PostalAddress>)],
    ) -> Result<()> {
        let keep: Vec<&str> = cards.iter().map(|(c, _)| c.contact.guid.as_str()).collect();
        self.atomically(|l| {
            l.conn.execute(
                &format!(
                    "DELETE FROM contacts WHERE {UNDER} AND guid NOT IN (SELECT value FROM json_each(?2))"
                ),
                params![book, crate::id_list(&keep)],
            )?;
            for (card, addresses) in cards {
                l.put_card(card)?;
                l.put_addresses(&[(card.contact.guid.clone(), addresses.clone())], false)?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contacts::{Contact, ContactDetails};
    use crate::dav::{DavAccount, PREFIX};

    fn account(lib: &Library) {
        lib.put_dav_account(&DavAccount {
            id: "a1".into(),
            kind: "caldav".into(),
            title: "cloud".into(),
            server: "https://cloud.example.org".into(),
            username: "kim".into(),
            card_home: Some("https://cloud.example.org/cards/".into()),
            ..Default::default()
        })
        .unwrap();
    }

    fn book(name: &str) -> DavBook {
        DavBook {
            guid: format!("{PREFIX}a1:{name}"),
            account: "a1".into(),
            title: name.into(),
            url: format!("https://cloud.example.org/cards/{name}/"),
            ctag: None,
        }
    }

    fn person(guid: &str, first: &str) -> Card {
        Card {
            contact: Contact {
                guid: guid.into(),
                first_name: Some(first.into()),
                middle_name: None,
                photo_url: None,
                photo_signature: None,
                photo_crop: None,
                last_name: None,
                company: None,
                is_company: false,
                birthday: None,
                notes: None,
                etag: None,
                methods: Vec::new(),
            },
            details: ContactDetails::default(),
        }
    }

    /// Apple's book says who is Apple's. Read as the whole truth, a pass over iCloud deleted
    /// every card of another account, and its addresses and names with it.
    #[test]
    fn a_pass_over_icloud_leaves_another_accounts_cards_alone() {
        let mut lib = Library::in_memory().unwrap();
        account(&lib);
        let b = book("contacts");
        lib.put_dav_books("a1", std::slice::from_ref(&b)).unwrap();
        let guid = format!("{}:kim", b.guid);
        let mut card = person(&guid, "Kim");
        card.details.nickname = Some("K".into());
        let home = PostalAddress {
            city: Some("Leeds".into()),
            ..Default::default()
        };
        lib.replace_dav_book_contacts(&b.guid, &[(card, vec![home])])
            .unwrap();
        lib.put_contacts(&[person("apple-1", "Ann").contact])
            .unwrap();
        // Apple's whole book read again, Ann deleted on the phone.
        lib.put_contacts(&[]).unwrap();
        lib.put_contact_details(&[], true).unwrap();
        lib.put_addresses(&[], true).unwrap();
        let all = lib.cards(None).unwrap();
        assert_eq!(all.len(), 1, "Apple's own are still judged by Apple's book");
        assert_eq!(all[0].contact.guid, guid);
        assert_eq!(all[0].details.nickname.as_deref(), Some("K"));
        assert_eq!(lib.contact_addresses(&guid).unwrap().len(), 1);
    }

    #[test]
    fn a_book_laid_out_again_or_no_longer_listed_takes_only_its_own_cards() {
        let mut lib = Library::in_memory().unwrap();
        account(&lib);
        let (a, b) = (book("a"), book("ab"));
        lib.put_dav_books("a1", &[a.clone(), b.clone()]).unwrap();
        let in_a = format!("{}:x", a.guid);
        let in_b = format!("{}:x", b.guid);
        lib.replace_dav_book_contacts(&a.guid, &[(person(&in_a, "A"), vec![])])
            .unwrap();
        lib.replace_dav_book_contacts(&b.guid, &[(person(&in_b, "B"), vec![])])
            .unwrap();
        lib.replace_dav_book_contacts(&a.guid, &[]).unwrap();
        let left: Vec<String> = lib
            .cards(None)
            .unwrap()
            .into_iter()
            .map(|c| c.contact.guid)
            .collect();
        assert_eq!(
            left,
            std::slice::from_ref(&in_b),
            "a book whose guid only begins the same stays"
        );
        lib.put_dav_books("a1", &[a]).unwrap();
        assert!(lib.cards(None).unwrap().is_empty());
        assert_eq!(book_of(&in_b), Some(b.guid.as_str()));
        assert_eq!(book_of("apple-1"), None);
    }
}
