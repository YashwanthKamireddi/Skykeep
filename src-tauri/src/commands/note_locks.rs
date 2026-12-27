//! Notes commands for locked notes and attachments.
//!
//! Locked notes open read-only: the password crosses from the window once, opens the note,
//! and is kept in this process's memory for the session only — never in the library, the
//! settings or the keyring — so the same note opens again without asking until the app quits,
//! the account signs out, or the window says to lock again ([`note_lock_forget`]). The opened
//! text is handed to the window and not stored either: a locked note's words never reach disk
//! here.

use crate::state::{Auth, Data, UiResult};
use quince_icloud::notes::attach::Attached;
use quince_icloud::notes::locked::Unlocked;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::State;
use zeroize::Zeroizing;

/// A password held in memory, wiped when let go of. Not by a `fill(0)` of our own on drop, as it
/// once was: the compiler may leave out a write nothing reads back.
type Secret = Zeroizing<String>;

/// The password that opened each locked note this session, by note.
static PASSWORDS: Mutex<Option<HashMap<String, Secret>>> = Mutex::new(None);

fn remembered(guid: &str) -> Option<Secret> {
    PASSWORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()?
        .get(guid)
        .cloned()
}

fn remember(guid: &str, password: &str) {
    PASSWORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(guid.to_string(), Secret::new(password.to_string()));
}

/// Every remembered password let go of: on sign-out, or when the window locks notes again.
pub fn forget_passwords() {
    *PASSWORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Open a locked note: its text and formatting. With no password, the one that opened it
/// earlier this session is used; a wrong one is forgotten, never kept.
/// Whether attaching files to notes is switched on (`NOTE_ATTACH_WRITES`): the window shows
/// its paperclip and takes drops only then, so turning the backend flag on is the whole change.
#[tauri::command]
pub fn note_attach_enabled() -> bool {
    quince_icloud::notes::attach::NOTE_ATTACH_WRITES
}

#[tauri::command]
pub async fn note_unlock(
    guid: String,
    password: Option<String>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Unlocked> {
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let password = password
        .map(Secret::new)
        .filter(|p| !p.is_empty())
        .or_else(|| remembered(&guid))
        .ok_or("Enter this note’s password to open it.")?;
    let (http, root, params) = crate::state::cloudkit_context(&auth).await?;
    match quince_icloud::notes::locked::unlock_cloudkit(&http, &root, params, &guid, &password)
        .await
    {
        Ok(opened) => {
            remember(&guid, &password);
            Ok(opened)
        }
        Err(e) => {
            if let Some(map) = PASSWORDS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_mut()
            {
                map.remove(&guid);
            }
            Err(e.to_string())
        }
    }
}

/// The hint left with a locked note's password, if any.
#[tauri::command]
pub async fn note_lock_hint(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Option<String>> {
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = crate::state::cloudkit_context(&auth).await?;
    quince_icloud::notes::locked::hint_cloudkit(&http, &root, params, &guid)
        .await
        .map_err(|e| e.to_string())
}

/// Lock every opened note again: the passwords this session held are wiped.
#[tauri::command]
pub fn note_lock_forget() {
    forget_passwords();
}

/// Add the file at `path` to a note at `at_offset` (UTF-16 units of `base`, the text the
/// editor shows, or of Apple's text when no base is given). Answers what was added, then
/// brings the library up to date.
/// A small picture of a file about to be added to a note — shown at once while the file goes
/// up to Apple, so adding never looks stuck. Only for a file the person just picked or dropped
/// (the same grant the add itself checks), read on this computer, never sent anywhere. Empty
/// for a file that is not a picture.
#[tauri::command]
pub async fn note_attach_preview(path: String) -> UiResult<tauri::ipc::Response> {
    crate::grants::take_read(&path)?;
    crate::cpu::run(move || {
        let Ok(bytes) = std::fs::read(&path) else {
            return Vec::new();
        };
        let bytes = if quince_media::is_heif(&bytes) {
            match quince_media::heic_to_jpeg(&bytes) {
                Ok(jpeg) => jpeg,
                Err(_) => return Vec::new(),
            }
        } else {
            bytes
        };
        match quince_media::fit(&bytes, 480) {
            Ok(Some(small)) => small,
            Ok(None) => bytes,
            Err(_) => Vec::new(),
        }
    })
    .await
    .map(tauri::ipc::Response::new)
    .map_err(|e| e.to_string())
}

/// What a pasted picture is, by its first bytes, as the extension its file is given: PNG, JPEG,
/// GIF, WebP or HEIC, the kinds a clipboard carries. Anything else is no picture.
fn pasted_picture_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if quince_media::is_heif(bytes) {
        Some("heic")
    } else {
        None
    }
}

/// A picture pasted into a note (a screenshot, or an image copied from a page or another app),
/// kept as a file of its own so it goes in exactly as a dropped one does (`note_attach_file`).
///
/// The window hands over the picture's bytes, never a path: the file made for them here is the
/// one granted for reading, so the window still names no file of its own choosing (grants.rs).
/// Only a picture is taken, by its first bytes. Each paste has a folder of its own in the cache,
/// its file named "Pasted Image", and folders older than a grant lasts are
/// cleared at the next paste: by then the picture is in the note, or was never going to be.
#[tauri::command]
pub async fn note_paste_picture(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> UiResult<String> {
    use tauri::Manager;
    const NOT_A_PICTURE: &str = "Only a picture can be pasted into a note as a picture.";
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(NOT_A_PICTURE.into());
    };
    let ext = pasted_picture_kind(bytes).ok_or(NOT_A_PICTURE)?;
    if bytes.len() as u64 > quince_icloud::notes::attach::MOST_BYTES {
        return Err(format!(
            "That picture is too large: a note takes files up to {} MB.",
            quince_icloud::notes::attach::MOST_BYTES / 1_048_576
        ));
    }
    let root = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("pasted");
    clear_old_pastes(&root).await;
    let dir = root.join(uuid::Uuid::new_v4().simple().to_string());
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("Couldn’t keep the pasted picture: {e}"))?;
    let path = dir.join(format!("Pasted Image.{ext}"));
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|e| format!("Couldn’t keep the pasted picture: {e}"))?;
    crate::grants::grant_read(&path);
    Ok(path.to_string_lossy().into_owned())
}

/// Pasted pictures' folders older than a grant lasts, removed. A folder that will not go now
/// (a file still open) is tried again at the next paste.
async fn clear_old_pastes(root: &std::path::Path) {
    let Ok(mut entries) = tokio::fs::read_dir(root).await else {
        return;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let old = entry
            .metadata()
            .await
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|at| at.elapsed().ok())
            .is_some_and(|age| age > crate::grants::LASTS);
        if old {
            let _ = tokio::fs::remove_dir_all(entry.path()).await;
        }
    }
}

#[tauri::command]
pub async fn note_attach_file(
    guid: String,
    path: String,
    at_offset: u64,
    base: Option<String>,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Attached> {
    if quince_core::notes::is_shared(&guid) {
        return Err(quince_core::notes::SHARED_READ_ONLY.into());
    }
    crate::grants::take_read(&path)?;
    // A computer's own bookkeeping (desktop.ini, .DS_Store…), as Send to iPhone leaves it out.
    let name = std::path::Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if crate::send::not_sent(&name) {
        return Err(format!("{name} is a system file, so it wasn’t added."));
    }
    quince_sync::switch::ensure_on(&data.0, "notes").await?;
    let (http, root, params) = crate::state::cloudkit_context(&auth).await?;
    let uploads = auth.client.lock().await.uploads().clone();
    let attached = quince_icloud::notes::attach::attach_file_cloudkit(
        &http,
        &uploads,
        &root,
        params.clone(),
        &guid,
        std::path::Path::new(&path),
        base.as_deref(),
        at_offset,
    )
    .await
    .map_err(|e| e.to_string())?;
    // Apple has it, and said what the note now is: kept here as that at once. Waiting for a
    // whole notes pass first held every file added — each one — on "Adding" for its length.
    // The pass still runs, behind, for the note's new tag and anything else that moved; one
    // failing must not read as the attach failing.
    {
        let mut library = data.0.lock().await;
        if let Err(e) = lay_attached(&mut library, &guid, &attached) {
            quiet!("keeping a note's new attachment: {e}");
        }
    }
    tauri::async_runtime::spawn(async move {
        use tauri::Manager;
        let data = app.state::<Data>();
        if let Err(e) = crate::commands::notes::resync_notes(&http, &root, params, &data).await {
            quiet!("notes refresh after an attachment: {e}");
        }
    });
    Ok(attached)
}

/// A note with a file just added, kept as Apple now holds it: its text and formatting as
/// written, its time edited moved on — and any edit still on its way to Apple laid back over
/// it, as a pass lays them, so nothing typed is shown lost meanwhile.
fn lay_attached(
    library: &mut quince_core::Library,
    guid: &str,
    attached: &Attached,
) -> quince_core::Result<()> {
    let (title, snippet) = quince_icloud::notes::title_and_snippet(&attached.body);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    library.atomically(|l| {
        l.set_note_text(
            guid,
            &attached.body,
            &title,
            Some(snippet.as_str()).filter(|s| !s.is_empty()),
        )?;
        if !attached.runs.is_empty() {
            let runs = serde_json::to_string(&attached.runs)
                .map_err(|e| quince_core::Error::Io(std::io::Error::other(e.to_string())))?;
            l.set_note_runs(guid, &runs)?;
        }
        l.touch_note(guid, now)?;
        crate::outbox::replay(l, crate::outbox::NOTES)
    })
}

#[cfg(test)]
mod passwords {
    use super::{forget_passwords, remember, remembered, PASSWORDS};
    use zeroize::ZeroizeOnDrop;

    /// Compiles only for a type that wipes itself when dropped.
    fn wiped_on_drop(_: &impl ZeroizeOnDrop) {}

    /// A note's password, both the one kept and the copy handed out to open the note, wipes
    /// itself when let go of; locking again forgets it.
    #[test]
    fn a_remembered_password_is_wiped_and_forgotten() {
        remember("N", "first");
        remember("N", "pässword");
        let handed_out = remembered("N").unwrap();
        assert_eq!(handed_out.as_str(), "pässword");
        wiped_on_drop(&handed_out);
        wiped_on_drop(&PASSWORDS.lock().unwrap().as_ref().unwrap()["N"]);
        assert!(remembered("another note").is_none());

        forget_passwords();
        assert!(remembered("N").is_none());
    }
}

#[cfg(test)]
mod pasted {
    use super::pasted_picture_kind;

    /// A pasted picture is known by its first bytes; anything else is refused.
    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        assert_eq!(
            pasted_picture_kind(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
            Some("png")
        );
        assert_eq!(
            pasted_picture_kind(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10]),
            Some("jpg")
        );
        assert_eq!(pasted_picture_kind(b"GIF89a\x01\0\x01\0"), Some("gif"));
        assert_eq!(pasted_picture_kind(b"RIFF\x24\0\0\0WEBPVP8 "), Some("webp"));
        let others: [&[u8]; 5] = [
            b"",
            b"hello",
            b"%PDF-1.7",
            b"PK\x03\x04",
            b"RIFF\0\0\0\0WAVE",
        ];
        for bytes in others {
            assert_eq!(pasted_picture_kind(bytes), None, "{bytes:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::lay_attached;
    use quince_core::Library;
    use quince_icloud::ckdocument::Run;
    use quince_icloud::notes::attach::Attached;

    fn note(lib: &mut Library, guid: &str, body: &str) {
        lib.put_notes(&[quince_core::notes::Note {
            guid: guid.into(),
            folder_guid: None,
            title: body.into(),
            snippet: None,
            body: Some(body.into()),
            locked: false,
            pinned: false,
            created_at: None,
            modified_at: Some(1),
            editable: true,
            etag: None,
            runs: None,
            shared_by: None,
        }])
        .unwrap();
    }

    fn attached(body: &str, runs: Vec<Run>) -> Attached {
        Attached {
            attachment: "A".into(),
            media: "M".into(),
            uti: "public.jpeg".into(),
            offset: 5,
            body: body.into(),
            runs,
        }
    }

    /// A file added is kept as Apple answered at once — text, formatting with the file's run,
    /// a new time edited — with no pass waited for.
    #[test]
    fn an_added_file_is_kept_without_a_pass() {
        let mut lib = Library::in_memory().unwrap();
        note(&mut lib, "N", "Trip\nend");
        let runs = vec![
            Run {
                length: 5,
                style: Some(0),
                ..Run::default()
            },
            Run {
                length: 1,
                attachment: Some("A".into()),
                ..Run::default()
            },
            Run {
                length: 4,
                ..Run::default()
            },
        ];
        lay_attached(
            &mut lib,
            "N",
            &attached("Trip\n\u{FFFC}\nend", runs.clone()),
        )
        .unwrap();
        assert_eq!(
            lib.note_body("N").unwrap().as_deref(),
            Some("Trip\n\u{FFFC}\nend")
        );
        let kept: Vec<Run> = serde_json::from_str(&lib.note_runs("N").unwrap().unwrap()).unwrap();
        assert_eq!(kept, runs);
        let n = lib.note("N").unwrap().unwrap();
        assert_eq!(n.title, "Trip");
        assert!(n.modified_at.unwrap() > 1);
    }

    /// Typing still on its way to Apple stays on screen over the note as Apple answered it.
    #[test]
    fn typing_not_yet_sent_stays_over_an_added_file() {
        let mut lib = Library::in_memory().unwrap();
        note(&mut lib, "N", "Trip\nend");
        crate::outbox::record_note_save(
            &mut lib,
            "N",
            "Trip\nend and more",
            Some("Trip\nend".into()),
            None,
            None,
        )
        .unwrap();
        lay_attached(&mut lib, "N", &attached("Trip\n\u{FFFC}\nend", Vec::new())).unwrap();
        assert_eq!(
            lib.note_body("N").unwrap().as_deref(),
            Some("Trip\nend and more")
        );
    }
}
