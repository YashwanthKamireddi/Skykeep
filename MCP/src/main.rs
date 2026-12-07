use anyhow::{ensure, Context, Result};
use quince_core::{
    notes::{NoteFolder, TRASH_FOLDER},
    Library,
};
use quince_icloud::ckdocument::Run;
use quince_sync::notes::{
    record_note_create, record_note_delete, record_note_move, record_note_pin, record_note_save,
    NOTES,
};
use serde_json::{json, Value};
use std::{
    env, io,
    path::{Path, PathBuf},
};

fn field<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("Missing or empty {key}"))
}

/// The note's text measured as Apple measures it: UTF-16 units.
fn utf16_len(text: &str) -> u64 {
    text.encode_utf16().count() as u64
}

/// Formatting given with a note: runs over its whole text, or none.
fn runs_arg(args: &Value, body: &str) -> Result<Option<Vec<Run>>> {
    let Some(value) = args.get("runs").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let runs: Vec<Run> = serde_json::from_value(value.clone()).context("Invalid runs")?;
    // An attachment's place is Apple's own run, kept as it is: a run naming one (as get_note
    // gives them back) is fine over a note that has it, and never makes one.
    ensure!(
        args.get("id").is_some() || runs.iter().all(|r| r.attachment.is_none()),
        "Runs cannot place attachments; use attach_file"
    );
    let covered: u64 = runs.iter().map(|r| r.length).sum();
    ensure!(
        covered == utf16_len(body),
        "Runs cover {covered} UTF-16 units but the body has {}",
        utf16_len(body)
    );
    Ok(Some(runs))
}

/// The library opened to queue a change in it — only one this bridge was built for: a change
/// laid in a library of another version could be one Skykeep reads wrongly.
fn writer(directory: &Path) -> Result<Library> {
    ensure!(
        Library::open_reader(directory)?.schema_version()? == Library::in_memory()?.schema_version()?,
        "The Skykeep database version differs from this bridge. Rebuild against the installed version."
    );
    Ok(Library::open(directory)?)
}

fn usable_folder(library: &Library, folder: &str) -> Result<()> {
    ensure!(
        library
            .note_folders()?
            .iter()
            .any(|f| f.guid == folder && !f.is_trash()),
        "Folder not found or unavailable for creation"
    );
    Ok(())
}

/// What iCloud's services need: the HTTP client riding the session Skykeep keeps for this
/// library, the CloudKit root and the service parameters. The stored session is used as it
/// is; only when Apple turns it down is it resumed (`fresh`).
async fn cloudkit(directory: &Path, fresh: bool) -> Result<(reqwest::Client, String, Vec<(String, String)>)> {
    let mut client = quince_auth::Client::new(directory)?;
    if fresh || client.session().service_url("ckdatabasews").is_none() {
        ensure!(
            client.resume().await?,
            "Apple asks for a fresh sign-in. Open Skykeep and sign in again."
        );
    }
    let root = client
        .session()
        .service_url("ckdatabasews")
        .context("Apple hasn't offered CloudKit for this account")?;
    Ok((client.http().clone(), root, client.service_params()))
}

/// Run `call` against iCloud, resuming the session once if Apple says it lapsed.
fn online<T, F, Fut>(directory: &Path, call: F) -> Result<T>
where
    F: Fn(reqwest::Client, String, Vec<(String, String)>) -> Fut,
    Fut: std::future::Future<Output = quince_icloud::Result<T>>,
{
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let (http, root, params) = cloudkit(directory, false).await?;
        match call(http, root, params).await {
            Err(quince_icloud::Error::ReauthRequired) => {
                let (http, root, params) = cloudkit(directory, true).await?;
                Ok(call(http, root, params).await?)
            }
            other => Ok(other?),
        }
    })
}

/// A 2×2 table a phone made and nobody typed in (iOS, 2026-10-21; the one quince-icloud's
/// table tests read), gzip + base64: what every table made here grows from, so its
/// structure is a phone's own and only rows, columns and text are added the way
/// `quince_icloud::table` adds them.
const BLANK_TABLE: &[&str] = &[
    "H4sIAAAAAAAC/+NgEJrCx8EgwCDVy8fFxsUCZDJKBWT5cQhIaXEwCKkpqRhAgS4WAgak2DgYhZgMGIE0M5BmBtKs",
    "QJoDSLMBaV4pHi4uiNlAHpOUbpY2B6OUOgeTkLKSonNQSGJSTqpzfk5pbp5LZlFqcklmfp5PalpJSH5QZnpGidR5",
    "xibG04xcixi5qrh8hNje798DRFICYANBLgfTGoxgEUagCJMUmNZgkhLj4gDK/QcCfqA6OFuLiYMRhIVEgF4UcN8/",
    "Zdc0O58NW/8ompg/bY4GijIKCXRslzZpf+khtX1CwmqWOrGjQipcAlxMBiBvsUhBAwoswg4UYYOJIKlixVDFDhOR",
    "4sni4mACBg6LEBMajwmFx4zCY6F1SFy+5dZXeNKjYYXps9Rqi3hhSEiULeB1iFVzXbrz8ZdVur7zYqB+5AL6iBPF",
    "jzxAEW60kACp4sJQxYM1JFhReGwoPHYUHoeUmhHEfE6gaXwo5nMDRQTh5sPUAXUZ8KOoAyVMAbg6vSAdIQYsIYkj",
    "3EhWj+wOIQx3CNPLHUocmSmpeSWZJZVKYslF2DKeEktxak6aEltyUVB+ebESZ2iop4tnXkpqhRJnchFEbbESd3Jq",
    "Tg6UoyWenJ+rl1hQkJOq5xzkEqLnF+xXmpuUWoRFIrikKDMvXUsUQwJki5YYmjCwZCgFcrQ0MMSDUtMzi0tSi3xL",
    "c0oywxJzSlN9UhOLS7SUiVCJYTvQmqLUVC1JrMJ++SmpWNzrkliSiF04VcsQIZyXX5JarOfp7JyTX5oSXJmXDPS9",
    "f1IWMKQdgYFdBowG1zJgdCD7EKbFDegfkI7g1BxIxASXgAxXwlQZEuJYmpKZH5SanF+UAgpebcJq9NyKEtNzQVar",
    "YlMcUpSYV5xclFlQEpwKUSaOrgxabGNKAPWDJIwEHnPIZbx94qQ1MeuT0uaqqWuNBNq5omP9WF339HemNm5q7ftn",
    "hFHKGglcUoqI7r3svah/1rrP+k5J+4wwymcjgVOTnsYvMnO+Nl2xUaJ21UQzI4ySy0jgMMe39l/s/mH7/LPf5135",
    "8tQIoxyzkuGS4sJwpRATsFpi4mAEAHKl+GwZBwAA",
];

/// What a system too old to draw a table shows in its place, as this account's phone writes
/// it on the tables it makes.
const TABLE_WORDS: quince_icloud::notes::attach::TableWords<'static> =
    quince_icloud::notes::attach::TableWords {
        title: "Tabla",
        subtitle_ios: "Actualiza iOS para ver esta tabla.",
        subtitle_mac: "Actualiza macOS para ver esta tabla.",
    };

/// A table's document holding `cells` (every row as wide as the first), grown from
/// [`BLANK_TABLE`] and written as base64 the way Apple carries it. `None` when
/// `quince_icloud::table` cannot make exactly that grid.
fn table_document(cells: &[Vec<String>]) -> Option<String> {
    use quince_icloud::table as t;
    let (rows, columns) = (cells.len(), cells.first()?.len());
    if rows == 0 || columns == 0 || cells.iter().any(|r| r.len() != columns) {
        return None;
    }
    // Typed in first: a table nobody has typed in has no list of writers yet, and a row or a
    // column cannot be added to it. Its first cell's own text, or a space taken back at the end.
    let first = cells[0][0].as_str();
    let mut doc = t::with_cell_in_base64(&BLANK_TABLE.concat(), 0, 0, if first.is_empty() { " " } else { first })?;
    for at in 2..rows {
        doc = t::with_row_in_base64(&doc, at)?;
    }
    for at in 2..columns {
        doc = t::with_column_in_base64(&doc, at)?;
    }
    if rows == 1 {
        doc = t::without_line_in_base64(&doc, false, 1)?;
    }
    if columns == 1 {
        doc = t::without_line_in_base64(&doc, true, 1)?;
    }
    for (r, row) in cells.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            if !text.is_empty() && (r, c) != (0, 0) {
                doc = t::with_cell_in_base64(&doc, r, c, text)?;
            }
        }
    }
    if first.is_empty() {
        doc = t::with_cell_in_base64(&doc, 0, 0, "")?;
    }
    (t::cells_from_base64(&doc)?.as_slice() == cells).then_some(doc)
}

/// The fields of a protobuf message: number, then a varint's value or a length-delimited
/// field's bytes. `None` for bytes that are not one.
fn proto_fields(mut b: &[u8]) -> Option<Vec<(u64, u64, &[u8])>> {
    fn varint(b: &mut &[u8]) -> Option<u64> {
        let (mut value, mut shift) = (0u64, 0);
        loop {
            let (&byte, rest) = b.split_first()?;
            *b = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }
    let mut out = Vec::new();
    while !b.is_empty() {
        let key = varint(&mut b)?;
        match key & 7 {
            0 => out.push((key >> 3, varint(&mut b)?, &b[..0])),
            2 => {
                let n = usize::try_from(varint(&mut b)?).ok()?;
                let (bytes, rest) = (b.get(..n)?, b.get(n..)?);
                out.push((key >> 3, 0, bytes));
                b = rest;
            }
            1 => b = b.get(8..)?,
            5 => b = b.get(4..)?,
            _ => return None,
        }
    }
    Some(out)
}

/// The id Apple gave the paragraph of the heading `heading` in a note's document: what a
/// link to that section names. Measured on a phone's note (iOS 27): a run's field 2 is its
/// paragraph's setting, and that setting's field 9 the paragraph's own uuid.
fn heading_paragraph(document: &str, text: &str, heading: &str) -> Result<String> {
    use base64::Engine;
    let raw = base64::engine::general_purpose::STANDARD.decode(document.trim())?;
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut at = 0usize;
    for run in quince_icloud::ckdocument::debug_attribute_runs(&raw) {
        let fields = proto_fields(&run).context("A run of this note cannot be read")?;
        let length = fields.iter().find(|f| f.0 == 1).map_or(0, |f| f.1) as usize;
        let start = at;
        at += length;
        let Some(setting) = fields.iter().find(|f| f.0 == 2).and_then(|f| proto_fields(f.2)) else {
            continue;
        };
        // A heading or a subheading, whose line reads as asked.
        if !setting.iter().any(|f| f.0 == 1 && (f.1 == 1 || f.1 == 2)) {
            continue;
        }
        let line_start = units[..start].iter().rposition(|&u| u == 10).map_or(0, |p| p + 1);
        let line_end = units[start..].iter().position(|&u| u == 10).map_or(units.len(), |p| start + p);
        if String::from_utf16_lossy(&units[line_start..line_end]).trim() != heading {
            continue;
        }
        if let Some(id) = setting.iter().find(|f| f.0 == 9 && f.2.len() == 16) {
            return Ok(uuid::Uuid::from_slice(id.2)?.to_string().to_uppercase());
        }
    }
    anyhow::bail!("No heading “{heading}” with an id of its own in that note. A note just made gets its paragraph ids once an Apple device has synced it.")
}

/// This installation's writer id, the one Skykeep signs its edits with, adopted here too: a
/// note written from the bridge then lists one writer for this computer, not one per run.
fn adopt_writer(library: &Library) {
    if let Some(id) = library
        .state("documents.writer")
        .ok()
        .flatten()
        .and_then(|w| uuid::Uuid::parse_str(&w).ok())
    {
        quince_icloud::topotext::set_writer(*id.as_bytes());
    }
}

fn pending_for(library: &Library, id: &str) -> Result<usize> {
    Ok(library
        .outbox_pending(NOTES)?
        .iter()
        .filter(|p| p.record == id)
        .count())
}

fn run(directory: PathBuf, operation: &str, args: Value) -> Result<Value> {
    ensure!(
        directory.join("library.db").is_file(),
        "Open Skykeep and sync Notes first."
    );
    let reader = Library::open_reader(&directory)?;
    adopt_writer(&reader);
    match operation {
        "remote_record" => {
            // Any record of the Notes zone as iCloud holds it, long values cut short: for
            // seeing what Apple writes before writing one like it.
            let id = field(&args, "id")?.to_owned();
            drop(reader);
            let mut record = online(&directory, |http, root, params| {
                let id = id.clone();
                async move {
                    quince_icloud::cloudkit::ZoneClient::new(&http, &root, "com.apple.notes", params)
                        .lookup_record("Notes", &id)
                        .await
                }
            })?
            .context("Apple has no such record")?;
            if let Some(fields) = record.get_mut("fields").and_then(Value::as_object_mut) {
                for value in fields.values_mut() {
                    if let Some(text) = value.get("value").and_then(Value::as_str) {
                        if text.len() > 120 {
                            value["value"] = json!(format!("<{} chars>", text.len()));
                        }
                    }
                }
            }
            Ok(record)
        }
        "list_folders" => Ok(json!(reader.note_folders()?)),
        "list_notes" => {
            let limit = args["max"].as_u64().unwrap_or(25).clamp(1, 1000) as usize;
            let notes = reader.notes_in(args["folder_id"].as_str())?;
            Ok(json!(notes.into_iter().take(limit).collect::<Vec<_>>()))
        }
        "search_notes" => {
            let limit = args["max"].as_u64().unwrap_or(25).clamp(1, 1000) as usize;
            let notes = reader.search_notes(field(&args, "query")?)?;
            Ok(json!(notes.into_iter().take(limit).collect::<Vec<_>>()))
        }
        "get_note" => {
            let id = field(&args, "id")?;
            let mut note = reader.note(id)?.context("Note not found")?;
            note.body = reader.note_body(id)?;
            // The formatting too, as runs over the body (the note itself leaves it out).
            let stored: Option<Vec<Run>> = reader
                .note_runs(id)?
                .and_then(|r| serde_json::from_str(&r).ok());
            let markdown = args["markdown"].as_bool().unwrap_or(false).then(|| {
                quince_icloud::markdown::note_to_markdown(
                    note.body.as_deref().unwrap_or_default(),
                    stored.as_deref().unwrap_or_default(),
                )
            });
            let mut note = json!(note);
            note["runs"] = json!(stored);
            if let Some(markdown) = markdown {
                note["markdown"] = json!(markdown);
            }
            Ok(note)
        }
        "move_note" | "delete_note" | "pin_note" => {
            let id = field(&args, "id")?;
            drop(reader);
            let mut library = writer(&directory)?;
            let note = library.note(id)?.context("Note not found")?;
            let in_trash = note.folder_guid.as_deref() == Some(TRASH_FOLDER);
            match operation {
                "move_note" => {
                    // No folder is Apple's own "Notes". Out of Recently Deleted, this recovers it.
                    let folder = args["folder_id"].as_str().filter(|f| !f.is_empty());
                    if let Some(folder) = folder {
                        usable_folder(&library, folder)?;
                    }
                    record_note_move(&mut library, id, folder.map(str::to_owned))?;
                }
                "delete_note" => {
                    // To Recently Deleted, where it waits thirty days. From there it is for good,
                    // and only when asked for in so many words.
                    ensure!(
                        !in_trash || args["permanent"].as_bool() == Some(true),
                        "This note is already in Recently Deleted. Deleting it again is for good: pass permanent true."
                    );
                    record_note_delete(&mut library, &note)?;
                }
                _ => {
                    ensure!(!in_trash, "A note in Recently Deleted cannot be pinned");
                    let pinned = args["pinned"].as_bool().context("Missing pinned")?;
                    record_note_pin(&mut library, id, pinned)?;
                }
            }
            Ok(json!({ "id": id, "queued": true }))
        }
        "rename_folder" => {
            let id = field(&args, "id")?.to_owned();
            let title = field(&args, "title")?.trim().to_owned();
            let folder = reader
                .note_folders()?
                .into_iter()
                .find(|f| f.guid == id)
                .context("Folder not found")?;
            drop(reader);
            online(&directory, |http, root, params| {
                let (id, title) = (id.clone(), title.clone());
                async move {
                    quince_icloud::notes::rename_folder_cloudkit(&http, &root, params, &id, &title)
                        .await
                }
            })?;
            Library::open(&directory)?.put_note_folders(&[NoteFolder {
                title: title.clone(),
                ..folder
            }])?;
            Ok(json!({ "id": id, "title": title }))
        }
        "delete_folder" => {
            let id = field(&args, "id")?.to_owned();
            let folders = reader.note_folders()?;
            let folder = folders
                .iter()
                .find(|f| f.guid == id)
                .context("Folder not found")?;
            // Said by name as well as by id: a folder takes every note in it, and in the
            // folders inside it, to Recently Deleted.
            ensure!(
                args["confirm_title"].as_str() == Some(folder.title.as_str()),
                "Pass confirm_title with the folder's exact title ({}) to delete it",
                folder.title
            );
            // This folder and every folder under it, as the delete at Apple walks them.
            let mut doomed = vec![id.clone()];
            let mut i = 0;
            while i < doomed.len() {
                let parent = doomed[i].clone();
                doomed.extend(
                    folders
                        .iter()
                        .filter(|f| f.parent_guid.as_deref() == Some(parent.as_str()))
                        .map(|f| f.guid.clone()),
                );
                i += 1;
            }
            let notes = reader.notes_in(None)?;
            drop(reader);
            // Its notes go to Recently Deleted first, and Apple can still count the last of
            // them as filed here for a moment: the folder's own delete is then turned down
            // ("would violate validating reference") and goes through when asked again.
            let mut tries = 0;
            loop {
                let deleted = online(&directory, |http, root, params| {
                    let id = id.clone();
                    async move {
                        quince_icloud::notes::delete_folder_cloudkit(
                            &http, &root, params, &[], &[], &id,
                        )
                        .await
                    }
                });
                match deleted {
                    Err(e) if tries < 4 && e.to_string().contains("validating reference") => {
                        tries += 1;
                        std::thread::sleep(std::time::Duration::from_secs(3));
                    }
                    other => break other?,
                }
            }
            // Kept here as Apple now holds it: the notes in Recently Deleted, the folders gone.
            let mut library = Library::open(&directory)?;
            let moved: Vec<&str> = notes
                .iter()
                .filter(|n| n.folder_guid.as_ref().is_some_and(|f| doomed.contains(f)))
                .map(|n| n.guid.as_str())
                .collect();
            library.atomically(|l| -> Result<()> {
                for guid in &moved {
                    l.set_note_folder(guid, Some(TRASH_FOLDER))?;
                }
                l.remove_note_folders(&doomed)?;
                Ok(())
            })?;
            Ok(json!({ "deleted_folders": doomed.len(), "notes_to_recently_deleted": moved.len() }))
        }
        "list_attachments" => {
            let id = field(&args, "id")?;
            reader.note(id)?.context("Note not found")?;
            let runs: Vec<Run> = reader
                .note_runs(id)?
                .and_then(|r| serde_json::from_str(&r).ok())
                .unwrap_or_default();
            // Where each sits, in UTF-16 units of the body, and what Apple says it is.
            let mut placed = Vec::new();
            let mut at = 0u64;
            for run in &runs {
                if let Some(attachment) = &run.attachment {
                    placed.push((attachment.clone(), at));
                }
                at += run.length;
            }
            drop(reader);
            let infos = online(&directory, |http, root, params| {
                let placed = placed.clone();
                async move {
                    let mut out = Vec::new();
                    for (attachment, offset) in placed {
                        let info = quince_icloud::note_media::info(
                            &http,
                            &root,
                            params.clone(),
                            &attachment,
                        )
                        .await?;
                        let mut info = json!(info);
                        info["offset"] = json!(offset);
                        out.push(info);
                    }
                    Ok(out)
                }
            })?;
            Ok(json!(infos))
        }
        "save_attachment" => {
            let id = field(&args, "attachment_id")?.to_owned();
            let path = PathBuf::from(field(&args, "path")?);
            ensure!(
                !path.exists() || args["overwrite"].as_bool() == Some(true),
                "{} already exists; pass overwrite true to replace it",
                path.display()
            );
            drop(reader);
            let bytes = online(&directory, |http, root, params| {
                let id = id.clone();
                async move {
                    quince_icloud::note_media::bytes(
                        &http,
                        &root,
                        params,
                        &id,
                        quince_icloud::note_media::Part::File,
                    )
                    .await
                }
            })?;
            std::fs::write(&path, &bytes).with_context(|| format!("Writing {}", path.display()))?;
            Ok(json!({ "path": path, "bytes": bytes.len() }))
        }
        "get_table" | "set_table_cell" => {
            let id = field(&args, "attachment_id")?.to_owned();
            drop(reader);
            let cells = if operation == "get_table" {
                online(&directory, |http, root, params| {
                    let id = id.clone();
                    async move {
                        let record = quince_icloud::cloudkit::ZoneClient::new(
                            &http,
                            &root,
                            "com.apple.notes",
                            params,
                        )
                        .lookup_record("Notes", &id)
                        .await?
                        .ok_or(quince_icloud::Error::NotFound)?;
                        record
                            .pointer("/fields/MergeableDataEncrypted/value")
                            .and_then(Value::as_str)
                            .and_then(quince_icloud::table::cells_from_base64)
                            .ok_or_else(|| {
                                quince_icloud::Error::Refused("That attachment is not a table Skykeep can read.".into())
                            })
                    }
                })?
            } else {
                let row = args["row"].as_u64().context("Missing row")? as usize;
                let column = args["column"].as_u64().context("Missing column")? as usize;
                let text = args["text"].as_str().context("Missing text")?.to_owned();
                online(&directory, |http, root, params| {
                    let (id, text) = (id.clone(), text.clone());
                    async move {
                        quince_icloud::notes::set_table_cell_cloudkit(
                            &http, &root, params, &id, row, column, &text,
                        )
                        .await
                    }
                })?
            };
            // What the window draws the table from, kept as Apple now holds it.
            if let Ok(stored) = serde_json::to_string(&cells) {
                let _ = Library::open(&directory)?
                    .set_state(&quince_icloud::table::state_key(&id), &stored);
            }
            Ok(json!({ "attachment_id": id, "cells": cells }))
        }
        "sync_status" => {
            let id = field(&args, "id")?;
            let pending = pending_for(&reader, id)?;
            let refused: Vec<_> = reader
                .outbox_refused()?
                .into_iter()
                .filter(|r| r.change.service == NOTES && r.change.record == id)
                .map(|r| r.reason)
                .collect();
            let exists = reader.note(id)?.is_some();
            Ok(json!({ "exists": exists, "pending": pending, "refused": refused }))
        }
        "queue_status" => {
            let pending = reader.outbox_pending(NOTES)?;
            let mut records: Vec<&str> = pending.iter().map(|p| p.record.as_str()).collect();
            records.dedup();
            let refused: Vec<_> = reader
                .outbox_refused()?
                .into_iter()
                .filter(|r| r.change.service == NOTES)
                .map(|r| json!({ "id": r.change.record, "reason": r.reason }))
                .collect();
            Ok(json!({ "pending": pending.len(), "notes_pending": records.len(), "refused": refused }))
        }
        "remote_note" => {
            // The note as Apple holds it now, read from iCloud rather than from the library:
            // what a phone shows, to check a write really arrived as it was made.
            let id = field(&args, "id")?.to_owned();
            drop(reader);
            let record = online(&directory, |http, root, params| {
                let id = id.clone();
                async move {
                    quince_icloud::cloudkit::ZoneClient::new(&http, &root, "com.apple.notes", params)
                        .lookup_record("Notes", &id)
                        .await
                }
            })?
            .context("Apple has no such note")?;
            let document = record
                .pointer("/fields/TextDataEncrypted/value")
                .and_then(Value::as_str)
                .context("That note has no body Apple will let us read")?;
            // Each run's fields as Apple wrote them, with the ones this app does not model —
            // to find out how a phone keeps something new (a section folded, say).
            let raw = (args["raw"].as_bool() == Some(true)).then(|| {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD
                    .decode(document.trim())
                    .map(|bytes| {
                        quince_icloud::ckdocument::debug_attribute_runs(&bytes)
                            .iter()
                            .map(|run| quince_icloud::ckdocument::debug_tree(run, 4))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            });
            let raw_doc = (args["raw"].as_bool() == Some(true)).then(|| {
                quince_icloud::ckdocument::debug_inflate(document)
                    .map(|plain| quince_icloud::ckdocument::debug_tree(&plain, 3))
                    .unwrap_or_default()
            });
            let raw_fields = (args["raw"].as_bool() == Some(true)).then(|| {
                record
                    .get("fields")
                    .and_then(Value::as_object)
                    .map(|f| {
                        f.iter()
                            .filter(|(k, _)| k.as_str() != "TextDataEncrypted")
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect::<serde_json::Map<_, _>>()
                    })
                    .unwrap_or_default()
            });
            Ok(json!({
                "id": id,
                "raw_runs": raw,
                "raw_doc": raw_doc,
                "raw_fields": raw_fields,
                "body": quince_icloud::ckdocument::stored_text_from_base64(document),
                "runs": quince_icloud::ckdocument::runs_from_base64(document),
                "folder": record.pointer("/fields/Folder/value/recordName"),
                "deleted": record.pointer("/fields/Deleted/value"),
                "created_ms": record.pointer("/fields/CreationDate/value"),
                "modified_ms": record.pointer("/fields/ModificationDate/value"),
                "change_tag": record.get("recordChangeTag"),
            }))
        }
        "create_folder" => {
            let title = field(&args, "title")?.trim().to_owned();
            let parent = args["parent_id"].as_str().filter(|p| !p.is_empty()).map(str::to_owned);
            if let Some(parent) = &parent {
                usable_folder(&reader, parent)?;
            }
            // One already there with that name, in that place, is answered rather than made twice.
            if let Some(found) = reader.note_folders()?.into_iter().find(|f| {
                !f.is_trash() && f.title == title && f.parent_guid == parent
            }) {
                return Ok(json!({ "id": found.guid, "created": false }));
            }
            drop(reader);
            let guid = online(&directory, |http, root, params| {
                let (title, parent) = (title.clone(), parent.clone());
                async move {
                    quince_icloud::notes::create_folder_cloudkit(
                        &http,
                        &root,
                        params,
                        &title,
                        parent.as_deref(),
                    )
                    .await
                }
            })?;
            let mut library = Library::open(&directory)?;
            library.put_note_folders(&[NoteFolder {
                guid: guid.clone(),
                title,
                sort_order: 0,
                parent_guid: parent,
                shared_by: None,
            }])?;
            Ok(json!({ "id": guid, "created": true }))
        }
        "add_divider" | "add_tag" => {
            use quince_icloud::notes::attach::{DIVIDER_UTI, HASHTAG_UTI};
            let id = field(&args, "id")?.to_owned();
            // A divider line's token is its own type and its text `---`; a tag's token is its
            // name in capitals and its text the name with its `#` (measured on a phone's note).
            let (uti, token, alt) = if operation == "add_divider" {
                (DIVIDER_UTI, DIVIDER_UTI.to_owned(), "---".to_owned())
            } else {
                let name = field(&args, "tag")?.trim().trim_start_matches('#').to_owned();
                ensure!(
                    !name.is_empty() && !name.chars().any(|c| c.is_whitespace() || c == '#'),
                    "A tag is one word, with no spaces"
                );
                (HASHTAG_UTI, name.to_uppercase(), format!("#{name}"))
            };
            let note = reader.note(&id)?.context("Note not found")?;
            ensure!(
                note.editable && !note.locked && note.folder_guid.as_deref() != Some(TRASH_FOLDER),
                "Skykeep cannot safely edit this note"
            );
            ensure!(
                pending_for(&reader, &id)? == 0,
                "The note is still on its way to iCloud. Wait until sync_status shows pending 0."
            );
            let base = reader.note_body(&id)?.context("Note body is unavailable")?;
            let at = args["at_offset"].as_u64().unwrap_or_else(|| utf16_len(&base));
            ensure!(at <= utf16_len(&base), "at_offset is past the end of the note");
            drop(reader);
            let attached = online(&directory, |http, root, params| {
                let (id, base, token, alt) = (id.clone(), base.clone(), token.clone(), alt.clone());
                async move {
                    quince_icloud::notes::attach::attach_inline_cloudkit(
                        &http, &root, params, &id, Some(&base), at, uti, &token, &alt,
                    )
                    .await
                }
            })?;
            let mut library = Library::open(&directory)?;
            let (title, snippet) = quince_icloud::notes::title_and_snippet(&attached.body);
            library.atomically(|l| -> Result<()> {
                l.set_note_text(
                    &id,
                    &attached.body,
                    &title,
                    Some(snippet.as_str()).filter(|s| !s.is_empty()),
                )?;
                if !attached.runs.is_empty() {
                    l.set_note_runs(&id, &serde_json::to_string(&attached.runs)?)?;
                }
                // A tag kept where Skykeep lists the tags (`notes.tag.<id>`), as a sync keeps it.
                if operation == "add_tag" {
                    let name = alt.trim_start_matches('#');
                    l.set_state(
                        &format!("{}{}", quince_icloud::notes::TAG_KEY, attached.attachment),
                        &json!({ "note": id, "tag": name }).to_string(),
                    )?;
                }
                Ok(())
            })?;
            Ok(json!({ "id": id, "attachment_id": attached.attachment, "offset": attached.offset }))
        }
        "refresh_tags" => {
            // Every tag in the account's notes, read from iCloud and kept where Skykeep lists
            // them: for the tags made before Skykeep kept them on its own sync.
            drop(reader);
            let records = online(&directory, |http, root, params| async move {
                quince_icloud::cloudkit::ZoneClient::new(&http, &root, "com.apple.notes", params)
                    .all_records("Notes", None)
                    .await
            })?;
            ensure!(records.complete, "iCloud did not hand over every record; try again");
            let text = |r: &Value, f: &str| {
                use base64::Engine;
                r.pointer(&format!("/fields/{f}/value"))
                    .and_then(Value::as_str)
                    .and_then(|v| base64::engine::general_purpose::STANDARD.decode(v).ok())
                    .and_then(|b| String::from_utf8(b).ok())
            };
            let mut library = Library::open(&directory)?;
            let mut kept = 0;
            library.atomically(|l| -> Result<()> {
                for r in &records.records {
                    if r["recordType"] != "InlineAttachment" {
                        continue;
                    }
                    let is_tag = text(r, "UTIEncrypted").is_some_and(|u| u.ends_with(".hashtag"));
                    let (Some(name), Some(note)) = (
                        r["recordName"].as_str(),
                        r.pointer("/fields/Note/value/recordName").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    let deleted = r.pointer("/fields/Deleted/value").and_then(Value::as_i64) == Some(1);
                    let tag = text(r, "AltTextEncrypted")
                        .or_else(|| text(r, "TokenContentIdentifierEncrypted"))
                        .map(|t| t.trim().trim_start_matches('#').to_string())
                        .filter(|t| !t.is_empty());
                    if let (true, false, Some(tag)) = (is_tag, deleted, tag) {
                        l.set_state(
                            &format!("{}{}", quince_icloud::notes::TAG_KEY, name),
                            &json!({ "note": note, "tag": tag }).to_string(),
                        )?;
                        kept += 1;
                    }
                }
                Ok(())
            })?;
            Ok(json!({ "tags_kept": kept }))
        }
        "note_link" => {
            // The address Notes itself writes for a link to a note, or to one of its sections
            // (iOS 27): `applenotes://showNote?identifier=<note>[&paragraphID=<paragraph>]`.
            // Set as a run's `link`, it opens the note — at that heading when it names one.
            let id = field(&args, "id")?.to_owned();
            let heading = args["heading"].as_str().map(str::trim).filter(|h| !h.is_empty()).map(str::to_owned);
            let Some(heading) = heading else {
                reader.note(&id)?.context("Note not found")?;
                return Ok(json!({ "link": format!("applenotes://showNote?identifier={id}") }));
            };
            drop(reader);
            let record = online(&directory, |http, root, params| {
                let id = id.clone();
                async move {
                    quince_icloud::cloudkit::ZoneClient::new(&http, &root, "com.apple.notes", params)
                        .lookup_record("Notes", &id)
                        .await
                }
            })?
            .context("Apple has no such note")?;
            let document = record
                .pointer("/fields/TextDataEncrypted/value")
                .and_then(Value::as_str)
                .context("That note has no body Apple will let us read")?;
            let text = quince_icloud::ckdocument::stored_text_from_base64(document)
                .context("That note's text cannot be read")?;
            let paragraph = heading_paragraph(document, &text, &heading)?;
            Ok(json!({ "link": format!("applenotes://showNote?identifier={id}&paragraphID={paragraph}") }))
        }
        "create_table" => {
            let id = field(&args, "id")?.to_owned();
            let cells: Vec<Vec<String>> = serde_json::from_value(args["cells"].clone())
                .context("cells must be rows of text, every row as long as the first")?;
            let table = table_document(&cells)
                .context("That grid cannot be made into a table (every row as long as the first, at least one cell)")?;
            let note = reader.note(&id)?.context("Note not found")?;
            ensure!(
                note.editable && !note.locked && note.folder_guid.as_deref() != Some(TRASH_FOLDER),
                "Skykeep cannot safely edit this note"
            );
            ensure!(
                pending_for(&reader, &id)? == 0,
                "The note is still on its way to iCloud. Wait until sync_status shows pending 0."
            );
            let base = reader.note_body(&id)?.context("Note body is unavailable")?;
            let at = args["at_offset"].as_u64().unwrap_or_else(|| utf16_len(&base));
            ensure!(at <= utf16_len(&base), "at_offset is past the end of the note");
            drop(reader);
            let attached = online(&directory, |http, root, params| {
                let (id, base, table, cells) = (id.clone(), base.clone(), table.clone(), cells.clone());
                async move {
                    quince_icloud::notes::attach::attach_table_cloudkit(
                        &http,
                        &root,
                        params,
                        &id,
                        Some(&base),
                        at,
                        &table,
                        &cells,
                        &TABLE_WORDS,
                    )
                    .await
                }
            })?;
            let mut library = Library::open(&directory)?;
            let (title, snippet) = quince_icloud::notes::title_and_snippet(&attached.body);
            library.atomically(|l| -> Result<()> {
                l.set_note_text(
                    &id,
                    &attached.body,
                    &title,
                    Some(snippet.as_str()).filter(|s| !s.is_empty()),
                )?;
                if !attached.runs.is_empty() {
                    l.set_note_runs(&id, &serde_json::to_string(&attached.runs)?)?;
                }
                l.set_state(
                    &quince_icloud::table::state_key(&attached.attachment),
                    &serde_json::to_string(&cells)?,
                )?;
                Ok(())
            })?;
            Ok(json!({ "id": id, "attachment_id": attached.attachment, "offset": attached.offset }))
        }
        "attach_file" => {
            let id = field(&args, "id")?.to_owned();
            let path = PathBuf::from(field(&args, "path")?);
            ensure!(path.is_file(), "File not found: {}", path.display());
            let note = reader.note(&id)?.context("Note not found")?;
            ensure!(
                note.editable && !note.locked && note.folder_guid.as_deref() != Some(TRASH_FOLDER),
                "Skykeep cannot safely edit this note"
            );
            ensure!(
                pending_for(&reader, &id)? == 0,
                "The note is still on its way to iCloud. Wait until sync_status shows pending 0."
            );
            let base = reader.note_body(&id)?.context("Note body is unavailable")?;
            let at = args["at_offset"].as_u64().unwrap_or_else(|| utf16_len(&base));
            ensure!(at <= utf16_len(&base), "at_offset is past the end of the note");
            drop(reader);
            // The file's bytes go through the session's own upload client (no read timeout),
            // as Skykeep sends them since v0.1.54.
            let uploads = quince_auth::Client::new(&directory)?.uploads().clone();
            let attached = online(&directory, |http, root, params| {
                let (id, path, base, uploads) = (id.clone(), path.clone(), base.clone(), uploads.clone());
                async move {
                    quince_icloud::notes::attach::attach_file_cloudkit(
                        &http,
                        &uploads,
                        &root,
                        params,
                        &id,
                        &path,
                        Some(&base),
                        at,
                    )
                    .await
                }
            })?;
            // Kept here as Apple now holds it, as the desktop does after adding a file.
            let mut library = Library::open(&directory)?;
            let (title, snippet) = quince_icloud::notes::title_and_snippet(&attached.body);
            library.atomically(|l| -> Result<()> {
                l.set_note_text(
                    &id,
                    &attached.body,
                    &title,
                    Some(snippet.as_str()).filter(|s| !s.is_empty()),
                )?;
                if !attached.runs.is_empty() {
                    l.set_note_runs(&id, &serde_json::to_string(&attached.runs)?)?;
                }
                Ok(())
            })?;
            Ok(json!({
                "id": id,
                "attachment": attached.attachment,
                "uti": attached.uti,
                "offset": attached.offset,
            }))
        }
        "create_note" | "edit_note" => {
            drop(reader);
            let mut library = writer(&directory)?;
            let body = field(&args, "body")?;
            let runs = runs_arg(&args, body)?;
            if operation == "create_note" {
                let folder = args["folder_id"].as_str();
                if let Some(folder) = folder {
                    usable_folder(&library, folder)?;
                }
                let Some(runs) = runs else {
                    let id = record_note_create(&mut library, folder.map(str::to_owned), body)?;
                    return Ok(json!({ "id": id, "queued": true }));
                };
                // A formatted note is made at Apple here and now, already set, in one write.
                // Queued as a create and then a save of its formatting, a phone that synced it
                // between the two kept the plain note it had read (see
                // `create_rich_cloudkit_named`).
                let id = quince_icloud::notes::new_note_name();
                let template = library.state(quince_icloud::notes::TEMPLATE_KEY)?;
                let folder = folder.map(str::to_owned);
                drop(library);
                online(&directory, |http, root, params| {
                    let (id, folder, body, runs, template) =
                        (id.clone(), folder.clone(), body.to_owned(), runs.clone(), template.clone());
                    async move {
                        quince_icloud::notes::create_rich_cloudkit_named(
                            &http,
                            &root,
                            params,
                            &id,
                            folder.as_deref(),
                            &body,
                            Some(&runs),
                            template.as_deref(),
                        )
                        .await
                    }
                })?;
                // Kept here as it was made, for Skykeep to show before its next pass reads it.
                let (title, snippet) = quince_icloud::notes::title_and_snippet(body);
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64);
                let mut library = Library::open(&directory)?;
                library.put_notes(&[quince_core::notes::Note {
                    guid: id.clone(),
                    folder_guid: folder,
                    title,
                    snippet: Some(snippet).filter(|s| !s.is_empty()),
                    body: Some(body.to_owned()),
                    locked: false,
                    pinned: false,
                    created_at: Some(now),
                    modified_at: Some(now),
                    editable: true,
                    etag: None,
                    runs: Some(serde_json::to_string(&runs)?),
                    shared_by: None,
                }])?;
                return Ok(json!({ "id": id, "queued": false }));
            }
            let id = field(&args, "id")?;
            let expected = args["expected_body"]
                .as_str()
                .context("Read the note first and provide expected_body")?;
            library.atomically(|lib| -> Result<Value> {
                let note = lib.note(id)?.context("Note not found")?;
                ensure!(
                    note.editable
                        && !note.locked
                        && note.folder_guid.as_deref() != Some(TRASH_FOLDER),
                    "Skykeep cannot safely edit this note"
                );
                let base = lib.note_body(id)?.context("Note body is unavailable")?;
                ensure!(
                    base == expected,
                    "The note changed. Read it again before editing."
                );
                if base == body && runs.is_none() {
                    return Ok(json!({ "id": id, "queued": false }));
                }
                let base_runs = lib
                    .note_runs(id)?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?;
                record_note_save(lib, id, body, Some(base), runs.clone(), base_runs)?;
                Ok(json!({ "id": id, "queued": true }))
            })
        }
        _ => anyhow::bail!("Unknown operation"),
    }
}

fn main() -> Result<()> {
    let directory = env::var_os("SKYKEEP_LIBRARY_DIR")
        .map(PathBuf::from)
        .context("Set SKYKEEP_LIBRARY_DIR to the folder containing library.db")?;
    let operation = env::args().nth(1).context("Missing operation")?;
    let args = serde_json::from_reader(io::stdin().lock())?;
    println!("{}", run(directory, &operation, args)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_reads_and_edits_a_note_in_skykeeps_outbox() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().to_owned();
        drop(Library::open(&path)?);

        let original = "Skykeep MCP test\nOriginal text";
        let revised = "Skykeep MCP test\nEdited text";
        let created = run(path.clone(), "create_note", json!({ "body": original }))?;
        let id = field(&created, "id")?;
        let note = run(path.clone(), "get_note", json!({ "id": id }))?;
        assert_eq!(note["body"], original);

        let stale = json!({ "id": id, "expected_body": "Old text", "body": revised });
        assert!(run(path.clone(), "edit_note", stale).is_err());

        let edit = json!({ "id": id, "expected_body": original, "body": revised });
        assert_eq!(run(path.clone(), "edit_note", edit)?["queued"], true);
        assert_eq!(
            run(path.clone(), "get_note", json!({ "id": id }))?["body"],
            revised
        );

        let status = run(path, "sync_status", json!({ "id": id }))?;
        assert_eq!(status["pending"], 2);
        assert_eq!(status["refused"], json!([]));
        Ok(())
    }

    #[test]
    fn where_growing_a_table_stops() {
        use quince_icloud::table as t;
        let blank = BLANK_TABLE.concat();
        let row = t::with_row_in_base64(&blank, 2);
        println!("row at end: {}", row.is_some());
        println!("row at 0: {}", t::with_row_in_base64(&blank, 0).is_some());
        println!("row at 1: {}", t::with_row_in_base64(&blank, 1).is_some());
        println!("column at end: {}", t::with_column_in_base64(&blank, 2).is_some());
        println!("column at 0: {}", t::with_column_in_base64(&blank, 0).is_some());
        if let Some(row) = row {
            println!("second row: {}", t::with_row_in_base64(&row, 3).is_some());
            println!("column after row: {}", t::with_column_in_base64(&row, 2).is_some());
            println!("cell in new row: {}", t::with_cell_in_base64(&row, 2, 0, "x").is_some());
        }
        let typed = t::with_cell_in_base64(&blank, 0, 0, "x").unwrap();
        println!("row after typing: {}", t::with_row_in_base64(&typed, 2).is_some());
        println!("column after typing: {}", t::with_column_in_base64(&typed, 2).is_some());
    }

    #[test]
    fn a_table_is_grown_from_the_phones_blank_one() {
        let grid = |rows: usize, columns: usize| -> Vec<Vec<String>> {
            (0..rows)
                .map(|r| (0..columns).map(|c| format!("f{r} c{c} áñ 👋")).collect())
                .collect()
        };
        for (rows, columns) in [(2, 2), (3, 6), (11, 2), (1, 1), (1, 4), (5, 1), (20, 8)] {
            let cells = grid(rows, columns);
            let doc = table_document(&cells);
            assert!(doc.is_some(), "{rows}x{columns} was not made");
            assert_eq!(
                quince_icloud::table::cells_from_base64(&doc.unwrap()),
                Some(cells),
                "{rows}x{columns}"
            );
        }
        // Empty cells stay empty, and a ragged grid is not a table.
        let sparse = vec![vec![String::new(), "a".into()], vec!["b".into(), String::new()]];
        assert!(table_document(&sparse).is_some());
        assert!(table_document(&[vec!["a".into()], vec![]]).is_none());
    }

    #[test]
    fn a_formatted_note_queues_its_runs_behind_the_create() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().to_owned();
        drop(Library::open(&path)?);

        let body = "Receta\nHarina\n";
        let runs = json!([
            { "length": 7, "style": 0 },
            { "length": 7, "style": 100, "bold": true },
        ]);
        // A plain note is queued; its formatting, set afterwards, queues behind it.
        let created = run(path.clone(), "create_note", json!({ "body": body }))?;
        let id = field(&created, "id")?;
        let edit = json!({ "id": id, "expected_body": body, "body": body, "runs": runs });
        assert_eq!(run(path.clone(), "edit_note", edit)?["queued"], true);
        assert_eq!(run(path.clone(), "sync_status", json!({ "id": id }))?["pending"], 2);
        let note = run(path.clone(), "get_note", json!({ "id": id }))?;
        assert_eq!(note["runs"][1]["bold"], true);
        assert_eq!(note["runs"][1]["style"], 100);

        // Runs that do not cover the text are refused before anything is made.
        let short = json!([{ "length": 3 }]);
        assert!(run(path.clone(), "create_note", json!({ "body": body, "runs": short })).is_err());

        let queue = run(path, "queue_status", json!({}))?;
        assert_eq!(queue["notes_pending"], 1);
        Ok(())
    }
}
