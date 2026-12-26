//! Search across every app at once.

use crate::library_lock;
use crate::state::{state_dir, Data, UiResult};
use quince_core::Library;
use serde::Serialize;
use std::path::PathBuf;
use tauri::State;

/// What one search found: the apps that found something, a few of each — or, for "Show All",
/// the next rows of one — and the number the window gave the question, so an answer that
/// arrives after a newer question's is known for stale and dropped.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Found {
    seq: u64,
    groups: Vec<quince_core::search::Group>,
}

/// The newest question asked: one still waiting for the reader when a newer one arrives is
/// not run at all, so a burst of keystrokes costs one search, not one per key.
static SEARCH_LATEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The library as search reads it: its own read-only connection, so searching never waits for
/// the lock a sync pass holds over the one that writes. Opened on the first search and again
/// whenever `library.db` is another file than it was (an account's library set aside for
/// another's moves the files under it).
pub(crate) static SEARCH_READER: std::sync::Mutex<Option<SearchReader>> =
    std::sync::Mutex::new(None);

/// The reader's file, which file that was (see `file_identity`), and the reader.
type SearchReader = (PathBuf, (u64, u64), Library);

/// Runs `read` on the search reader; `None` when there is no reader to be had (the library
/// is being moved, say), and the caller reads through the shared library instead.
pub(crate) fn read_for_search<T>(
    dir: &std::path::Path,
    read: impl FnOnce(&Library) -> quince_core::Result<T>,
) -> Option<Result<T, String>> {
    let file = dir.join("library.db");
    let id = std::fs::metadata(&file)
        .ok()
        .map(|m| library_lock::file_identity(&m))?;
    let mut reader = SEARCH_READER.lock().unwrap_or_else(|e| e.into_inner());
    if !matches!(&*reader, Some((f, i, _)) if *f == file && *i == id) {
        *reader = Library::open_reader(dir).ok().map(|l| (file, id, l));
    }
    let (_, _, library) = reader.as_ref()?;
    let found = read(library).map_err(|e| e.to_string());
    // Where an open file cannot be moved (Windows), it is not kept open between searches: an
    // account's library set aside would otherwise fail to move.
    #[cfg(not(unix))]
    {
        *reader = None;
    }
    Some(found)
}

/// One search across every app's library — notes, reminders, events, contacts, files, photos —
/// the best few of each and how many in all; or, with `only`, the next `each` of one app from
/// its `skip`th. Offline: read from the library alone, on its own connection, off the async
/// runtime. `None` when a newer question has been asked since.
#[tauri::command]
pub(crate) async fn search_everything(
    query: String,
    seq: Option<u64>,
    each: Option<usize>,
    only: Option<String>,
    skip: Option<usize>,
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<Option<Found>> {
    use std::sync::atomic::Ordering::SeqCst;
    let seq = seq.unwrap_or(0);
    SEARCH_LATEST.fetch_max(seq, SeqCst);
    let each = each.unwrap_or(5).clamp(1, 500);
    let skip = skip.unwrap_or(0);
    let dir = state_dir(&app);
    let (q, o) = (query.clone(), only.clone());
    // While the library is still being opened at the start, its file is not read on a
    // connection of search's own: its migrations may not be in, and on Windows an open file
    // stops a damaged library from being set aside. The search waits its turn on the shared
    // library instead, as everything else does until it is open.
    let open = data.0.is_open();
    let read = tauri::async_runtime::spawn_blocking(move || {
        if seq < SEARCH_LATEST.load(SeqCst) {
            return Some(Ok(None));
        }
        if !open {
            return None;
        }
        read_for_search(&dir, |l| l.search(&q, each, o.as_deref(), skip)).map(|r| r.map(Some))
    })
    .await
    .map_err(|e| e.to_string())?;
    let groups = match read {
        Some(found) => found?,
        None => Some(
            data.0
                .lock()
                .await
                .search(&query, each, only.as_deref(), skip)
                .map_err(|e| e.to_string())?,
        ),
    };
    Ok(groups.map(|groups| Found { seq, groups }))
}
