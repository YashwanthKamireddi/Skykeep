//! Notes commands: notes, folders, tables, pictures and attachments.

use crate::accounts::owned_by;
use crate::commands::files::{hand_over_attachment, saved_attachment};
use crate::commands::search::read_for_search;
use crate::scheme::percent_decode;
use crate::state::{cloudkit_context, settle, state_dir, Auth, Data, UiResult, NOTES_PASS, SYNCED};
use crate::{
    asked_as, attachment_name, grants, media_file_id, move_into_place, outbox, refresh, saving,
    timing,
};
use quince_core::notes::{Note, NoteFolder};
use quince_core::Library;
use tauri::{Emitter, Manager, State};

pub(crate) async fn refresh_notes(
    http: &reqwest::Client,
    root: &str,
    params: Vec<(String, String)>,
    data: &State<'_, Data>,
) -> Result<(), String> {
    let _one = NOTES_PASS.lock().await;
    let (since, shared) = {
        let library = data.0.lock().await;
        (
            library.sync_token("notes").map_err(|e| e.to_string())?,
            quince_icloud::notes::shared_zones(&library).map_err(|e| e.to_string())?,
        )
    };
    let asked_for = asked_as(&params);
    let fetched =
        quince_icloud::notes::fetch_cloudkit(http, root, params, since.as_deref(), &shared)
            .await
            .map_err(|e| e.to_string())?;
    // Stored as one transaction, so the screens read beside it (`lock_for_pass`).
    let mut library = data.0.lock_for_pass().await;
    owned_by(&library, asked_for.as_deref())?;
    // Edits still on their way to Apple stay as typed here — stored with the pass, as one.
    tokio::task::block_in_place(|| {
        library.atomically(|library| {
            quince_icloud::notes::apply_cloudkit(library, fetched)?;
            outbox::replay(library, outbox::NOTES)?;
            Ok::<_, quince_icloud::Error>(())
        })
    })
    .map_err(|e| e.to_string())
}

/// Undo percent-encoding in a path segment. Enough for the ids this scheme carries.
/// The note attachment, and which of its pictures, a `quince://` request asks for:
/// `note/<attachment id>/preview` or `note/<attachment id>/file`, escaped as Tauri escapes it.
pub(crate) fn note_part(path: &str) -> Option<(String, quince_icloud::note_media::Part)> {
    let path = percent_decode(path.trim_start_matches('/'));
    let rest = path.strip_prefix("note/")?;
    let (id, part) = rest.rsplit_once('/')?;
    let part = match part {
        "preview" => quince_icloud::note_media::Part::Preview,
        "file" | "inline" => quince_icloud::note_media::Part::File,
        "drawing" | "drawing-dark" => quince_icloud::note_media::Part::Drawing,
        _ => return None,
    };
    (!id.is_empty()).then(|| (id.to_string(), part))
}

/// A note attachment's picture, from disk when it has been fetched before, from Apple when
/// not — kept, so a note opens on its pictures at once the next time.
async fn note_media_cached(
    app: &tauri::AppHandle,
    id: &str,
    part: quince_icloud::note_media::Part,
) -> Result<Vec<u8>, String> {
    let safe = media_file_id(id);
    let name = match part {
        quince_icloud::note_media::Part::Preview => "preview",
        quince_icloud::note_media::Part::File => "file",
        quince_icloud::note_media::Part::Drawing => "drawing",
    };
    let path = state_dir(app)
        .join("note-media")
        .join(format!("{safe}-{name}"));
    if let Ok(bytes) = tokio::fs::read(&path).await {
        return Ok(bytes);
    }
    quince_sync::switch::ensure_on(&app.state::<Data>().0, "notes").await?;
    let (http, root, params) = {
        let auth = app.state::<Auth>();
        let client = auth.client.lock().await;
        let root = client
            .session()
            .service_url("ckdatabasews")
            .ok_or("no CloudKit")?;
        (client.http().clone(), root, client.service_params())
    };
    let bytes = quince_icloud::note_media::bytes(&http, &root, params, id, part)
        .await
        .map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await.ok();
    }
    // Whole or not at all: written beside it and renamed in, so a second request for the same
    // picture (a drawing's light and dark ink, the viewer) never reads half a file — which
    // the window took for a broken picture and showed as a file for the rest of the session.
    let part = path.with_extension("part");
    if tokio::fs::write(&part, &bytes).await.is_ok() {
        let _ = tokio::fs::rename(&part, &path).await;
    }
    Ok(bytes)
}

/// A note's picture as the window can draw it: a HEIC original (what an iPhone takes) made a
/// JPEG on this computer once and kept beside it — the engine draws no HEIC, and the picture
/// fell back to a file chip. Opening it elsewhere still hands over the original.
///
/// A drawing is shown as its ink alone, for the page's look (`dark`): see
/// `quince_media::drawing_ink`.
pub(crate) async fn note_media_shown(
    app: &tauri::AppHandle,
    id: &str,
    part: quince_icloud::note_media::Part,
    dark: bool,
) -> Result<Vec<u8>, String> {
    let bytes = note_media_cached(app, id, part).await?;
    let drawing = part == quince_icloud::note_media::Part::Drawing;
    if !drawing && !quince_media::is_heif(&bytes) {
        return Ok(bytes);
    }
    let safe = media_file_id(id);
    let name = match (drawing, dark) {
        (true, true) => format!("{safe}-ink-dark.png"),
        (true, false) => format!("{safe}-ink.png"),
        _ => format!("{safe}-shown.jpg"),
    };
    let shown = state_dir(app).join("note-media").join(name);
    if let Ok(made) = tokio::fs::read(&shown).await {
        return Ok(made);
    }
    // In turn with Photos' own: a note full of photos unpacked them all at once.
    let _turn = crate::photos::making(true).await?;
    let jpeg = crate::cpu::run(move || {
        if drawing {
            quince_media::drawing_ink(&bytes, dark)
        } else {
            quince_media::heic_to_jpeg(&bytes)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    let part_path = shown.with_extension("part");
    if tokio::fs::write(&part_path, &jpeg).await.is_ok() {
        let _ = tokio::fs::rename(&part_path, &shown).await;
    }
    Ok(jpeg)
}

/// The longest side a note's picture is drawn at in the note. A photo from a phone is 12 to 48
/// megapixels; drawn in the note at its full size, a long note of them was a decode of each
/// whole picture while scrolling, and the memory to hold them. The viewer and Open still have
/// the whole picture.
const INLINE_LONG: u32 = 1600;

/// A picture made the size a note draws it, or `None` when it already is (or is one that must
/// not be redrawn: a GIF would lose its motion).
fn inline_picture(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(b"GIF8") {
        return None;
    }
    quince_media::fit(bytes, INLINE_LONG).ok().flatten()
}

/// A note's picture as drawn in the note: `note_media_shown`'s picture made no larger than
/// `INLINE_LONG`, made once and kept beside it. One small enough already is served as it is.
pub(crate) async fn note_media_inline(app: &tauri::AppHandle, id: &str) -> Result<Vec<u8>, String> {
    let made = state_dir(app)
        .join("note-media")
        .join(format!("{}-inline", media_file_id(id)));
    if let Ok(bytes) = tokio::fs::read(&made).await {
        return Ok(bytes);
    }
    let shown = note_media_shown(app, id, quince_icloud::note_media::Part::File, false).await?;
    let (shown, small) = crate::cpu::run(move || {
        let small = inline_picture(&shown);
        (shown, small)
    })
    .await?;
    let Some(small) = small else {
        return Ok(shown);
    };
    let part = made.with_extension("part");
    if tokio::fs::write(&part, &small).await.is_ok() {
        let _ = tokio::fs::rename(&part, &made).await;
    }
    Ok(small)
}

/// The edge of the small square picture the notes list shows beside a note: three times its
/// 34 points, sharp on a high-density screen.
const NOTE_THUMB: u32 = 102;

/// Where a note's picture already sits on this computer, to make the list's small one from:
/// the picture as the note draws it, a drawing as Apple renders it, or a document's rendering
/// — each kept the first time the note drew it. Never fetched for the list.
pub(crate) fn note_thumb_source(dir: &std::path::Path, id: &str) -> Option<std::path::PathBuf> {
    let safe = media_file_id(id);
    ["inline", "drawing", "preview"]
        .iter()
        .map(|part| dir.join(format!("{safe}-{part}")))
        .find(|p| p.is_file())
}

/// The note attachment whose small list picture a `quince://` request asks for:
/// `note/<attachment id>/thumb`.
pub(crate) fn note_thumb_part(path: &str) -> Option<String> {
    let path = percent_decode(path.trim_start_matches('/'));
    let id = path.strip_prefix("note/")?.strip_suffix("/thumb")?;
    (!id.is_empty() && !id.contains('/')).then(|| id.to_string())
}

/// A note's small list picture: made once from the picture already kept on this computer
/// (`note_thumb_source`), cut to a square as Notes shows it, and kept. Nothing is asked of
/// Apple — a picture not kept yet is no picture, and the list shows none.
pub(crate) async fn note_media_thumb(app: &tauri::AppHandle, id: &str) -> Result<Vec<u8>, String> {
    let dir = state_dir(app).join("note-media");
    let made = dir.join(format!("{}-thumb", media_file_id(id)));
    if let Ok(bytes) = tokio::fs::read(&made).await {
        return Ok(bytes);
    }
    let source = note_thumb_source(&dir, id).ok_or("not kept on this computer")?;
    let bytes = tokio::fs::read(&source).await.map_err(|e| e.to_string())?;
    let small = crate::cpu::run(move || quince_media::avatar(&bytes, None, NOTE_THUMB))
        .await?
        .map_err(|e| e.to_string())?;
    let part = made.with_extension("part");
    if tokio::fs::write(&part, &small).await.is_ok() {
        let _ = tokio::fs::rename(&part, &made).await;
    }
    Ok(small)
}

/// Each note's first picture that this computer already holds, by note, for the small picture
/// the list shows beside it (`note/<id>/thumb`). Read from the library and the files already
/// kept: nothing is fetched for it, so a note whose pictures were never drawn here shows none
/// until they are.
#[tauri::command]
pub(crate) async fn note_pictures(
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<std::collections::HashMap<String, String>> {
    let first = data
        .0
        .read(quince_core::Library::note_first_pictures)
        .await
        .map_err(|e| e.to_string())?;
    let dir = state_dir(&app).join("note-media");
    crate::cpu::run(move || {
        first
            .into_iter()
            .filter(|(_, id)| note_thumb_source(&dir, id).is_some())
            .collect()
    })
    .await
}

/// What a note's attachment is, to draw it where it sits. Asked of Apple once and kept in the
/// library — an attachment never changes under its id — so a note opens on its pictures and
/// cards at once, offline too, instead of two lookups per attachment every time it is drawn.
/// A kept answer this version reads differently is asked again (`note_media::kept`).
/// Read only: nothing is written to Apple.
#[tauri::command]
pub(crate) async fn note_attachment_info(
    id: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<serde_json::Value> {
    let key = format!("notes.attachment.{id}");
    if let Ok(Some(kept)) = data.0.read(|library| library.state(&key)).await {
        if let Some(info) = quince_icloud::note_media::kept(&kept) {
            return Ok(info);
        }
    }
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    let info = quince_icloud::note_media::info(&http, &root, params, &id)
        .await
        .map_err(|e| e.to_string())?;
    let info = serde_json::to_value(&info).map_err(|e| e.to_string())?;
    if let Ok(json) = serde_json::to_string(&info) {
        let _ = data.0.lock().await.set_state(&key, &json);
    }
    Ok(info)
}

/// Open a note's attachment in the app this computer uses for it: the file is fetched,
/// saved beside the others under its own name, and handed over. Opened before, it is handed
/// over from where it was saved at once — an attachment never changes under its id — with
/// nothing asked of Apple: asking its name again first, every time, kept each open waiting a
/// round trip, and behind the session's lock whenever a check of the session held it.
#[tauri::command]
pub(crate) async fn note_attachment_open(
    id: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
) -> UiResult<()> {
    timing::mark("attachment asked");
    let folder: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
    if folder.is_empty() {
        return Err("That attachment is not one Skykeep knows.".into());
    }
    let dir = state_dir(&app).join("note-files").join(&folder);
    if let Some(path) = saved_attachment(&dir).await {
        return hand_over_attachment(&app, &path).await;
    }
    // Its name and its bytes asked for together, not one after the other.
    quince_sync::switch::ensure_on(&app.state::<Data>().0, "notes").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    let (info, bytes) = tokio::join!(
        quince_icloud::note_media::info(&http, &root, params, &id),
        note_media_cached(&app, &id, quince_icloud::note_media::Part::File),
    );
    let info = info.map_err(|e| e.to_string())?;
    let bytes = bytes?;
    timing::mark("attachment fetched");
    // The name is whoever shared the note's to choose: made a plain file name here, never a
    // path, and never one that pretends to be something else.
    let name = attachment_name(info.filename.as_deref(), &folder);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let path = dir.join(&name);
    // Written beside it and renamed into place: a file cut short by a crash is never the one a
    // later open finds and hands over. Hidden (a leading dot) until whole, which no saved name
    // has.
    let partial = dir.join(".partial");
    tokio::fs::write(&partial, &bytes)
        .await
        .map_err(|e| e.to_string())?;
    // Readable by this user alone, and never runnable, whatever was there before.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o600))
            .await
            .map_err(|e| e.to_string())?;
    }
    move_into_place(&partial, &path)
        .await
        .map_err(|e| e.to_string())?;
    saving::mark_from_internet(&path);
    hand_over_attachment(&app, &path).await
}

/// Re-read notes after a write, so what is on screen is what Apple stored.
pub(crate) async fn resync_notes(
    http: &reqwest::Client,
    root: &str,
    params: Vec<(String, String)>,
    data: &State<'_, Data>,
) -> Result<(), String> {
    refresh_notes(http, root, params, data).await
}

/// One note, by record name. `None` once Apple no longer has it.
async fn note_by_guid(data: &State<'_, Data>, guid: &str) -> Result<Note, String> {
    // Wherever it is filed, Recently Deleted included: Delete Now and Recover act on notes
    // there, and looking only in "All" answered each of them "no longer in the library".
    data.0
        .read(|library| library.note(guid))
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "That note is no longer in the local library.".into())
}

/// Save a note's body.
///
/// Writes to Apple first and re-reads after, so the editor never shows a version Apple has
/// not accepted. A note whose document cannot be rewritten safely is refused with the
/// reason rather than flattened.
/// One note's text, whole.
///
/// A list of notes carries no bodies — five thousand ordinary ones come to nearly ten
/// megabytes, and sending that into the window on every refresh to draw text nobody reads is
/// the unbounded payload the plan rules out. The note being read asks for its own.
#[tauri::command]
pub(crate) async fn note_body(guid: String, data: State<'_, Data>) -> UiResult<Option<String>> {
    data.0
        .read(|library| library.note_body(&guid))
        .await
        .map_err(|e| e.to_string())
}

/// One note's row as the library lists it — title, preview, time edited — without its text:
/// what a save just made of it, for the list to show at once without reading every row again.
#[tauri::command]
pub(crate) async fn note_row(guid: String, data: State<'_, Data>) -> UiResult<Option<Note>> {
    data.0
        .read(|library| library.note(&guid))
        .await
        .map_err(|e| e.to_string())
}

/// A note written out as Markdown at `path` (chosen in the save dialog): its text as it is on
/// screen, typing not yet sent included, set as it is in Notes — headings, lists,
/// checklists, code, quotes, bold, italic, links.
#[tauri::command]
pub(crate) async fn note_export_markdown(
    body: String,
    runs: Vec<quince_icloud::ckdocument::Run>,
    path: String,
) -> UiResult<()> {
    grants::take_write(&path)?;
    let text = quince_icloud::markdown::note_to_markdown(&body, &runs);
    tokio::fs::write(&path, text)
        .await
        .map_err(|e| format!("Could not save it there: {e}"))
}

/// How a note's text is set — Apple's attribute runs, in order — as stored at the last sync.
#[tauri::command]
pub(crate) async fn note_runs(guid: String, data: State<'_, Data>) -> UiResult<serde_json::Value> {
    let stored = data
        .0
        .read(|library| library.note_runs(&guid))
        .await
        .map_err(|e| e.to_string())?;
    Ok(stored
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(serde_json::Value::Array(Vec::new())))
}

/// Change one cell of a Notes table, and keep the table as Apple now holds it.
#[tauri::command]
pub(crate) async fn note_table_set_cell(
    id: String,
    row: usize,
    column: usize,
    text: String,
    seen: (usize, usize, String),
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<Vec<String>>> {
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    let written = quince_icloud::notes::set_table_cell_cloudkit_raw(
        &http,
        &root,
        params.clone(),
        &id,
        quince_icloud::notes::CellEdit {
            row,
            column,
            text: &text,
            seen: (seen.0, seen.1, &seen.2),
        },
    )
    .await;
    let table = match written {
        Ok(table) => table,
        Err(e) => {
            // Refused: as Apple has it now is kept, so the window shows that when it looks again.
            if let Ok(now) = quince_icloud::notes::table_now(&http, &root, params, &id).await {
                let _ = keep_table(&data, &id, &now).await;
            }
            return Err(e.to_string());
        }
    };
    keep_table(&data, &id, &table).await
}

/// A table as Apple now sends it, kept as sent (see [`quince_icloud::table::stored`]) and
/// answered as its cells.
async fn keep_table(data: &Data, id: &str, table: &str) -> UiResult<Vec<Vec<String>>> {
    let cells = quince_icloud::notes::cells_of(table).map_err(|e| e.to_string())?;
    data.0
        .lock()
        .await
        .set_state(&quince_icloud::table::state_key(id), table)
        .map_err(|e| e.to_string())?;
    Ok(cells)
}

/// A table's cells, row by row, as the last pass read them — `None` when none are known.
#[tauri::command]
pub(crate) async fn note_table(
    id: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Option<Vec<Vec<String>>>> {
    if let Some(cells) = quince_icloud::table::stored(&*data.0.lock().await, &id) {
        return Ok(Some(cells));
    }
    // Not kept, or kept as cells by an older Skykeep — a table made before this app read
    // tables, which a pass of changes does not bring — so asked of Apple now, and kept.
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    let client = quince_icloud::cloudkit::ZoneClient::new(&http, &root, "com.apple.notes", params);
    let record = client
        .lookup_record("Notes", &id)
        .await
        .map_err(|e| e.to_string())?;
    let Some(table) = record
        .as_ref()
        .and_then(|r| r.pointer("/fields/MergeableDataEncrypted/value"))
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(None);
    };
    if quince_icloud::table::cells_from_base64(table).is_none() {
        return Ok(None);
    }
    keep_table(&data, &id, table).await.map(Some)
}

#[tauri::command]
pub(crate) async fn note_save(
    guid: String,
    body: String,
    // The text the editor began from. With it a save can tell an edit made on another device
    // since, and keep both rather than write over it.
    base: Option<String>,
    // The note's formatting, when it is edited formatted: runs over `body`.
    runs: Option<Vec<quince_icloud::ckdocument::Run>>,
    // The formatting the editor began from, over `base`: a line not restyled since keeps
    // what Apple holds now, so a tick made on the phone is not undone.
    base_runs: Option<Vec<quince_icloud::ckdocument::Run>>,
    data: State<'_, Data>,
) -> UiResult<String> {
    let note = note_by_guid(&data, &guid).await?;
    if quince_core::notes::is_shared(&guid) {
        return Err(quince_core::notes::SHARED_READ_ONLY.into());
    }
    if !note.editable {
        return Err(
            "This note holds formatting Skykeep can't rewrite safely, so it stays read-only."
                .into(),
        );
    }
    // Kept in the library first — durable, and what every read shows — then sent behind
    // (outbox.rs), merged with whatever Apple holds by then against the text it was typed
    // over. Offline, it waits there, across a restart, until Apple can be reached.
    {
        let mut library = data.0.lock().await;
        outbox::record_note_save(&mut library, &guid, &body, base, runs, base_runs)
            .map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(body)
}

/// Write a new note and return the record name it has — chosen here, before Apple hears of
/// it. In the library at once and sent behind (outbox.rs): offline, it waits there, and the
/// first edits to it queue behind the create.
#[tauri::command]
pub(crate) async fn note_create(
    folder_guid: Option<String>,
    body: String,
    data: State<'_, Data>,
) -> UiResult<String> {
    create_note(&data, folder_guid, &body).await
}

/// A note made: in the library at once, queued for Apple. Notes' own windows and the command
/// line both come here.
async fn create_note(data: &Data, folder_guid: Option<String>, body: &str) -> UiResult<String> {
    if body.trim().is_empty() {
        return Err("A note needs something in it.".into());
    }
    let guid = {
        let mut library = data.0.lock().await;
        outbox::record_note_create(&mut library, folder_guid, body).map_err(|e| e.to_string())?
    };
    outbox::kick();
    Ok(guid)
}

/// The folder a note asked for goes in: the one named, which must be a folder this library holds
/// and not Recently Deleted (asked for wrongly, a script is told, not quietly filed elsewhere);
/// none named, Notes' own default folder (`None`), as the quick capture files one.
fn note_folder_for(
    folders: &[quince_core::notes::NoteFolder],
    asked: Option<&str>,
) -> UiResult<Option<String>> {
    match asked {
        None | Some("DefaultFolder-CloudKit") => Ok(None),
        Some(quince_core::notes::TRASH_FOLDER) => {
            Err("A note can't be made in Recently Deleted.".into())
        }
        Some(id) if folders.iter().any(|f| f.guid == id) => Ok(Some(id.to_string())),
        Some(id) => Err(format!("No Notes folder has the id {id}.")),
    }
}

/// A note another program asked for (`--create-note`): checked, then made by Notes' own path,
/// and shown at once in a Notes window that is open.
pub async fn create_note_asked(
    app: &tauri::AppHandle,
    text: &str,
    folder: Option<&str>,
) -> UiResult<String> {
    let data = app.state::<Data>();
    let folder = {
        let library = data.0.lock().await;
        let folders = library.note_folders().map_err(|e| e.to_string())?;
        note_folder_for(&folders, folder)?
    };
    let made = create_note(&data, folder, text).await?;
    let report = refresh::status_changed(&data.0, &["notes"]).await;
    app.emit(SYNCED, &report).ok();
    Ok(made)
}

/// Delete a note: to Recently Deleted, or from there for good. `shown_in` is the folder the note
/// was listed or opened in when Delete was pressed (none for Notes' own): Delete Now only when
/// that was Recently Deleted (record_note_delete_shown). At once here, sent behind.
#[tauri::command]
pub(crate) async fn note_delete(
    guid: String,
    shown_in: Option<String>,
    data: State<'_, Data>,
) -> UiResult<()> {
    let note = note_by_guid(&data, &guid).await?;
    {
        let mut library = data.0.lock().await;
        outbox::record_note_delete_shown(&mut library, &note, shown_in.as_deref())
            .map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// Move a note into a folder, or out of every folder when `folder_guid` is absent. At once
/// here, sent behind.
#[tauri::command]
pub(crate) async fn note_move(
    guid: String,
    folder_guid: Option<String>,
    data: State<'_, Data>,
) -> UiResult<()> {
    note_by_guid(&data, &guid).await?;
    {
        let mut library = data.0.lock().await;
        outbox::record_note_move(&mut library, &guid, folder_guid).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// Pin a note to the top of its list, or unpin it. At once here, sent behind.
#[tauri::command]
pub(crate) async fn note_pin(guid: String, pinned: bool, data: State<'_, Data>) -> UiResult<()> {
    note_by_guid(&data, &guid).await?;
    {
        let mut library = data.0.lock().await;
        outbox::record_note_pin(&mut library, &guid, pinned).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// A new Notes folder, inside another when `parent` is given.
#[tauri::command]
pub(crate) async fn note_folder_create(
    title: String,
    parent: Option<String>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<String> {
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    let guid = quince_icloud::notes::create_folder_cloudkit(
        &http,
        &root,
        params.clone(),
        &title,
        parent.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;
    settle(resync_notes(&http, &root, params, &data).await)?;
    Ok(guid)
}

#[tauri::command]
pub(crate) async fn note_folder_rename(
    guid: String,
    title: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    quince_icloud::notes::rename_folder_cloudkit(&http, &root, params.clone(), &guid, &title)
        .await
        .map_err(|e| e.to_string())?;
    settle(resync_notes(&http, &root, params, &data).await)
}

/// Delete a folder: its notes, and those of every folder inside it, to Recently Deleted.
#[tauri::command]
pub(crate) async fn note_folder_delete(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    // Read what is needed, then let go of the library before any network call.
    let (folders, notes) = {
        let library = data.0.lock().await;
        (
            library.note_folders().map_err(|e| e.to_string())?,
            library.notes_in(None).map_err(|e| e.to_string())?,
        )
    };
    quince_icloud::notes::delete_folder_cloudkit(
        &http,
        &root,
        params.clone(),
        &folders,
        &notes,
        &guid,
    )
    .await
    .map_err(|e| e.to_string())?;
    settle(resync_notes(&http, &root, params, &data).await)
}

#[tauri::command]
pub(crate) async fn note_folders(data: State<'_, Data>) -> UiResult<Vec<NoteFolder>> {
    data.0
        .read(Library::note_folders)
        .await
        .map_err(|e| e.to_string())
}

/// Notes holding every word of `query`, from every folder but Recently Deleted.
#[tauri::command]
pub(crate) async fn notes_search(
    query: String,
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<Vec<Note>> {
    // On the search reader, so a sync pass holding the library does not hold the list up.
    let (dir, q) = (state_dir(&app), query.clone());
    let read =
        tauri::async_runtime::spawn_blocking(move || read_for_search(&dir, |l| l.search_notes(&q)))
            .await
            .map_err(|e| e.to_string())?;
    match read {
        Some(found) => found,
        None => data
            .0
            .lock()
            .await
            .search_notes(&query)
            .map_err(|e| e.to_string()),
    }
}

/// How many notes each folder holds, and all of them but Recently Deleted.
#[tauri::command]
pub(crate) async fn note_counts(data: State<'_, Data>) -> UiResult<(i64, Vec<(String, i64)>)> {
    data.0
        .read(Library::note_counts)
        .await
        .map_err(|e| e.to_string())
}

/// Notes in a folder, or every note when no folder is given.
#[tauri::command]
pub(crate) async fn notes_in(
    folder_guid: Option<String>,
    data: State<'_, Data>,
) -> UiResult<Vec<Note>> {
    data.0
        .read(|library| library.notes_in(folder_guid.as_deref()))
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {

    /// A note asked for with no folder goes in Notes' default folder; a folder named must be one
    /// the library holds, and never Recently Deleted.
    #[test]
    fn a_note_asked_for_goes_in_the_right_folder() {
        use quince_core::notes::{NoteFolder, TRASH_FOLDER};
        let folder = |guid: &str| NoteFolder {
            guid: guid.into(),
            title: guid.into(),
            sort_order: 0,
            parent_guid: None,
            shared_by: None,
        };
        let folders = [folder("work"), folder(TRASH_FOLDER)];
        assert_eq!(super::note_folder_for(&folders, None).unwrap(), None);
        assert_eq!(
            super::note_folder_for(&folders, Some("DefaultFolder-CloudKit")).unwrap(),
            None
        );
        assert_eq!(
            super::note_folder_for(&folders, Some("work"))
                .unwrap()
                .as_deref(),
            Some("work")
        );
        assert!(super::note_folder_for(&folders, Some(TRASH_FOLDER)).is_err());
        assert!(super::note_folder_for(&folders, Some("gone")).is_err());
    }

    /// A phone's photo is drawn in its note no larger than the note needs; a small one, and a
    /// GIF (which would lose its motion), as they are.
    #[test]
    fn a_note_picture_is_drawn_at_the_size_the_note_needs() {
        let jpeg = |w: u32, h: u32| {
            let mut out = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(w, h, image::Rgb([200, 120, 40]))
                .write_to(&mut out, image::ImageFormat::Jpeg)
                .unwrap();
            out.into_inner()
        };
        let small = super::inline_picture(&jpeg(4032, 3024)).expect("made smaller");
        let drawn = image::load_from_memory(&small).unwrap();
        assert_eq!((drawn.width(), drawn.height()), (super::INLINE_LONG, 1200));
        assert!(super::inline_picture(&jpeg(1200, 800)).is_none());
        assert!(super::inline_picture(b"GIF89a....").is_none());
    }
}
