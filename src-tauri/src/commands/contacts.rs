//! Contacts commands: cards, lists, import and export, and their pictures.

use crate::accounts::owned_by;
use crate::state::{
    downloads, settle, state_dir, write_whole, Auth, Data, UiResult, CONTACTS_PASS,
};
use crate::{asked_as, grants, outbox, saving};
use quince_core::Library;
use std::path::PathBuf;
use tauri::{Manager, State};

/// Everything a contacts write needs from the session, with the auth lock released first.
pub(crate) async fn contacts_context(
    auth: &State<'_, Auth>,
) -> Result<(reqwest::Client, String, Vec<(String, String)>), String> {
    let client = auth.client.lock().await;
    let root = client
        .session()
        .service_url("contacts")
        .ok_or("Apple hasn't offered a contacts service for this account.")?;
    Ok((client.http().clone(), root, client.service_params()))
}

/// Re-read the address book after a write, so what is on screen is what Apple stored.
pub(crate) async fn resync_contacts(
    http: &reqwest::Client,
    root: &str,
    params: Vec<(String, String)>,
    data: &State<'_, Data>,
) -> Result<(), String> {
    let asked_for = asked_as(&params);
    let people = quince_icloud::contacts::fetch(http, root, params)
        .await
        .map_err(|e| e.to_string())?;
    let mut library = data.0.lock().await;
    owned_by(&library, asked_for.as_deref())?;
    library
        .atomically(|library| {
            quince_icloud::contacts::apply(library, people)?;
            outbox::replay(library, outbox::CONTACTS)?;
            Ok::<_, quince_icloud::Error>(())
        })
        .map_err(|e| e.to_string())
}

/// The Contacts lists, as the last pass stored them.
#[tauri::command]
pub(crate) async fn contact_lists(
    data: State<'_, Data>,
) -> UiResult<Vec<quince_icloud::contacts::ContactList>> {
    Ok(data
        .0
        .read(|library| Ok(quince_icloud::contacts::stored_lists(library)))
        .await
        .unwrap_or_default())
}

/// One Contacts list write at a time. Each reads the list as Apple holds it and sends it
/// back whole; two at once would both read the same etag and one would be refused.
static CONTACT_LISTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Change a Contacts list: make one (no `guid`), rename it, add people to it or take them
/// out, or delete it. Answers with the list's id.
///
/// Apple only takes a list whole, so membership is sent as what to add and remove and laid
/// over the list as Apple holds it at the moment of writing — someone added on the phone a
/// second ago stays in. A write that loses to one made elsewhere is read again and retried.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn contact_list_write(
    guid: Option<String>,
    name: Option<String>,
    add: Option<Vec<String>>,
    remove: Option<Vec<String>>,
    delete: Option<bool>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<String> {
    let _one = CONTACTS_PASS.lock().await;
    let _one = CONTACT_LISTS.lock().await;
    quince_sync::switch::ensure_on(&data.0, "contacts").await?;
    let (http, root, params) = contacts_context(&auth).await?;
    // A list is iCloud's, and holds iCloud's cards only: another account's are on its server.
    let add: Vec<String> = add
        .unwrap_or_default()
        .into_iter()
        .filter(|g| !quince_core::dav::is_dav(g))
        .collect();
    let remove = remove.unwrap_or_default();
    let mut attempt = 0;
    let done = loop {
        attempt += 1;
        let (book, tokens) =
            quince_icloud::contacts::fetch_book_with_tokens(&http, &root, params.clone())
                .await
                .map_err(|e| e.to_string())?;
        let tokens = quince_icloud::contacts::Ledger::holding(tokens);
        let written = match guid.as_deref().filter(|g| !g.is_empty()) {
            None => {
                quince_icloud::contacts::create_list(
                    &http,
                    &root,
                    params.clone(),
                    &tokens,
                    name.as_deref().unwrap_or("Untitled List"),
                    &add,
                )
                .await
            }
            Some(guid) => {
                let Some(mut list) = book
                    .lists
                    .into_iter()
                    .find(|l| l.guid.eq_ignore_ascii_case(guid))
                else {
                    // Already gone — deleted here a moment ago, or on another device.
                    break guid.to_string();
                };
                if delete.unwrap_or(false) {
                    quince_icloud::contacts::delete_list(
                        &http,
                        &root,
                        params.clone(),
                        &tokens,
                        &list.guid,
                    )
                    .await
                } else {
                    if let Some(name) = name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                        list.name = name.to_string();
                    }
                    list.members
                        .retain(|m| !remove.iter().any(|r| r.eq_ignore_ascii_case(m)));
                    for person in &add {
                        if !list.members.iter().any(|m| m.eq_ignore_ascii_case(person)) {
                            list.members.push(person.clone());
                        }
                    }
                    quince_icloud::contacts::update_list(
                        &http,
                        &root,
                        params.clone(),
                        &tokens,
                        &list,
                    )
                    .await
                }
                .map(|()| list.guid)
            }
        };
        match written {
            Ok(guid) => break guid,
            Err(quince_icloud::Error::Conflict) if attempt < 3 => continue,
            Err(e) => return Err(e.to_string()),
        }
    };
    settle(resync_contacts(&http, &root, params, &data).await)?;
    Ok(done)
}

/// Create a contact, or save changes to one. Returns the id Apple knows it by.
///
/// An edit starts from Apple's own card, so everything this app does not model — a photo,
/// related names, social profiles — is written back untouched rather than dropped.
#[tauri::command]
pub(crate) async fn contact_save(
    contact: quince_core::contacts::Card,
    // The card as the form opened it: only what differs from it is written.
    base: Option<quince_core::contacts::Card>,
    // Another account's address book a new card goes into, rather than iCloud.
    book: Option<String>,
    data: State<'_, Data>,
) -> UiResult<String> {
    if contact.contact.guid.is_empty()
        && quince_icloud::contacts::blank_card(&contact.contact)
        && contact.details.is_empty()
    {
        return Err("Add a name, a phone number or an email address first.".into());
    }
    // In the library at once — a new card under the id it will have at Apple — and queued
    // (outbox.rs). Sent, an edit starts from Apple's own card, so everything this app does not
    // model — a photo, related names, social profiles — is written back untouched.
    let guid = {
        let mut library = data.0.lock().await;
        match book.filter(|_| contact.contact.guid.is_empty()) {
            Some(book) => {
                if library
                    .dav_book(&book)
                    .map_err(|e| e.to_string())?
                    .is_none()
                {
                    return Err("That address book is no longer here.".into());
                }
                quince_sync::contacts::record_card_create_in(&mut library, &contact, &book)
                    .map_err(|e| e.to_string())?
            }
            None => {
                outbox::record_card_save(&mut library, &contact, base).map_err(|e| e.to_string())?
            }
        }
    };
    outbox::kick();
    Ok(guid)
}

/// Delete a card: gone here at once, deleted at Apple behind (outbox.rs).
#[tauri::command]
pub(crate) async fn contact_delete(guid: String, data: State<'_, Data>) -> UiResult<()> {
    {
        let mut library = data.0.lock().await;
        // The one card, not the whole book: deleting fifty people read every card fifty times,
        // each under the library's lock.
        let contact = library
            .cards_by_guid(std::slice::from_ref(&guid))
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .ok_or("That contact is no longer in the local library.")?
            .contact;
        outbox::record_contact_delete(&mut library, &contact).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// These people as a vCard file in Downloads, written by Apple. Returns where it went.
#[tauri::command]
pub(crate) async fn contacts_export(
    guids: Vec<String>,
    file_name: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> UiResult<String> {
    if guids.is_empty() {
        return Err("Choose someone to export.".into());
    }
    // Another account's cards are written as their server holds them, here; iCloud's by Apple.
    let (theirs, apple): (Vec<String>, Vec<String>) =
        guids.into_iter().partition(|g| quince_core::dav::is_dav(g));
    let mut vcard = String::new();
    if !apple.is_empty() {
        quince_sync::switch::ensure_on(&app.state::<Data>().0, "contacts").await?;
        let (http, root, params) = contacts_context(&auth).await?;
        // An export changes nothing; its tokens are read with the book on the way.
        let tokens = quince_icloud::contacts::Ledger::new();
        vcard = quince_icloud::contacts::export_vcards(
            &http, &root, params, &tokens, &apple, &file_name,
        )
        .await
        .map_err(|e| e.to_string())?;
    }
    if !theirs.is_empty() {
        let texts = app
            .state::<Data>()
            .0
            .read(move |l| {
                theirs
                    .iter()
                    .filter_map(|g| l.dav_card(g).transpose())
                    .collect::<quince_core::Result<Vec<_>>>()
            })
            .await
            .map_err(|e| e.to_string())?;
        for t in texts {
            if !vcard.is_empty() && !vcard.ends_with('\n') {
                vcard.push_str("\r\n");
            }
            vcard.push_str(&t.ics);
        }
    }
    let downloads = downloads(&app)?;
    // A name fit for a file: no folders, streams or devices smuggled in, never empty.
    let clean = if file_name.trim().trim_end_matches(".vcf").is_empty() {
        "iCloud vCards.vcf"
    } else {
        file_name.as_str()
    };
    let path = saving::save_path(&downloads, clean, "iCloud vCards.vcf")?;
    std::fs::write(&path, vcard).map_err(|e| format!("Couldn't save the vCard: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

/// Add everyone in a vCard file to Contacts. Answers how many came in, how many could not be
/// read, and how many were left out because they are in Contacts already.
#[tauri::command]
pub(crate) async fn contacts_import(
    paths: Vec<String>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<(usize, usize, usize)> {
    for path in &paths {
        grants::take_read(path)?;
    }
    let _one = CONTACTS_PASS.lock().await;
    // Every file chosen, vCard or CSV (Google Contacts, Outlook), read into cards first, so a
    // file that cannot be read stops the import before anything is sent.
    let mut cards = Vec::new();
    let mut unreadable = 0;
    for path in &paths {
        let name = || {
            std::path::Path::new(path)
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned())
        };
        let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read {}: {e}", name()))?;
        let text = quince_icloud::contacts::file_text(bytes).ok_or_else(|| {
            format!(
                "The letters in {} can't be read. Save it again as UTF-8 (in Excel, \u{201c}CSV UTF-8\u{201d}) and import it.",
                name()
            )
        })?;
        if path.to_ascii_lowercase().ends_with(".csv") {
            let (from_csv, skipped) = quince_icloud::contacts::csv_to_vcards(&text);
            cards.extend(from_csv);
            unreadable += skipped;
        } else {
            cards.extend(quince_icloud::contacts::split_vcards(&text));
        }
    }
    if cards.is_empty() {
        return Err("Those files hold no contacts.".into());
    }
    quince_sync::switch::ensure_on(&data.0, "contacts").await?;
    let (http, root, params) = contacts_context(&auth).await?;
    let (book, tokens) = quince_icloud::contacts::fetch_with_tokens(&http, &root, params.clone())
        .await
        .map_err(|e| e.to_string())?;
    // Each batch is a write that moves the book on: the next carries the tokens Apple
    // answered it with, or reads them again — never the first batch's spent ones.
    let tokens = quince_icloud::contacts::Ledger::holding(tokens);
    // Someone already in Contacts is left out, as Apple's Contacts leaves them: an export of
    // this same book imported back once doubled every person in it.
    let before = cards.len();
    cards.retain(|card| !quince_icloud::contacts::already_in(card, &book));
    let known = before - cards.len();
    if cards.is_empty() {
        return Ok((0, unreadable, known));
    }
    // In batches Apple takes in one import: well under its 10 MB, a few hundred cards each.
    let mut imported = 0;
    for batch in quince_icloud::contacts::batch_vcards(&cards, 8 * 1024 * 1024, 400) {
        let (ids, failed) =
            quince_icloud::contacts::import_vcards(&http, &root, params.clone(), &tokens, &batch)
                .await
                .map_err(|e| e.to_string())?;
        imported += ids.len();
        unreadable += failed;
    }
    settle(resync_contacts(&http, &root, params, &data).await)?;
    Ok((imported, unreadable, known))
}

/// The card that is this person's own, as the last pass stored it.
#[tauri::command]
pub(crate) async fn contact_me(data: State<'_, Data>) -> UiResult<Option<String>> {
    Ok(data
        .0
        .read(|library| library.state(quince_icloud::contacts::ME_KEY))
        .await
        .ok()
        .flatten()
        .filter(|s| !s.is_empty()))
}

/// Make this card "My Card", on every device.
#[tauri::command]
pub(crate) async fn contact_set_me(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    if quince_core::dav::is_dav(&guid) {
        return Err("My Card is one of your iCloud cards.".into());
    }
    let _one = CONTACTS_PASS.lock().await;
    quince_sync::switch::ensure_on(&data.0, "contacts").await?;
    let (http, root, params) = contacts_context(&auth).await?;
    let tokens = quince_icloud::contacts::Ledger::new();
    quince_icloud::contacts::set_me_card(&http, &root, params.clone(), &tokens, &guid)
        .await
        .map_err(|e| e.to_string())?;
    settle(resync_contacts(&http, &root, params, &data).await)
}

/// The address book, optionally filtered by name or by any stored number or address.
#[tauri::command]
pub(crate) async fn contacts_list(
    search: Option<String>,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_core::contacts::Card>> {
    data.0
        .read(|library| library.cards(search.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

/// These cards alone, whole: what Contacts reads when a pass names the cards it changed.
#[tauri::command]
pub(crate) async fn contacts_get(
    guids: Vec<String>,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_core::contacts::Card>> {
    data.0
        .read(move |library| library.cards_by_guid(&guids))
        .await
        .map_err(|e| e.to_string())
}

/// Where a contact's picture is cached on disk, named by the signature Apple gives it so a
/// changed picture lands at a new path rather than behind a stale one.
/// The edge of a served avatar.
///
/// Drawn at 26px in a list and 68px on a card, so 256 covers both on a display of any density
/// while staying a few kilobytes rather than the few hundred Apple stores.
const AVATAR_PX: u32 = 256;

/// What a picture actually is, read from its own first bytes.
///
/// Apple serves contact pictures as PNG today and said nothing about keeping to it, and a
/// cached copy on disk carries no header to consult — so the bytes are asked directly rather
/// than a type being assumed. An unrecognised one is still handed over: the webview sniffs
/// too, and the interface already falls back to initials if it cannot draw it.
pub(crate) fn image_type(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "image/heic",
        _ => "application/octet-stream",
    }
}

pub(crate) fn photo_path(dir: &std::path::Path, guid: &str, signature: &str) -> PathBuf {
    // The signature is base64 and can hold characters a filename cannot.
    let safe: String = signature
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let guid_safe: String = guid
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    // No extension: the format is Apple's to choose, and is read back from the bytes.
    // "faces": the folder before held pictures cut with the crop read upside down, and is
    // never read again.
    dir.join("faces").join(format!("{guid_safe}-{safe}"))
}

/// A contact's earlier pictures, once a new one is kept: one file per signature, and every
/// changed picture used to leave the last one behind for good.
fn forget_older_faces(kept: &std::path::Path) {
    let (Some(dir), Some(name)) = (kept.parent(), kept.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    // `<guid>-<signature>`, and the signature can hold dashes of its own: the guid is told by
    // its length. A name not of that shape is left alone.
    let Some(guid) = guid_of_face(name) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let other = e.file_name();
        let Some(other) = other.to_str() else {
            continue;
        };
        if other != name && guid_of_face(other) == Some(guid) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The contact part of a face file's name (see [`photo_path`]): a contact's guid is a UUID,
/// 36 characters.
fn guid_of_face(name: &str) -> Option<&str> {
    const UUID: usize = 36;
    (name.len() > UUID + 1 && name.as_bytes()[UUID] == b'-').then(|| &name[..UUID])
}

/// Serve a contact's picture to the interface.
///
/// Through a scheme of our own rather than over IPC: the webview loads it the way it loads
/// any image, into its own cache, so a list of a hundred people does not push a hundred
/// images through a message channel on every scroll. Fetched from Apple once and kept on
/// disk after that.
/// A picture ready to serve, and whether it is safe to let the webview keep it.
pub(crate) struct Photo {
    pub(crate) bytes: Vec<u8>,
    pub(crate) durable: bool,
}

pub(crate) async fn contact_photo(
    app: &tauri::AppHandle,
    guid: &str,
) -> Result<Photo, Box<dyn std::error::Error + Send + Sync>> {
    // Beside a sync pass: one of these per face in view, and three at a time while warming
    // after every pass, each in the writer's turn kept every window's reads queued behind
    // whatever store was running (desktop audit H1).
    let photo = app
        .state::<Data>()
        .0
        .read(|library| library.contact_photo_source(guid))
        .await?
        .ok_or("that contact has no picture")?;

    // A picture shared by the person it belongs to arrives with no signature, and Apple's
    // own preference on those is that they update themselves. With nothing to tell a cached
    // copy it has gone stale, none is kept: a stale face is worse than a second fetch.
    let dir = state_dir(app);
    let cached = photo
        .signature
        .as_deref()
        .map(|signature| photo_path(&dir, guid, signature));
    let durable = cached.is_some();
    if let Some(path) = &cached {
        if let Ok(bytes) = tokio::fs::read(path).await {
            return Ok(Photo { bytes, durable });
        }
    }

    // A picture chosen here and not yet at Apple is the image itself, as icloud.com sends it;
    // any other is fetched from Apple (quince_icloud::contacts::photo_bytes reads both).
    quince_sync::switch::ensure_on(&app.state::<Data>().0, "contacts").await?;
    let (http, params) = {
        let auth = app.state::<Auth>();
        let client = auth.client.lock().await;
        (client.http().clone(), client.service_params())
    };
    let bytes = quince_icloud::contacts::photo_bytes(&http, &params, &photo.url).await?;

    // Cut to the square its owner chose and sized for a face, off the interface's thread.
    // Apple stores these whole — one of them is 1696x2528 — and a list of them has to scroll.
    let crop = photo.crop.as_deref().and_then(quince_media::Crop::parse);
    let drawn = tokio::task::spawn_blocking(move || quince_media::avatar(&bytes, crop, AVATAR_PX))
        .await?
        .map_err(|e| Unreadable(format!("that picture could not be read: {e}")))?;

    if let Some(path) = &cached {
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await.ok();
        }
        if write_whole(path, &drawn).await.is_ok() {
            forget_older_faces(path);
        }
    }
    Ok(Photo {
        bytes: drawn,
        durable,
    })
}

/// A contact's picture that came but cannot be drawn: the same bytes will not read any better
/// next time.
#[derive(Debug)]
pub(crate) struct Unreadable(String);

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unreadable {}

/// Whether a picture failed for good: Apple no longer has it, or what it sent cannot be drawn.
/// Anything else — offline, a lapsed session, a busy server — passes, and it is asked again.
fn lasting_failure(e: &(dyn std::error::Error + Send + Sync + 'static)) -> bool {
    e.is::<Unreadable>()
        || matches!(
            e.downcast_ref::<quince_icloud::Error>(),
            Some(quince_icloud::Error::NotFound)
        )
}

/// The pictures, by contact and signature, that failed for good this run: warming after every
/// sync pass asked Apple for each of them again, every few minutes, for as long as the app ran.
/// A new picture (a new signature) is tried afresh.
static FACES_FAILED: std::sync::Mutex<std::collections::BTreeSet<(String, String)>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Fetch, in the background, every contact photo not yet on disk, so a face is already here
/// when its row is drawn rather than fetched from Apple as it scrolls into view. Three at a
/// time; one that fails is tried again after the next sync, unless it failed for good.
pub fn warm_contact_photos(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Contacts turned off in Settings' Apps Using iCloud: no face is fetched.
        if !quince_sync::switch::is_on(&app.state::<Data>().0, "contacts").await {
            return;
        }
        // Who has a picture, and which — not every card whole with every method, under the
        // lock, after every pass — and then, with the library let go, which are not on disk.
        let pictured = app
            .state::<Data>()
            .0
            .read(Library::contact_photo_signatures)
            .await
            .unwrap_or_default();
        let dir = state_dir(&app);
        let wanted: Vec<(String, String)> = tauri::async_runtime::spawn_blocking(move || {
            let failed = FACES_FAILED.lock().map(|f| f.clone()).unwrap_or_default();
            pictured
                .into_iter()
                .filter(|face| !failed.contains(face))
                .filter(|(guid, sig)| !photo_path(&dir, guid, sig).exists())
                .collect()
        })
        .await
        .unwrap_or_default();
        use futures_util::StreamExt;
        futures_util::stream::iter(wanted)
            .for_each_concurrent(3, |face| {
                let app = app.clone();
                async move {
                    if let Err(e) = contact_photo(&app, &face.0).await {
                        if lasting_failure(e.as_ref()) {
                            if let Ok(mut failed) = FACES_FAILED.lock() {
                                failed.insert(face);
                            }
                        }
                    }
                }
            })
            .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A contact's picture Apple no longer has, or one that cannot be drawn, is not asked for
    /// again after every sync; one lost to the network or a lapsed session is.
    #[test]
    fn only_a_picture_gone_for_good_stops_being_asked_for() {
        type Failure = Box<dyn std::error::Error + Send + Sync>;
        let gone: Failure = Box::new(quince_icloud::Error::NotFound);
        let unreadable: Failure = Box::new(super::Unreadable("bad bytes".into()));
        let lapsed: Failure = Box::new(quince_icloud::Error::ReauthRequired);
        let refused: Failure = Box::new(quince_icloud::Error::Protocol("401".into()));
        let other: Failure = "that contact has no picture".into();
        assert!(super::lasting_failure(gone.as_ref()));
        assert!(super::lasting_failure(unreadable.as_ref()));
        assert!(!super::lasting_failure(lapsed.as_ref()));
        assert!(!super::lasting_failure(refused.as_ref()));
        assert!(!super::lasting_failure(other.as_ref()));
    }

    /// Apple serves contact pictures as PNG, which is not what the first version of this
    /// assumed. The type is read from the bytes so a change of format is not a broken image.
    #[test]
    fn an_image_is_recognised_by_its_own_first_bytes() {
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), "image/png");
        assert_eq!(image_type(b"\xff\xd8\xff\xe0JFIF"), "image/jpeg");
        assert_eq!(image_type(b"GIF89a"), "image/gif");
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(image_type(b"\0\0\0\x18ftypheic"), "image/heic");
        assert_eq!(image_type(b"not a picture"), "application/octet-stream");
        assert_eq!(image_type(b""), "application/octet-stream", "and no panic");
    }

    /// A signature is base64 and holds `/` and `+`; a filename cannot. Two different pictures
    /// must still land on two different files.
    #[test]
    fn a_cached_picture_is_named_safely_and_uniquely() {
        let dir = std::path::Path::new("/tmp/quince");
        let one = photo_path(dir, "A-B/C", "FAhjvQxoOa/G338LIq+u7A==");
        let two = photo_path(dir, "A-B/C", "ZZhjvQxoOa/G338LIq+u7A==");
        let name = one.file_name().unwrap().to_string_lossy().to_string();
        assert!(
            name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "a filename Apple's base64 cannot break: {name}"
        );
        assert_ne!(one, two, "a new picture must not read the old one's cache");
    }

    /// A picture is written whole or not at all, and a contact keeps only its newest.
    #[tokio::test]
    async fn pictures_are_written_whole_and_one_face_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let guid = "0D8D2C3B-6C1E-4C9B-9E57-3A1B2C3D4E5F";
        let other = "1D8D2C3B-6C1E-4C9B-9E57-3A1B2C3D4E5F";
        let old = photo_path(dir.path(), guid, "first");
        let theirs = photo_path(dir.path(), other, "x");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        write_whole(&old, b"before").await.unwrap();
        write_whole(&theirs, b"someone else").await.unwrap();
        let new = photo_path(dir.path(), guid, "second");
        write_whole(&new, b"after").await.unwrap();
        forget_older_faces(&new);
        assert!(!old.exists(), "the older picture goes");
        assert_eq!(std::fs::read(&new).unwrap(), b"after");
        assert!(theirs.exists(), "another contact's stays");
        let left: Vec<_> = std::fs::read_dir(new.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 2, "no part files left behind");
        // A write that cannot land leaves nothing, not a cut-off file.
        let nowhere = dir.path().join("missing").join("x");
        assert!(write_whole(&nowhere, b"z").await.is_err());
        assert!(!nowhere.exists());
    }
}
