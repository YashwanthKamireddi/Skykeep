//! The address books of an account other than iCloud (CardDAV: Nextcloud, Fastmail, any
//! server), shown in Contacts beside iCloud's cards, as Apple's Contacts shows another account.
//!
//! Each card's vCard text is kept as the server holds it (`quince_core::dav_cards`) and laid out
//! into ordinary contacts, so the list, search, birthdays and the outbox treat them as they do
//! iCloud's. A change made here is queued (`quince_sync::contacts`, in the account's own queue)
//! and sent from here: made to the text a line at a time (`quince_icloud::vcard`) and written
//! with `If-Match`, so another device's change to another field, a photo, related names and
//! everything else Skykeep has no field for stays.

use crate::library_lock::LibraryLock;
use crate::outbox;
use quince_core::contacts::{Card, PostalAddress};
use quince_core::dav::{DavAccount, DavResource};
use quince_core::dav_cards::{book_of, DavBook};
use quince_core::outbox::Pending;
use quince_core::Library;
use quince_icloud::caldav::{self, Remote, RemoteBook, Resource};
use quince_icloud::vcard::{self, CardChange};
use quince_icloud::Error;
use quince_sync::contacts::{ContactAddress, ContactDelete, ContactSave};
use std::collections::HashMap;

pub use quince_sync::contacts::card_queue;

/// What a pass found for one book.
pub(crate) struct Found {
    book: DavBook,
    fetched: Vec<Resource>,
    gone: Vec<String>,
    looked: bool,
}

fn as_book(account: &str, b: &RemoteBook) -> DavBook {
    DavBook {
        guid: caldav::calendar_guid(account, &b.url),
        account: account.to_string(),
        title: b.title.clone(),
        url: b.url.clone(),
        ctag: b.ctag.clone(),
    }
}

/// Read what changed in each of the account's books: only those whose tag moved, and only
/// the cards whose tags moved in those.
pub(crate) async fn look(
    library: &LibraryLock,
    remote: &Remote,
    account: &str,
    home: &str,
) -> Result<Vec<Found>, Error> {
    let listed = remote.books(home).await?;
    let held: HashMap<String, DavBook> = library
        .read({
            let account = account.to_string();
            move |l| l.dav_books(Some(&account))
        })
        .await?
        .into_iter()
        .map(|b| (b.guid.clone(), b))
        .collect();
    // An account that shows contacts always has a book. An answer with none is a broken
    // answer: stored, it would delete every card here.
    if listed.is_empty() && !held.is_empty() {
        return Err(Error::Protocol(
            "the server listed no address books, so nothing was changed".into(),
        ));
    }
    let mut found = Vec::new();
    for b in &listed {
        let book = as_book(account, b);
        let same = b.ctag.is_some() && held.get(&book.guid).is_some_and(|h| h.ctag == b.ctag);
        if same {
            found.push(Found {
                book,
                fetched: Vec::new(),
                gone: Vec::new(),
                looked: false,
            });
            continue;
        }
        let theirs = remote.card_etags(&b.url).await?;
        let ours = library
            .read({
                let guid = book.guid.clone();
                move |l| l.dav_card_etags(&guid)
            })
            .await?;
        let (wanted, gone) = caldav::differences(&theirs, &ours);
        let fetched = if wanted.is_empty() {
            Vec::new()
        } else {
            remote.fetch_cards(&b.url, &wanted).await?
        };
        found.push(Found {
            book,
            fetched,
            gone,
            looked: true,
        });
    }
    Ok(found)
}

/// What a pass found, stored, with what still waits to be sent laid back over it. Answers
/// whether anything in Contacts moved.
pub(crate) fn store(
    l: &mut Library,
    account: &str,
    found: Vec<Found>,
) -> quince_core::Result<bool> {
    let shown = |b: &DavBook| (b.guid.clone(), b.title.clone());
    let before: Vec<_> = l.dav_books(Some(account))?.iter().map(shown).collect();
    let books: Vec<DavBook> = found.iter().map(|f| f.book.clone()).collect();
    l.put_dav_books(account, &books)?;
    let after: Vec<_> = l.dav_books(Some(account))?.iter().map(shown).collect();
    let mut moved = before != after;
    for f in found {
        if !f.looked || (f.fetched.is_empty() && f.gone.is_empty()) {
            continue;
        }
        moved = true;
        let book = f.book.guid;
        for href in f.gone {
            l.forget_dav_card(&caldav::card_guid(&book, &href))?;
        }
        for r in f.fetched {
            l.put_dav_card(&DavResource {
                guid: caldav::card_guid(&book, &r.href),
                calendar: book.clone(),
                href: r.href,
                etag: r.etag,
                ics: r.ics,
            })?;
        }
        lay_book(l, &book)?;
    }
    if moved {
        outbox::replay(l, &card_queue(account))?;
    }
    Ok(moved)
}

/// A book's people laid out again from the text held for its cards.
pub(crate) fn lay_book(l: &mut Library, book: &str) -> quince_core::Result<()> {
    let cards: Vec<(Card, Vec<PostalAddress>)> = l
        .dav_cards(book)?
        .into_iter()
        .filter_map(|r| {
            let read = vcard::read(&r.ics)?;
            let mut contact = read.contact;
            contact.guid = r.guid;
            contact.etag = r.etag;
            Some((
                Card {
                    contact,
                    details: read.details,
                },
                read.addresses,
            ))
        })
        .collect();
    l.replace_dav_book_contacts(book, &cards)
}

/// An account's books laid out again from what the server last sent, with only what still
/// waits to be sent laid over them.
pub fn lay_account(l: &mut Library, account: &str) -> quince_core::Result<()> {
    for b in l.dav_books(Some(account))? {
        lay_book(l, &b.guid)?;
    }
    outbox::replay(l, &card_queue(account))
}

// --- Sending: the account's queue of card changes.

fn unreadable(e: &serde_json::Error) -> Error {
    Error::Refused(format!("That change can’t be read: {e}"))
}

fn gone() -> Error {
    Error::Refused("This contact was deleted on another device, so the change wasn’t saved.".into())
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// Send one change to the account's server.
pub(crate) async fn send_change(
    library: &LibraryLock,
    remote: &Remote,
    account: &DavAccount,
    p: &Pending,
) -> Result<(), Error> {
    match p.kind.as_str() {
        "save" => {
            let s: ContactSave = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let change = CardChange {
                contact: &s.contact,
                base: s.base.as_ref(),
                details: s.details.as_ref(),
                base_details: s.base_details.as_ref(),
            };
            let held = library.lock().await.dav_card(&p.record)?;
            if held.is_none() && s.create {
                return send_create(library, remote, p, &change).await;
            }
            match write(library, remote, account, &p.record, p, |text| {
                vcard::change(text, &change, now())
            })
            .await
            {
                Err(Error::NotFound) => Err(gone()),
                other => other,
            }
        }
        "address" => {
            let a: ContactAddress = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let laid = |text: &str| {
                let current = vcard::read(text).map(|r| r.addresses).unwrap_or_default();
                let after =
                    quince_icloud::contacts::address::laid_over(&current, &a.base, &a.edits)?;
                vcard::set_addresses(text, &after, now())
            };
            match write(library, remote, account, &p.record, p, laid).await {
                Err(Error::NotFound) => Err(gone()),
                other => other,
            }
        }
        "delete" => {
            let _: ContactDelete = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            send_delete(library, remote, account, p).await
        }
        other => Err(Error::Refused(format!(
            "Skykeep does not know how to send “{other}” to this account."
        ))),
    }
}

async fn send_create(
    library: &LibraryLock,
    remote: &Remote,
    p: &Pending,
    change: &CardChange<'_>,
) -> Result<(), Error> {
    let book = book_of(&p.record)
        .ok_or_else(|| Error::Refused("That address book is no longer here.".into()))?
        .to_string();
    let url = library
        .lock()
        .await
        .dav_book(&book)?
        .map(|b| b.url)
        .ok_or_else(|| Error::Refused("That address book is no longer on the server.".into()))?;
    let uid = p.record.rsplit(':').next().unwrap_or(&p.record);
    let address = format!("{url}{uid}.vcf");
    let text = vcard::new_card(uid, change, now())?;
    match remote.create_card(&address, &text).await {
        // Already there: the answer to the last try was lost on the way.
        Ok(()) | Err(Error::Conflict) => {}
        Err(e) => return Err(e),
    }
    settle(library, remote, &book, &address, p).await
}

/// A card's text changed by `make` and written over the version it was made from. Changed on
/// another device since, it is made again on the newer version, so what changed there stays.
/// `NotFound`: the card is gone.
async fn write(
    library: &LibraryLock,
    remote: &Remote,
    account: &DavAccount,
    guid: &str,
    p: &Pending,
    make: impl Fn(&str) -> Result<String, Error>,
) -> Result<(), Error> {
    let Some(r) = library.lock().await.dav_card(guid)? else {
        return Err(Error::NotFound);
    };
    let address = caldav::join(&account.card_home.clone().unwrap_or_default(), &r.href)?;
    let (mut text, mut etag) = (r.ics, r.etag);
    for attempt in 0..3 {
        let changed = make(&text)?;
        match remote
            .update_card(&address, &changed, etag.as_deref())
            .await
        {
            Ok(()) => return settle(library, remote, &r.calendar, &address, p).await,
            Err(Error::Conflict) if attempt < 2 => {
                let fresh = remote.get_card(&address).await?;
                text = fresh.ics;
                etag = fresh.etag;
            }
            Err(e) => return Err(e),
        }
    }
    Err(Error::Conflict)
}

/// What the server now holds at `address`, read back into `book`, and the book laid out again
/// with what still waits laid back over it.
async fn settle(
    library: &LibraryLock,
    remote: &Remote,
    book: &str,
    address: &str,
    p: &Pending,
) -> Result<(), Error> {
    let fresh = remote.get_card(address).await?;
    let r = DavResource {
        guid: caldav::card_guid(book, &fresh.href),
        calendar: book.to_string(),
        href: fresh.href,
        etag: fresh.etag,
        ics: fresh.ics,
    };
    let mut l = library.lock().await;
    l.atomically(|l| {
        l.put_dav_card(&r)?;
        lay_book(l, book)?;
        outbox::replay_except(l, &p.service, p.id)?;
        Ok::<(), Error>(())
    })
}

async fn send_delete(
    library: &LibraryLock,
    remote: &Remote,
    account: &DavAccount,
    p: &Pending,
) -> Result<(), Error> {
    let Some(r) = library.lock().await.dav_card(&p.record)? else {
        // Never on the server, or deleted there already.
        return Ok(());
    };
    let address = caldav::join(&account.card_home.clone().unwrap_or_default(), &r.href)?;
    let mut etag = r.etag.clone();
    for attempt in 0..3 {
        match remote.delete(&address, etag.as_deref()).await {
            Ok(()) => break,
            // Changed on another device since it was read: deleted all the same, as asked.
            Err(Error::Conflict) if attempt < 2 => match remote.get_card(&address).await {
                Ok(fresh) => etag = fresh.etag,
                Err(Error::NotFound) => break,
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        }
    }
    let mut l = library.lock().await;
    l.atomically(|l| {
        l.forget_dav_card(&p.record)?;
        lay_book(l, &r.calendar)?;
        outbox::replay_except(l, &p.service, p.id)?;
        Ok::<(), Error>(())
    })
}
