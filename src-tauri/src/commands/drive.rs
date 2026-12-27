//! iCloud Drive commands: folders, downloads, thumbnails, trash and moves.

use crate::accounts::owned_by;
use crate::scheme::percent_decode;
use crate::state::{downloads, drive_pass, settle, state_dir, write_whole, Auth, Data, UiResult};
use crate::{asked_as, folder_download, mount, saving};
use quince_core::drive::DriveItem;
use serde::Serialize;
use std::path::PathBuf;
use tauri::{Emitter, Manager, State};

#[tauri::command]
pub(crate) async fn drive_sync_folder(
    folder_id: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<usize> {
    // iCloud Drive turned off in Settings' Apps Using iCloud: the folder kept here is shown.
    if !quince_sync::switch::is_on(&data.0, "drive").await {
        return Ok(0);
    }
    let (http, root, params) = {
        let client = auth.client.lock().await;
        let root = client
            .session()
            .service_url("drivews")
            .ok_or("Apple hasn't offered iCloud Drive for this account.")?;
        (client.http().clone(), root, client.service_params())
    };
    let pass = drive_pass(&folder_id);
    let _one = pass.lock().await;
    let items = match quince_icloud::drive::fetch_folder(&http, &root, params, &folder_id).await {
        Ok(items) => items,
        // Deleted or moved on another device: forgotten here too, so the screen can step back
        // out of it rather than show a folder that is not there. A folder shared with this
        // account is kept, and said to be one that can't be opened yet (drive::unlisted).
        Err(e @ (quince_icloud::Error::NotFound | quince_icloud::Error::Protocol(_))) => {
            let mut library = data.0.lock().await;
            return Err(quince_icloud::drive::unlisted(&mut library, &folder_id, e).to_string());
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut library = data.0.lock().await;
    let stored = quince_icloud::drive::store_folder(&mut library, &folder_id, &items)
        .map_err(|e| e.to_string())?;
    // File Explorer's copy of the folder follows what the window was just shown (#319).
    mount::drive_stored(vec![folder_id]);
    Ok(stored)
}

#[tauri::command]
pub(crate) async fn drive_children(
    folder_id: String,
    data: State<'_, Data>,
) -> UiResult<Vec<DriveItem>> {
    data.0
        .read(|library| library.drive_children(&folder_id))
        .await
        .map_err(|e| e.to_string())
}

/// One item, for building the breadcrumb trail back to the root.
#[tauri::command]
pub(crate) async fn drive_item(
    drivewsid: String,
    data: State<'_, Data>,
) -> UiResult<Option<DriveItem>> {
    data.0
        .read(|library| library.drive_item(&drivewsid))
        .await
        .map_err(|e| e.to_string())
}

/// Refused, before Apple is asked, for a folder someone else shared with this account (or one
/// inside such a share), as the library knows it: nothing is put into, moved into or copied
/// into someone else's share until Skykeep supports shares. The engine refuses an id of the
/// shared kinds too (quince_icloud::drive); this also catches a share's root that Apple marks
/// only by its `share` field.
pub(crate) async fn not_into_shared(data: &State<'_, Data>, folder_id: &str) -> Result<(), String> {
    let shared = data
        .0
        .read(|library| library.drive_shared_with_me(folder_id))
        .await
        .map_err(|e| e.to_string())?;
    if shared {
        return Err(quince_core::drive::SHARED_READ_ONLY.into());
    }
    Ok(())
}

/// Everything a Drive write needs from the session, with the auth lock released first.
pub(crate) async fn drive_context(
    auth: &State<'_, Auth>,
) -> Result<(reqwest::Client, String, Vec<(String, String)>), String> {
    let client = auth.client.lock().await;
    let root = client
        .session()
        .service_url("drivews")
        .ok_or("Apple hasn't offered iCloud Drive for this account.")?;
    Ok((client.http().clone(), root, client.service_params()))
}

/// Re-read one folder after a write, so what is on screen is what Apple stored.
pub(crate) async fn resync_drive_folder(
    http: &reqwest::Client,
    root: &str,
    params: Vec<(String, String)>,
    data: &State<'_, Data>,
    folder_id: &str,
) -> Result<(), String> {
    let pass = drive_pass(folder_id);
    let _one = pass.lock().await;
    let asked_for = asked_as(&params);
    let items = quince_icloud::drive::fetch_folder(http, root, params, folder_id)
        .await
        .map_err(|e| e.to_string())?;
    let mut library = data.0.lock().await;
    owned_by(&library, asked_for.as_deref())?;
    quince_icloud::drive::store_folder(&mut library, folder_id, &items)
        .map_err(|e| e.to_string())?;
    // File Explorer's copy follows (#319).
    mount::drive_stored(vec![folder_id.to_string()]);
    Ok(())
}

/// Save a file's bytes to the user's Downloads folder.
///
/// Apple's own name is kept, with a number appended rather than silently overwriting
/// something already there — the same rule a browser follows. Returns the path saved to.
#[tauri::command]
pub(crate) async fn drive_download(
    drivewsid: String,
    item: Option<quince_core::drive::DriveItem>,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<String> {
    quince_record::because(quince_record::Why::Saved, async move {
        // A file seen only in Recents was never in a folder this library has read, so the item
        // comes with the request; the library's own copy wins when there is one.
        let stored = {
            let library = data.0.lock().await;
            library.drive_item(&drivewsid).map_err(|e| e.to_string())?
        };
        let item = stored
            .or(item.filter(|i| i.drivewsid == drivewsid))
            .ok_or("That item is no longer in the local library.")?;
        if item.is_container() {
            return Err("That's a folder, not a file.".into());
        }
        quince_sync::switch::ensure_on(&data.0, "drive").await?;

        let (http, root, params) = {
            let client = auth.client.lock().await;
            let root = client
                .session()
                .service_url("docws")
                .ok_or("Apple hasn't offered downloads for this account.")?;
            (client.http().clone(), root, client.service_params())
        };

        let downloads = downloads(&app)?;
        // The name is whoever shared the folder's to choose (a `..\\` or a `C:` in it would reach
        // out of Downloads on Windows): saved as one plain name in Downloads, or not at all.
        tokio::fs::create_dir_all(&downloads)
            .await
            .map_err(|e| e.to_string())?;
        let destination = saving::save_path(&downloads, &item.display_name(), "Download")?;

        quince_icloud::drive::download_to(&http, &root, params, &item, &destination)
            .await
            .map_err(|e| e.to_string())?;
        saving::mark_from_internet(&destination);
        Ok(destination.to_string_lossy().into_owned())
    })
    .await
}

/// Downloads that can still be stopped, by batch.
pub(crate) fn downloads_running(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, folder_download::Stop>> {
    static RUNNING: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, folder_download::Stop>>,
    > = std::sync::OnceLock::new();
    RUNNING.get_or_init(Default::default)
}

/// The downloads running now, by what they are known by (`Journal::key`): the same one twice
/// at once would write into the one folder from two sides.
pub(crate) fn downloads_by_key() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static RUNNING: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    RUNNING.get_or_init(Default::default)
}

/// Where unfinished folder downloads are remembered, so downloading the same again resumes.
fn download_journal(app: &tauri::AppHandle) -> folder_download::Journal {
    folder_download::Journal::new(state_dir(app).join("downloads"))
}

/// An unfinished download from before, for the window to offer to go on with.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UnfinishedDownload {
    key: String,
    title: String,
    items: Vec<quince_core::drive::DriveItem>,
    /// What of it is in Downloads now.
    saved: Vec<String>,
}

/// Downloads into Downloads that did not finish — cancelled, stopped short, or cut off by
/// quitting — oldest first.
///
/// Async, so its disk reads (the journal, each saved path) run off the main thread, where a
/// slow or disconnected Downloads volume would hold every window still.
#[tauri::command]
pub(crate) async fn drive_downloads_unfinished(app: tauri::AppHandle) -> Vec<UnfinishedDownload> {
    let running = downloads_by_key()
        .lock()
        .map(|k| k.clone())
        .unwrap_or_default();
    download_journal(&app)
        .unfinished()
        .into_iter()
        .filter(|r| !running.contains(&r.key))
        .map(|r| UnfinishedDownload {
            saved: r
                .placed
                .iter()
                .filter(|p| std::fs::symlink_metadata(&p.path).is_ok())
                .map(|p| p.path.to_string_lossy().into_owned())
                .collect(),
            key: r.key,
            title: r.title,
            items: r.items,
        })
        .collect()
}

/// Let an unfinished download go: it is no longer offered, and downloading the same again
/// starts afresh. What it saved stays where it is.
#[tauri::command]
pub(crate) async fn drive_download_forget(app: tauri::AppHandle, key: String) {
    download_journal(&app).forget(&key);
}

/// Save folders — and a selection of files and folders — from Drive into Downloads, as the
/// same tree (see `folder_download`), or go on with the same download where it was left.
/// Progress arrives as `quince://download` events; the answer is what was saved, where, what
/// was not, and whether it can be gone on with.
///
/// The items come from the window only to be found: the library's own copy of each wins when
/// it has one, as a single download's does, and nothing the window says is ever a path here —
/// every name is made a plain one, in a folder made for it in Downloads.
#[tauri::command]
pub(crate) async fn drive_download_items(
    app: tauri::AppHandle,
    batch: String,
    title: String,
    items: Vec<quince_core::drive::DriveItem>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<folder_download::DownloadReport> {
    if items.is_empty() {
        return Err("Nothing was chosen to download.".into());
    }
    let chosen = {
        let library = data.0.lock().await;
        let mut chosen = Vec::with_capacity(items.len());
        for item in items {
            let stored = library
                .drive_item(&item.drivewsid)
                .map_err(|e| e.to_string())?;
            chosen.push(stored.unwrap_or(item));
        }
        chosen
    };
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, drivews, params) = drive_context(&auth).await?;
    let docws = {
        let client = auth.client.lock().await;
        client
            .session()
            .service_url("docws")
            .ok_or("Apple hasn't offered downloads for this account.")?
    };
    let downloads = downloads(&app)?;
    tokio::fs::create_dir_all(&downloads)
        .await
        .map_err(|e| e.to_string())?;

    let key = folder_download::Journal::key(&chosen);
    let fresh = downloads_by_key()
        .lock()
        .is_ok_and(|mut k| k.insert(key.clone()));
    if !fresh {
        return Err("That is downloading already.".into());
    }
    let stop = folder_download::Stop::default();
    downloads_running()
        .lock()
        .map(|mut m| m.insert(batch.clone(), stop.clone()))
        .ok();
    let drive = folder_download::Drive {
        http,
        drivews,
        docws,
        params,
        retry_after: std::time::Duration::from_secs(1),
        free_space: folder_download::free_space,
        room_every: folder_download::ROOM_EVERY,
    };
    let emit: folder_download::Emit = {
        let app = app.clone();
        std::sync::Arc::new(move |event| {
            app.emit(folder_download::DOWNLOAD, &event).ok();
        })
    };
    let journal = download_journal(&app);
    let request = folder_download::Request {
        batch: &batch,
        title: &title,
        items: chosen,
        into: &downloads,
        journal: Some(&journal),
        backup: None,
    };
    let report = quince_record::because(
        quince_record::Why::Saved,
        folder_download::run(&drive, request, emit, &stop),
    )
    .await;
    downloads_running()
        .lock()
        .map(|mut m| m.remove(&batch))
        .ok();
    downloads_by_key().lock().map(|mut k| k.remove(&key)).ok();
    report
}

/// Stop downloads: a whole batch, or the batches these files are in. What has arrived stays;
/// what is arriving is dropped with its partial file, and nothing more begins.
#[tauri::command]
pub(crate) fn drive_download_cancel(ids: Vec<String>, batch: Option<String>) {
    let mut batches: Vec<String> = ids
        .iter()
        .filter_map(|id| id.split_once(':').map(|(b, _)| b.to_string()))
        .collect();
    batches.extend(batch);
    if let Ok(running) = downloads_running().lock() {
        for b in batches {
            if let Some(stop) = running.get(&b) {
                stop.stop();
            }
        }
    }
}

/// Create a folder, and reflect it locally without waiting for the next full sync.
#[tauri::command]
pub(crate) async fn drive_create_folder(
    parent_id: String,
    name: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    // Typed here: refused as icloud.com refuses it, a hidden name too (drive::typed_name).
    quince_icloud::drive::typed_name(name.trim()).map_err(|e| e.to_string())?;
    not_into_shared(&data, &parent_id).await?;
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = drive_context(&auth).await?;
    quince_icloud::drive::create_folder(&http, &root, params.clone(), &parent_id, &name)
        .await
        .map_err(|e| e.to_string())?;
    settle(resync_drive_folder(&http, &root, params, &data, &parent_id).await)
}

#[tauri::command]
pub(crate) async fn drive_rename(
    drivewsid: String,
    name: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    let item = {
        let library = data.0.lock().await;
        library
            .drive_item(&drivewsid)
            .map_err(|e| e.to_string())?
            .ok_or("That item is no longer in the local library.")?
    };
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = drive_context(&auth).await?;
    quince_icloud::drive::rename(&http, &root, params.clone(), &item, &name)
        .await
        .map_err(|e| e.to_string())?;
    let parent = item
        .parent_id
        .as_deref()
        .unwrap_or(quince_core::drive::ROOT);
    settle(resync_drive_folder(&http, &root, params, &data, parent).await)
}

/// Delete from the window, only what it showed (see `drive::delete_as_shown`): a file as the
/// version shown, a folder only as the version shown or the one a question since showed
/// (`expect`). A folder that is not comes back as it now stands, to be asked about.
#[tauri::command]
pub(crate) async fn drive_delete(
    drivewsid: String,
    expect: Option<String>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<quince_icloud::drive::Removed> {
    let (item, shown) = {
        let library = data.0.lock().await;
        let item = library
            .drive_item(&drivewsid)
            .map_err(|e| e.to_string())?
            .ok_or("That item is no longer in the local library.")?;
        let shown = if item.is_container() {
            library
                .drive_children(&item.drivewsid)
                .map_err(|e| e.to_string())?
        } else {
            Vec::new()
        };
        (item, shown)
    };
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = drive_context(&auth).await?;
    let removed = quince_icloud::drive::delete_as_shown(
        &http,
        &root,
        params.clone(),
        &item,
        &shown,
        expect.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;
    let parent = item
        .parent_id
        .as_deref()
        .unwrap_or(quince_core::drive::ROOT);
    settle(resync_drive_folder(&http, &root, params, &data, parent).await)?;
    Ok(removed)
}

/// Drive's two hosts — `drivews` lists and writes, `docws` copies — and what goes with them.
async fn drive_hosts(
    auth: &State<'_, Auth>,
) -> Result<(reqwest::Client, String, String, Vec<(String, String)>), String> {
    let client = auth.client.lock().await;
    let session = client.session();
    Ok((
        client.http().clone(),
        session
            .service_url("drivews")
            .ok_or("Apple hasn't offered iCloud Drive for this account.")?,
        session
            .service_url("docws")
            .ok_or("Apple hasn't offered iCloud Drive for this account.")?,
        client.service_params(),
    ))
}

/// Copy a file or folder into another folder, as Finder's Copy and Paste: named as Finder
/// names a copy where its name is taken there (quince_icloud::drive::copy_to). A folder is
/// never pasted into itself or into a folder inside it, as Finder will not.
#[tauri::command]
pub(crate) async fn drive_copy(
    drivewsid: String,
    destination_id: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    let item = {
        let library = data.0.lock().await;
        let item = library
            .drive_item(&drivewsid)
            .map_err(|e| e.to_string())?
            .ok_or("That item is no longer in the local library.")?;
        // Up from the destination through the folders the library knows: the folder copied
        // must not be one of them.
        let mut at = Some(destination_id.clone());
        for _ in 0..64 {
            let Some(id) = at.take() else { break };
            if id == item.drivewsid {
                return Err(format!(
                    "“{}” can’t be copied into a folder inside itself.",
                    item.display_name()
                ));
            }
            at = library
                .drive_item(&id)
                .ok()
                .flatten()
                .and_then(|f| f.parent_id);
        }
        item
    };
    not_into_shared(&data, &destination_id).await?;
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, drivews, docws, params) = drive_hosts(&auth).await?;
    quince_icloud::drive::copy_to(
        &http,
        &docws,
        &drivews,
        params.clone(),
        &item,
        &destination_id,
    )
    .await
    .map_err(|e| e.to_string())?;
    let source = item
        .parent_id
        .as_deref()
        .unwrap_or(quince_core::drive::ROOT);
    // The folder it was copied beside changed for a moment too, and is read again with it.
    settle(resync_drive_folder(&http, &drivews, params.clone(), &data, &destination_id).await)?;
    if source != destination_id {
        settle(resync_drive_folder(&http, &drivews, params, &data, source).await)?;
    }
    Ok(())
}

/// Apple's thumbnails for one folder's files, keyed by drivewsid: each an address the
/// window's `<img>` loads from the cache on disk itself (`quince://…/dthumb/<file>`).
///
/// Kept on disk beside the library, named by item and version, so a folder opened again
/// shows its pictures at once and only a changed file is fetched anew. Each was read, encoded
/// as a `data:` URL and sent through IPC on every look at the folder — some megabytes of text
/// every ten seconds for a folder of photos, parsed on the window's own thread.
#[tauri::command]
pub(crate) async fn drive_thumbnails(
    folder_id: String,
    app: tauri::AppHandle,
) -> UiResult<std::collections::HashMap<String, String>> {
    Ok(folder_thumbnail_files(&app, &folder_id)
        .await?
        .into_iter()
        .filter_map(|(id, file)| {
            let name = file.file_name()?.to_str()?.to_string();
            Some((id, drive_thumb_src(&name)))
        })
        .collect())
}

/// Where the window loads a cached thumbnail from: the address `convertFileSrc` gives
/// `dthumb/<file>` on the `quince` scheme on this platform.
fn drive_thumb_src(file: &str) -> String {
    if cfg!(any(windows, target_os = "android")) {
        format!("http://quince.localhost/dthumb/{file}")
    } else {
        format!("quince://localhost/dthumb/{file}")
    }
}

/// The cached thumbnail a `quince://` request asks for: `dthumb/<file>`, a name in the
/// thumbnail cache — letters, digits, `_` and `-` only, so never a path anywhere else.
pub(crate) fn drive_thumb_part(path: &str) -> Option<String> {
    let path = percent_decode(path.trim_start_matches('/'));
    let file = path.strip_prefix("dthumb/")?;
    (!file.is_empty()
        && file
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
    .then(|| file.to_string())
}

/// A cached thumbnail's bytes, for the `quince://` handler. The name holds the file's version,
/// so what is served under one name never changes.
pub(crate) async fn drive_thumb_shown(
    app: &tauri::AppHandle,
    file: &str,
) -> Result<Vec<u8>, String> {
    let bytes = tokio::fs::read(state_dir(app).join("thumbnails").join(file))
        .await
        .map_err(|e| e.to_string())?;
    if bytes.is_empty() {
        return Err("no picture".into());
    }
    Ok(bytes)
}

/// Apple's pictures of a folder's files, by item id: for the iCloud Drive folder's thumbnails
/// (mount.rs), from the same cache as the window's grid.
pub(crate) async fn folder_thumbnails(
    app: &tauri::AppHandle,
    folder_id: &str,
) -> Result<std::collections::HashMap<String, Vec<u8>>, String> {
    let files = folder_thumbnail_files(app, folder_id).await?;
    tauri::async_runtime::spawn_blocking(move || {
        files
            .into_iter()
            .filter_map(|(id, file)| std::fs::read(file).ok().map(|bytes| (id, bytes)))
            .filter(|(_, bytes)| !bytes.is_empty())
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Where in the cache `file` keeps its thumbnail: named by item and version.
fn thumbnail_file(cache: &std::path::Path, file: &quince_core::drive::DriveItem) -> PathBuf {
    let safe = |s: &str| {
        s.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
    };
    cache.join(format!(
        "{}-{}",
        safe(&file.drivewsid),
        safe(file.etag.as_deref().unwrap_or(""))
    ))
}

/// Which of `files` have a picture in the cache (by id, where it is), and which were never
/// asked about at this version. One empty file records "Apple has none": in neither.
fn cached_thumbnails(
    cache: &std::path::Path,
    files: &[quince_core::drive::DriveItem],
) -> (
    std::collections::HashMap<String, PathBuf>,
    Vec<quince_core::drive::DriveItem>,
) {
    let mut found = std::collections::HashMap::new();
    let mut missing = Vec::new();
    for f in files.iter().filter(|f| f.kind == "FILE") {
        let at = thumbnail_file(cache, f);
        match std::fs::metadata(&at) {
            Ok(m) if m.len() == 0 => {} // known to have none
            Ok(_) => {
                found.insert(f.drivewsid.clone(), at);
            }
            Err(_) => missing.push(f.clone()),
        }
    }
    (found, missing)
}

/// Apple's pictures of a folder's files, by item id, as files in the cache: those already
/// there, and those not yet asked about fetched from Apple once and kept.
async fn folder_thumbnail_files(
    app: &tauri::AppHandle,
    folder_id: &str,
) -> Result<std::collections::HashMap<String, PathBuf>, String> {
    let files = app
        .state::<Data>()
        .0
        .read(|library| library.drive_children(folder_id))
        .await
        .map_err(|e| e.to_string())?;
    let cache = state_dir(app).join("thumbnails");
    // Looked over off the async threads: a folder of thousands is that many looks at the disk.
    let (mut out, missing) = {
        let cache = cache.clone();
        tauri::async_runtime::spawn_blocking(move || {
            std::fs::create_dir_all(&cache).ok();
            cached_thumbnails(&cache, &files)
        })
        .await
        .map_err(|e| e.to_string())?
    };
    if missing.is_empty() {
        return Ok(out);
    }
    // Offline, or Apple failing, the pictures already in the cache still come back: an error
    // here once threw them all away, and a folder opened offline with one new file in it lost
    // every picture it had (desktop audit H15). The new ones are asked for next time.
    let got = match fetch_thumbnails(app, &missing).await {
        Ok(got) => got,
        Err(e) => {
            quiet!("drive thumbnails not fetched: {e}");
            return Ok(out);
        }
    };
    // Each looked up once and moved out, rather than a scan and a copy of the bytes per file.
    let mut got: std::collections::HashMap<String, Vec<u8>> = got.into_iter().collect();
    for f in &missing {
        let bytes = got.remove(&f.drivewsid);
        let at = thumbnail_file(&cache, f);
        // An empty file records "Apple has no picture for this version", so it is not asked again.
        let written = write_whole(&at, bytes.as_deref().unwrap_or(&[])).await;
        if bytes.is_some() && written.is_ok() {
            out.insert(f.drivewsid.clone(), at);
        }
    }
    Ok(out)
}

/// Apple's thumbnails for `missing`, by item id.
async fn fetch_thumbnails(
    app: &tauri::AppHandle,
    missing: &[quince_core::drive::DriveItem],
) -> Result<Vec<(String, Vec<u8>)>, String> {
    quince_sync::switch::ensure_on(&app.state::<Data>().0, "drive").await?;
    let (http, docws, params) = {
        let auth = app.state::<Auth>();
        let client = auth.client.lock().await;
        (
            client.http().clone(),
            client
                .session()
                .service_url("docws")
                .ok_or("Apple hasn't offered iCloud Drive for this account.")?,
            client.service_params(),
        )
    };
    quince_icloud::drive::thumbnails(&http, &docws, params, missing)
        .await
        .map_err(|e| e.to_string())
}

/// A thumbnail's type, read from its first bytes.
pub(crate) fn thumb_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(b"RIFF") {
        "image/webp"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else {
        "image/jpeg"
    }
}

/// How much iCloud storage is used and how much there is, for "X GB available".
#[tauri::command]
pub(crate) async fn storage_info(auth: State<'_, Auth>) -> UiResult<quince_icloud::drive::Storage> {
    let (http, setup, params) = {
        let client = auth.client.lock().await;
        (
            client.http().clone(),
            client.setup_url().to_string(),
            client.service_params(),
        )
    };
    quince_icloud::drive::storage(&http, &setup, params)
        .await
        .map_err(|e| e.to_string())
}

/// Drive's Recently Deleted, read live: Apple decides how long things stay there, so a copy
/// kept here would only ever be a wrong count.
#[tauri::command]
pub(crate) async fn drive_trash(
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_icloud::drive::TrashItem>> {
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = drive_context(&auth).await?;
    quince_icloud::drive::trash_items(&http, &root, params)
        .await
        .map_err(|e| e.to_string())
}

/// The files opened most recently, newest first — Drive's Recents.
#[tauri::command]
pub(crate) async fn drive_recents(
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_icloud::drive::RecentItem>> {
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = {
        let client = auth.client.lock().await;
        let root = client
            .session()
            .service_url("docws")
            .ok_or("Apple hasn't offered Recents for this account.")?;
        (client.http().clone(), root, client.service_params())
    };
    quince_icloud::drive::recents(&http, &root, params)
        .await
        .map_err(|e| e.to_string())
}

/// Recover or delete for good every one of these, in one request, as Recover All and
/// Delete All do on icloud.com. Answers what could not be done, each with why — the rest are
/// done and gone from Recently Deleted.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrashRefusal {
    drivewsid: String,
    reason: String,
}

#[tauri::command]
pub(crate) async fn drive_trash_out(
    items: Vec<quince_core::drive::DriveItem>,
    recover: bool,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<TrashRefusal>> {
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = drive_context(&auth).await?;
    let failed = if recover {
        quince_icloud::drive::put_back_many(&http, &root, params, &items).await
    } else {
        quince_icloud::drive::delete_forever_many(&http, &root, params, &items).await
    }
    .map_err(|e| e.to_string())?;
    Ok(failed
        .into_iter()
        .map(|(drivewsid, reason)| TrashRefusal { drivewsid, reason })
        .collect())
}

/// Move an item into a different folder, refreshing both the old and new location.
#[tauri::command]
pub(crate) async fn drive_move(
    drivewsid: String,
    destination_id: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    let item = {
        let library = data.0.lock().await;
        library
            .drive_item(&drivewsid)
            .map_err(|e| e.to_string())?
            .ok_or("That item is no longer in the local library.")?
    };
    not_into_shared(&data, &destination_id).await?;
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = drive_context(&auth).await?;
    quince_icloud::drive::move_to(&http, &root, params.clone(), &item, &destination_id)
        .await
        .map_err(|e| e.to_string())?;
    let old_parent = item
        .parent_id
        .as_deref()
        .unwrap_or(quince_core::drive::ROOT);
    settle(resync_drive_folder(&http, &root, params.clone(), &data, old_parent).await)?;
    if old_parent != destination_id {
        settle(resync_drive_folder(&http, &root, params, &data, &destination_id).await)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// A Drive thumbnail is asked for by its name in the cache, and nothing else: no path to
    /// anywhere outside it gets through.
    #[test]
    fn a_drive_thumbnail_is_served_from_the_cache_alone() {
        use super::drive_thumb_part;
        use super::drive_thumb_src;
        let name = "FILE__com_apple_CloudDocs__ABC-etag_1";
        assert_eq!(
            drive_thumb_part(&format!("/dthumb/{name}")).as_deref(),
            Some(name)
        );
        assert!(drive_thumb_src(name).ends_with(&format!("/dthumb/{name}")));
        for bad in [
            "/dthumb/",
            "/dthumb/../library.db",
            "/dthumb/%2E%2E%2Flibrary.db",
            "/dthumb/a/b",
            "/dthumb/a.b",
            "/photo/abc",
        ] {
            assert!(drive_thumb_part(bad).is_none(), "{bad}");
        }
    }

    /// What a look at a folder's pictures finds in the cache: those kept, by where they are;
    /// those Apple has none for, nowhere; and those never asked about, to fetch. Folders have
    /// no picture and are not asked about.
    #[test]
    fn the_thumbnail_cache_says_what_it_holds_without_reading_it() {
        use super::cached_thumbnails;
        use super::thumbnail_file;
        use quince_core::drive::DriveItem;
        let cache = tempfile::tempdir().unwrap();
        let item = |id: &str, kind: &str| DriveItem {
            drivewsid: id.into(),
            parent_id: None,
            name: id.into(),
            extension: None,
            kind: kind.into(),
            size: None,
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: Some("e1".into()),
            share: None,
        };
        let kept = item("FILE::kept", "FILE");
        let none = item("FILE::none", "FILE");
        let new = item("FILE::new", "FILE");
        std::fs::write(thumbnail_file(cache.path(), &kept), b"\xff\xd8\xffpicture").unwrap();
        std::fs::write(thumbnail_file(cache.path(), &none), b"").unwrap();
        let files = [kept, none, new, item("FOLDER::trip", "FOLDER")];
        let (found, missing) = cached_thumbnails(cache.path(), &files);
        assert_eq!(found.len(), 1);
        assert_eq!(found["FILE::kept"], thumbnail_file(cache.path(), &files[0]));
        let missing: Vec<&str> = missing.iter().map(|f| f.drivewsid.as_str()).collect();
        assert_eq!(missing, ["FILE::new"]);
    }
}
