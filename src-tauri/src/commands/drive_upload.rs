//! iCloud Drive uploads: planned, sent and cancelled.

use crate::commands::drive::{drive_context, not_into_shared, resync_drive_folder};
use crate::grants;
use crate::state::{settle, Auth, Data, UiResult};
use tauri::{Emitter, State};

/// Where an upload's progress is announced, one event per file as it moves.
const UPLOAD: &str = "quince://upload";

/// One file's upload, as the window shows it.
#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct UploadEvent {
    /// Unique within the batch the window started.
    id: String,
    batch: String,
    name: String,
    /// The folders it sits in below the one it was dropped on, for a folder upload.
    within: String,
    sent: u64,
    total: u64,
    /// `preparing` (a folder being made on Apple), `waiting`, `sending`, `verifying`, `done`,
    /// `failed` or `cancelled`; and once per batch `planned`, when every file in it is known.
    state: &'static str,
    /// A folder rather than a file: its row stands for making the folder, not for bytes.
    #[serde(default)]
    folder: bool,
    error: Option<String>,
}

/// Uploads that can still be stopped, by id: waiting, or sending their bytes.
fn uploads_running(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, futures_util::future::AbortHandle>>
{
    static RUNNING: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, futures_util::future::AbortHandle>>,
    > = std::sync::OnceLock::new();
    RUNNING.get_or_init(Default::default)
}

/// Batches stopped as a whole: no more of their folders are made or files queued.
fn cancelled_batches() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static CANCELLED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    CANCELLED.get_or_init(Default::default)
}

fn cancelled(batch: &str) -> bool {
    cancelled_batches().lock().is_ok_and(|b| b.contains(batch))
}

/// Files stopped one by one with their ✕, by id: one stopped while its folder upload was still
/// being walked had no stop registered yet, so it was sent anyway once the walk was done.
fn cancelled_uploads() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static CANCELLED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    CANCELLED.get_or_init(Default::default)
}

/// Whether this file was stopped before it began — on its own, or with its whole batch. Asked
/// as each file is about to send: Cancel pressed while a folder upload is still being planned
/// stops the planning, and must stop the files already found too.
fn upload_stopped(batch: &str, id: &str) -> bool {
    cancelled(batch) || cancelled_uploads().lock().is_ok_and(|c| c.contains(id))
}

/// A batch is over: what was remembered about stopping it is let go.
fn forget_cancelled(batch: &str) {
    cancelled_batches().lock().map(|mut b| b.remove(batch)).ok();
    let mine = format!("{batch}:");
    cancelled_uploads()
        .lock()
        .map(|mut c| c.retain(|id| !id.starts_with(&mine)))
        .ok();
}

/// Stop uploads: these files, or a whole batch. A file already being filed in iCloud is past
/// stopping and finishes; anything waiting or still sending stops, with nothing of it kept.
#[tauri::command]
pub(crate) fn drive_upload_cancel(ids: Vec<String>, batch: Option<String>) {
    if let Some(batch) = &batch {
        cancelled_batches()
            .lock()
            .map(|mut b| b.insert(batch.clone()))
            .ok();
    }
    cancelled_uploads()
        .lock()
        .map(|mut c| c.extend(ids.iter().cloned()))
        .ok();
    if let Ok(running) = uploads_running().lock() {
        for (id, handle) in running.iter() {
            let in_batch = batch
                .as_deref()
                .is_some_and(|b| id.starts_with(&format!("{b}:")));
            if in_batch || ids.contains(id) {
                handle.abort();
            }
        }
    }
}

/// Something in an upload that will not go up, said in the tray with its own row as well as in
/// the answer: found while the upload was being planned — a file that could not be read, a link,
/// a folder Apple would not make — it had no row, and the tray said "Uploaded" over it.
fn upload_failed(
    app: &tauri::AppHandle,
    batch: &str,
    name: &str,
    within: &str,
    folder: bool,
    error: String,
    failed: &mut Vec<String>,
) {
    app.emit(
        UPLOAD,
        &UploadEvent {
            id: format!("{batch}:x:{}", failed.len()),
            batch: batch.to_string(),
            name: name.to_string(),
            within: within.to_string(),
            sent: 0,
            total: 0,
            state: "failed",
            folder,
            error: Some(error.clone()),
        },
    )
    .ok();
    failed.push(format!("{name}: {error}"));
}

/// One file to send, and the Drive folder it goes into.
struct UploadJob {
    event: UploadEvent,
    path: std::path::PathBuf,
    folder: String,
}

/// The Drive folder called `name` inside `parent`: the one already there, or a new one.
///
/// Dropping a folder that is already in iCloud adds to it, as Finder offers to, rather than
/// making "Photos 2" beside it. Files inside that already exist are kept too: Apple renames
/// the newcomer rather than overwrite.
async fn folder_for(
    http: &reqwest::Client,
    root: &str,
    params: &[(String, String)],
    data: &State<'_, Data>,
    parent: &str,
    name: &str,
) -> Result<(String, bool), String> {
    settle(resync_drive_folder(http, root, params.to_vec(), data, parent).await)?;
    let existing = {
        let library = data.0.lock().await;
        library
            .drive_children(parent)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|i| i.is_container() && i.name.eq_ignore_ascii_case(name))
    };
    if let Some(folder) = existing {
        return Ok((folder.drivewsid, false));
    }
    quince_icloud::drive::create_folder(http, root, params.to_vec(), parent, name)
        .await
        .map(|f| (f.drivewsid, true))
        .map_err(|e| e.to_string())
}

/// Every file under the paths dropped or chosen, with folders made to match on the way.
///
/// Links are not followed: one that points back up the tree would never finish, and one that
/// points outside it would upload something nobody chose.
#[allow(clippy::too_many_arguments)]
async fn plan_upload(
    app: &tauri::AppHandle,
    http: &reqwest::Client,
    root: &str,
    params: &[(String, String)],
    data: &State<'_, Data>,
    batch: &str,
    folder_id: &str,
    paths: &[String],
    failed: &mut Vec<String>,
) -> Vec<UploadJob> {
    let mut jobs = Vec::new();
    let mut folders_made = 0;
    // (path on disk, Drive folder it goes into, folders below the drop target)
    // (path on disk, Drive folder it goes into, folders below the drop target, and for a
    // folder already made on Apple its id and whether this upload made it)
    #[allow(clippy::type_complexity)]
    let mut pending: Vec<(std::path::PathBuf, String, String, Option<(String, bool)>)> = paths
        .iter()
        .map(|p| {
            (
                std::path::PathBuf::from(p),
                folder_id.to_string(),
                String::new(),
                None,
            )
        })
        .collect();
    while let Some((path, into, within, resolved)) = pending.pop() {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into(),
        );
        // What was chosen is followed if it is a link (a Music folder linked from another
        // disk); only what is found inside is not.
        let chosen = within.is_empty() && resolved.is_none();
        let meta = match if chosen {
            tokio::fs::metadata(&path).await
        } else {
            tokio::fs::symlink_metadata(&path).await
        } {
            Ok(meta) => meta,
            Err(e) => {
                upload_failed(app, batch, &name, &within, false, e.to_string(), failed);
                continue;
            }
        };
        if cancelled(batch) {
            break;
        }
        if meta.is_dir() {
            // Said at once, with its own row: making a folder tree on Apple takes a moment
            // per folder, and a folder upload used to show nothing at all until every folder
            // in it was made.
            let mut shown = UploadEvent {
                id: format!("{batch}:dir:{}", folders_made),
                batch: batch.to_string(),
                name: name.clone(),
                within: within.clone(),
                sent: 0,
                total: 0,
                state: "preparing",
                folder: true,
                error: None,
            };
            folders_made += 1;
            app.emit(UPLOAD, &shown).ok();
            // Made already, with its siblings in one request, when its parent was made by this
            // upload; otherwise found or made by name — dropped into a folder that may hold one.
            let found = match resolved {
                Some(done) => Ok(done),
                None => folder_for(http, root, params, data, &into, &name).await,
            };
            let (folder, fresh) = match found {
                Ok(folder) => {
                    shown.state = "done";
                    app.emit(UPLOAD, &shown).ok();
                    folder
                }
                Err(e) => {
                    shown.state = "failed";
                    shown.error = Some(e.to_string());
                    app.emit(UPLOAD, &shown).ok();
                    failed.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let below = if within.is_empty() {
                name.clone()
            } else {
                format!("{within}/{name}")
            };
            let mut entries = match tokio::fs::read_dir(&path).await {
                Ok(entries) => entries,
                Err(e) => {
                    shown.state = "failed";
                    shown.error = Some(e.to_string());
                    app.emit(UPLOAD, &shown).ok();
                    failed.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let mut children = Vec::new();
            while let Ok(Some(entry)) = entries.next_entry().await {
                children.push(entry.path());
            }
            // Popped from the end, so reversed to go in name order.
            children.sort();
            // A folder this upload just made holds nothing yet, so its folders cannot clash
            // with anything there: all of them are made in one request, rather than a read of
            // the parent and a request each — hundreds of round trips for a git repository.
            let mut made: std::collections::HashMap<String, Result<String, String>> =
                std::collections::HashMap::new();
            if fresh {
                let dirs: Vec<String> = {
                    let mut d = Vec::new();
                    for child in &children {
                        if tokio::fs::symlink_metadata(child)
                            .await
                            .is_ok_and(|m| m.is_dir())
                        {
                            d.push(
                                child
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default(),
                            );
                        }
                    }
                    d
                };
                if !dirs.is_empty() {
                    match quince_icloud::drive::create_folders(
                        http,
                        root,
                        params.to_vec(),
                        &folder,
                        &dirs,
                    )
                    .await
                    {
                        Ok(results) => made.extend(results),
                        Err(e) => {
                            for d in dirs {
                                made.insert(d, Err(e.to_string()));
                            }
                        }
                    }
                }
            }
            for child in children.into_iter().rev() {
                let child_name = child
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                match made.remove(&child_name) {
                    Some(Ok(id)) => {
                        pending.push((child, folder.clone(), below.clone(), Some((id, true))))
                    }
                    Some(Err(e)) => upload_failed(app, batch, &child_name, &below, true, e, failed),
                    None => pending.push((child, folder.clone(), below.clone(), None)),
                }
            }
        } else if meta.is_file() {
            let event = UploadEvent {
                id: format!("{batch}:{}", jobs.len()),
                batch: batch.to_string(),
                name,
                within,
                sent: 0,
                total: meta.len(),
                state: "waiting",
                folder: false,
                error: None,
            };
            // Shown the moment it is found, not once the whole tree has been walked.
            app.emit(UPLOAD, &event).ok();
            jobs.push(UploadJob {
                event,
                path,
                folder: into,
            });
        } else {
            upload_failed(
                app,
                batch,
                &name,
                &within,
                false,
                "a link or a special file, which isn\u{2019}t uploaded".into(),
                failed,
            );
        }
    }
    jobs
}

/// Put files from this machine into a Drive folder.
///
/// Paths, never bytes. The interface hands over what the person chose — from the file dialog
/// or from a drag onto the window — and the file is read here and streamed straight to Apple,
/// so putting a film in Drive costs no more memory than putting a note in it.
///
/// Each file is reported on separately: one that Apple refuses must not take the rest of a
/// dragged selection down with it.
///
/// Folders are uploaded whole, and each file's progress is announced as it moves.
///
/// Three at a time: enough to keep the connection busy through each file's round trips
/// without asking Apple for dozens of upload slots at once. Every file is proven intact
/// before it counts as done — see `quince_icloud::drive::upload`. Returns what failed.
#[tauri::command]
pub(crate) async fn drive_upload(
    app: tauri::AppHandle,
    batch: String,
    folder_id: String,
    paths: Vec<String>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<String>> {
    use futures_util::StreamExt;

    for path in &paths {
        grants::take_read(path)?;
    }
    not_into_shared(&data, &folder_id).await?;
    quince_sync::switch::ensure_on(&data.0, "drive").await?;
    let (http, root, params) = drive_context(&auth).await?;
    let uploads = auth.client.lock().await.uploads().clone();
    let docws = {
        let client = auth.client.lock().await;
        client
            .session()
            .service_url("docws")
            .ok_or("Apple hasn't offered uploads for this account.")?
    };

    let mut failed = Vec::new();
    let jobs = plan_upload(
        &app,
        &http,
        &root,
        &params,
        &data,
        &batch,
        &folder_id,
        &paths,
        &mut failed,
    )
    .await;
    // Everything in it has been found: the window can count to a total that will not move.
    app.emit(
        UPLOAD,
        &UploadEvent {
            id: format!("{batch}:planned"),
            batch: batch.clone(),
            name: String::new(),
            within: String::new(),
            sent: 0,
            total: jobs.iter().map(|j| j.event.total).sum(),
            state: "planned",
            folder: true,
            error: None,
        },
    )
    .ok();

    // Every file's stop is made and registered before any starts, so Cancel — the batch's, or
    // one waiting file's ✕ — reaches the files still waiting. Made as each began (three at a
    // time), only those three could be stopped and every other planned file went on up.
    let prepared: Vec<_> = jobs
        .into_iter()
        .map(|job| {
            let (app, http, uploads, docws, root, params) = (
                app.clone(),
                http.clone(),
                uploads.clone(),
                docws.clone(),
                root.clone(),
                params.clone(),
            );
            let (abort, registration) = futures_util::future::AbortHandle::new_pair();
            // An empty file has no bytes to report, so nothing ever took its stop away before it
            // was filed: a Cancel then could cut its filing short and call it cancelled while it
            // was in iCloud. Waiting, it is still stopped (`upload_stopped`); begun, it finishes.
            if job.event.total > 0 {
                uploads_running()
                    .lock()
                    .map(|mut m| m.insert(job.event.id.clone(), abort))
                    .ok();
            }
            let id = job.event.id.clone();
            let cancelled_event = {
                let mut e = job.event.clone();
                e.state = "cancelled";
                e
            };
            let app_for_cancel = app.clone();
            let stopped_event = cancelled_event.clone();
            let run = async move {
                let mut event = job.event.clone();
                if upload_stopped(&event.batch, &event.id) {
                    app.emit(UPLOAD, &stopped_event).ok();
                    return None;
                }
                event.state = "sending";
                app.emit(UPLOAD, &event).ok();

                // Told about every quarter-megabyte, passed on at every whole percent: a
                // smooth bar without a flood of messages for a large file.
                let last = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
                let progress: quince_icloud::drive::Progress = {
                    let (app, event, last) = (app.clone(), event.clone(), last.clone());
                    std::sync::Arc::new(move |sent: u64, total: u64| {
                        let step = (total / 100).max(1);
                        let before = last.load(std::sync::atomic::Ordering::Relaxed);
                        if sent / step != before / step || sent == total {
                            last.store(sent, std::sync::atomic::Ordering::Relaxed);
                            let mut e = event.clone();
                            e.sent = sent;
                            e.state = if sent >= total {
                                // Every byte is up and it is being filed: too late to stop
                                // cleanly, so it can no longer be cancelled.
                                uploads_running().lock().map(|mut m| m.remove(&e.id)).ok();
                                "verifying"
                            } else {
                                "sending"
                            };
                            app.emit(UPLOAD, &e).ok();
                        }
                    })
                };
                let outcome = quince_icloud::drive::upload(
                    &http,
                    &uploads,
                    &docws,
                    &root,
                    params,
                    &job.folder,
                    &job.path,
                    progress,
                )
                .await;
                event.sent = event.total;
                match outcome {
                    Ok(_) => {
                        event.state = "done";
                        app.emit(UPLOAD, &event).ok();
                        None
                    }
                    Err(e) => {
                        event.state = "failed";
                        event.error = Some(e.to_string());
                        app.emit(UPLOAD, &event).ok();
                        Some(format!("{}: {e}", event.name))
                    }
                }
            };
            async move {
                let outcome = futures_util::future::Abortable::new(run, registration).await;
                uploads_running().lock().map(|mut m| m.remove(&id)).ok();
                match outcome {
                    Ok(result) => result,
                    // Stopped before its bytes were filed: nothing of it is in iCloud.
                    Err(_) => {
                        app_for_cancel.emit(UPLOAD, &cancelled_event).ok();
                        None
                    }
                }
            }
        })
        .collect();
    let results: Vec<Option<String>> = futures_util::stream::iter(prepared)
        .buffer_unordered(3)
        .collect()
        .await;
    failed.extend(results.into_iter().flatten());
    forget_cancelled(&batch);

    settle(resync_drive_folder(&http, &root, params, &data, &folder_id).await)?;
    Ok(failed)
}

#[cfg(test)]
mod tests {

    /// Cancel pressed while a folder upload is still being walked — before any file has a stop
    /// of its own — reaches every file found by then, as does one file's ✕; the next batch
    /// starts clean.
    #[test]
    fn an_upload_cancelled_before_it_began_is_never_sent() {
        use super::drive_upload_cancel;
        use super::forget_cancelled;
        use super::upload_stopped;
        drive_upload_cancel(Vec::new(), Some("planning".into()));
        assert!(upload_stopped("planning", "planning:0"));
        assert!(upload_stopped("planning", "planning:41"));
        assert!(!upload_stopped("other", "other:0"));
        forget_cancelled("planning");
        assert!(!upload_stopped("planning", "planning:0"));

        drive_upload_cancel(vec!["one:2".into()], None);
        assert!(upload_stopped("one", "one:2"));
        assert!(!upload_stopped("one", "one:3"));
        forget_cancelled("one");
        assert!(!upload_stopped("one", "one:2"));
    }
}
