//! Apple Notes, read from its CloudKit zone.
//!
//! The zone mixes several record types. `Note` holds the content; `Folder` holds a name; and
//! `Note_UserSpecific` carries per-device state — crucially including whether a note was
//! deleted, which is *not* on the note itself.
//!
//! Text arrives in two shapes. Bodies are wrapped in Apple's document protobuf; titles and
//! folder names are bare UTF-8. One decoder handles both.

use crate::cloudkit::{field, share, Database, ZoneClient};
use crate::{Error, Result};
use quince_core::notes::{shared_zone_key, Note, NoteFolder, TRASH_FOLDER};
use quince_core::sharing::Place;
use serde_json::Value;

const CONTAINER: &str = "com.apple.notes";
const ZONE: &str = "Notes";

/// A picture or file added to a note (behind `attach::NOTE_ATTACH_WRITES`).
#[path = "notes_attach.rs"]
pub mod attach;
/// Password-locked notes, opened read-only.
#[path = "notes_locked.rs"]
pub mod locked;

/// The first folder in a note's `Folders` list, where it has one.
fn first_folder(record: &Value) -> Option<String> {
    record
        .pointer("/fields/Folders/value")?
        .as_array()?
        .iter()
        .find_map(|entry| entry.get("recordName")?.as_str().map(ToString::to_string))
}

fn folder_from_record(record: &Value) -> Option<NoteFolder> {
    Some(NoteFolder {
        guid: field::record_name(record)?,
        title: field::document_text(record, "TitleEncrypted").unwrap_or_else(|| "Notes".into()),
        sort_order: 0,
        // Apple Notes nests folders and keeps the link here. Neither folder Apple makes for
        // itself has one, so this account never shows it — but a folder created with one is
        // accepted and handed straight back, which is how it was confirmed. Without it,
        // somebody's filing comes out as one long list with every level jumbled together.
        parent_guid: field::reference(record, "ParentFolder"),
        shared_by: None,
    })
}

/// Whether this note's document can be rewritten without losing anything.
///
/// Apple's body is not only text: version vectors, folder links and per-device merge state
/// sit around it. The test is exact — take the text out, put the same text back, and the
/// bytes must come back identical. When they do, an edit is a surgical swap and everything
/// else survives. When they do not, there is something in this document the code does not
/// model, and saving would flatten it, so the note stays read-only.
fn can_rewrite(record: &Value) -> bool {
    let Some(encoded) = record
        .pointer("/fields/TextDataEncrypted/value")
        .and_then(Value::as_str)
    else {
        return false;
    };
    // Compares the compressed payload's own bytes, not a decoded string: the check has to
    // cover whatever whitespace the note really ends with, which reading it as text would
    // quietly trim away.
    base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded.trim())
        .ok()
        .is_some_and(|raw| crate::ckdocument::is_rewritable(&raw))
}

fn note_from_record(record: &Value) -> Option<Note> {
    let guid = field::record_name(record)?;
    let title = field::document_text(record, "TitleEncrypted");
    // Its lines as the phone draws them; the runs below move with them.
    let body = field::document_text(record, "TextDataEncrypted")
        .map(|b| crate::ckdocument::apple_line_breaks(&b).into_owned());
    // A note kept as a file is read from the file, but writing one back means sending a file,
    // which this does not do yet — so it is shown and not offered for editing.
    let from_asset = record.pointer(&format!("/fields/{FROM_ASSET}")).is_some();
    let editable = body.is_some() && can_rewrite(record) && !from_asset;

    Some(Note {
        guid,
        // `Folders` first, `Folder` only if there is no list.
        //
        // Apple carries both, and they can disagree: one note measured had
        // Folder pointing at Recently Deleted and Folders naming the real one. The phone
        // shows it where Folders says, so the list is what counts and the singular is a
        // leftover. Reading the leftover put a note the owner had taken back out of the
        // trash straight back into it here — and hid it, because deleted notes are filtered
        // from every folder view.
        folder_guid: first_folder(record).or_else(|| field::reference(record, "Folder")),
        // The stored title where there is one; otherwise the phone's rule applied to the text,
        // and "New Note" — Apple's word, not ours — only when there is no text at all.
        title: title
            .map(|t| words_only(&t))
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                body.as_deref()
                    .map(|b| title_and_snippet(b).0)
                    .filter(|t| !t.is_empty())
            })
            .unwrap_or_else(|| "New Note".into()),
        // Apple's own snippet of a note full of attachments is a row of their marks.
        snippet: field::document_text(record, "SnippetEncrypted")
            .map(|t| words_only(&t))
            .filter(|t| !t.is_empty()),
        body,
        runs: record
            .pointer("/fields/TextDataEncrypted/value")
            .and_then(Value::as_str)
            .map(crate::ckdocument::shown_runs_from_base64)
            .filter(|r| !r.is_empty())
            .and_then(|r| serde_json::to_string(&r).ok()),
        // Set from Apple's own records in `read_records` (a `PasswordProtectedNote`, or its
        // per-user record). Inferring it from a body that failed to decode would label our own
        // parsing failures as "locked", which is a claim we would not be able to stand behind.
        locked: false,
        pinned: false, // carried on the per-user record, applied below
        created_at: field::timestamp_seconds(record, "CreationDate"),
        modified_at: field::timestamp_seconds(record, "ModificationDate"),
        editable,
        etag: record
            .get("recordChangeTag")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        shared_by: None,
    })
}

/// Read notes from CloudKit into the local library.
///
/// Pass `since` to fetch only what changed; as with reminders, absence in a delta means
/// unchanged rather than deleted.
/// Said when a write would leave a note's attachments unsound (see
/// [`crate::ckdocument::attachments_sound_in_base64`]): nothing is sent.
const ATTACHMENTS_UNSOUND: &str =
    "Skykeep didn’t save this: it would have left a table or attachment in this note referenced twice, which Notes on iPhone can’t open. Nothing was changed.";

/// Refuses a change to a note or folder another account shares with this one, before anything
/// is sent: those are read here, not written yet (see `store_shared`). Every write below asks
/// it first, so no path — a window's, the phone's, the outbox's — can send one to this
/// account's own zone, where it would land as a stray copy.
fn refuse_shared<'a>(names: impl IntoIterator<Item = Option<&'a str>>) -> Result<()> {
    if names
        .into_iter()
        .flatten()
        .any(quince_core::notes::is_shared)
    {
        return Err(Error::Refused(quince_core::notes::SHARED_READ_ONLY.into()));
    }
    Ok(())
}

pub async fn sync_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    library: &mut quince_core::Library,
    since: Option<&str>,
) -> Result<(usize, usize, Option<String>)> {
    let shared = shared_zones(library)?;
    let fetched = fetch_cloudkit(http, ckdatabasews_root, params, since, &shared).await?;
    apply_cloudkit(library, fetched)
}

/// One pass over the zone, with nothing stored yet.
///
/// Split from storing so a refresh does the slow half without holding the library open —
/// every screen reads that library, and locking it for the length of a network walk is
/// what makes an app feel stuck.
pub struct NotesFetch {
    records: Vec<Value>,
    token: Option<String>,
    incremental: bool,
    /// Notes' shared database, zone by zone (#385). `None` when it could not be listed this
    /// pass, which leaves everything shared as it is stored.
    shared: Option<Vec<SharedRead>>,
}

/// One zone another account shares with this one, as one pass read it.
struct SharedRead {
    /// Its [`shared_zone_key`]: the start of every name kept here for its records.
    key: String,
    /// What was read; `None` when reading it failed, which leaves the zone as stored.
    walk: Option<crate::cloudkit::ZoneWalk>,
}

/// Where the library keeps [`SharedZones`] between passes.
pub const SHARED_KEY: &str = "notes.shared_zones";

/// What is kept of one shared zone between passes.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SharedZone {
    /// Where its change feed was read up to.
    pub cursor: Option<String>,
    /// Who shares it, from its `cloudkit.share`: a pass that carries only changes rarely
    /// carries the share again, and the notes it brings still need a name beside them.
    pub shared_by: Option<String>,
}

/// Every shared zone read before, by [`shared_zone_key`].
pub type SharedZones = std::collections::BTreeMap<String, SharedZone>;

/// The shared zones as the last pass left them, for [`fetch_cloudkit`] to carry on from.
pub fn shared_zones(library: &quince_core::Library) -> quince_core::Result<SharedZones> {
    Ok(library
        .state(SHARED_KEY)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

/// Ask Apple what changed: this account's own Notes zone from `since`, and beside it every
/// zone others share with it, each from where `shared` says it was left. Touches no local
/// state.
///
/// A note or folder someone shares with this account is not in this account's zone at all:
/// it stays in the owner's, which Apple lists in Notes' shared database (icloud.com reads it
/// for `isSharedToMe`, docs/icloud-web/notes.md). Reading only the private database is why
/// shared notes never showed (#385). A pass from the start (`since` absent) reads every
/// shared zone from the start too, so the whole library is read again together.
pub async fn fetch_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    since: Option<&str>,
    shared: &SharedZones,
) -> Result<NotesFetch> {
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params.clone());
    // Side by side, so the shared database adds no wait to a pass.
    let (walk, mut shared) = futures_util::future::join(
        client.all_records(ZONE, since),
        fetch_shared(
            http,
            ckdatabasews_root,
            params,
            since.is_some().then_some(shared),
        ),
    )
    .await;
    let mut walk = walk?;
    let whole = walk.whole();
    static MISSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static MISSED_SHARED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let all = !crate::download::come_back(
        !fill_assets(http, &mut walk.records).await && since.is_some(),
        &MISSED,
    );
    let mut missed = Vec::new();
    for (i, read) in shared.iter_mut().flatten().enumerate() {
        if let Some(w) = read.walk.as_mut() {
            if !fill_assets(http, &mut w.records).await && !w.from_start {
                missed.push(i);
            }
        }
    }
    if crate::download::come_back(!missed.is_empty(), &MISSED_SHARED) {
        // Left as they are stored, and read from the same place next time.
        for (i, read) in shared.iter_mut().flatten().enumerate() {
            if missed.contains(&i) {
                read.walk = None;
            }
        }
    }
    Ok(NotesFetch {
        records: walk.records,
        // With a note's text missed, the next pass starts where this one did and asks again:
        // moved on, the note kept its old text, or none, until it was next changed. (A first
        // pass goes on: read whole again each time, it might never end.)
        token: match since {
            Some(since) if !all => Some(since.to_string()),
            _ => walk.token,
        },
        // A walk cut short by the page cap is not the whole truth, whatever it was asked
        // for — pruning against a partial view would delete records that are perfectly fine.
        // A cursor Apple refused (expired) started the walk over from the beginning: that
        // walk is the whole zone, and rows deleted while the cursor sat unused are pruned by it.
        incremental: !whole,
        shared,
    })
}

/// Long notes' files, eight at a time: one after another, a first pass over an account with
/// many long notes waited on each download in turn. Answers whether every one that is there
/// came.
async fn fill_assets(http: &reqwest::Client, records: &mut [Value]) -> bool {
    use crate::download::{beside, Beside};
    let wanted: Vec<(usize, String)> = records
        .iter()
        .enumerate()
        .filter_map(|(i, r)| asset_url(r).map(|u| (i, u)))
        .collect();
    use futures_util::StreamExt;
    let fetched: Vec<(usize, Beside)> = futures_util::stream::iter(wanted)
        .map(|(i, url)| async move { (i, beside(http, &url).await) })
        .buffer_unordered(8)
        .collect()
        .await;
    let mut all = true;
    for (i, file) in fetched {
        match (file, records.get_mut(i)) {
            (Beside::Here(bytes), Some(record)) => put_asset_body(record, &bytes),
            (Beside::Missed, _) => all = false,
            _ => {}
        }
    }
    all
}

/// Every zone in Notes' shared database, each read from its cursor in `known` (from the start
/// where it has none, or `known` is absent). Never fails the pass: a shared database that
/// cannot be listed answers `None`, and a zone that cannot be read is marked so, and either
/// way what is stored of it stays as it is.
async fn fetch_shared(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    known: Option<&SharedZones>,
) -> Option<Vec<SharedRead>> {
    let listed = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params.clone())
        .in_database(Database::Shared)
        .zone_list()
        .await;
    let zones = match listed {
        Ok(zones) => zones,
        Err(e) => {
            quiet!("notes: shared database not listed: {e}");
            return None;
        }
    };
    let mut out = Vec::new();
    for listed in zones {
        // CloudKit finds a shared zone only by its name and owner together.
        let Some(owner) = listed.owner else {
            continue;
        };
        let zone = listed.name;
        let key = shared_zone_key(&owner, &zone);
        // Listed but not readable now: still shared, so kept as stored and not asked.
        if listed.unreadable {
            out.push(SharedRead { key, walk: None });
            continue;
        }
        let cursor = known
            .and_then(|k| k.get(&key))
            .and_then(|z| z.cursor.clone());
        let walk = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params.clone())
            .in_database(Database::Shared)
            .owned_by(Some(owner))
            .all_records(&zone, cursor.as_deref())
            .await;
        out.push(SharedRead {
            key,
            walk: walk
                .inspect_err(|e| quiet!("notes: a shared zone not read: {e}"))
                .ok(),
        });
    }
    Some(out)
}

/// The most document a note record carries inline. CloudKit limits a whole record to about a
/// megabyte; past that Apple keeps the document as a file, which this does not write yet.
const MOST_INLINE: usize = 700 * 1024;

/// Refuse a document too large to send inline, before anything is sent — the text stays on
/// screen, where a failed request midway would have left it in doubt.
fn fits_inline(document: &str) -> Result<()> {
    if document.len() > MOST_INLINE {
        return Err(Error::Protocol(
            "This note is longer than Skykeep can save to iCloud yet. Nothing was changed.".into(),
        ));
    }
    Ok(())
}

/// Marks a record whose text was fetched from its `TextDataAsset` rather than read inline.
const FROM_ASSET: &str = "_QuinceTextFromAsset";

/// Fetch a long note's text from the file Apple keeps it in.
///
/// Measured on the account: a note of about a million characters has no `TextDataEncrypted`
/// at all. The phone moved its document into `TextDataAsset`, a downloadable file holding the
/// same gzipped document, and a note read only from the inline field came out empty and
/// read-only. The file is fetched here and put where the inline text would be, so everything
/// after reads it the same way, and the record is marked so nothing tries to write it back
/// inline. A failed download leaves the note as it was: unread, never emptied.
/// One record's long text, fetched and put in place — the pass does many of these at once.
#[cfg(test)]
async fn read_asset_body(http: &reqwest::Client, record: &mut Value) {
    if let Some(url) = asset_url(record) {
        if let crate::download::Beside::Here(bytes) = crate::download::beside(http, &url).await {
            put_asset_body(record, &bytes);
        }
    }
}

fn asset_url(record: &Value) -> Option<String> {
    if field::record_type(record).as_deref() != Some("Note")
        || record.pointer("/fields/TextDataEncrypted").is_some()
    {
        return None;
    }
    record
        .pointer("/fields/TextDataAsset/value/downloadURL")
        .and_then(Value::as_str)
        .map(|u| u.replace("${f}", "note"))
}

fn put_asset_body(record: &mut Value, bytes: &[u8]) {
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    if let Some(fields) = record.get_mut("fields").and_then(Value::as_object_mut) {
        fields.insert(
            "TextDataEncrypted".into(),
            serde_json::json!({ "type": "ENCRYPTED_BYTES", "value": B64.encode(bytes) }),
        );
        fields.insert(FROM_ASSET.into(), Value::Bool(true));
    }
}

/// Store a fetched pass. Touches no network.
/// Where the document a new note is shaped from is kept.
pub const TEMPLATE_KEY: &str = "notes.document_template";

pub fn apply_cloudkit(
    library: &mut quince_core::Library,
    fetched: NotesFetch,
) -> Result<(usize, usize, Option<String>)> {
    // One pass is one change: a failure or crash part way leaves the library as it was.
    library.atomically(|library| apply_cloudkit_whole(library, fetched))
}

fn apply_cloudkit_whole(
    library: &mut quince_core::Library,
    fetched: NotesFetch,
) -> Result<(usize, usize, Option<String>)> {
    let NotesFetch {
        records,
        token,
        incremental,
        shared,
    } = fetched;

    let mut read = read_records(&records);
    let template = read.template.take();
    let sharing = std::mem::take(&mut read.sharing);
    let (folders, notes) = store_read(library, read, incremental)?;
    // Whom each note and folder reaches, beside them; a share's own record may come without
    // them (someone invited, someone leaving), so it is kept apart.
    library.set_shares(Place::NoteFolder, &sharing.folders)?;
    library.set_shares(Place::Note, &sharing.notes)?;
    // A share that names what it shares makes that place shared, whatever its own record said.
    library.set_shares(Place::NoteFolder, &sharing.roots)?;
    library.set_shares(Place::Note, &sharing.roots)?;
    library.put_shares(Place::Note, &sharing.shares, &sharing.gone, !incremental)?;
    // A full pass is the whole truth; an incremental one only carries changes, where
    // absence means unchanged rather than deleted.
    if !incremental {
        library.retain_notes(&notes)?;
    }
    if let Some(document) = template {
        library.set_state(TEMPLATE_KEY, &document)?;
    }
    if let Some(shared) = shared {
        store_shared(library, shared)?;
    }
    library.mark_synced("notes", token.as_deref())?;
    Ok((folders.len(), notes.len(), token))
}

/// What one pass's records say, before anything is stored.
#[derive(Default)]
struct Read {
    folders: Vec<NoteFolder>,
    /// Folders Apple has deleted: removed outright, or — as icloud.com's own delete leaves
    /// them on the way — flagged `Deleted`, which its folder list filters out.
    gone_folders: Vec<String>,
    template: Option<String>,
    notes: Vec<Note>,
    gone: Vec<String>,
    /// Deletion and pinning live on the per-user record, keyed by a reference to the note.
    deleted_notes: std::collections::HashSet<String>,
    pins: std::collections::HashMap<String, bool>,
    /// Apple names this record type outright, so locking is something we read rather than
    /// guess.
    locked_notes: std::collections::HashSet<String>,
    /// Tables found in this pass: id and Apple's data for it (None when gone).
    tables: Vec<(String, Option<String>)>,
    /// Whom what this pass read reaches (sharing.rs).
    sharing: SharingRead,
}

/// What one pass says of sharing: the share each note and folder it read is the root of
/// (`""` none), whom each share it read reaches, and the names of records gone (any may have
/// been a share: a tombstone doesn't say).
#[derive(Default)]
struct SharingRead {
    notes: Vec<(String, Option<String>)>,
    folders: Vec<(String, Option<String>)>,
    /// Each share's root, where the share names it: (root, the share).
    roots: Vec<(String, Option<String>)>,
    shares: Vec<(String, quince_core::sharing::Sharing)>,
    gone: Vec<String>,
}

fn read_records(records: &[Value]) -> Read {
    let mut out = Read::default();
    for record in records {
        let removed = record
            .get("deleted")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || field::flag(record, "Deleted");

        let Some(kind) = field::record_type(record) else {
            // A tombstone has a name and nothing else. Skipping them left notes deleted
            // elsewhere on screen here, and saving one of those wrote it back to Apple —
            // which is exactly how a deleted note reappears.
            if removed {
                if let Some(name) = field::record_name(record) {
                    // A tombstone does not say what it was: a folder's name is tried as a
                    // folder too — removing one this library does not have does nothing — or
                    // a folder deleted on a phone stayed in the sidebar here for good.
                    out.gone_folders.push(name.clone());
                    out.sharing.gone.push(name.clone());
                    out.gone.push(name);
                }
            }
            continue;
        };

        match kind.as_str() {
            // A locked note is a record of its own type, not a `Note` (icloud.com reads both).
            // Only `Note` was read, so a locked note never reached the library, on the phone
            // or here: it showed up only once its lock was taken off.
            "Note" | LOCKED_NOTE => {
                let Some(name) = field::record_name(record) else {
                    continue;
                };
                if removed {
                    out.gone.push(name);
                } else if kind == LOCKED_NOTE {
                    // Listed by its title, locked: its body is sealed with the note's own
                    // password, opened only when it is typed (`notes_locked`), never read,
                    // fetched or written here.
                    if let Some(mut note) = note_from_record(record) {
                        note.body = None;
                        note.runs = None;
                        note.editable = false;
                        out.locked_notes.insert(note.guid.clone());
                        out.sharing
                            .notes
                            .push((note.guid.clone(), share::kept(record)));
                        out.notes.push(note);
                    }
                } else {
                    // A document Apple wrote is worth keeping the shape of. A note created
                    // here is built from it, because one built from nothing shows on a phone
                    // as an empty note. Noticed during sync rather than fetched on demand:
                    // notes sit far enough into the zone walk that the first page of a hundred
                    // and thirty-nine records held none of them.
                    if out.template.is_none()
                        && record.pointer(&format!("/fields/{FROM_ASSET}")).is_none()
                    {
                        out.template = record
                            .pointer("/fields/TextDataEncrypted/value")
                            .and_then(Value::as_str)
                            .filter(|d| crate::ckdocument::has_merge_records(d))
                            .map(ToString::to_string);
                    }
                    if let Some(note) = note_from_record(record) {
                        out.sharing
                            .notes
                            .push((note.guid.clone(), share::kept(record)));
                        out.notes.push(note);
                    }
                }
            }
            "Folder" => {
                if removed || field::flag(record, "Deleted") {
                    out.gone_folders.extend(field::record_name(record));
                } else if let Some(folder) = folder_from_record(record) {
                    out.sharing
                        .folders
                        .push((folder.guid.clone(), share::kept(record)));
                    out.folders.push(folder);
                }
            }
            share::RECORD_TYPE => {
                if let Some(name) = field::record_name(record) {
                    if removed {
                        out.sharing.gone.push(name);
                    } else {
                        if let Some(root) = share::root(record) {
                            out.sharing.roots.push((root, Some(name.clone())));
                        }
                        out.sharing.shares.push((name, share::sharing(record)));
                    }
                }
            }
            // A table: Apple's data for it, kept beside the library's settings under its id,
            // which is what the note's text names it by. Read when shown (see
            // [`crate::table::stored`]).
            "Attachment" => {
                let Some(name) = field::record_name(record) else {
                    continue;
                };
                let uti = record
                    .pointer("/fields/UTI/value")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if uti == crate::table::UTI {
                    let data = (!removed)
                        .then(|| {
                            record
                                .pointer("/fields/MergeableDataEncrypted/value")
                                .and_then(Value::as_str)
                        })
                        .flatten()
                        .map(str::to_owned);
                    out.tables.push((name, data));
                }
            }
            // Per-user state. The note it refers to is what matters, not this record's name.
            "Note_UserSpecific" | "PasswordProtectedNote_UserSpecific" => {
                if let Some(target) = field::reference(record, "Note") {
                    if kind == "PasswordProtectedNote_UserSpecific" {
                        out.locked_notes.insert(target.clone());
                    }
                    if removed {
                        out.deleted_notes.insert(target);
                    } else {
                        // Pinned or not, as this record says: an unpin is as much news as a pin.
                        out.pins.insert(target, field::flag(record, "IsPinned"));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Store what a pass read. Answers the folders and notes it held, by name.
fn store_read(
    library: &mut quince_core::Library,
    read: Read,
    incremental: bool,
) -> Result<(Vec<String>, Vec<String>)> {
    let Read {
        folders,
        gone_folders,
        template: _,
        mut notes,
        mut gone,
        deleted_notes,
        pins,
        locked_notes,
        tables,
        sharing: _,
    } = read;
    for (name, data) in &tables {
        library.set_state(
            &crate::table::state_key(name),
            data.as_deref().unwrap_or_default(),
        )?;
    }
    // A note the owner deleted is still present as a Note record; only the per-user record
    // says so. Without this, deleted notes would keep showing.
    notes.retain(|n| !deleted_notes.contains(&n.guid));
    gone.extend(deleted_notes);
    // Pinning lives on its own record, and a pass carries only what changed: pinning a note
    // changes that record and not the note, and editing a note changes the note and not that
    // record. Read together only when both came in the same pass, a pin made here never showed
    // and an edited pinned note came back unpinned. So each half stands on its own: a note in
    // this pass keeps the pin already stored unless this pass says otherwise, and a pin in
    // this pass reaches its note whether or not the note came too.
    let stored = if incremental {
        library.note_flags()?
    } else {
        std::collections::HashMap::new()
    };
    for note in &mut notes {
        let (was_pinned, was_locked) = stored.get(&note.guid).copied().unwrap_or((false, false));
        note.pinned = pins.get(&note.guid).copied().unwrap_or(was_pinned);
        // Locked when Apple says so in this pass, or when it was and still has no text to read.
        // `|| was_locked` alone meant a note unlocked on a phone stayed locked here for good.
        note.locked = locked_notes.contains(&note.guid) || (was_locked && note.body.is_none());
    }
    let in_pass: std::collections::HashSet<String> = notes.iter().map(|n| n.guid.clone()).collect();

    // A note may reference a folder that this page did not carry; keeping the reference
    // would break the foreign key, so drop it and leave the note unfiled.
    let known: std::collections::HashSet<&str> = folders.iter().map(|f| f.guid.as_str()).collect();
    let stored: std::collections::HashSet<String> = library
        .note_folders()?
        .into_iter()
        .map(|f| f.guid)
        .collect();
    for note in &mut notes {
        if let Some(folder) = &note.folder_guid {
            if !known.contains(folder.as_str()) && !stored.contains(folder) {
                note.folder_guid = None;
            }
        }
    }

    library.put_note_folders(&folders)?;
    library.put_notes(&notes)?;
    if !gone_folders.is_empty() {
        library.remove_note_folders(&gone_folders)?;
    }
    for (guid, pinned) in &pins {
        if !in_pass.contains(guid) {
            library.set_note_pinned(guid, *pinned)?;
        }
    }
    if !gone.is_empty() {
        library.forget_notes(&gone)?;
    }
    Ok((
        folders.into_iter().map(|f| f.guid).collect(),
        notes.into_iter().map(|n| n.guid).collect(),
    ))
}

/// Store what a pass read of the shared database: each zone's notes and folders under names
/// of their own (`shared/<owner>/<zone>/…`), read-only, with who shares them beside them.
///
/// Read-only because a change to one has to be written to the owner's zone through the shared
/// database, which nothing here does yet, and has not been watched on a phone. Writing it to
/// this account's own zone instead would make a stray copy, so every change to a shared note
/// or folder is refused before it is queued (`SHARED_READ_ONLY`).
fn store_shared(library: &mut quince_core::Library, zones: Vec<SharedRead>) -> Result<()> {
    let known = shared_zones(library)?;
    let mut next = SharedZones::new();
    for SharedRead { key, walk } in zones {
        let before = known.get(&key).cloned().unwrap_or_default();
        let Some(walk) = walk else {
            // Not read this time: left as it was, to be read on from the same place.
            next.insert(key, before);
            continue;
        };
        let whole = walk.whole();
        let shared_by = share_owner(&walk.records).or(before.shared_by);
        let records: Vec<Value> = walk
            .records
            .iter()
            .filter_map(|r| localized(r, &key))
            .collect();
        let mut read = read_records(&records);
        // Never a template: a new note here is this account's, shaped by its own documents.
        read.template = None;
        let by = Some(shared_by.clone().unwrap_or_default());
        for note in &mut read.notes {
            note.editable = false;
            note.shared_by.clone_from(&by);
        }
        for folder in &mut read.folders {
            folder.shared_by.clone_from(&by);
        }
        let (folders, notes) = store_read(library, read, !whole)?;
        if whole {
            library.retain_shared(&key, &notes, &folders)?;
        }
        next.insert(
            key,
            SharedZone {
                cursor: walk.token,
                shared_by,
            },
        );
    }
    // A zone no longer listed is no longer shared with this account: left, or no longer
    // shared by its owner. What was kept of it goes, as it goes from the phone.
    let mut held: std::collections::BTreeSet<String> =
        library.shared_zones()?.into_iter().collect();
    held.extend(known.into_keys());
    for key in held.iter().filter(|k| !next.contains_key(*k)) {
        library.retain_shared(key, &[], &[])?;
    }
    let kept = serde_json::to_string(&next)
        .map_err(|e| Error::Protocol(format!("couldn't keep the shared notes' place: {e}")))?;
    library.set_state(SHARED_KEY, &kept)?;
    Ok(())
}

/// A record from a shared zone under the names this library keeps it by: its own and every
/// note or folder it points at, behind the zone's key (`shared_zone_key`). `None` for a
/// record that is left out.
///
/// Per-user records are left out: in another account's zone they need not be this account's,
/// and one read as this account's would hide or pin a note by someone else's choice. A table
/// keeps its own name, which is how the note's text finds it.
fn localized(record: &Value, zone_key: &str) -> Option<Value> {
    let kind = field::record_type(record);
    if kind
        .as_deref()
        .is_some_and(|k| k.ends_with("_UserSpecific"))
    {
        return None;
    }
    let mut r = record.clone();
    let behind = |v: &mut Value| {
        if let Some(name) = v.as_str() {
            *v = Value::String(format!("{zone_key}{name}"));
        }
    };
    if kind.as_deref() != Some("Attachment") {
        if let Some(name) = r.get_mut("recordName") {
            behind(name);
        }
    }
    for f in ["Folder", "ParentFolder", "Note"] {
        if let Some(name) = r.pointer_mut(&format!("/fields/{f}/value/recordName")) {
            behind(name);
        }
    }
    if let Some(list) = r
        .pointer_mut("/fields/Folders/value")
        .and_then(Value::as_array_mut)
    {
        for entry in list {
            if let Some(name) = entry.get_mut("recordName") {
                behind(name);
            }
        }
    }
    Some(r)
}

/// Who owns a shared zone, as a `cloudkit.share` in it names them: their name, else the
/// address Apple found them by. CloudKit gives a share its `owner` and its `participants`
/// (the owner among them, `type` OWNER), each with a `userIdentity`.
fn share_owner(records: &[Value]) -> Option<String> {
    records
        .iter()
        .filter(|r| field::record_type(r).as_deref() == Some("cloudkit.share"))
        .find_map(|share| {
            let owner = share.get("owner").or_else(|| {
                share
                    .get("participants")?
                    .as_array()?
                    .iter()
                    .find(|p| p.get("type").and_then(Value::as_str) == Some("OWNER"))
            })?;
            person_name(owner)
        })
}

fn person_name(participant: &Value) -> Option<String> {
    let who = participant.get("userIdentity")?;
    let parts = who.get("nameComponents");
    let name = ["givenName", "familyName"]
        .iter()
        .filter_map(|k| parts?.get(*k)?.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !name.is_empty() {
        return Some(name);
    }
    let lookup = who.get("lookupInfo")?;
    ["emailAddress", "phoneNumber"].iter().find_map(|k| {
        lookup
            .get(*k)?
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })
}

/// Milliseconds since the epoch, which is how CloudKit writes timestamps.
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Apple's own rule for a note's title and its preview: the first line with anything on it
/// is the title, and the next such line is the snippet.
///
/// Measured on the account: a note whose text opens with a blank line was given, by the
/// phone, the title of its first line with words on it ("Your iCloud") and the next line as
/// its preview. This had taken the first line as written, blank or not — so such a note was
/// "Untitled" here and titled on the phone, and an empty title was written for it. Deriving
/// both the phone's way is what keeps a note saved here looking, in the list on a phone,
/// exactly like one typed there.
#[must_use]
pub fn title_and_snippet(body: &str) -> (String, String) {
    // The first line with words on it, as the phone takes it — not the first line that is
    // merely not blank. A pasted note opening with a rule of box-drawing characters
    // (`━━━━`) was sent with that rule as its title, and the phone showed none.
    let mut lines = body
        .lines()
        .map(words_only)
        .filter(|l| l.chars().any(char::is_alphanumeric));
    let title = lines.next().unwrap_or_default();
    let snippet = lines.next().unwrap_or_default();
    (title, snippet)
}

/// Whether an edit from `before` to `after` leaves the note's title line — and every line
/// above it — exactly as it was.
///
/// While it does, the title Apple holds stays: it is the one the phone set, by the phone's own
/// rule, and the phone and this list show it. Worked out again here on every save, a note the
/// phone titled by a line this rule passes over (a row of emoji, say) was retitled by an edit
/// to its last line — a different title here than on the phone, for a line nobody touched.
#[must_use]
pub fn title_line_unchanged(before: &str, after: &str) -> bool {
    title_head(before) == title_head(after)
}

/// A note's text up to the end of its title line: the first line with words on it, as
/// [`title_and_snippet`] finds it — or the whole text, when no line has words.
fn title_head(body: &str) -> &str {
    let mut from = 0;
    for line in body.split('\n') {
        let end = from + line.len();
        if words_only(line).chars().any(char::is_alphanumeric) {
            return &body[..end];
        }
        from = end + 1;
    }
    body
}

/// A line of a note as words: without the marks Apple puts in the text where an attachment
/// sits (U+FFFC) or a line breaks inside a paragraph (U+2028). A table placed after a note's
/// first words made the title "frfge￼", drawn as a box in every list.
#[must_use]
pub fn words_only(line: &str) -> String {
    line.replace(['\u{FFFC}', '\u{2028}'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Save a new body onto an existing note.
///
/// The document is rewritten in place against whatever Apple currently holds, not against
/// the local copy: the note may have moved on since the last sync, and the version vectors
/// and merge state inside it belong to that newer version. Refuses outright rather than
/// writing a document it cannot reproduce, because the failure mode of guessing here is
/// losing the note's history.
pub async fn edit_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    note: &Note,
    body: &str,
) -> Result<()> {
    edit_cloudkit_from(http, ckdatabasews_root, params, note, None, body)
        .await
        .map(|_| ())
}

/// Save `body` over a note that read `base` when the editing began, and answer with the text
/// Apple now holds.
///
/// If the note has changed on another device since — Apple's text is no longer `base` — the
/// two edits are combined when they touch different parts of the note, as two people
/// editing apart would expect, and refused when they touch the same part. Writing `body`
/// regardless replaced the other device's words with ours and recorded them as deleted, so
/// they went from every device. The write itself is exact: a conflict at that moment reads
/// the note again and decides again, never resending a document built from the old one.
pub async fn edit_cloudkit_from(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    note: &Note,
    base: Option<&str>,
    body: &str,
) -> Result<String> {
    edit_rich_cloudkit_from(
        http,
        ckdatabasews_root,
        params,
        note,
        base,
        body,
        None,
        None,
    )
    .await
}

/// [`edit_cloudkit_from`], with the note's formatting as an editor shows it: `runs` describe
/// `body`, and are laid over the text Apple ends up holding — moved along with another
/// device's edit when one is merged in.
#[allow(clippy::too_many_arguments)]
pub async fn edit_rich_cloudkit_from(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    note: &Note,
    base: Option<&str>,
    body: &str,
    runs: Option<&[crate::ckdocument::Run]>,
    base_runs: Option<&[crate::ckdocument::Run]>,
) -> Result<String> {
    refuse_shared([Some(note.guid.as_str())])?;
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    for _ in 0..3 {
        let current = client
            .lookup_record(ZONE, &note.guid)
            .await?
            .ok_or_else(|| Error::Refused("Apple no longer has that note.".into()))?;
        let encoded = current
            .pointer("/fields/TextDataEncrypted/value")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Error::Refused("That note has no body Apple will let us read.".into())
            })?;
        // Its lines as this window showed them: the edit was made to that text.
        let encoded = crate::ckdocument::with_apple_line_breaks_in_base64(encoded);
        let encoded = encoded.as_ref();
        // Apple's text exactly as stored. Read through the display decoder, a note holding a
        // character that decoder declines read as empty — "everything deleted on the phone"
        // — and the merge kept only what was typed here.
        let theirs = crate::ckdocument::stored_text_from_base64(encoded).ok_or_else(|| {
            Error::Refused(
                "Skykeep couldn't read this note's text as Apple holds it, so nothing was saved."
                    .into(),
            )
        })?;
        let Some((target, rewritten)) =
            rewrite_for_save(encoded, &theirs, base, body, runs, base_runs)?
        else {
            // Apple already holds this text, set this way: nothing to write. A save that only
            // re-reads the note (it was opened, looked at) must never become a write.
            return Ok(theirs);
        };
        let (title, snippet) = title_and_snippet(&target);
        // Apple's title, exactly as it holds it, while the edit leaves the title line alone
        // (`title_line_unchanged`); the new first line's when the edit reached it.
        let held_title = current
            .pointer("/fields/TitleEncrypted")
            .filter(|_| title_line_unchanged(&theirs, &target))
            .filter(|_| {
                field::document_text(&current, "TitleEncrypted")
                    .is_some_and(|t| !words_only(&t).is_empty())
            })
            .cloned();
        let Some(tag) = current.get("recordChangeTag").and_then(Value::as_str) else {
            return Err(Error::Refused(
                "Apple did not say which version of the note it holds.".into(),
            ));
        };
        match client
            .update_record_exact(
                ZONE,
                &note.guid,
                "Note",
                tag,
                serde_json::json!({
                    "TextDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": rewritten },
                    "TitleEncrypted": held_title.unwrap_or_else(|| serde_json::json!({
                        "type": "ENCRYPTED_BYTES",
                        "value": crate::ckdocument::bare_text_to_base64(&title),
                    })),
                    "SnippetEncrypted": {
                        "type": "ENCRYPTED_BYTES",
                        "value": crate::ckdocument::bare_text_to_base64(&snippet),
                    },
                    "ModificationDate": { "type": "TIMESTAMP", "value": now_millis() },
                }),
            )
            .await
        {
            Ok(_) => return Ok(target),
            Err(Error::Conflict) => {} // changed under us: read it again and decide again
            Err(e) => return Err(e),
        }
    }
    Err(Error::Refused(
        "This note keeps changing on another device, so nothing was saved yet; your text is still here.".into(),
    ))
}

/// What a save writes over Apple's document `encoded` (whose text is `theirs`): the text it
/// ends up holding and the document to write — or `None` when that is exactly what Apple
/// already holds, text and formatting, so nothing is written at all.
///
/// The formatting goes the least invasive way that gives what the editor shows: when Apple's
/// own runs, carried over the text edit as a text-only edit carries them, already describe the
/// formatting wanted, only the text is rewritten and every other run keeps Apple's bytes —
/// how the runs happen to be cut (Apple's come in pieces, the editor's merged) never turns into
/// a rewrite. Only a real restyle writes runs.
fn rewrite_for_save(
    encoded: &str,
    theirs: &str,
    base: Option<&str>,
    body: &str,
    runs: Option<&[crate::ckdocument::Run]>,
    base_runs: Option<&[crate::ckdocument::Run]>,
) -> Result<Option<(String, String)>> {
    // What is written has its lines as the phone draws them, its runs moved with them.
    let breaks = crate::ckdocument::apple_line_breaks;
    let moved = |text: &str, runs: Option<&[crate::ckdocument::Run]>| {
        runs.map(|r| crate::ckdocument::runs_with_apple_line_breaks(text, r.to_vec()))
    };
    let (runs, base_runs) = (moved(body, runs), base.and_then(|b| moved(b, base_runs)));
    let (runs, base_runs) = (runs.as_deref(), base_runs.as_deref());
    let (body, base) = (breaks(body), base.map(breaks));
    let (body, base) = (body.as_ref(), base.as_deref());
    let target = match base {
        Some(base) if base != theirs => merge_edits(base, body, theirs).ok_or_else(|| {
            Error::Refused(
                "This note was changed on another device while you were writing, in the same place. Nothing was saved; your text is still here."
                    .into(),
            )
        })?,
        _ => body.to_string(),
    };
    // A section's id is no part of how the text is set: kept apart here, and laid on last.
    let sections = runs.map_or_else(Vec::new, |runs| {
        let here = crate::ckdocument::sections_of(body, runs);
        if target == body {
            here
        } else {
            crate::ckdocument::sections_carried(body, &here, &target)
        }
    });
    let with_sections = |doc: String| crate::ckdocument::put_sections(&doc, &sections);
    let runs = runs.map(crate::ckdocument::without_sections);
    let base_runs = base_runs.map(crate::ckdocument::without_sections);
    let (runs, base_runs) = (runs.as_deref(), base_runs.as_deref());
    let their_runs =
        crate::ckdocument::without_sections(&crate::ckdocument::runs_from_base64(encoded));
    let wanted = runs.map(|runs| {
        let laid = if target == body {
            runs.to_vec()
        } else {
            crate::ckdocument::carry_runs(body, runs, &target)
        };
        // Lines not restyled here keep what Apple holds — a tick made on the phone.
        match (base, base_runs) {
            (Some(base), Some(base_runs)) => crate::ckdocument::keep_their_formatting(
                base,
                base_runs,
                theirs,
                &their_runs,
                &target,
                &laid,
            ),
            _ => laid,
        }
    });
    if target == theirs
        && wanted
            .as_deref()
            .is_none_or(|w| same_formatting(theirs, w, &their_runs))
        && with_sections(encoded.to_string()).is_none_or(|doc| doc == encoded)
    {
        return Ok(None);
    }
    let text_only = || crate::ckdocument::replace_text_in_base64(encoded, &target);
    let rewritten = match wanted.as_deref() {
        None => text_only(),
        Some(wanted) => match text_only() {
            Some(doc)
                if same_formatting(
                    &target,
                    wanted,
                    &crate::ckdocument::runs_from_base64(&doc),
                ) =>
            {
                Some(doc)
            }
            _ => crate::ckdocument::replace_rich_in_base64(encoded, &target, wanted),
        },
    }
    .and_then(with_sections)
    .ok_or_else(|| {
        Error::Refused(
            "Skykeep can’t safely save changes to this note yet, so nothing was changed. Editing it on an Apple device is safe."
                .into(),
        )
    })?;
    fits_inline(&rewritten)?;
    if !crate::ckdocument::attachments_sound_in_base64(encoded, &rewritten) {
        return Err(Error::Refused(ATTACHMENTS_UNSOUND.into()));
    }
    Ok(Some((target, rewritten)))
}

/// `runs` over `text` in one canonical shape, so two descriptions of the same formatting
/// compare equal however they are cut: each unit takes its own character attributes and the
/// paragraph setting of the unit that ends its line (as Apple and the editor both read a
/// line's setting), a tick only on a checklist line, a list's start only on a numbered one —
/// then neighbours that differ in nothing but length are one run. An attachment's run is
/// never joined to anything: each stands for its own character. `None` when the runs do not
/// describe the text.
#[must_use]
pub fn canonical_runs(
    text: &str,
    runs: &[crate::ckdocument::Run],
) -> Option<Vec<crate::ckdocument::Run>> {
    use crate::ckdocument::Run;
    let units: Vec<u16> = text.encode_utf16().collect();
    if runs.iter().map(|r| r.length).sum::<u64>() != units.len() as u64 {
        return None;
    }
    let mut each: Vec<&Run> = Vec::with_capacity(units.len());
    for r in runs {
        each.extend(std::iter::repeat_n(r, usize::try_from(r.length).ok()?));
    }
    // Where each unit's line ends: its newline, or the text's last unit.
    let mut ends = vec![0usize; units.len()];
    let mut end = units.len().saturating_sub(1);
    for i in (0..units.len()).rev() {
        if units[i] == u16::from(b'\n') {
            end = i;
        }
        ends[i] = end;
    }
    let mut out: Vec<Run> = Vec::new();
    for (i, own) in each.iter().enumerate() {
        let line = each[ends[i]];
        let style = line.style;
        let unit = Run {
            length: 1,
            style,
            indent: line.indent,
            checked: (style == Some(103)).then(|| line.checked.unwrap_or(false)),
            start: line.start.filter(|&n| style == Some(102) && n != 1),
            quote: line.quote,
            bold: own.bold,
            italic: own.italic,
            underline: own.underline,
            strike: own.strike,
            link: own.link.clone().filter(|l| !l.is_empty()),
            attachment: own.attachment.clone(),
            emphasis: own.emphasis,
            section: None,
        };
        match out.last_mut() {
            Some(last)
                if last.attachment.is_none()
                    && unit.attachment.is_none()
                    && *last
                        == Run {
                            length: last.length,
                            ..unit.clone()
                        } =>
            {
                last.length += 1;
            }
            _ => out.push(unit),
        }
    }
    Some(out)
}

/// Whether `a` and `b` set `text` the same way: equal once both are in [`canonical_runs`]'s
/// shape. Runs that do not describe the text are never the same as anything.
#[must_use]
pub fn same_formatting(
    text: &str,
    a: &[crate::ckdocument::Run],
    b: &[crate::ckdocument::Run],
) -> bool {
    match (canonical_runs(text, a), canonical_runs(text, b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// One edit of `base`, character by character: which of its characters it removed, and what
/// it put in each gap between them (gap `i` is just before character `i`).
struct Script {
    removed: Vec<bool>,
    added: Vec<Vec<char>>,
}

/// The edit that turns `base` into `other`, as removals and additions. The unchanged start
/// and end are matched directly; the stretch between by longest common subsequence, so an
/// edit in two places reads as two edits — or, when that stretch is too large to compare
/// cheaply, as one replacement of it.
fn script(base: &[char], other: &[char]) -> Script {
    let mut removed = vec![false; base.len()];
    let mut added = vec![Vec::new(); base.len() + 1];
    let pre = base.iter().zip(other).take_while(|(a, b)| a == b).count();
    let max_suf = base.len().min(other.len()) - pre;
    let suf = base
        .iter()
        .rev()
        .zip(other.iter().rev())
        .take(max_suf)
        .take_while(|(a, b)| a == b)
        .count();
    let (b, o) = (&base[pre..base.len() - suf], &other[pre..other.len() - suf]);
    if b.len().saturating_mul(o.len()) <= 4_000_000 {
        // lcs[i][j]: the longest common subsequence of b[i..] and o[j..].
        let w = o.len() + 1;
        let mut lcs = vec![0u32; (b.len() + 1) * w];
        for i in (0..b.len()).rev() {
            for j in (0..o.len()).rev() {
                lcs[i * w + j] = if b[i] == o[j] {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < b.len() || j < o.len() {
            if i < b.len() && j < o.len() && b[i] == o[j] {
                i += 1;
                j += 1;
            } else if j < o.len() && (i == b.len() || lcs[i * w + j + 1] >= lcs[(i + 1) * w + j]) {
                added[pre + i].push(o[j]);
                j += 1;
            } else {
                removed[pre + i] = true;
                i += 1;
            }
        }
    } else {
        for r in &mut removed[pre..pre + b.len()] {
            *r = true;
        }
        added[pre + b.len()] = o.to_vec();
    }
    Script { removed, added }
}

/// Combine two edits of `base` — `mine` and `theirs` — the way Notes' own merge does: nothing
/// either side wrote is lost. What either removed goes; what either added stays, in place;
/// two additions at the same point are both kept, the other device's first, and an addition
/// both made is kept once.
///
/// It used to refuse when the two touched the same place — and a refusal was a save that did
/// not happen, with "changed on another device" over a note nobody else was really editing.
pub fn merge_edits(base: &str, mine: &str, theirs: &str) -> Option<String> {
    if mine == theirs || base == theirs {
        return Some(mine.to_string());
    }
    if base == mine {
        return Some(theirs.to_string());
    }
    let b: Vec<char> = base.chars().collect();
    let m = hunks(&script(&b, &mine.chars().collect::<Vec<_>>()), b.len());
    let t = hunks(&script(&b, &theirs.chars().collect::<Vec<_>>()), b.len());
    let mut out = String::with_capacity(mine.len().max(theirs.len()) + 16);
    let mut at = 0;
    for (from, to, mine_hunks, their_hunks) in clusters(&m, &t) {
        out.extend(&b[at..from]);
        let ours = render(&b, mine_hunks, from, to);
        let other = render(&b, their_hunks, from, to);
        if mine_hunks.is_empty() {
            out.extend(other);
        } else if their_hunks.is_empty() || ours == other {
            out.extend(ours);
        } else if let Some(both) = render_apart(&b, mine_hunks, their_hunks, from, to)
            .or_else(|| render_apart(&b, their_hunks, mine_hunks, from, to))
        {
            // Only touching: a word deleted on one side, typed beside on the other. Taken as
            // one side written over the other, the deleted word came back on every device.
            out.extend(both);
        } else if extends(&ours, &other) {
            // One is the other written further: most often Apple holding an earlier save of
            // this very text, read back late. Both kept, every save wrote the note once more
            // (a long note pasted in became five copies of itself).
            out.extend(ours);
        } else if extends(&other, &ours) {
            out.extend(other);
        } else {
            out.extend(other);
            out.extend(ours);
        }
        at = to;
    }
    out.extend(&b[at..]);
    Some(out)
}

/// One change to `base`: its characters `start..end` replaced by `text` (an insertion where
/// the two are equal).
struct Hunk {
    start: usize,
    end: usize,
    text: Vec<char>,
}

/// An edit as its separate changes, in order: each a run of removed characters with what was
/// added around and among them, or an addition alone.
fn hunks(script: &Script, len: usize) -> Vec<Hunk> {
    let mut out = Vec::new();
    let mut gap = 0;
    while gap <= len {
        if script.added[gap].is_empty() && !(gap < len && script.removed[gap]) {
            gap += 1;
            continue;
        }
        let start = gap;
        let mut text = Vec::new();
        loop {
            text.extend(&script.added[gap]);
            if gap < len && script.removed[gap] {
                gap += 1;
            } else {
                break;
            }
        }
        out.push(Hunk {
            start,
            end: gap,
            text,
        });
        // The character at `gap` stays; the next change can start no sooner than after it.
        gap += 1;
    }
    out
}

/// The two edits' changes, grouped where they meet: a group is every change on either side
/// that touches the same stretch of `base` (or the same point in it), with that stretch.
fn clusters<'a>(
    mine: &'a [Hunk],
    theirs: &'a [Hunk],
) -> Vec<(usize, usize, &'a [Hunk], &'a [Hunk])> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < mine.len() || j < theirs.len() {
        let first = match (mine.get(i), theirs.get(j)) {
            (Some(a), Some(b)) => a.start.min(b.start),
            (Some(a), None) => a.start,
            (None, Some(b)) => b.start,
            (None, None) => break,
        };
        let (i0, j0) = (i, j);
        let mut end = first;
        loop {
            if let Some(h) = mine.get(i).filter(|h| h.start <= end) {
                end = end.max(h.end);
                i += 1;
            } else if let Some(h) = theirs.get(j).filter(|h| h.start <= end) {
                end = end.max(h.end);
                j += 1;
            } else {
                break;
            }
        }
        out.push((first, end, &mine[i0..i], &theirs[j0..j]));
    }
    out
}

/// `base[from..to]` as one side's changes leave it.
fn render(base: &[char], changes: &[Hunk], from: usize, to: usize) -> Vec<char> {
    let mut out = Vec::new();
    let mut at = from;
    for h in changes {
        out.extend(&base[at..h.start]);
        out.extend(&h.text);
        at = h.end;
    }
    out.extend(&base[at..to]);
    out
}

/// `base[from..to]` with both sides' changes, when they only touch: one side only removed
/// characters (`removals`), the other only added between them (`additions`), and never
/// strictly inside a stretch removed. Both then hold, each where it was made. `None` for
/// anything else — an addition inside what the other removed keeps the typing, as before.
fn render_apart(
    base: &[char],
    removals: &[Hunk],
    additions: &[Hunk],
    from: usize,
    to: usize,
) -> Option<Vec<char>> {
    if !removals.iter().all(|h| h.text.is_empty())
        || !additions.iter().all(|h| h.start == h.end)
        || additions.iter().any(|a| {
            removals
                .iter()
                .any(|r| r.start < a.start && a.start < r.end)
        })
    {
        return None;
    }
    let mut out = Vec::new();
    let added_at = |gap: usize, out: &mut Vec<char>| {
        for a in additions.iter().filter(|a| a.start == gap) {
            out.extend(&a.text);
        }
    };
    for (gap, &c) in base.iter().enumerate().take(to).skip(from) {
        added_at(gap, &mut out);
        if !removals.iter().any(|r| r.start <= gap && gap < r.end) {
            out.push(c);
        }
    }
    added_at(to, &mut out);
    Some(out)
}

/// Whether `longer` is `shorter` with more written before or after it.
fn extends(longer: &[char], shorter: &[char]) -> bool {
    longer.len() > shorter.len() && (longer.starts_with(shorter) || longer.ends_with(shorter))
}

/// Write a new note, optionally into a folder.
///
/// Returns the record name Apple will know it by, so the caller can open it without waiting
/// for the next sync.
pub async fn create_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    folder_guid: Option<&str>,
    body: &str,
    template: Option<&str>,
) -> Result<String> {
    let record_name = new_note_name();
    create_cloudkit_named(
        http,
        ckdatabasews_root,
        params,
        &record_name,
        folder_guid,
        body,
        template,
    )
    .await?;
    Ok(record_name)
}

/// A new note's record name, chosen here before anything is sent — so a note made offline is
/// one note, under one name, however many times it is sent.
#[must_use]
pub fn new_note_name() -> String {
    // Apple names a note record with a bare uppercase UUID and nothing else. Every note on a
    // real account is shaped that way; the four that were not are the ones this app made.
    //
    // The shape is load-bearing, not cosmetic. Apple derives a second record from it —
    // `Note_UserSpecific::_<account>/<this name>` — which is where per-person state like
    // pinning lives, and the server validates that derived name. A record called `Note/<uuid>`
    // produced `Note_UserSpecific::_<account>/Note/<uuid>`, which Apple rejected outright: it
    // is why deleting a note written here used to need a forced delete, and why a note made
    // here was never quite the same kind of thing as a note made on the phone.
    uuid::Uuid::new_v4().to_string().to_uppercase()
}

/// [`create_cloudkit`] under a name chosen beforehand, exactly once: sent again — the answer
/// lost, the app closed before it heard, a queue replayed — a note Apple already holds under
/// that name is left as it is, not made twice.
pub async fn create_cloudkit_named(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    record_name: &str,
    folder_guid: Option<&str>,
    body: &str,
    template: Option<&str>,
) -> Result<()> {
    refuse_shared([Some(record_name), folder_guid])?;
    if body.trim().is_empty() {
        return Err(Error::Protocol("a note needs something in it".into()));
    }
    // A new note's lines as the phone draws them.
    let body = crate::ckdocument::apple_line_breaks(body);
    let body = body.as_ref();
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    let held = client.lookup_record(ZONE, record_name).await?;
    if held.is_some_and(|r| r.get("recordName").and_then(Value::as_str) == Some(record_name)) {
        // Made already, by an earlier send of this same create.
        return Ok(());
    }
    let stamp = now_millis();
    let (title, snippet) = title_and_snippet(body);

    // A document Apple's own reader will show. See `document_like_apples`.
    let document = document_like_apples(template, body);
    fits_inline(&document)?;

    let mut fields = serde_json::json!({
        "TextDataEncrypted": {
            "type": "ENCRYPTED_BYTES",
            "value": document,
        },
        "TitleEncrypted": {
            "type": "ENCRYPTED_BYTES",
            "value": crate::ckdocument::bare_text_to_base64(&title),
        },
        "SnippetEncrypted": {
            "type": "ENCRYPTED_BYTES",
            "value": crate::ckdocument::bare_text_to_base64(&snippet),
        },
        "CreationDate": { "type": "TIMESTAMP", "value": stamp },
        "ModificationDate": { "type": "TIMESTAMP", "value": stamp },
        // Every note Apple made carries these four and no note written here ever did. They
        // are not decoration: a client reading a note with no minimum version has nothing to
        // decide against, and Apple's own reader is stricter than this one. INT64 rather than
        // NUMBER_INT64 — the notes zone spells it the short way, and the reminders zone does
        // not, which is the sort of thing only reading the real records tells you.
        "MinimumSupportedNotesVersion": { "type": "INT64", "value": 0 },
        "AttachmentViewType": { "type": "INT64", "value": 0 },
        "PaperStyleType": { "type": "INT64", "value": 0 },
        "Deleted": { "type": "INT64", "value": 0 },
    });
    // Filed as a move files it — `Folders`, which the phone reads, beside the older `Folder`
    // — and in Apple's own "Notes" when no folder is chosen, since Apple has no "none".
    // `Folder` alone left a note made here in a different folder on the phone than here.
    if let Some(filing) = filed_in(&client, folder_guid.unwrap_or(DEFAULT_FOLDER)).as_object() {
        for key in ["Folder", "Folders", "FoldersModificationDate"] {
            if let Some(v) = filing.get(key) {
                fields[key] = v.clone();
            }
        }
    }
    client
        .create_record(ZONE, record_name, "Note", fields)
        .await?;
    Ok(())
}

/// A note's text in a document Apple's own reader will show.
///
/// A document built from nothing — text, one attribute run, the version fields — is read back
/// here perfectly and shows on a phone as an empty note. Laying one beside a note Apple wrote
/// says why: inside the note message Apple keeps a handful of merge records, and ours had none.
///
/// ```text
/// Apple's   note [ text, 3,3,3,3,3,3,3, 4, 5 ]
/// ours      note [ text,                   5 ]
/// ```
///
/// Those records say which writer produced which stretch of text, and field 4 names the writer
/// with a UUID. Synthesising a plausible-looking set was tried and the phone still showed
/// nothing; what works is taking a document Apple already wrote and swapping only the text —
/// the same operation an edit performs, which has always worked.
///
/// Copying them is not the sleight of hand it first looks like. Field 4 identifies the writer,
/// and a phone stamps every note it makes with the same one, so notes sharing a writer is the
/// normal case rather than a collision. Each note's records are its own and reference nothing
/// outside it.
///
/// An account with no note to learn from — a new one — gets a document built from scratch.
/// That is the shape that does not render, and there is nothing better to be had until the
/// account has one note on it; the alternative is refusing to create a note at all.
///
/// Tried and rejected along the way: copying `ReplicaIDToUserIDEncrypted` and
/// `ReplicaIDToNotesVersionDataEncrypted`, which are identical on every note on an account and
/// so looked like a registry worth stamping onto a new one. Apple drops them silently on a
/// write. They are the server's to keep, not a client's to set — and notes that lack them
/// render perfectly, so they were never the reason.
fn document_like_apples(template: Option<&str>, body: &str) -> String {
    template
        .filter(|document| crate::ckdocument::has_merge_records(document))
        // The borrowed note's history goes; the writer stays. Carrying another note's record
        // of which stretch of text came from where made a phone show a short note as the same
        // word repeated, with gaps where the arithmetic ran off the end of it.
        .and_then(crate::ckdocument::without_history)
        .and_then(|document| crate::ckdocument::replace_text_in_base64(&document, body))
        // Another note's tables are never a new note's: a reference carried over would be one
        // attachment in two notes, which Notes on a phone cannot open.
        .filter(|document| !crate::ckdocument::has_attachments_in_base64(document))
        .unwrap_or_else(|| crate::ckdocument::text_to_base64(body))
}

/// Move a note into a folder, or out of every folder.
pub async fn move_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    note: &Note,
    folder_guid: Option<&str>,
) -> Result<()> {
    refuse_shared([Some(note.guid.as_str()), folder_guid])?;
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    let kind = kept_as(&client, &note.guid).await?;
    client
        .update_record(
            ZONE,
            &note.guid,
            &kind,
            note.etag.as_deref(),
            filed_in(&client, folder_guid.unwrap_or(DEFAULT_FOLDER)),
        )
        .await?;
    Ok(())
}

/// A folder's title as icloud.com writes it: the UTF-8 bytes, base64, nothing else
/// (`FolderEncodings` in its bundle) — not the gzip a note's title is sent in.
fn plain_title(title: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(title.as_bytes())
}

/// Make a folder, as icloud.com's New Folder does: a `Folder` record with its title (plain
/// UTF-8, base64 — "encrypted" in name only) and, when it sits inside another, a
/// `ParentFolder` reference. Returns the record name, a client-made UUID as icloud.com uses.
pub async fn create_folder_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    title: &str,
    parent: Option<&str>,
) -> Result<String> {
    refuse_shared([parent])?;
    let title = title.trim();
    if title.is_empty() {
        return Err(Error::Refused("A folder needs a name.".into()));
    }
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    let name = uuid::Uuid::new_v4().to_string();
    // As every folder on a real account carries it, Apple's own two included.
    let mut fields = serde_json::json!({
        "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": plain_title(title) },
        "MinimumSupportedNotesVersion": { "type": "INT64", "value": 0 },
    });
    if let Some(parent) = parent {
        fields["ParentFolder"] = client.reference_to(ZONE, parent);
    }
    client.create_record(ZONE, &name, "Folder", fields).await?;
    Ok(name)
}

/// Rename a folder: its title, written over what Apple holds now. Apple's own two cannot be.
pub async fn rename_folder_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    guid: &str,
    title: &str,
) -> Result<()> {
    refuse_shared([Some(guid)])?;
    let title = title.trim();
    if guid == DEFAULT_FOLDER || guid == quince_core::notes::TRASH_FOLDER {
        return Err(Error::Refused(
            "Apple's own folders keep their names.".into(),
        ));
    }
    if title.is_empty() {
        return Err(Error::Refused("A folder needs a name.".into()));
    }
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    let current = client
        .lookup_record(ZONE, guid)
        .await?
        .ok_or_else(|| Error::Refused("That folder is no longer in iCloud.".into()))?;
    let tag = current.get("recordChangeTag").and_then(Value::as_str);
    client
        .update_record(
            ZONE,
            guid,
            "Folder",
            tag,
            serde_json::json!({
                "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": plain_title(title) },
                "TitleModificationDate": { "type": "TIMESTAMP", "value": now_millis() },
            }),
        )
        .await?;
    Ok(())
}

/// Delete a folder as icloud.com does: every note in it — and in every folder inside it —
/// goes to Recently Deleted first, then the folder records go, deepest first. The folder
/// itself has to be removed outright: measured on a real account, CloudKit refuses a
/// `Deleted` flag on a folder ("Field Deleted not found in Folder"), and icloud.com's own
/// delete ends the same way. Nothing a person wrote is in a folder record — its notes are
/// all safe in Recently Deleted before it goes — and a failure part-way loses nothing.
pub async fn delete_folder_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    all_known: &[NoteFolder],
    notes_known: &[Note],
    guid: &str,
) -> Result<()> {
    refuse_shared([Some(guid)])?;
    if guid == DEFAULT_FOLDER || guid == quince_core::notes::TRASH_FOLDER {
        return Err(Error::Refused(
            "Apple's own folders can't be deleted.".into(),
        ));
    }
    // The folders and notes as Apple holds them now, not as this computer last read them: a
    // note filed in the folder on a phone since the last sync was not in the list this was
    // handed, was not moved to Recently Deleted, and was left filed in a folder that no longer
    // existed. Without a fresh answer nothing is deleted.
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params.clone());
    let walk = client.all_records(ZONE, None).await?;
    let fresh_folders: Vec<NoteFolder> = walk
        .records
        .iter()
        .filter(|r| r["recordType"] == "Folder")
        .filter_map(folder_from_record)
        .collect();
    let fresh_notes: Vec<Note> = walk
        .records
        .iter()
        .filter(|r| r["recordType"] == "Note")
        .filter_map(note_from_record)
        .collect();
    let (all, notes) = if walk.complete {
        (&fresh_folders[..], &fresh_notes[..])
    } else {
        return Err(Error::Refused("Couldn't read all of this folder from iCloud just now, so nothing was deleted — try again.".into()));
    };
    let _ = (all_known, notes_known);
    // This folder, then every folder under it, deepest last.
    let mut doomed = vec![guid.to_string()];
    let mut i = 0;
    while i < doomed.len() {
        let parent = doomed[i].clone();
        doomed.extend(
            all.iter()
                .filter(|f| f.parent_guid.as_deref() == Some(parent.as_str()))
                .map(|f| f.guid.clone()),
        );
        i += 1;
    }
    for note in notes.iter().filter(|n| {
        n.folder_guid
            .as_deref()
            .is_some_and(|f| doomed.iter().any(|d| d == f))
    }) {
        move_cloudkit(
            http,
            ckdatabasews_root,
            params.clone(),
            note,
            Some(quince_core::notes::TRASH_FOLDER),
        )
        .await?;
    }
    for folder in doomed.iter().rev() {
        if client.lookup_record(ZONE, folder).await?.is_some() {
            client.delete_record(ZONE, folder).await?;
        }
    }
    Ok(())
}

/// Apple's own "Notes" folder, where a note filed nowhere in particular lives.
pub const DEFAULT_FOLDER: &str = "DefaultFolder-CloudKit";

/// The fields that put a note in a folder, as the phone writes them.
///
/// The phone reads `Folders`, a list; `Folder` is an older single reference it keeps beside
/// it. Only `Folder` was written here, so a note moved in this app stayed where it was on the
/// phone — and a note "deleted" here by moving it would have too. Both are written, with the
/// date the phone stamps on a move. A note is always in some folder: Apple has no "none".
fn filed_in(client: &ZoneClient<'_>, folder: &str) -> Value {
    let reference = client.reference_to(ZONE, folder);
    serde_json::json!({
        "Folder": reference,
        "Folders": { "type": "REFERENCE_LIST", "value": [reference["value"].clone()] },
        "FoldersModificationDate": { "type": "TIMESTAMP", "value": now_millis() },
        "ModificationDate": { "type": "TIMESTAMP", "value": now_millis() },
    })
}
/// The name of the record that holds one person's state for a note — whether it is pinned.
///
/// Measured on the account: `Note_UserSpecific::<owner>/Private::Notes::<owner>::<note>`,
/// where the owner is the zone's. Apple validates it, so it is built exactly, never guessed.
fn user_specific_name(owner: &str, note_guid: &str) -> String {
    format!("Note_UserSpecific::{owner}/Private::Notes::{owner}::{note_guid}")
}

/// Said when a locked note has no per-user record to pin it on.
pub const PIN_LOCKED_ELSEWHERE: &str = "Pin this locked note on your iPhone, iPad or Mac.";

/// The record type Apple keeps a locked note under.
const LOCKED_NOTE: &str = "PasswordProtectedNote";

/// The type Apple keeps a note's record under now: `Note`, or [`LOCKED_NOTE`] for one locked
/// (on a phone since, perhaps). A write naming the other type is refused, so each write asks.
async fn kept_as(client: &ZoneClient<'_>, guid: &str) -> Result<String> {
    Ok(client
        .lookup_record(ZONE, guid)
        .await?
        .and_then(|r| field::record_type(&r))
        .unwrap_or_else(|| "Note".into()))
}

/// Pin a note, or unpin it, the way the phone does.
///
/// Pinning is not on the note: it is `IsPinned` on the per-user record beside it. That
/// record is updated where Apple already made one, and made — under the name Apple would
/// give it — for a note that has none yet. The note itself is not touched.
pub async fn pin_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    note: &Note,
    pinned: bool,
) -> Result<()> {
    refuse_shared([Some(note.guid.as_str())])?;
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    let record = client
        .lookup_record(ZONE, &note.guid)
        .await?
        .ok_or_else(|| Error::Protocol("that note is no longer in iCloud".into()))?;
    let owner = record
        .pointer("/zoneID/ownerRecordName")
        .or_else(|| record.pointer("/created/userRecordName"))
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Protocol("iCloud did not say whose note this is".into()))?
        .to_string();
    let name = user_specific_name(&owner, &note.guid);
    let flag = serde_json::json!({ "IsPinned": { "type": "INT64", "value": i64::from(pinned) } });
    let locked = field::record_type(&record).as_deref() == Some(LOCKED_NOTE);

    // A locked note's per-user record is a `PasswordProtectedNote_UserSpecific`, named the
    // same way under its own type. Whichever Apple holds is updated as the type it is.
    let mut existing = client.lookup_record(ZONE, &name).await?;
    let mut held_as = name.clone();
    if existing.is_none() && locked {
        held_as = name.replacen("Note_UserSpecific", "PasswordProtectedNote_UserSpecific", 1);
        existing = client.lookup_record(ZONE, &held_as).await?;
    }
    if let Some(existing) = existing {
        let tag = existing.get("recordChangeTag").and_then(Value::as_str);
        let kind = field::record_type(&existing).unwrap_or_else(|| "Note_UserSpecific".into());
        client
            .update_record(ZONE, &held_as, &kind, tag, flag)
            .await?;
    } else if locked {
        // Not made here: what a phone makes for a locked note has not been seen, and a record
        // made in the wrong shape would sit beside the note for good.
        return Err(Error::Refused(PIN_LOCKED_ELSEWHERE.into()));
    } else {
        let mut fields = flag;
        fields["Note"] = client.reference_to(ZONE, &note.guid);
        fields["Note"]["value"]["action"] = Value::from("NONE");
        fields["Folder"] =
            client.reference_to(ZONE, note.folder_guid.as_deref().unwrap_or(DEFAULT_FOLDER));
        fields["Folder"]["value"]["action"] = Value::from("NONE");
        fields["Deleted"] = serde_json::json!({ "type": "INT64", "value": 0 });
        fields["IsSystemPaper"] = serde_json::json!({ "type": "INT64", "value": 0 });
        client
            .create_record(ZONE, &name, "Note_UserSpecific", fields)
            .await?;
    }
    Ok(())
}

/// Delete a note the way the phone does.
///
/// This used to remove the record outright, which on iCloud is final: no Recently Deleted, no
/// thirty days, nothing on any device to recover — several notes were lost that way. Measured
/// on the account, the phone never does that. Deleting files a note in `TrashFolder-CloudKit`
/// with `Deleted` still 0, and that is Recently Deleted; deleting it again from there sets
/// `Deleted` to 1 and leaves the record for Apple to clear. Nothing here removes a record.
pub async fn delete_cloudkit(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    note: &Note,
) -> Result<()> {
    refuse_shared([Some(note.guid.as_str())])?;
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    let kind = kept_as(&client, &note.guid).await?;
    if note.folder_guid.as_deref() == Some(TRASH_FOLDER) {
        // Already in Recently Deleted: this is "Delete Now". Apple marks the record rather
        // than removing it, and so does this — only while Apple still has it there. Recovered
        // on the phone since this window last looked, it is a live note, and deleting it
        // for good would destroy what someone just chose to keep.
        let still_there = std::sync::atomic::AtomicBool::new(true);
        client
            .edit_record(ZONE, &note.guid, &kind, |current| {
                let in_trash = current
                    .pointer("/fields/Folders/value")
                    .and_then(Value::as_array)
                    .is_some_and(|f| {
                        f.iter().any(|r| {
                            r.get("recordName").and_then(Value::as_str) == Some(TRASH_FOLDER)
                        })
                    })
                    || current
                        .pointer("/fields/Folder/value/recordName")
                        .and_then(Value::as_str)
                        == Some(TRASH_FOLDER);
                if !in_trash {
                    still_there.store(false, std::sync::atomic::Ordering::Relaxed);
                    return None;
                }
                Some(serde_json::json!({
                    "Deleted": { "type": "INT64", "value": 1 },
                    "ModificationDate": { "type": "TIMESTAMP", "value": now_millis() },
                }))
            })
            .await?;
        if !still_there.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Error::Refused(
                "This note was recovered on another device, so it was kept.".into(),
            ));
        }
        return Ok(());
    }
    // Delete means Recently Deleted, where it waits thirty days to be recovered.
    let fields = filed_in(&client, TRASH_FOLDER);
    client
        .update_record(ZONE, &note.guid, &kind, note.etag.as_deref(), fields)
        .await?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ckdocument::Run;

    fn plain(length: u64) -> Run {
        Run {
            length,
            ..Run::default()
        }
    }

    fn attached(id: &str) -> Run {
        Run {
            attachment: Some(id.into()),
            ..plain(1)
        }
    }

    /// Shaped like his "Attachments" note (text made generic): Apple's runs in pieces — a word
    /// split in two, a sentence in five — and the editor's, the same formatting merged.
    #[test]
    fn runs_cut_differently_are_the_same_formatting() {
        let text = "Attachments\n\u{FFFC}\n\u{FFFC}\nA few words to try it out \n\u{FFFC}";
        let apple = vec![
            plain(10),
            plain(1),
            plain(1),
            attached("A1"),
            plain(1),
            attached("A2"),
            plain(1),
            plain(2),
            plain(10),
            plain(8),
            plain(5),
            plain(1),
            plain(1),
            attached("A3"),
        ];
        let editor = vec![
            plain(12),
            attached("A1"),
            plain(1),
            attached("A2"),
            plain(1 + 26 + 1),
            attached("A3"),
        ];
        assert!(same_formatting(text, &apple, &editor));
        assert_eq!(canonical_runs(text, &apple), canonical_runs(text, &editor));
        // Bold on one word is a difference; so is an attachment moved or dropped.
        let mut bold = editor.clone();
        bold.splice(
            4..5,
            [
                plain(1),
                Run {
                    bold: true,
                    ..plain(2)
                },
                plain(26),
            ],
        );
        assert!(!same_formatting(text, &apple, &bold));
        let mut moved = editor.clone();
        moved[1] = attached("A2");
        moved[3] = attached("A1");
        assert!(!same_formatting(text, &apple, &moved));
        let mut dropped = editor.clone();
        dropped[1] = plain(1);
        assert!(!same_formatting(text, &apple, &dropped));
        // A line's setting is its newline's: a stray style on a character inside it is not one.
        let stray = vec![
            Run {
                style: Some(1),
                ..plain(5)
            },
            plain(5),
            plain(2),
            attached("A1"),
            plain(1),
            attached("A2"),
            plain(28),
            attached("A3"),
        ];
        assert!(same_formatting(text, &stray, &editor));
        // Runs that do not describe the text are never the same as anything.
        assert!(!same_formatting(text, &editor[..2], &editor[..2]));
    }

    /// A document as a phone leaves one: a title, pictures each on a line of their own (their
    /// runs stamped, so Apple's runs come in pieces), a sentence, a last picture.
    fn fixture() -> String {
        let mut doc =
            crate::ckdocument::text_to_base64("Attachments\nA few words to try it out \n");
        for (i, at) in [12u64, 14, 16].into_iter().enumerate() {
            doc = crate::ckdocument::insert_attachment_in_base64(
                &doc,
                at,
                &format!("00000000-0000-4000-8000-00000000000{i}"),
                "public.jpeg",
                10 + i as u64,
            )
            .expect("placed")
            .0;
        }
        doc
    }

    /// Opening a note and leaving it — a "save" of exactly what Apple holds, its runs merged as
    /// the editor merges them — writes nothing.
    #[test]
    fn a_save_that_changes_nothing_writes_nothing() {
        let doc = fixture();
        let text = crate::ckdocument::stored_text_from_base64(&doc).unwrap();
        let apple = crate::ckdocument::runs_from_base64(&doc);
        let editor = canonical_runs(&text, &apple).unwrap();
        assert_ne!(
            apple.len(),
            editor.len(),
            "the fixture's runs come in pieces"
        );
        assert!(
            rewrite_for_save(&doc, &text, Some(&text), &text, Some(&editor), Some(&apple))
                .unwrap()
                .is_none()
        );
        assert!(rewrite_for_save(&doc, &text, None, &text, None, None)
            .unwrap()
            .is_none());
    }

    /// A real edit writes the text, and every run it did not touch keeps Apple's bytes: the
    /// editor's merged runs never re-cut or rewrite the rest of the note.
    #[test]
    fn a_real_edit_keeps_every_other_run_byte_for_byte() {
        let doc = fixture();
        let text = crate::ckdocument::stored_text_from_base64(&doc).unwrap();
        let apple = crate::ckdocument::runs_from_base64(&doc);
        let editor = canonical_runs(&text, &apple).unwrap();
        let at = text.find("out ").unwrap() + 3;
        let typed = format!("{}!{}", &text[..at], &text[at..]);
        let mine = crate::ckdocument::carry_runs(&text, &editor, &typed);
        let (kept, written) =
            rewrite_for_save(&doc, &text, Some(&text), &typed, Some(&mine), Some(&apple))
                .unwrap()
                .expect("an edit is written");
        assert_eq!(kept, typed);
        let raw = |d: &str| {
            use base64::Engine;
            crate::ckdocument::debug_attribute_runs(
                &base64::engine::general_purpose::STANDARD.decode(d).unwrap(),
            )
        };
        let (before, after) = (raw(&doc), raw(&written));
        assert_eq!(before.len(), after.len(), "the runs were re-cut");
        let changed: Vec<usize> = (0..before.len())
            .filter(|&i| before[i] != after[i])
            .collect();
        assert_eq!(
            changed.len(),
            1,
            "only the run typed into changes: {changed:?}"
        );
        let i = changed[0];
        assert_eq!(
            crate::ckdocument::debug_run_length(&after[i]),
            crate::ckdocument::debug_run_length(&before[i]) + 1
        );
        assert!(same_formatting(
            &typed,
            &crate::ckdocument::runs_from_base64(&written),
            &mine
        ));
        // What the save wrote before: the editor's runs laid over the whole note, which re-cut
        // and re-encoded runs nobody touched.
        let old = crate::ckdocument::replace_rich_in_base64(&doc, &typed, &mine).unwrap();
        let old = raw(&old);
        assert!(
            old.len() != before.len()
                || (0..before.len()).filter(|&i| before[i] != old[i]).count() > 1,
            "the old path rewrote only the edited run; this test would not catch the bug"
        );
    }

    /// A heading added elsewhere just above one that is linked to keeps an id of its own: neither
    /// link goes to the other's heading, though the two begin with the same letter.
    #[test]
    fn a_heading_added_above_never_takes_the_ones_id() {
        use crate::ckdocument::{sections_carried, sections_of};
        let budget = uuid::Uuid::from_u128(0x1111);
        let (from, to) = ("Budget\nrent\n", "Bills\nnew\nBudget\nrent\nmore\n");
        assert_eq!(sections_carried(from, &[(0, budget)], to), [(10, budget)]);
        // Taken out there: its id goes to no other line.
        assert!(sections_carried(from, &[(0, budget)], "rent\n").is_empty());
        // Return before the heading: its words keep the id, not the blank line above.
        let heading = Run {
            length: 8,
            style: Some(1),
            section: Some(budget.to_string()),
            ..Run::default()
        };
        assert_eq!(sections_of("\nBudget\n", &[heading]), [(1, budget)]);
    }

    /// A link to a section holds only while the heading keeps its id: read from Apple's
    /// document, kept by an edit elsewhere in the note, and written when a heading linked to
    /// for the first time is given one — with nothing else of the note changed by it.
    #[test]
    fn a_heading_keeps_the_id_a_link_names() {
        use crate::ckdocument::{put_sections, runs_from_base64, sections_of, without_sections};
        let text = "Plan\nintro\nBudget\nrent\n";
        let head = |length, style| Run {
            length,
            style: Some(style),
            ..Run::default()
        };
        let styled = [head(5, 0), plain(6), head(7, 1), plain(5)];
        let doc =
            crate::ckdocument::add_merge_records_for_test(&crate::ckdocument::text_to_base64(text));
        let doc = crate::ckdocument::replace_rich_in_base64(&doc, text, &styled).expect("styled");
        let budget = uuid::Uuid::from_u128(0x1111);
        let apples = put_sections(&doc, &[(11, budget)]).expect("given an id");
        let apple = runs_from_base64(&apples);
        assert_eq!(sections_of(text, &apple), [(11, budget)]);
        assert!(same_formatting(text, &apple, &styled));

        // Typing under it, from an editor that knows the id and from one that does not.
        let typed = "Plan\nintro\nBudget\nrent 40\n";
        for section in [apple[2].section.clone(), None] {
            let mut mine = apple.clone();
            mine[2].section = section;
            mine[3].length += 3;
            let (_, written) =
                rewrite_for_save(&apples, text, Some(text), typed, Some(&mine), Some(&apple))
                    .unwrap()
                    .expect("a change");
            assert_eq!(
                sections_of(typed, &runs_from_base64(&written)),
                [(11, budget)]
            );
        }

        // The title linked to for the first time, while a line above Budget grew elsewhere.
        let theirs = "Plan\nintro more\nBudget\nrent\n";
        let elsewhere = crate::ckdocument::replace_text_in_base64(&apples, theirs).unwrap();
        let plan = uuid::Uuid::from_u128(0x2222);
        let mut mine = apple.clone();
        mine[0].section = Some(plan.to_string());
        let (kept, written) = rewrite_for_save(
            &elsewhere,
            theirs,
            Some(text),
            text,
            Some(&mine),
            Some(&apple),
        )
        .unwrap()
        .expect("a change");
        assert_eq!(kept, theirs);
        let after = runs_from_base64(&written);
        assert_eq!(sections_of(theirs, &after), [(0, plan), (16, budget)]);
        assert_eq!(
            without_sections(&after),
            without_sections(&runs_from_base64(&elsewhere))
        );
        // Again, with nothing left to change: nothing is written.
        assert!(rewrite_for_save(
            &written,
            theirs,
            Some(theirs),
            theirs,
            Some(&after),
            Some(&after)
        )
        .unwrap()
        .is_none());
    }

    /// A note with text pasted from Windows in it, as Apple holds one: a phone's document with
    /// its merge records, `\r\n` and a bare `\r` between lines, a checklist and a picture.
    fn windows_pasted() -> String {
        let text = "Shopping\r\nmilk\r\neggs\rbread\n\u{1F95A} done\r\n";
        let doc =
            crate::ckdocument::add_merge_records_for_test(&crate::ckdocument::text_to_base64(text));
        let units = |s: &str| s.encode_utf16().count() as u64;
        // A title; "milk\r\neggs\rbread\n" a checklist; the rest body.
        let runs = vec![
            Run {
                length: units("Shopping\r\n"),
                style: Some(0),
                ..Run::default()
            },
            Run {
                length: units("milk\r\neggs\rbread\n"),
                style: Some(103),
                checked: Some(false),
                ..Run::default()
            },
            plain(units("\u{1F95A} done\r\n")),
        ];
        let doc = crate::ckdocument::replace_rich_in_base64(&doc, text, &runs).expect("styled");
        crate::ckdocument::insert_attachment_in_base64(
            &doc,
            units("Shopping\r\nmilk\r\neggs\rbread\n"),
            "00000000-0000-4000-8000-000000000001",
            "public.jpeg",
            7,
        )
        .expect("placed")
        .0
    }

    fn rewritable(doc: &str) -> String {
        use base64::Engine;
        crate::ckdocument::debug_rewritable(
            &base64::engine::general_purpose::STANDARD
                .decode(doc)
                .unwrap(),
        )
    }

    /// Read: every `\r\n` and bare `\r` is a line, as on the phone, and the runs still describe
    /// the text in UTF-16 units — each line keeps its own setting.
    #[test]
    fn windows_line_breaks_read_as_lines_with_their_runs() {
        let doc = windows_pasted();
        assert_eq!(rewritable(&doc), "ok");
        let note = note_from_record(&json!({
            "recordName": "N", "recordType": "Note",
            "fields": { "TextDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": doc } },
        }))
        .unwrap();
        let body = note.body.unwrap();
        assert_eq!(
            body,
            "Shopping\nmilk\neggs\nbread\n\u{FFFC}\n\u{1F95A} done\n"
        );
        let runs: Vec<Run> = serde_json::from_str(&note.runs.unwrap()).unwrap();
        assert_eq!(
            runs.iter().map(|r| r.length).sum::<u64>(),
            body.encode_utf16().count() as u64
        );
        // Line by line: the title, three checklist items, the picture, the body.
        let canon = canonical_runs(&body, &runs).expect("the runs describe the text");
        let lines: Vec<(Option<u64>, u64)> = canon.iter().map(|r| (r.style, r.length)).collect();
        assert_eq!(lines[0], (Some(0), 9), "{lines:?}");
        assert_eq!(lines[1], (Some(103), 16), "{lines:?}");
        assert!(canon.iter().any(|r| r.attachment.is_some()));
        // A note with no carriage return is read exactly as before.
        let plain_doc = fixture();
        assert_eq!(
            crate::ckdocument::shown_runs_from_base64(&plain_doc),
            crate::ckdocument::runs_from_base64(&plain_doc)
        );
    }

    /// Write: a one-word edit to such a note sends its lines as the phone draws them, its
    /// merge records still describing the text unit for unit, the picture still in one place,
    /// and every line still set as it was.
    #[test]
    fn an_edit_writes_windows_line_breaks_as_apples() {
        let doc = windows_pasted();
        let encoded = crate::ckdocument::with_apple_line_breaks_in_base64(&doc);
        assert_eq!(rewritable(&encoded), "ok");
        let theirs = crate::ckdocument::stored_text_from_base64(&encoded).unwrap();
        assert!(!theirs.contains('\r'));
        // The rewrite and the reading agree on where every run falls.
        assert!(same_formatting(
            &theirs,
            &crate::ckdocument::runs_from_base64(&encoded),
            &crate::ckdocument::shown_runs_from_base64(&doc),
        ));
        assert!(crate::ckdocument::attachments_sound_in_base64(
            &doc, &encoded
        ));

        let shown = crate::ckdocument::shown_text_from_base64(&doc).unwrap();
        assert_eq!(shown, theirs);
        let runs = crate::ckdocument::shown_runs_from_base64(&doc);
        // One word typed, and a line pasted with a Windows line break.
        let typed = shown
            .replace("milk", "oat milk")
            .replace("done", "done\r\nnext");
        let mine = crate::ckdocument::carry_runs(&shown, &runs, &shown.replace("milk", "oat milk"));
        let mine = crate::ckdocument::carry_runs(
            &shown.replace("milk", "oat milk"),
            &mine,
            &typed.replace("\r\n", "\r\r"),
        );
        let (kept, written) = rewrite_for_save(
            &encoded,
            &theirs,
            Some(&shown),
            &typed.replace("\r\n", "\r\r"),
            Some(&mine),
            Some(&runs),
        )
        .unwrap()
        .expect("an edit is written");
        assert_eq!(
            kept,
            "Shopping\noat milk\neggs\nbread\n\u{FFFC}\n\u{1F95A} done\n\nnext\n"
        );
        assert_eq!(
            crate::ckdocument::stored_text_from_base64(&written).as_deref(),
            Some(kept.as_str())
        );
        assert_eq!(rewritable(&written), "ok");
        assert!(crate::ckdocument::attachments_sound_in_base64(
            &doc, &written
        ));
        let read = crate::ckdocument::runs_from_base64(&written);
        assert_eq!(
            read.iter().map(|r| r.length).sum::<u64>(),
            kept.encode_utf16().count() as u64
        );
        assert_eq!(read[0].style, Some(0));
        assert!(read
            .iter()
            .any(|r| r.style == Some(103) && r.checked == Some(false)));

        // A CRLF typed or pasted is one line break, its runs one unit shorter.
        let crlf = format!("{shown}x\r\ny");
        let mut runs_crlf = runs.clone();
        runs_crlf.push(plain(4));
        let (kept, written) =
            rewrite_for_save(&encoded, &theirs, None, &crlf, Some(&runs_crlf), None)
                .unwrap()
                .expect("written");
        assert_eq!(kept, format!("{shown}x\ny"));
        assert_eq!(rewritable(&written), "ok");
    }

    /// A note as a phone keeps one, with everything Notes can hold: a drawing, a scanned
    /// document, a picture, a PDF, a contact card, an audio recording, a table, a #tag and an
    /// @mention, a link, a checklist ticked and not, a title and a heading — and in every run
    /// a field this app does not know (a collapsed section, or whatever a newer phone adds),
    /// in a document with its merge records. One word typed here: that run alone changes, and
    /// only in its length; every other run, every attachment's reference and every unknown
    /// field goes back byte for byte; the merge records still describe the text; and the
    /// attachments stay sound for the phone.
    #[test]
    fn a_one_word_edit_keeps_everything_else_byte_for_byte() {
        let text = "Trip\nPacking\nTickets booked\nPassport\nSee the guide\n";
        let units = |s: &str| s.encode_utf16().count() as u64;
        let mut doc =
            crate::ckdocument::add_merge_records_for_test(&crate::ckdocument::text_to_base64(text));
        let styled = vec![
            Run {
                length: units("Trip\n"),
                style: Some(0),
                ..Run::default()
            },
            Run {
                length: units("Packing\n"),
                style: Some(1),
                ..Run::default()
            },
            Run {
                length: units("Tickets booked\n"),
                style: Some(103),
                checked: Some(true),
                ..Run::default()
            },
            Run {
                length: units("Passport\n"),
                style: Some(103),
                checked: Some(false),
                ..Run::default()
            },
            plain(units("See the ")),
            Run {
                length: units("guide"),
                link: Some("https://example.com/guide".into()),
                ..Run::default()
            },
            plain(units("\n")),
        ];
        doc = crate::ckdocument::replace_rich_in_base64(&doc, text, &styled).expect("styled");
        // Every kind of attachment, each on a line of its own, as a phone places them.
        for (i, uti) in [
            "com.apple.paper",
            "com.apple.notes.gallery",
            "public.jpeg",
            "com.adobe.pdf",
            "public.vcard",
            "com.apple.m4a-audio",
            "com.apple.notes.table",
            "com.apple.notes.inlinetextattachment.hashtag",
            "com.apple.notes.inlinetextattachment.mention",
        ]
        .into_iter()
        .enumerate()
        {
            let shown = crate::ckdocument::stored_text_from_base64(&doc).unwrap();
            let at = units(&shown);
            doc = crate::ckdocument::insert_attachment_in_base64(
                &doc,
                at,
                &format!("00000000-0000-4000-8000-00000000001{i}"),
                uti,
                100 + i as u64,
            )
            .expect("placed")
            .0;
        }
        // A field this app does not model in every run (field 30, a varint), as a newer phone
        // may write one.
        let raw = |d: &str| {
            use base64::Engine;
            crate::ckdocument::debug_attribute_runs(
                &base64::engine::general_purpose::STANDARD.decode(d).unwrap(),
            )
        };
        let unknown = [0xF0_u8, 0x01, 0x07];
        let marked: Vec<Vec<u8>> = raw(&doc)
            .into_iter()
            .map(|mut r| {
                r.extend_from_slice(&unknown);
                r
            })
            .collect();
        let doc = crate::ckdocument::with_raw_runs_for_test(&doc, &marked);
        assert_eq!(rewritable(&doc), "ok", "a sound document to begin with");

        // One word typed, through the save the window makes.
        let theirs = crate::ckdocument::stored_text_from_base64(&doc).unwrap();
        let apple = crate::ckdocument::runs_from_base64(&doc);
        let editor = canonical_runs(&theirs, &apple).unwrap();
        let at = theirs.find("booked").unwrap();
        let typed = format!("{}all {}", &theirs[..at], &theirs[at..]);
        let mine = crate::ckdocument::carry_runs(&theirs, &editor, &typed);
        let (kept, written) = rewrite_for_save(
            &doc,
            &theirs,
            Some(&theirs),
            &typed,
            Some(&mine),
            Some(&apple),
        )
        .unwrap()
        .expect("an edit is written");
        assert_eq!(kept, typed);

        let (before, after) = (raw(&doc), raw(&written));
        assert_eq!(before.len(), after.len(), "no run re-cut, added or lost");
        let changed: Vec<usize> = (0..before.len())
            .filter(|&i| before[i] != after[i])
            .collect();
        assert_eq!(changed.len(), 1, "only the run typed into: {changed:?}");
        let i = changed[0];
        assert_eq!(
            crate::ckdocument::debug_run_length(&after[i]),
            crate::ckdocument::debug_run_length(&before[i]) + units("all ")
        );
        assert!(
            after.iter().all(|r| r.ends_with(&unknown)),
            "every unknown field kept"
        );
        // Every attachment where it was, by the same reference.
        let ids = |d: &str| -> Vec<String> {
            crate::ckdocument::runs_from_base64(d)
                .into_iter()
                .filter_map(|r| r.attachment)
                .collect()
        };
        assert_eq!(ids(&written), ids(&doc));
        assert_eq!(ids(&doc).len(), 9);
        assert!(crate::ckdocument::attachments_sound_in_base64(
            &doc, &written
        ));
        assert_eq!(
            rewritable(&written),
            "ok",
            "merge records still describe the text"
        );
        // Read back: the same note, one word longer, set as it was.
        let read = crate::ckdocument::runs_from_base64(&written);
        assert!(same_formatting(&typed, &read, &mine));

        // A tick here (the other write a note takes): the passport line ticked, every unknown
        // field and attachment still there.
        let line = typed.find("Passport").unwrap();
        let start = typed[..line].encode_utf16().count() as u64;
        let ticked = crate::ckdocument::set_paragraph_in_base64(
            &written,
            start,
            crate::ckdocument::ParagraphChange::Checked(true),
            Some("Passport"),
        )
        .expect("ticked");
        assert!(
            raw(&ticked).iter().all(|r| r.ends_with(&unknown)),
            "unknown fields kept by a tick"
        );
        assert_eq!(ids(&ticked), ids(&doc));
        assert!(crate::ckdocument::attachments_sound_in_base64(
            &written, &ticked
        ));
        assert_eq!(rewritable(&ticked), "ok");

        // A restyle from the editor (the heading made body text): the runs are written from
        // the editor's, and every one still carries what this app does not know.
        let shown = crate::ckdocument::stored_text_from_base64(&ticked).unwrap();
        let theirs_runs = crate::ckdocument::runs_from_base64(&ticked);
        let mut restyled = canonical_runs(&shown, &theirs_runs).unwrap();
        for r in &mut restyled {
            if r.style == Some(1) {
                r.style = None;
            }
        }
        let (_, rewritten) = rewrite_for_save(
            &ticked,
            &shown,
            Some(&shown),
            &shown,
            Some(&restyled),
            Some(&theirs_runs),
        )
        .unwrap()
        .expect("a restyle is written");
        let holds = |r: &Vec<u8>| r.windows(unknown.len()).any(|w| w == unknown);
        assert!(
            raw(&rewritten).iter().all(holds),
            "unknown fields kept by a restyle"
        );
        assert_eq!(ids(&rewritten), ids(&doc));
        assert!(crate::ckdocument::attachments_sound_in_base64(
            &ticked, &rewritten
        ));
        assert_eq!(rewritable(&rewritten), "ok");
    }

    /// A locked note is never offered for editing: its text is sealed, and nothing here
    /// could write it back as the phone keeps it.
    #[test]
    fn a_locked_note_is_never_editable() {
        let sealed = json!({
            "recordName": "L", "recordType": "Note",
            "fields": {
                "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": bare("Bank") },
                "TextDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": "AAECAwQFBgcICQ==" },
                "CryptoInitializationVector": { "type": "BYTES", "value": "AAAAAAAAAAAAAAAA" },
                "CryptoTag": { "type": "BYTES", "value": "AAAAAAAAAAAAAAAAAAAAAA==" },
            }
        });
        let note = note_from_record(&sealed).unwrap();
        assert!(!note.editable);
        assert!(note.body.is_none());
    }

    /// A restyle is written — and the lines it did not touch still read as Apple set them.
    #[test]
    fn a_restyle_is_written() {
        let doc = fixture();
        let text = crate::ckdocument::stored_text_from_base64(&doc).unwrap();
        let apple = crate::ckdocument::runs_from_base64(&doc);
        let mut mine = canonical_runs(&text, &apple).unwrap();
        // The title made a title.
        let first = mine[0].clone();
        mine.splice(
            0..1,
            [
                Run {
                    length: 12,
                    style: Some(0),
                    ..first.clone()
                },
                Run {
                    length: first.length - 12,
                    ..first
                },
            ],
        );
        let (_, written) =
            rewrite_for_save(&doc, &text, Some(&text), &text, Some(&mine), Some(&apple))
                .unwrap()
                .expect("a restyle is written");
        let read = crate::ckdocument::runs_from_base64(&written);
        assert_eq!(read[0].style, Some(0));
        assert!(same_formatting(&text, &read, &mine));
    }

    /// A table on a note's first line, or a note of nothing but attachments: the title and
    /// snippet are its words, never the marks where the attachments sit.
    #[test]
    fn titles_and_snippets_are_words_not_attachment_marks() {
        assert_eq!(
            title_and_snippet("frfge\u{FFFC}\nHello"),
            ("frfge".into(), "Hello".into())
        );
        assert_eq!(words_only("\u{FFFC}\u{FFFC}\u{FFFC}"), "");
        assert_eq!(words_only("one\u{2028}two"), "one two");
    }

    /// An edit below the title line leaves the title Apple holds; one that reaches the title
    /// line, or a line above it, does not.
    #[test]
    fn an_edit_below_the_title_line_keeps_the_title() {
        let tent = "\u{1F3D5}\u{1F3D5}\n\nTent\nStove";
        assert!(title_line_unchanged(
            tent,
            "\u{1F3D5}\u{1F3D5}\n\nTent\nStove and lamp"
        ));
        assert!(title_line_unchanged(
            "Groceries\nMilk",
            "Groceries\nMilk\nEggs"
        ));
        assert!(title_line_unchanged("Groceries", "Groceries\nMilk"));
        // The title line itself, or anything above it.
        assert!(!title_line_unchanged(
            tent,
            "\u{1F3D5}\u{1F3D5}\n\nTents\nStove"
        ));
        assert!(!title_line_unchanged(tent, "\u{1F3D5}\n\nTent\nStove"));
        assert!(!title_line_unchanged("Groceries\nMilk", "Shopping\nMilk"));
        assert!(!title_line_unchanged(
            "Groceries\nMilk",
            "\nGroceries\nMilk"
        ));
        // A pasted block above the old title is a new title line.
        assert!(!title_line_unchanged(
            "Cedar list\nplanks",
            "Pasted\nCedar list\nplanks"
        ));
        // No line with words: only the same text is the same title.
        assert!(title_line_unchanged("\u{FFFC}", "\u{FFFC}"));
        assert!(!title_line_unchanged("\u{FFFC}", "\u{FFFC}\nhello"));
    }

    #[test]
    fn a_title_is_the_first_line_with_words_on_it() {
        let pasted = "━━━━━━━━━━━━━━━━\n\n𝗨𝗡𝗜𝗧 𝟭: 𝗜𝗡𝗧𝗥𝗢\n•  ──\nQuantum states";
        assert_eq!(
            title_and_snippet(pasted),
            ("𝗨𝗡𝗜𝗧 𝟭: 𝗜𝗡𝗧𝗥𝗢".to_string(), "Quantum states".to_string())
        );
    }

    #[test]
    fn a_notes_own_record_is_named_as_apple_names_it() {
        // Copied from a pinned note on the account.
        assert_eq!(
            user_specific_name(
                "_909a7c35ff0feea469084c60822e0cfd",
                "C454914D-6726-4216-ADDC-E441B9BB8952"
            ),
            "Note_UserSpecific::_909a7c35ff0feea469084c60822e0cfd/Private::Notes::\
             _909a7c35ff0feea469084c60822e0cfd::C454914D-6726-4216-ADDC-E441B9BB8952"
        );
    }
    use quince_core::Library;
    use serde_json::json;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn bare(text: &str) -> String {
        use base64::{engine::general_purpose::STANDARD as B64, Engine};
        B64.encode(text.as_bytes())
    }

    fn note_record(name: &str, title: &str, body: Option<&str>, folder: &str) -> Value {
        let mut fields = serde_json::Map::new();
        fields.insert(
            "TitleEncrypted".into(),
            json!({ "type": "ENCRYPTED_BYTES", "value": bare(title) }),
        );
        fields.insert(
            "TextDataEncrypted".into(),
            json!({ "type": "ENCRYPTED_BYTES",
                    "value": body.map_or_else(|| bare("\u{1}\u{2}"), bare) }),
        );
        fields.insert(
            "Folder".into(),
            json!({ "type": "REFERENCE", "value": { "recordName": folder } }),
        );
        fields.insert(
            "ModificationDate".into(),
            json!({ "type": "TIMESTAMP", "value": 1_700_000_000_000_i64 }),
        );
        json!({ "recordName": name, "recordType": "Note", "fields": fields })
    }

    fn folder_record(name: &str, title: &str) -> Value {
        json!({
            "recordName": name, "recordType": "Folder",
            "fields": { "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": bare(title) } }
        })
    }

    async fn serve(body: Value) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/changes/zone$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn notes_and_folders_land_with_their_titles() {
        let server = serve(json!({ "zones": [{
            "records": [
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "BED 1: Tomatoes", Some("the body"), "Folder/f1"),
            ],
            "syncToken": "t1", "moreComing": false }] }))
        .await;

        let mut library = Library::in_memory().unwrap();
        let (folders, notes, _) = sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        assert_eq!((folders, notes), (1, 1));

        let stored = library.notes_in(None).unwrap();
        assert_eq!(stored[0].title, "BED 1: Tomatoes");
        // A listed note carries no body — the text is stored, and asked for on its own when
        // the note is opened. Carrying it here is what made a folder of thousands slow, and
        // a body that came back short and got saved would take the rest of the note with it.
        assert_eq!(stored[0].body, None);
        assert_eq!(
            library.note_body(&stored[0].guid).unwrap().as_deref(),
            Some("the body"),
            "the text arrived and was stored"
        );
        assert_eq!(library.note_folders().unwrap()[0].title, "Notes");
    }

    /// A folder deleted elsewhere — flagged `Deleted` on its way out, as icloud.com does it —
    /// leaves the list, and a note still filed in it is kept, unfiled, not lost.
    /// A folder deleted on a phone arrives as a bare tombstone — a name, no type — and still
    /// leaves the sidebar.
    #[tokio::test]
    async fn a_folder_tombstone_removes_the_folder() {
        let mut library = Library::in_memory().unwrap();
        let first = serve(json!({ "zones": [{
            "records": [folder_record("F-gone", "Old")], "syncToken": "t1", "moreComing": false }] }))
        .await;
        sync_cloudkit(
            &reqwest::Client::new(),
            &first.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        let second = serve(json!({ "zones": [{
            "records": [{ "recordName": "F-gone", "deleted": true }], "syncToken": "t2", "moreComing": false }] }))
        .await;
        sync_cloudkit(
            &reqwest::Client::new(),
            &second.uri(),
            vec![],
            &mut library,
            Some("t1"),
        )
        .await
        .unwrap();
        assert!(library.note_folders().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_folder_flagged_deleted_leaves_the_list() {
        let mut library = Library::in_memory().unwrap();
        let first = serve(json!({ "zones": [{
            "records": [
                folder_record("F-keep", "Keep"),
                folder_record("F-gone", "Old"),
                note_record("Note/n1", "Kept note", Some("body"), "F-gone"),
            ],
            "syncToken": "t1", "moreComing": false }] }))
        .await;
        sync_cloudkit(
            &reqwest::Client::new(),
            &first.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        assert_eq!(library.note_folders().unwrap().len(), 2);

        let mut flagged = folder_record("F-gone", "Old");
        flagged["fields"]["Deleted"] = json!({ "type": "INT64", "value": 1 });
        let second = serve(json!({ "zones": [{
            "records": [flagged], "syncToken": "t2", "moreComing": false }] }))
        .await;
        sync_cloudkit(
            &reqwest::Client::new(),
            &second.uri(),
            vec![],
            &mut library,
            Some("t1"),
        )
        .await
        .unwrap();
        let titles: Vec<String> = library
            .note_folders()
            .unwrap()
            .into_iter()
            .map(|f| f.title)
            .collect();
        assert_eq!(titles, ["Keep"]);
        assert_eq!(
            library.notes_in(None).unwrap().len(),
            1,
            "the note survives"
        );
    }

    /// New Folder writes icloud.com's shape: a title, and a parent reference when nested.
    #[tokio::test]
    async fn a_new_folder_is_a_titled_record_inside_its_parent() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/modify$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "records": [{ "recordName": "x" }] })),
            )
            .mount(&server)
            .await;
        create_folder_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            " Recipes ",
            Some("F-parent"),
        )
        .await
        .unwrap();
        let requests = server.received_requests().await.unwrap();
        let record = serde_json::from_slice::<Value>(&requests[0].body).unwrap()["operations"][0]
            ["record"]
            .clone();
        assert_eq!(record["recordType"], "Folder");
        assert_eq!(record["fields"]["TitleEncrypted"]["value"], bare("Recipes"));
        assert_eq!(
            record["fields"]["ParentFolder"]["value"]["recordName"],
            "F-parent"
        );
    }

    /// Deletion lives on the per-user record, not the note. Missing that leaves deleted
    /// notes on screen forever.
    #[tokio::test]
    async fn a_note_deleted_via_its_user_record_disappears() {
        let server = serve(json!({ "zones": [{
            "records": [
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "Gone", Some("x"), "Folder/f1"),
                { "recordName": "NoteUS/1", "recordType": "Note_UserSpecific",
                  "fields": {
                      "Deleted": { "type": "INT64", "value": 1 },
                      "Note": { "type": "REFERENCE", "value": { "recordName": "Note/n1" } }
                  }}
            ],
            "syncToken": "t1", "moreComing": false }] }))
        .await;

        let mut library = Library::in_memory().unwrap();
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        assert!(library.notes_in(None).unwrap().is_empty());
    }

    #[tokio::test]
    async fn pinning_comes_from_the_per_user_record() {
        let server = serve(json!({ "zones": [{
            "records": [
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "Pinned one", Some("x"), "Folder/f1"),
                { "recordName": "NoteUS/1", "recordType": "Note_UserSpecific",
                  "fields": {
                      "IsPinned": { "type": "INT64", "value": 1 },
                      "Note": { "type": "REFERENCE", "value": { "recordName": "Note/n1" } }
                  }}
            ],
            "syncToken": "t1", "moreComing": false }] }))
        .await;

        let mut library = Library::in_memory().unwrap();
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        assert!(library.notes_in(None).unwrap()[0].pinned);
    }

    fn pin_record(pinned: i64) -> Value {
        json!({ "recordName": "NoteUS/1", "recordType": "Note_UserSpecific",
        "fields": {
            "IsPinned": { "type": "INT64", "value": pinned },
            "Note": { "type": "REFERENCE", "value": { "recordName": "Note/n1" } }
        }})
    }

    async fn pass(library: &mut Library, records: Vec<Value>, since: Option<&str>) {
        let server = serve(json!({ "zones": [{
            "records": records, "syncToken": "t2", "moreComing": false }] }))
        .await;
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            library,
            since,
        )
        .await
        .unwrap();
    }

    /// Pinning here writes the per-user record and not the note, so the pass after it carries
    /// that record alone. The pin was only ever applied to notes in the same pass, so it was
    /// dropped and the note never showed as pinned — and unpinning, likewise.
    #[tokio::test]
    async fn a_pin_reaches_its_note_without_the_note_in_the_pass() {
        let mut library = Library::in_memory().unwrap();
        pass(
            &mut library,
            vec![
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "Curtains", Some("x"), "Folder/f1"),
            ],
            None,
        )
        .await;
        assert!(!library.notes_in(None).unwrap()[0].pinned);

        pass(&mut library, vec![pin_record(1)], Some("t1")).await;
        assert!(library.notes_in(None).unwrap()[0].pinned, "pinned");
        pass(&mut library, vec![pin_record(0)], Some("t2")).await;
        assert!(!library.notes_in(None).unwrap()[0].pinned, "and unpinned");
    }

    /// And the other way round: editing a pinned note changes the note and not its per-user
    /// record, and the edit came back unpinned.
    #[tokio::test]
    async fn an_edited_pinned_note_stays_pinned() {
        let mut library = Library::in_memory().unwrap();
        pass(
            &mut library,
            vec![
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "Curtains", Some("x"), "Folder/f1"),
                pin_record(1),
            ],
            None,
        )
        .await;
        pass(
            &mut library,
            vec![note_record(
                "Note/n1",
                "Curtains",
                Some("x and more"),
                "Folder/f1",
            )],
            Some("t1"),
        )
        .await;
        assert!(library.notes_in(None).unwrap()[0].pinned);
    }

    /// Locking is read from Apple's own record type, not inferred from a body that failed
    /// to decode — otherwise our parsing failures would reach the user as "locked", a claim
    /// we could not stand behind.
    #[tokio::test]
    async fn locking_comes_from_apples_own_record() {
        let server = serve(json!({ "zones": [{
            "records": [
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "Private", Some("x"), "Folder/f1"),
                { "recordName": "PPN/1", "recordType": "PasswordProtectedNote_UserSpecific",
                  "fields": { "Note": { "type": "REFERENCE",
                                        "value": { "recordName": "Note/n1" } } } }
            ],
            "syncToken": "t1", "moreComing": false }] }))
        .await;

        let mut library = Library::in_memory().unwrap();
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        let stored = library.notes_in(None).unwrap();
        assert_eq!(stored.len(), 1, "a locked note still exists");
        assert!(stored[0].locked);
        assert_eq!(stored[0].title, "Private", "its title is not secret");
    }

    /// A locked note is a `PasswordProtectedNote` record, not a `Note`. Only `Note` was read,
    /// so locked notes were missing on every device Skykeep runs on until their lock came off
    /// (#801). Listed by title, locked, its sealed body neither read nor offered for editing.
    #[tokio::test]
    async fn a_locked_note_is_listed_by_its_title() {
        let mut locked = note_record("PPN/n2", "Bank details", Some("sealed"), "Folder/f1");
        locked["recordType"] = json!("PasswordProtectedNote");
        let server = serve(json!({ "zones": [{
            "records": [
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "Groceries", Some("Milk"), "Folder/f1"),
                locked,
            ],
            "syncToken": "t1", "moreComing": false }] }))
        .await;

        let mut library = Library::in_memory().unwrap();
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        let stored = library.notes_in(None).unwrap();
        let note = stored
            .iter()
            .find(|n| n.guid == "PPN/n2")
            .expect("the locked note is listed");
        assert!(note.locked);
        assert_eq!(note.title, "Bank details");
        assert!(note.body.is_none() && !note.editable);
        assert!(stored.iter().any(|n| n.guid == "Note/n1" && !n.locked));
    }

    /// A body that simply would not decode must NOT be reported as locked.
    #[tokio::test]
    async fn an_undecodable_body_is_not_called_locked() {
        let server = serve(json!({ "zones": [{
            "records": [
                folder_record("Folder/f1", "Notes"),
                note_record("Note/n1", "Odd one", None, "Folder/f1"),
            ],
            "syncToken": "t1", "moreComing": false }] }))
        .await;

        let mut library = Library::in_memory().unwrap();
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        let stored = library.notes_in(None).unwrap();
        assert!(
            !stored[0].locked,
            "we must not claim Apple locked something it did not"
        );
        assert!(stored[0].body.is_none());
    }

    /// A note pointing at a folder we have never seen must not break the foreign key.
    #[tokio::test]
    async fn an_unknown_folder_leaves_the_note_unfiled() {
        let server = serve(json!({ "zones": [{
            "records": [note_record("Note/n1", "Orphan", Some("x"), "Folder/missing")],
            "syncToken": "t1", "moreComing": false }] }))
        .await;

        let mut library = Library::in_memory().unwrap();
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &mut library,
            None,
        )
        .await
        .unwrap();
        let stored = library.notes_in(None).unwrap();
        assert_eq!(stored.len(), 1);
        assert!(stored[0].folder_guid.is_none());
    }
}

#[cfg(test)]
mod write_tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn note(guid: &str) -> Note {
        Note {
            guid: guid.into(),
            folder_guid: Some("Folder/a".into()),
            title: "Curtains".into(),
            snippet: None,
            body: Some("Curtains\nmeasure the bay window".into()),
            locked: false,
            pinned: false,
            created_at: None,
            modified_at: None,
            editable: true,
            etag: Some("tag".into()),
            runs: None,
            shared_by: None,
        }
    }

    /// A document shaped like the real ones: text with a phone's merge records around it.
    fn document(text: &str) -> String {
        crate::ckdocument::add_merge_records_for_test(&crate::ckdocument::text_to_base64(text))
    }

    async fn server(existing: &str) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/lookup$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "records": [{
                    "recordName": "Note/1",
                    "recordType": "Note",
                    "recordChangeTag": "fresh",
                    "fields": {
                        "TextDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": document(existing) }
                    }
                }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/modify$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "records": [{ "recordName": "Note/1" }] })),
            )
            .mount(&server)
            .await;
        server
    }

    async fn sent(server: &MockServer) -> Value {
        let requests = server.received_requests().await.unwrap();
        let modify = requests
            .iter()
            .find(|r| r.url.path().ends_with("/records/modify"))
            .expect("a modify was sent");
        serde_json::from_slice::<Value>(&modify.body).unwrap()["operations"][0]["record"].clone()
    }

    /// A note as the phone titled it, by a line this app's rule would pass over.
    async fn titled_server(existing: &str, title: &str) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/lookup$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "records": [{
                    "recordName": "Note/1",
                    "recordType": "Note",
                    "recordChangeTag": "fresh",
                    "fields": {
                        "TextDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": document(existing) },
                        "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": crate::ckdocument::bare_text_to_base64(title) }
                    }
                }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/modify$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "records": [{ "recordName": "Note/1" }] })),
            )
            .mount(&server)
            .await;
        server
    }

    /// An edit below the title line writes back the title Apple holds — the phone's — not one
    /// worked out here; an edit of the title line writes the new one.
    #[tokio::test]
    async fn an_edit_keeps_apples_title_until_the_title_line_changes() {
        let camp = "\u{1F3D5}\u{1F3D5}";
        let text = format!("{camp}\nTent\nStove");
        let server = titled_server(&text, camp).await;
        edit_cloudkit_from(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            Some(&text),
            &format!("{text} and lamp"),
        )
        .await
        .unwrap();
        assert_eq!(
            sent(&server).await["fields"]["TitleEncrypted"]["value"],
            crate::ckdocument::bare_text_to_base64(camp)
        );

        let server = titled_server(&text, camp).await;
        edit_cloudkit_from(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            Some(&text),
            "Camping\nTent\nStove",
        )
        .await
        .unwrap();
        assert_eq!(
            sent(&server).await["fields"]["TitleEncrypted"]["value"],
            crate::ckdocument::bare_text_to_base64("Camping")
        );
    }

    /// The phone added to the very line being edited here: both additions are written, as
    /// Notes merges them — the phone's first — and neither device's words are lost.
    #[tokio::test]
    async fn an_edit_over_a_phone_edit_in_the_same_place_keeps_both() {
        let server = server("Curtains\nmeasure the bay window twice").await;
        let saved = edit_cloudkit_from(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            Some("Curtains\nmeasure the bay window"),
            "Curtains\nmeasure the bay window once",
        )
        .await
        .unwrap();
        assert_eq!(saved, "Curtains\nmeasure the bay window twice once");
        let wrote = server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|r| r.url.path().ends_with("/records/modify"));
        assert!(wrote, "the merged note is written");
    }

    /// Apart, both survive: the phone's line and ours.
    #[tokio::test]
    async fn an_edit_apart_from_a_phone_edit_keeps_both() {
        let server = server("Curtains!\nmeasure the bay window").await;
        let saved = edit_cloudkit_from(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            Some("Curtains\nmeasure the bay window"),
            "Curtains\nmeasure the bay window\norder the rail",
        )
        .await
        .unwrap();
        assert_eq!(saved, "Curtains!\nmeasure the bay window\norder the rail");
    }

    #[tokio::test]
    async fn an_edit_rewrites_the_body_in_place() {
        let server = server("Curtains\nmeasure the bay window").await;
        edit_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            "Curtains\nmeasure the bay window\norder the rail",
        )
        .await
        .unwrap();

        let record = sent(&server).await;
        let written = record["fields"]["TextDataEncrypted"]["value"]
            .as_str()
            .unwrap();
        assert_eq!(
            crate::ckdocument::text_from_base64(written).as_deref(),
            Some("Curtains\nmeasure the bay window\norder the rail")
        );
        // The records a phone merges on came through the save, describing the new text.
        assert_eq!(
            crate::ckdocument::debug_records(written),
            Some(utf16("Curtains\nmeasure the bay window\norder the rail"))
        );
    }

    /// The change tag comes from what Apple holds now, not from the local copy, so an edit
    /// applies to the current version rather than racing a change made on a phone.
    #[tokio::test]
    async fn an_edit_uses_the_change_tag_apple_just_gave_us() {
        let server = server("before").await;
        edit_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            "after",
        )
        .await
        .unwrap();
        assert_eq!(sent(&server).await["recordChangeTag"], "fresh");
    }

    /// Apple's list shows the first line as the title and the next as the preview.
    #[test]
    fn the_first_line_is_the_title() {
        assert_eq!(
            title_and_snippet("Shopping\n\nmilk and bread\neggs"),
            ("Shopping".into(), "milk and bread".into())
        );
        assert_eq!(
            title_and_snippet("  just one line  "),
            ("just one line".into(), String::new())
        );
        // What the phone did with a note that opens on a blank line: the first line with
        // words on it is the title, the next the preview.
        assert_eq!(
            title_and_snippet("\nYour iCloud\n\nPhotos\n\nCalendar"),
            ("Your iCloud".into(), "Photos".into())
        );
        assert_eq!(title_and_snippet(""), (String::new(), String::new()));
    }

    #[tokio::test]
    async fn an_empty_note_is_refused_before_anything_is_sent() {
        let server = server("x").await;
        let outcome = create_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            None,
            "   \n  ",
            None,
        )
        .await;
        assert!(outcome.is_err());
        assert!(
            server.received_requests().await.unwrap().is_empty(),
            "nothing should reach Apple"
        );
    }

    #[tokio::test]
    async fn a_new_note_carries_its_folder_and_a_readable_body() {
        let server = server("x").await;
        let name = create_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            Some("Folder/a"),
            "Packing\npassport",
            None,
        )
        .await
        .unwrap();
        // Apple names a note with a bare uppercase UUID and nothing else. The shape is
        // load-bearing: Apple derives `Note_UserSpecific::_<account>/<name>` from it and
        // validates that, so a name with a prefix in it made a note the phone treated as a
        // different kind of thing and would not let us delete normally.
        assert!(
            !name.contains('/'),
            "a bare name, the way Apple's are: {name}"
        );
        assert_eq!(name.len(), 36, "a UUID: {name}");
        assert_eq!(name, name.to_uppercase(), "uppercase, the way Apple's are");

        let record = sent(&server).await;
        assert_eq!(
            record["fields"]["Folder"]["value"]["recordName"],
            "Folder/a"
        );
        assert_eq!(
            crate::ckdocument::text_from_base64(
                record["fields"]["TextDataEncrypted"]["value"]
                    .as_str()
                    .unwrap()
            )
            .as_deref(),
            Some("Packing\npassport")
        );
        // The title Apple shows in its list is bare text, not a wrapped document.
        assert_eq!(
            crate::ckdocument::text_from_base64(
                record["fields"]["TitleEncrypted"]["value"]
                    .as_str()
                    .unwrap()
            )
            .as_deref(),
            Some("Packing")
        );
    }

    /// A create sent again under the same name — the first answer lost — makes nothing more.
    #[tokio::test]
    async fn a_named_create_sent_twice_makes_one_note() {
        let server = server("Packing").await;
        create_cloudkit_named(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            "Note/1",
            None,
            "Packing",
            None,
        )
        .await
        .unwrap();
        assert!(
            operations(&server).await.is_empty(),
            "Apple holds it already: nothing is written"
        );
        // Under a name Apple does not hold, it is made.
        create_cloudkit_named(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            "NEW-NAME",
            None,
            "Packing",
            None,
        )
        .await
        .unwrap();
        let ops = operations(&server).await;
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0]["operationType"], "create");
        assert_eq!(ops[0]["record"]["recordName"], "NEW-NAME");
    }

    /// The operations sent to Apple, every one.
    async fn operations(server: &MockServer) -> Vec<Value> {
        let mut out = Vec::new();
        for r in server.received_requests().await.unwrap() {
            if let Ok(body) = serde_json::from_slice::<Value>(&r.body) {
                out.extend(body["operations"].as_array().cloned().unwrap_or_default());
            }
        }
        out
    }

    /// Delete is Recently Deleted, as on the phone. Removing the record — what this did —
    /// is final on iCloud: notes deleted here were gone from every device with nothing left
    /// to recover.
    #[tokio::test]
    async fn deleting_files_the_note_in_recently_deleted() {
        let server = server("x").await;
        delete_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
        )
        .await
        .unwrap();
        let ops = operations(&server).await;
        assert!(
            ops.iter()
                .all(|op| op["operationType"] != "forceDelete" && op["operationType"] != "delete"),
            "nothing is ever removed: {ops:?}"
        );
        let fields = &ops[0]["record"]["fields"];
        assert_eq!(fields["Folders"]["value"][0]["recordName"], TRASH_FOLDER);
        assert_eq!(fields["Folder"]["value"]["recordName"], TRASH_FOLDER);
    }

    /// Deleting again from Recently Deleted marks it, as the phone does; still no removal.
    #[tokio::test]
    async fn deleting_from_recently_deleted_marks_the_record() {
        let server = in_folder(TRASH_FOLDER).await;
        let mut trashed = note("Note/1");
        trashed.folder_guid = Some(TRASH_FOLDER.into());
        delete_cloudkit(&reqwest::Client::new(), &server.uri(), vec![], &trashed)
            .await
            .unwrap();
        let ops = operations(&server).await;
        assert!(ops
            .iter()
            .all(|op| op["operationType"] != "forceDelete" && op["operationType"] != "delete"));
        assert_eq!(ops[0]["record"]["fields"]["Deleted"]["value"], 1);
    }

    /// Recovered on the phone since this window looked, the note is live again: Delete Now
    /// writes nothing and says so.
    #[tokio::test]
    async fn delete_now_spares_a_note_recovered_elsewhere() {
        let server = in_folder(DEFAULT_FOLDER).await;
        let mut trashed = note("Note/1");
        trashed.folder_guid = Some(TRASH_FOLDER.into());
        let err = delete_cloudkit(&reqwest::Client::new(), &server.uri(), vec![], &trashed)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("recovered"), "{err}");
        assert!(operations(&server).await.is_empty(), "nothing is written");
    }

    /// A note Apple holds in `folder`.
    async fn in_folder(folder: &str) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/lookup$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "records": [{
                    "recordName": "Note/1", "recordType": "Note", "recordChangeTag": "fresh",
                    "fields": {
                        "TextDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": document("x") },
                        "Folders": { "type": "REFERENCE_LIST", "value": [{ "recordName": folder }] },
                    }
                }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/modify$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "records": [{ "recordName": "Note/1" }] })),
            )
            .mount(&server)
            .await;
        server
    }

    /// The phone reads `Folders`; writing only `Folder` left a moved note where it was.
    #[tokio::test]
    async fn moving_writes_the_folder_the_phone_reads() {
        let server = server("x").await;
        move_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            Some("Folder/a"),
        )
        .await
        .unwrap();
        let fields = &sent(&server).await["fields"];
        assert_eq!(fields["Folders"]["value"][0]["recordName"], "Folder/a");
        assert_eq!(fields["Folder"]["value"]["recordName"], "Folder/a");
    }

    /// Apple has no "no folder": a note filed nowhere in particular is in Notes.
    #[tokio::test]
    async fn filing_nowhere_is_filing_in_notes() {
        let server = server("x").await;
        move_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &note("Note/1"),
            None,
        )
        .await
        .unwrap();
        let fields = &sent(&server).await["fields"];
        assert_eq!(fields["Folders"]["value"][0]["recordName"], DEFAULT_FOLDER);
    }

    /// Moved to Recently Deleted, a locked note is written as the type Apple keeps it under:
    /// one named `Note` is refused, and the change would wait in the queue for good.
    #[tokio::test]
    async fn a_locked_note_is_written_as_its_own_type() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/lookup$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "records": [{ "recordName": "PPN/1", "recordType": "PasswordProtectedNote",
                              "recordChangeTag": "t1", "fields": {} }]
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/records/modify$"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "records": [{ "recordName": "PPN/1" }] })),
            )
            .mount(&server)
            .await;
        let mut locked = note("PPN/1");
        locked.locked = true;
        delete_cloudkit(&reqwest::Client::new(), &server.uri(), vec![], &locked)
            .await
            .unwrap();
        move_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            &locked,
            Some("Folder/a"),
        )
        .await
        .unwrap();
        let ops = operations(&server).await;
        assert_eq!(ops.len(), 2);
        assert!(ops
            .iter()
            .all(|op| op["record"]["recordType"] == "PasswordProtectedNote"));
    }
}

/// Folders other people have, that this account does not.
///
/// This account holds only the two Apple makes for itself, neither nested. A folder created
/// with a `ParentFolder` reference was accepted and handed straight back, which is how the
/// field was confirmed — these carry that shape.
#[cfg(test)]
mod folder_shape_tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str, title: &str, parent: Option<&str>) -> Value {
        let mut fields = json!({
            "TitleEncrypted": {
                "type": "ENCRYPTED_BYTES",
                "value": crate::ckdocument::bare_text_to_base64(title),
            },
        });
        if let Some(parent) = parent {
            fields["ParentFolder"] = json!({
                "type": "REFERENCE",
                "value": { "action": "VALIDATE", "recordName": parent },
            });
        }
        json!({ "recordName": name, "recordType": "Folder", "fields": fields })
    }

    #[test]
    fn a_nested_folder_keeps_the_one_it_sits_in() {
        let outer = folder_from_record(&folder("F1", "University", None)).unwrap();
        let inner = folder_from_record(&folder("F2", "Semester 5", Some("F1"))).unwrap();
        assert_eq!(outer.parent_guid, None);
        assert_eq!(inner.parent_guid.as_deref(), Some("F1"));
        assert_eq!(inner.title, "Semester 5");
    }

    /// The two Apple makes for itself have no parent and must not gain one.
    #[test]
    fn apples_own_folders_stay_at_the_top() {
        for name in ["DefaultFolder-CloudKit", "TrashFolder-CloudKit"] {
            let parsed = folder_from_record(&json!({
                "recordName": name,
                "recordType": "Folder",
                "fields": {
                    "MinimumSupportedNotesVersion": { "type": "INT64", "value": 0 },
                    "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": "Tm90ZXM=" },
                }
            }))
            .unwrap();
            assert_eq!(parsed.parent_guid, None);
            assert_eq!(parsed.title, "Notes", "plain base64, which Apple also uses");
        }
    }

    /// A folder whose parent has been deleted must still appear, at the top rather than
    /// nowhere — a folder that references nothing is not a folder that does not exist.
    #[test]
    fn a_folder_whose_parent_is_gone_is_still_a_folder() {
        let orphan = folder_from_record(&folder("F3", "Odds and ends", Some("GONE"))).unwrap();
        assert_eq!(orphan.title, "Odds and ends");
        assert_eq!(orphan.parent_guid.as_deref(), Some("GONE"));
    }
}

#[cfg(test)]
fn utf16(text: &str) -> u64 {
    text.encode_utf16().count() as u64
}

/// Shaping a new note like one Apple wrote.
#[cfg(test)]
mod template_tests {
    use super::*;

    /// A document with a phone's merge records, to stand in for one Apple wrote.
    fn apples_shape(text: &str) -> String {
        crate::ckdocument::add_merge_records_for_test(&crate::ckdocument::text_to_base64(text))
    }

    /// A new note's records are its own: none of the history of the note it was shaped by,
    /// and the text it holds written by this app.
    ///
    /// The history is lengths measured against text that is not in this note. Carried over, a
    /// fifteen-character note came out on a phone as the same word four times with gaps in
    /// between. Carrying none at all left it blank.
    #[test]
    fn a_new_note_has_records_of_its_own() {
        let template = apples_shape("Something Apple wrote");
        let made = document_like_apples(Some(&template), "Something written here");
        assert_eq!(
            crate::ckdocument::text_from_base64(&made).as_deref(),
            Some("Something written here")
        );
        assert_eq!(
            crate::ckdocument::debug_records(&made),
            Some(utf16("Something written here")),
            "records that describe exactly this text"
        );
        assert_eq!(
            crate::ckdocument::debug_writers(&made),
            1,
            "this app alone wrote it; the template's writer did not"
        );
    }

    /// A note's own history is its own, and an edit adds to it rather than replacing it.
    #[test]
    fn editing_a_note_keeps_the_notes_own_history() {
        let mine = apples_shape("What I wrote before");
        let edited =
            crate::ckdocument::replace_text_in_base64(&mine, "What I wrote after").unwrap();
        assert_eq!(
            crate::ckdocument::debug_records(&edited),
            Some(utf16("What I wrote after"))
        );
        assert_eq!(
            crate::ckdocument::debug_writers(&edited),
            2,
            "the phone, then this app"
        );
    }

    /// A new account has no note to learn from. Building from nothing is the only option, and
    /// refusing to create a note at all would be worse.
    #[test]
    fn with_nothing_to_learn_from_it_still_makes_a_note() {
        let made = document_like_apples(None, "The first note on this account");
        assert_eq!(
            crate::ckdocument::text_from_base64(&made).as_deref(),
            Some("The first note on this account")
        );
    }

    /// A template that is itself the shape that does not render is no use as a template.
    #[test]
    fn a_template_without_the_records_is_not_used_as_one() {
        let useless = crate::ckdocument::text_to_base64("no merge records here");
        let made = document_like_apples(Some(&useless), "New text");
        assert_eq!(
            crate::ckdocument::text_from_base64(&made).as_deref(),
            Some("New text"),
            "the note is still made"
        );
    }

    /// Rubbish stored as a template must not take a note down with it.
    #[test]
    fn rubbish_stored_as_a_template_is_ignored() {
        for bad in ["", "not base64 !!", "aGVsbG8="] {
            let made = document_like_apples(Some(bad), "Still fine");
            assert_eq!(
                crate::ckdocument::text_from_base64(&made).as_deref(),
                Some("Still fine")
            );
        }
    }
}

/// What a note is called, and what shows under the name.
#[cfg(test)]
mod title_tests {
    use super::*;

    /// The phone names a note by its first line with words on it. Measured: a note opening on
    /// a blank line was titled "Your iCloud" by the phone, its first line with text. Taking
    /// the blank line — what this did — left it "Untitled" here and titled there.
    #[test]
    fn the_title_is_the_first_line_with_words_on_it() {
        assert_eq!(title_and_snippet("\nhello").0, "hello");
        assert_eq!(title_and_snippet("\n\n\nhello").0, "hello");
        assert_eq!(title_and_snippet("hello\nworld").0, "hello");
        assert_eq!(title_and_snippet("  hello  \nworld").0, "hello");
    }

    /// The line under it is the next one that says something, so a note separated by a blank
    /// line still previews.
    #[test]
    fn the_preview_is_the_next_line_with_something_on_it() {
        assert_eq!(title_and_snippet("Shopping\n\n\nMilk").1, "Milk");
        assert_eq!(title_and_snippet("Shopping\nMilk").1, "Milk");
        assert_eq!(title_and_snippet("Shopping").1, "");
        assert_eq!(title_and_snippet("").1, "");
    }

    /// A note of nothing but blank lines has no name and nothing to preview, which is what it
    /// is rather than an error.
    #[test]
    fn a_note_of_blank_lines_has_neither() {
        assert_eq!(title_and_snippet("\n\n\n"), (String::new(), String::new()));
    }
}

/// Which folder a note is in, when Apple's two answers disagree.
#[cfg(test)]
mod folder_of_tests {
    use super::*;
    use serde_json::json;

    fn note_in(folder: Option<&str>, folders: Option<&[&str]>) -> Value {
        let mut fields = json!({
            "TextDataEncrypted": {
                "type": "ENCRYPTED_BYTES",
                "value": crate::ckdocument::text_to_base64("Curtains\nMeasure the window"),
            },
        });
        if let Some(one) = folder {
            fields["Folder"] = json!({
                "type": "REFERENCE",
                "value": { "action": "NONE", "recordName": one },
            });
        }
        if let Some(list) = folders {
            fields["Folders"] = json!({
                "type": "REFERENCE_LIST",
                "value": list.iter().map(|n| json!({ "action": "NONE", "recordName": n }))
                    .collect::<Vec<_>>(),
            });
        }
        json!({ "recordName": "N1", "recordType": "Note", "fields": fields })
    }

    /// The case this was found on: one note where the two fields disagree. The phone shows it
    /// where the list says, so the list is what counts. Believing the other one put a note the
    /// owner had taken back out of the trash straight back into it — and hid it, because
    /// deleted notes are filtered out of every folder view.
    #[test]
    fn the_list_wins_over_the_leftover() {
        let parsed = note_from_record(&note_in(
            Some("TrashFolder-CloudKit"),
            Some(&["DefaultFolder-CloudKit"]),
        ))
        .unwrap();
        assert_eq!(
            parsed.folder_guid.as_deref(),
            Some("DefaultFolder-CloudKit")
        );
    }

    /// Where they agree, nothing changes.
    #[test]
    fn agreement_is_left_alone() {
        let parsed = note_from_record(&note_in(
            Some("DefaultFolder-CloudKit"),
            Some(&["DefaultFolder-CloudKit"]),
        ))
        .unwrap();
        assert_eq!(
            parsed.folder_guid.as_deref(),
            Some("DefaultFolder-CloudKit")
        );
    }

    /// A note with no list still has to be filed somewhere.
    #[test]
    fn without_a_list_the_single_field_is_used() {
        let parsed = note_from_record(&note_in(Some("TrashFolder-CloudKit"), None)).unwrap();
        assert_eq!(parsed.folder_guid.as_deref(), Some("TrashFolder-CloudKit"));
    }

    /// And a note with neither is in no folder rather than in a wrong one.
    #[test]
    fn with_neither_it_is_in_no_folder() {
        assert_eq!(
            note_from_record(&note_in(None, None)).unwrap().folder_guid,
            None
        );
    }

    /// An empty list is not an answer; the other field still is.
    #[test]
    fn an_empty_list_falls_back() {
        let parsed = note_from_record(&note_in(Some("DefaultFolder-CloudKit"), Some(&[]))).unwrap();
        assert_eq!(
            parsed.folder_guid.as_deref(),
            Some("DefaultFolder-CloudKit")
        );
    }
}

/// A long note, kept by Apple as a file rather than inline, is read from the file.
#[cfg(test)]
mod asset_body_tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn a_note_kept_as_a_file_is_read_and_not_offered_for_editing() {
        use base64::{engine::general_purpose::STANDARD as B64, Engine};
        let server = MockServer::start().await;
        let document = B64
            .decode(crate::ckdocument::text_to_base64(
                "A very long note\nand more",
            ))
            .unwrap();
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(document))
            .mount(&server)
            .await;
        let mut record = json!({
            "recordName": "N1", "recordType": "Note",
            "fields": { "TextDataAsset": { "type": "ASSETID", "value": {
                "downloadURL": format!("{}/B/abc/${{f}}?o=x", server.uri()) } } }
        });
        read_asset_body(&reqwest::Client::new(), &mut record).await;
        let note = note_from_record(&record).unwrap();
        assert_eq!(note.body.as_deref(), Some("A very long note\nand more"));
        assert!(
            !note.editable,
            "writing one back means sending a file, which is not built"
        );
    }

    #[test]
    fn a_document_too_large_to_send_inline_is_refused_before_sending() {
        assert!(fits_inline(&"x".repeat(MOST_INLINE + 1)).is_err());
        assert!(fits_inline(&"x".repeat(1000)).is_ok());
    }
}

/// A note with no stored title is named from its text, the phone's way.
#[cfg(test)]
mod merge_tests {
    use super::merge_edits;

    /// Edits in different places both survive — the phone's added line is not erased by
    /// a save made here from before it.
    #[test]
    fn edits_apart_are_combined() {
        let base = "Groceries\nmilk\neggs";
        let mine = "Groceries\nmilk\neggs\nbread";
        let theirs = "Groceries!\nmilk\neggs";
        assert_eq!(
            merge_edits(base, mine, theirs).as_deref(),
            Some("Groceries!\nmilk\neggs\nbread")
        );
    }

    /// Edits in the same place both survive, as Notes merges them: nothing typed is lost.
    #[test]
    fn edits_in_one_place_both_survive() {
        assert_eq!(
            merge_edits("a b c", "a X c", "a Y c").as_deref(),
            Some("a YX c")
        );
        assert_eq!(
            merge_edits("ab", "aXb", "aYb").as_deref(),
            Some("aYXb"),
            "two inserts at one point"
        );
        // Both typed at the end: the phone's line, then this one's.
        assert_eq!(
            merge_edits("Tea filter\n", "Tea filter\nSpoon", "Tea filter\nKnife").as_deref(),
            Some("Tea filter\nKnifeSpoon")
        );
        // One deleted a word the other edited beside: the deletion and the edit both hold.
        assert_eq!(
            merge_edits("one two three", "one three", "one two three!").as_deref(),
            Some("one three!")
        );
    }

    /// Edits in two places on one side, and another on the other, all survive.
    #[test]
    fn several_edits_on_each_side_combine() {
        let base = "milk\neggs\nbread\njam";
        let mine = "milk!\neggs\nbread\njam?";
        let theirs = "milk\neggs\nbutter\njam";
        assert_eq!(
            merge_edits(base, mine, theirs).as_deref(),
            Some("milk!\neggs\nbutter\njam?")
        );
    }

    /// A word deleted on the phone stays deleted when this side typed right beside it — at
    /// its end or its start. Both edits hold; the phone's deletion is not undone.
    #[test]
    fn a_deletion_beside_typing_stays_deleted() {
        // Deleted on the phone; typed here right after the deleted word.
        assert_eq!(
            merge_edits("Buy milk\n", "Buy milk and eggs\n", "Buy\n").as_deref(),
            Some("Buy and eggs\n")
        );
        // The same, sides swapped.
        assert_eq!(
            merge_edits("Buy milk\n", "Buy\n", "Buy milk and eggs\n").as_deref(),
            Some("Buy and eggs\n")
        );
        // Typed right before the deleted word.
        assert_eq!(
            merge_edits("Buy milk\n", "Buy fresh milk\n", "Buy \n").as_deref(),
            Some("Buy fresh \n")
        );
        // Typed inside the deleted word is never lost.
        assert_eq!(
            merge_edits("Buy milk\n", "Buy mi!lk\n", "Buy\n").as_deref(),
            Some("Buy mi!lk\n")
        );
    }

    #[test]
    fn the_same_edit_or_none_is_trivial() {
        assert_eq!(merge_edits("a", "ab", "ab").as_deref(), Some("ab"));
        assert_eq!(merge_edits("a", "a", "ab").as_deref(), Some("ab"));
        assert_eq!(merge_edits("a", "ab", "a").as_deref(), Some("ab"));
    }

    /// Apple holding an earlier save of this very text (its own write read back late, or a
    /// base that was not moved on): the text is written once, not once more per save. A
    /// 42,000-character note pasted in had become five copies of itself.
    #[test]
    fn an_earlier_save_of_the_same_text_is_not_written_twice() {
        let long: String = (0..4000).map(|i| format!("line {i}\n")).collect();
        let first = &long[..long.len() / 2];
        // Base empty, Apple has half of it, the editor all of it.
        assert_eq!(
            merge_edits("", &long, first).as_deref(),
            Some(long.as_str())
        );
        // Base the note's first line; the same, and with the editor further still.
        let more = format!("{long}and more");
        assert_eq!(
            merge_edits("line 0\n", &more, &long).as_deref(),
            Some(more.as_str())
        );
        // A title typed after, at the start, on top of a late copy.
        let titled = format!("Title\n{long}");
        assert_eq!(
            merge_edits("", &titled, &long).as_deref(),
            Some(titled.as_str())
        );
    }

    #[test]
    fn text_beyond_ascii_is_cut_by_character() {
        assert_eq!(merge_edits("ü 𝐔", "ü 𝐔 x", "Ü 𝐔").as_deref(), Some("Ü 𝐔 x"));
    }
}

#[cfg(test)]
mod derived_title_tests {
    use super::*;
    use serde_json::json;

    fn record(text: Option<&str>) -> Value {
        let mut fields = json!({});
        if let Some(t) = text {
            fields["TextDataEncrypted"] =
                json!({ "type": "ENCRYPTED_BYTES", "value": crate::ckdocument::text_to_base64(t) });
        }
        json!({ "recordName": "N", "recordType": "Note", "fields": fields })
    }

    /// Measured: the phone left one note with no TitleEncrypted at all, its text "hi".
    #[test]
    fn a_missing_title_comes_from_the_text() {
        assert_eq!(
            note_from_record(&record(Some("\nhi\nthere")))
                .unwrap()
                .title,
            "hi"
        );
        assert_eq!(
            note_from_record(&record(Some(""))).unwrap().title,
            "New Note"
        );
        assert_eq!(note_from_record(&record(None)).unwrap().title, "New Note");
    }
}

/// A table as Apple holds it now.
pub async fn table_now(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    attachment: &str,
) -> Result<String> {
    read_back(
        &ZoneClient::new(http, ckdatabasews_root, CONTAINER, params),
        attachment,
    )
    .await
}

/// What Apple now holds of a table, as it sends it: its write answer does not carry the
/// table back (measured), so it is read.
async fn read_back(client: &ZoneClient<'_>, attachment: &str) -> Result<String> {
    client
        .lookup_record(ZONE, attachment)
        .await?
        .ok_or(Error::NotFound)?
        .pointer("/fields/MergeableDataEncrypted/value")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::Protocol("Apple kept a table this cannot read back".into()))
}

/// The cells of a table as Apple sends it.
pub fn cells_of(data: &str) -> Result<Vec<Vec<String>>> {
    crate::table::cells_from_base64(data)
        .ok_or_else(|| Error::Protocol("Apple kept a table this cannot read back".into()))
}

/// The note a table lives in, marked changed now, as a phone marks it when one of its tables
/// is edited (`ModificationDate`): a table edited here was stored at Apple but did not show on
/// the phone, whose note had no change to read. Best effort: the edit itself is already kept.
async fn touch_note_of(client: &ZoneClient<'_>, attachment: &str) {
    let Ok(Some(record)) = client.lookup_record(ZONE, attachment).await else {
        return;
    };
    let Some(note) = record
        .pointer("/fields/Note/value/recordName")
        .and_then(Value::as_str)
    else {
        return;
    };
    let _ = client
        .edit_record(ZONE, note, "Note", |_| {
            Some(serde_json::json!({
                "ModificationDate": { "type": "TIMESTAMP", "value": now_millis() }
            }))
        })
        .await;
}

/// A cell of a table to be written: where it is, its new text, and the table's rows, columns and
/// the cell's text as they were shown when it was typed over.
pub struct CellEdit<'a> {
    pub row: usize,
    pub column: usize,
    pub text: &'a str,
    pub seen: (usize, usize, &'a str),
}

/// Change one cell of a Notes table, as a device edits it.
///
/// Recomputed from Apple's own current copy of the table and written against its exact
/// version (see [`ZoneClient::edit_record`]), so an edit made on a phone meanwhile is never
/// written over. Only a cell already typed in can be changed — see
/// [`crate::table::with_cell`] — and a table this cannot rewrite exactly is refused, not
/// written. So is one whose rows or columns changed elsewhere, or that cell ([`CellEdit::seen`]): a row added above on the phone put the
/// words in the row before. Answers the table as Apple now holds it.
pub async fn set_table_cell_cloudkit_raw(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    attachment: &str,
    edit: CellEdit<'_>,
) -> Result<String> {
    let CellEdit {
        row,
        column,
        text,
        seen,
    } = edit;
    let moved = std::sync::atomic::AtomicBool::new(false);
    let client = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    client
        .edit_record(ZONE, attachment, "Attachment", |record| {
            let current = record
                .pointer("/fields/MergeableDataEncrypted/value")?
                .as_str()?;
            let cells = crate::table::cells_from_base64(current)?;
            let now = cells.get(row)?.get(column)?;
            if (cells.len(), cells[row].len(), now.trim_end()) != (seen.0, seen.1, seen.2.trim_end())
            {
                moved.store(true, std::sync::atomic::Ordering::Relaxed);
                return None;
            }
            let edited = crate::table::with_cell_in_base64(current, row, column, text)?;
            Some(serde_json::json!({
                "MergeableDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": edited },
                "LastModificationDate": { "type": "TIMESTAMP", "value": now_millis() }
            }))
        })
        .await?
        .ok_or_else(|| {
            if moved.load(std::sync::atomic::Ordering::Relaxed) {
                return Error::Refused(
                    "This table was just changed on another device. Look at it again, then make your change."
                        .into(),
                );
            }
            Error::Refused("That cell can’t be changed here: this table holds something Skykeep can’t rewrite exactly.".into())
        })?;
    touch_note_of(&client, attachment).await;
    read_back(&client, attachment).await
}

#[cfg(test)]
mod atomic_apply_tests {
    use super::*;
    use serde_json::json;

    /// A failure as the pass stores its position — the last thing it writes — standing in for
    /// a crash part way through.
    fn fail_on_position(library: &quince_core::Library) {
        library
            .conn()
            .execute_batch(
                "CREATE TEMP TRIGGER crash_i BEFORE INSERT ON main.sync_state
                   BEGIN SELECT RAISE(ABORT, 'crash mid-apply'); END;
                 CREATE TEMP TRIGGER crash_u BEFORE UPDATE ON main.sync_state
                   BEGIN SELECT RAISE(ABORT, 'crash mid-apply'); END;",
            )
            .unwrap();
    }

    /// A pass that fails part way leaves the library as it was: the note it had already
    /// removed is still there, and the position is the old one.
    #[test]
    fn a_pass_that_fails_part_way_stores_none_of_itself() {
        let mut library = quince_core::Library::in_memory().unwrap();
        library
            .put_notes(&[Note {
                guid: "N1".into(),
                folder_guid: None,
                title: "Kept".into(),
                snippet: None,
                body: Some("Kept".into()),
                locked: false,
                pinned: false,
                created_at: None,
                modified_at: None,
                editable: true,
                etag: None,
                runs: None,
                shared_by: None,
            }])
            .unwrap();
        library.mark_synced("notes", Some("old")).unwrap();
        fail_on_position(&library);
        let pass = || NotesFetch {
            records: vec![json!({ "recordName": "N1", "deleted": true })],
            token: Some("new".into()),
            incremental: true,
            shared: None,
        };
        assert!(apply_cloudkit(&mut library, pass()).is_err());
        assert!(
            library.note("N1").unwrap().is_some(),
            "the removal rolled back"
        );
        assert_eq!(library.sync_token("notes").unwrap().as_deref(), Some("old"));
        assert!(library.conn().is_autocommit());

        // Nothing failing, the same pass lands whole.
        library
            .conn()
            .execute_batch("DROP TRIGGER temp.crash_i; DROP TRIGGER temp.crash_u;")
            .unwrap();
        apply_cloudkit(&mut library, pass()).unwrap();
        assert!(library.note("N1").unwrap().is_none());
        assert_eq!(library.sync_token("notes").unwrap().as_deref(), Some("new"));
    }
}

/// Notes others share with this account (#385): they live in the owner's zone in Notes' shared
/// database, which a pass reads beside this account's own. The shapes below are CloudKit Web
/// Services' own (`zones/list`, `changes/zone`, a `cloudkit.share` with its owner), handmade:
/// no shared note was at hand to record.
#[cfg(test)]
mod shared_tests {
    use super::*;
    use crate::cloudkit::ZoneWalk;
    use quince_core::Library;
    use serde_json::json;
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const OWNER: &str = "_4f1c2b7e9a0d8c6b5a4f3e2d1c0b9a87";

    fn bare(text: &str) -> String {
        use base64::{engine::general_purpose::STANDARD as B64, Engine};
        B64.encode(text.as_bytes())
    }

    fn zone_id() -> Value {
        json!({ "zoneName": "Notes", "ownerRecordName": OWNER, "zoneType": "REGULAR_CUSTOM_ZONE" })
    }

    fn folder(name: &str, title: &str) -> Value {
        json!({
            "recordName": name, "recordType": "Folder", "recordChangeTag": "f1", "zoneID": zone_id(),
            "fields": { "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": bare(title) } }
        })
    }

    fn note(name: &str, title: &str, body: &str, folder: &str) -> Value {
        json!({
            "recordName": name, "recordType": "Note", "recordChangeTag": "n1", "zoneID": zone_id(),
            "fields": {
                "TitleEncrypted": { "type": "ENCRYPTED_BYTES", "value": bare(title) },
                "TextDataEncrypted": { "type": "ENCRYPTED_BYTES", "value": bare(body) },
                "Folders": { "type": "REFERENCE_LIST", "value": [
                    { "recordName": folder, "action": "VALIDATE", "zoneID": zone_id() }
                ] },
                "ModificationDate": { "type": "TIMESTAMP", "value": 1_790_000_000_000_i64 }
            }
        })
    }

    /// The share that roots a shared folder, as CloudKit gives one: its owner, and its
    /// participants with the owner among them.
    fn share() -> Value {
        let ana = json!({
            "userIdentity": {
                "userRecordName": OWNER,
                "nameComponents": { "givenName": "Ana", "familyName": "Lima" },
                "lookupInfo": { "emailAddress": "ana@example.com" }
            },
            "type": "OWNER", "permission": "READ_WRITE", "acceptanceStatus": "ACCEPTED"
        });
        json!({
            "recordName": "Share-1D3E5F70", "recordType": "cloudkit.share", "zoneID": zone_id(),
            "fields": { "cloudkit.type": { "value": "com.apple.notes.folder" } },
            "owner": ana.clone(),
            "participants": [ana, {
                "userIdentity": { "userRecordName": "_me", "lookupInfo": { "emailAddress": "me@example.com" } },
                "type": "USER", "permission": "READ_WRITE", "acceptanceStatus": "ACCEPTED"
            }],
            "publicPermission": "NONE"
        })
    }

    fn zone(records: Vec<Value>, token: &str) -> Value {
        json!({ "zones": [{ "zoneID": zone_id(), "records": records, "syncToken": token, "moreComing": false }] })
    }

    /// A server playing iCloud: this account's own zone holding `own`, and one zone Ana shares
    /// holding `shared`.
    async fn icloud(own: Vec<Value>, shared: Value) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r"/private/changes/zone$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "zones": [{
                "zoneID": { "zoneName": "Notes", "zoneType": "REGULAR_CUSTOM_ZONE" },
                "records": own, "syncToken": "own-1", "moreComing": false }] })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"/shared/zones/list$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "zones": [{
                "zoneID": zone_id(), "syncToken": "z", "atomic": true }] })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"/shared/changes/zone$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(shared))
            .mount(&server)
            .await;
        server
    }

    fn own_notes() -> Vec<Value> {
        vec![
            folder("DefaultFolder-CloudKit", "Notes"),
            note(
                "MINE-1",
                "Groceries",
                "Groceries\nMilk",
                "DefaultFolder-CloudKit",
            ),
        ]
    }

    async fn sync(server: &MockServer, library: &mut Library, since: Option<&str>) {
        sync_cloudkit(
            &reqwest::Client::new(),
            &server.uri(),
            vec![],
            library,
            since,
        )
        .await
        .unwrap();
    }

    /// The reported bug: a folder shared with this account, and the note in it, never showed.
    /// They show now, under names that cannot meet this account's own (Ana's zone has its own
    /// DefaultFolder-CloudKit), read-only, with Ana's name beside them. A per-user record in
    /// her zone pins nothing here, and this account's own notes are as they were.
    #[tokio::test]
    async fn a_folder_shared_with_this_account_shows_read_only_with_its_owner() {
        let server = icloud(
            own_notes(),
            zone(
                vec![
                    share(),
                    folder("9F1A0C2E", "Trip plans"),
                    note("AB12CD34", "Lisbon", "Lisbon\nTram 28 at nine", "9F1A0C2E"),
                    // Filed in a folder of Ana's that is not shared: shown, unfiled.
                    note("EF56", "Packing", "Packing\nSocks", "DefaultFolder-CloudKit"),
                    json!({ "recordName": "Note_UserSpecific::_x/AB12CD34", "recordType": "Note_UserSpecific",
                            "fields": { "Note": { "value": { "recordName": "AB12CD34" } },
                                        "IsPinned": { "value": 1 } } }),
                ],
                "shared-1",
            ),
        )
        .await;
        let mut library = Library::in_memory().unwrap();
        sync(&server, &mut library, None).await;

        let key = shared_zone_key(OWNER, "Notes");
        let folders = library.note_folders().unwrap();
        let trip = folders
            .iter()
            .find(|f| f.title == "Trip plans")
            .expect("the shared folder is listed");
        assert_eq!(trip.guid, format!("{key}9F1A0C2E"));
        assert_eq!(trip.shared_by.as_deref(), Some("Ana Lima"));
        let own = folders
            .iter()
            .find(|f| f.guid == "DefaultFolder-CloudKit")
            .unwrap();
        assert_eq!(
            (own.title.as_str(), own.shared_by.as_deref()),
            ("Notes", None)
        );

        let lisbon = library
            .note(&format!("{key}AB12CD34"))
            .unwrap()
            .expect("the shared note is in the library");
        assert_eq!(lisbon.folder_guid.as_deref(), Some(trip.guid.as_str()));
        assert_eq!(lisbon.shared_by.as_deref(), Some("Ana Lima"));
        assert!(!lisbon.editable, "read-only");
        assert!(!lisbon.pinned, "her per-user record pins nothing here");
        assert_eq!(
            library.note_body(&lisbon.guid).unwrap().as_deref(),
            Some("Lisbon\nTram 28 at nine")
        );
        let packing = library.note(&format!("{key}EF56")).unwrap().unwrap();
        assert_eq!(packing.folder_guid, None, "her unshared folder is not ours");

        let mine = library.note("MINE-1").unwrap().unwrap();
        assert!(mine.shared_by.is_none());
        assert_eq!(mine.folder_guid.as_deref(), Some("DefaultFolder-CloudKit"));

        // Her zone was asked for by name and owner, as CloudKit finds a shared one.
        let asked: Vec<Value> = server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path().ends_with("/shared/changes/zone"))
            .map(|r| serde_json::from_slice(&r.body).unwrap())
            .collect();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0]["zones"][0]["zoneID"]["ownerRecordName"], OWNER);
        assert_eq!(
            shared_zones(&library).unwrap()[&key].cursor.as_deref(),
            Some("shared-1")
        );
    }

    /// The next pass carries on from where the last left each shared zone, and a note that
    /// changed there keeps its owner's name though the share did not come again.
    #[tokio::test]
    async fn the_next_pass_reads_a_shared_zone_on_from_its_cursor() {
        let mut library = Library::in_memory().unwrap();
        let first = icloud(
            own_notes(),
            zone(
                vec![
                    share(),
                    folder("9F1A0C2E", "Trip plans"),
                    note("AB12CD34", "Lisbon", "Lisbon", "9F1A0C2E"),
                ],
                "shared-1",
            ),
        )
        .await;
        sync(&first, &mut library, None).await;

        let next = icloud(
            vec![],
            zone(
                vec![note(
                    "AB12CD34",
                    "Lisbon",
                    "Lisbon\nTram 28 at ten",
                    "9F1A0C2E",
                )],
                "shared-2",
            ),
        )
        .await;
        sync(&next, &mut library, Some("own-1")).await;
        let asked: Value = next
            .received_requests()
            .await
            .unwrap()
            .iter()
            .find(|r| r.url.path().ends_with("/shared/changes/zone"))
            .map(|r| serde_json::from_slice(&r.body).unwrap())
            .unwrap();
        assert_eq!(asked["zones"][0]["syncToken"], "shared-1");

        let key = shared_zone_key(OWNER, "Notes");
        let lisbon = library.note(&format!("{key}AB12CD34")).unwrap().unwrap();
        assert_eq!(lisbon.shared_by.as_deref(), Some("Ana Lima"));
        assert_eq!(
            library.note_body(&lisbon.guid).unwrap().as_deref(),
            Some("Lisbon\nTram 28 at ten")
        );
        assert!(
            library.note("MINE-1").unwrap().is_some(),
            "an empty delta deletes nothing"
        );
    }

    fn walk(records: Vec<Value>, whole: bool) -> Option<ZoneWalk> {
        Some(ZoneWalk {
            records,
            token: Some("t".into()),
            complete: true,
            from_start: whole,
        })
    }

    fn pass(own: Vec<Value>, incremental: bool, shared: Option<Vec<SharedRead>>) -> NotesFetch {
        NotesFetch {
            records: own,
            token: Some("own".into()),
            incremental,
            shared,
        }
    }

    fn ana(walk: Option<ZoneWalk>) -> SharedRead {
        SharedRead {
            key: shared_zone_key(OWNER, "Notes"),
            walk,
        }
    }

    /// This account's own folder, shared out: the folder names its share, the share whom it
    /// reaches, and a note in it is shared with it; a note in an unshared folder is the
    /// person's alone. A pass carrying only the share (someone invited) says whom it reaches
    /// now; the folder without its share and the share's tombstone, that no one else does.
    #[test]
    fn whom_this_accounts_own_notes_reach() {
        use quince_core::sharing::{Place, Sharing};
        let mut library = Library::in_memory().unwrap();
        let shared_folder = |share: bool| {
            let mut f = folder("F", "Trip plans");
            if share {
                f["share"] = json!({ "recordName": "Share-1D3E5F70", "zoneID": zone_id() });
            }
            f
        };
        let records = vec![
            shared_folder(true),
            folder("G", "Home"),
            share(),
            note("A", "Lisbon", "Lisbon", "F"),
            note("B", "Milk", "Milk", "G"),
        ];
        apply_cloudkit(&mut library, pass(records, false, None)).unwrap();
        let of = |l: &Library, place, guid| l.sharing(place, guid).unwrap();
        let one = Some(Sharing::People { count: Some(1) });
        assert_eq!(of(&library, Place::Note, "A"), one, "in the shared folder");
        assert_eq!(of(&library, Place::NoteFolder, "F"), one);
        assert_eq!(of(&library, Place::Note, "B"), Some(Sharing::Private));

        let mut wider = share();
        wider["participants"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "type": "USER", "acceptanceStatus": "PENDING" }));
        apply_cloudkit(&mut library, pass(vec![wider], true, None)).unwrap();
        assert_eq!(
            of(&library, Place::Note, "A"),
            Some(Sharing::People { count: Some(2) }),
            "someone invited, the folder unchanged"
        );

        let gone = json!({ "recordName": "Share-1D3E5F70", "deleted": true });
        apply_cloudkit(
            &mut library,
            pass(vec![shared_folder(false), gone], true, None),
        )
        .unwrap();
        assert_eq!(of(&library, Place::Note, "A"), Some(Sharing::Private));
    }

    /// A share no folder or note names — the field Apple roots it by read under another name —
    /// leaves every note not known, never the person's alone; a share that names its root
    /// makes that folder shared whatever the folder's own record said.
    #[test]
    fn a_share_nothing_names_leaves_notes_not_known() {
        use quince_core::sharing::{Place, Sharing};
        let mut library = Library::in_memory().unwrap();
        let mut renamed = folder("F", "Trip plans");
        renamed["shareReference"] = json!({ "recordName": "Share-1D3E5F70" });
        let records = vec![
            renamed,
            folder("G", "Home"),
            share(),
            note("A", "Lisbon", "Lisbon", "F"),
            note("B", "Milk", "Milk", "G"),
        ];
        apply_cloudkit(&mut library, pass(records, false, None)).unwrap();
        for guid in ["A", "B"] {
            assert_eq!(library.sharing(Place::Note, guid).unwrap(), None, "{guid}");
        }

        let mut rooted = share();
        rooted["rootRecord"] = json!({ "recordName": "F" });
        apply_cloudkit(&mut library, pass(vec![rooted], true, None)).unwrap();
        assert_eq!(
            library.sharing(Place::Note, "A").unwrap(),
            Some(Sharing::People { count: Some(1) }),
            "named by its share"
        );
        assert_eq!(
            library.sharing(Place::Note, "B").unwrap(),
            Some(Sharing::Private),
            "every share claimed again"
        );
    }

    /// Each zone prunes only itself: a whole pass of this account's own zone leaves shared
    /// notes alone, and a whole read of Ana's zone drops only what she no longer shares.
    #[test]
    fn a_whole_read_prunes_only_its_own_zone() {
        let key = shared_zone_key(OWNER, "Notes");
        let mut library = Library::in_memory().unwrap();
        let shared = vec![
            share(),
            folder("F", "Trip plans"),
            note("A", "Lisbon", "Lisbon", "F"),
            note("B", "Porto", "Porto", "F"),
        ];
        apply_cloudkit(
            &mut library,
            pass(own_notes(), false, Some(vec![ana(walk(shared, true))])),
        )
        .unwrap();
        assert_eq!(library.notes_in(None).unwrap().len(), 3);

        // This account's zone read whole, Ana's not read this time (unreachable): nothing of
        // hers goes, and the cursor she was left at stays.
        apply_cloudkit(
            &mut library,
            pass(own_notes(), false, Some(vec![ana(None)])),
        )
        .unwrap();
        assert!(library.note(&format!("{key}A")).unwrap().is_some());
        assert_eq!(
            shared_zones(&library).unwrap()[&key].cursor.as_deref(),
            Some("t")
        );

        // Hers read whole without B: B goes, A and this account's own stay.
        apply_cloudkit(
            &mut library,
            pass(
                vec![],
                true,
                Some(vec![ana(walk(
                    vec![
                        folder("F", "Trip plans"),
                        note("A", "Lisbon", "Lisbon", "F"),
                    ],
                    true,
                ))]),
            ),
        )
        .unwrap();
        assert!(library.note(&format!("{key}B")).unwrap().is_none());
        assert!(library.note(&format!("{key}A")).unwrap().is_some());
        assert!(library.note("MINE-1").unwrap().is_some());
        assert_eq!(
            library
                .note(&format!("{key}A"))
                .unwrap()
                .unwrap()
                .shared_by
                .as_deref(),
            Some("Ana Lima"),
            "her name kept from the read that had the share"
        );

        // A shared database that could not be listed touches nothing shared.
        apply_cloudkit(&mut library, pass(vec![], true, None)).unwrap();
        assert!(library.note(&format!("{key}A")).unwrap().is_some());

        // Listed, and her zone gone from it: no longer shared with this account, so it goes,
        // folder and all, and this account's own stays.
        apply_cloudkit(&mut library, pass(vec![], true, Some(vec![]))).unwrap();
        assert!(library.note(&format!("{key}A")).unwrap().is_none());
        assert!(library
            .note_folders()
            .unwrap()
            .iter()
            .all(|f| !f.guid.starts_with(&key)));
        assert!(library.note("MINE-1").unwrap().is_some());
        assert!(shared_zones(&library).unwrap().is_empty());
    }

    /// Nothing shared is ever written: each write refuses before a single request, so none can
    /// land in this account's own zone as a stray copy.
    #[tokio::test]
    async fn a_shared_note_or_folder_is_never_written() {
        let server = MockServer::start().await;
        let http = reqwest::Client::new();
        let root = server.uri();
        let key = shared_zone_key(OWNER, "Notes");
        let shared = Note {
            guid: format!("{key}AB12CD34"),
            folder_guid: Some(format!("{key}F")),
            title: "Lisbon".into(),
            snippet: None,
            body: Some("Lisbon".into()),
            locked: false,
            pinned: false,
            created_at: None,
            modified_at: None,
            editable: false,
            etag: Some("n1".into()),
            runs: None,
            shared_by: Some("Ana Lima".into()),
        };
        let refused = |r: Result<()>| {
            assert!(
                matches!(&r, Err(Error::Refused(m)) if m == quince_core::notes::SHARED_READ_ONLY),
                "{r:?}"
            );
        };
        refused(edit_cloudkit(&http, &root, vec![], &shared, "Lisbon!").await);
        refused(move_cloudkit(&http, &root, vec![], &shared, None).await);
        refused(pin_cloudkit(&http, &root, vec![], &shared, true).await);
        refused(delete_cloudkit(&http, &root, vec![], &shared).await);
        refused(rename_folder_cloudkit(&http, &root, vec![], &format!("{key}F"), "X").await);
        refused(delete_folder_cloudkit(&http, &root, vec![], &[], &[], &format!("{key}F")).await);
        refused(
            create_cloudkit_named(
                &http,
                &root,
                vec![],
                "NEW",
                Some(&format!("{key}F")),
                "Hi",
                None,
            )
            .await,
        );
        refused(
            create_folder_cloudkit(&http, &root, vec![], "Sub", Some(&format!("{key}F")))
                .await
                .map(|_| ()),
        );
        assert!(server.received_requests().await.unwrap().is_empty());
    }

    /// A shared database answer that can't be read, or that lists Ana's zone as unreadable
    /// right now, says nothing about what is shared: her notes stay. Read as "no zones", it
    /// deleted every shared note kept here.
    #[tokio::test]
    async fn a_list_that_cannot_be_read_forgets_nothing_shared() {
        let mut library = Library::in_memory().unwrap();
        let first = icloud(
            own_notes(),
            zone(
                vec![
                    share(),
                    folder("F", "Trip plans"),
                    note("A", "Lisbon", "Lisbon", "F"),
                ],
                "shared-1",
            ),
        )
        .await;
        sync(&first, &mut library, None).await;
        let key = shared_zone_key(OWNER, "Notes");
        let lisbon = format!("{key}A");
        assert!(library.note(&lisbon).unwrap().is_some());

        for listing in [
            ResponseTemplate::new(200).set_body_string("<html>try again</html>"),
            ResponseTemplate::new(200).set_body_json(json!({ "zones": [{
                "zoneID": zone_id(), "serverErrorCode": "INTERNAL_ERROR",
                "reason": "try again later" }] })),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path_regex(r"/private/changes/zone$"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "zones": [{
                    "zoneID": { "zoneName": "Notes", "zoneType": "REGULAR_CUSTOM_ZONE" },
                    "records": [], "syncToken": "own-2", "moreComing": false }] })))
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path_regex(r"/shared/zones/list$"))
                .respond_with(listing)
                .mount(&server)
                .await;
            sync(&server, &mut library, Some("own-1")).await;
            assert!(library.note(&lisbon).unwrap().is_some(), "her note is kept");
            assert!(library
                .note_folders()
                .unwrap()
                .iter()
                .any(|f| f.guid == format!("{key}F")));
            assert_eq!(
                shared_zones(&library).unwrap()[&key].cursor.as_deref(),
                Some("shared-1"),
                "read on from where it was"
            );
        }
    }
}
