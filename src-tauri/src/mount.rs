//! iCloud Drive as a folder on this computer (quince-vfs), served by the app itself: its
//! signed-in session, its library, and what it learns kept in the library for the window too.
//! Off until it is turned on in Settings. Everything a folder does: files written (kept here,
//! then sent), folders made, renames, moves, deletes into Recently Deleted. See
//! docs/mount-design.md.

// The folder itself is FUSE, on Linux only; on Windows it waits for the Cloud Files API.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_variables))]

use crate::state::{Auth, Data};
use quince_core::drive::DriveItem;
use quince_vfs::{Fut, Remote, Store};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

/// Whether the folder is wanted, kept in the library.
const ON_KEY: &str = "drive_folder_on";
/// Where it is mounted, when moved from the default.
const PATH_KEY: &str = "drive_folder_path";
/// The folders while they are up; dropping one lets its folder go.
#[cfg(target_os = "linux")]
static SESSIONS: Mutex<Vec<(Which, PathBuf, fuser::BackgroundSession)>> = Mutex::new(Vec::new());

/// What the iCloud Drive folder has written and not yet sent, while it is up.
static WRITES: Mutex<Option<Arc<quince_vfs::writes::Writes>>> = Mutex::new(None);

/// On Windows, the files File Explorer's iCloud Drive is waiting on a program to let go of
/// (Word holding a document): what Settings says waits, and why.
#[cfg(windows)]
fn held_waiting() -> Option<quince_vfs::writes::Waiting> {
    let held = quince_vfs::held_by_programs();
    (held > 0).then(|| quince_vfs::writes::Waiting {
        files: held,
        held,
        ..quince_vfs::writes::Waiting::default()
    })
}
#[cfg(not(windows))]
fn held_waiting() -> Option<quince_vfs::writes::Waiting> {
    None
}

/// What the iCloud Drive folder keeps on this computer, while it is up.
#[cfg(target_os = "linux")]
static KEEPER: Mutex<Option<quince_vfs::fuse::Keeper>> = Mutex::new(None);

struct AppRemote {
    app: AppHandle,
    /// The download links in use, shared with the phone's Files app reader
    /// (`quince_icloud::drive_parts`).
    links: Arc<quince_icloud::drive_parts::Links>,
}

/// The session's address for one Apple service, with the auth lock let go first. Nothing while
/// iCloud Drive is turned off in Settings' Apps Using iCloud: the folder then serves what is
/// kept here, as it does offline, and what it wrote waits to be sent until it is back on.
async fn context(
    app: &AppHandle,
    service: &str,
) -> Result<(reqwest::Client, String, Vec<(String, String)>), String> {
    quince_sync::switch::ensure_on(&app.state::<Data>().0, "drive").await?;
    let auth = app.state::<Auth>();
    let client = auth.client.lock().await;
    let root = client
        .session()
        .service_url(service)
        .ok_or("Apple hasn't offered iCloud Drive for this account.")?;
    Ok((client.http().clone(), root, client.service_params()))
}

/// The session's client for a file's bytes (`quince_auth::Client::uploads`).
/// A Drive send that failed, and whether that is Apple's last word on the bytes: a refusal
/// (a name or a size Drive won't take, someone else's share) is; Drive busy, the network, a
/// sign-in to renew are of the moment, and the folder tries again.
fn failed(e: quince_icloud::Error) -> quince_vfs::Failed {
    if matches!(e, quince_icloud::Error::NotFound) {
        return quince_vfs::Failed::gone(e.to_string());
    }
    // Not when the connection went as it was being filed: tried again once it is back, when a
    // copy already there is found by its bytes.
    let unsure =
        matches!(&e, quince_icloud::Error::Refused(m) if m == quince_icloud::drive::FILED_UNSURE);
    let settled = matches!(e, quince_icloud::Error::Refused(_))
        && !unsure
        && !quince_icloud::drive::transient(&e);
    let failed = if settled {
        quince_vfs::Failed::settled(e.to_string())
    } else {
        quince_vfs::Failed::from(e.to_string())
    };
    failed.of_kind(e.kind())
}

/// iCloud with no room for a file: said as that, in the reader's language, and tried again as
/// the folder retries.
fn icloud_full() -> quince_vfs::Failed {
    quince_vfs::Failed::from("Your iCloud storage is full. It uploads when there's room.")
        .of_kind(quince_core::problem::Kind::QuotaFull)
}

pub(crate) async fn uploads(app: &AppHandle) -> reqwest::Client {
    app.state::<Auth>().client.lock().await.uploads().clone()
}

/// iCloud Drive as the folders on this computer reach it: for Send to iPhone (send.rs) too.
pub fn drive_remote(app: &AppHandle) -> Arc<dyn Remote> {
    Arc::new(AppRemote {
        app: app.clone(),
        links: Arc::new(quince_icloud::drive_parts::Links::new()),
    })
}

/// The iCloud Drive folder's keeper, while the folder is up.
#[cfg(target_os = "linux")]
fn keeper() -> Option<quince_vfs::fuse::Keeper> {
    KEEPER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Whether a Drive file's contents are all on this computer. `None` where that can't be told
/// from here: on Windows the files are Explorer's own.
pub fn file_here(item: &DriveItem) -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        Some(keeper().is_some_and(|k| k.here(item)))
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// The first `most` bytes of a Drive file, for a connection (connections.rs): through the
/// folder and what it keeps while it is up, else the same bytes of it asked of Apple by the
/// session the app is signed in with, kept nowhere.
pub async fn file_bytes(app: AppHandle, item: DriveItem, most: u64) -> Result<Vec<u8>, String> {
    // Empty: nothing to fetch, and Apple answers asking for it with a 400.
    if item.size == Some(0) {
        return Ok(Vec::new());
    }
    #[cfg(target_os = "linux")]
    if let Some(keeper) = keeper() {
        return keeper.read(&item, most).await;
    }
    drive_remote(&app).read(&item, 0, most).await
}

impl Remote for AppRemote {
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let (app, folder) = (self.app.clone(), folder.to_string());
        Box::pin(async move {
            let (http, root, params) = context(&app, "drivews").await?;
            let asked_for = crate::asked_as(&params);
            let pass = crate::state::drive_pass(&folder);
            let _one = pass.lock().await;
            let items = quince_icloud::drive::fetch_folder(&http, &root, params, &folder)
                .await
                .map_err(|e| e.to_string())?;
            // Kept, so the window's Drive knows it too and the next look needs no network —
            // only in the library of the account whose session read it.
            let data = app.state::<Data>();
            let mut library = data.0.lock().await;
            crate::accounts::owned_by(&library, asked_for.as_deref())?;
            quince_icloud::drive::store_folder(&mut library, &folder, &items)
                .map_err(|e| e.to_string())?;
            Ok(items)
        })
    }

    fn mkdir(&self, parent: &DriveItem, name: &str) -> Fut<DriveItem> {
        let (app, parent, name) = (self.app.clone(), parent.drivewsid.clone(), name.to_string());
        Box::pin(async move {
            let (http, root, params) = context(&app, "drivews").await?;
            quince_icloud::drive::create_folder(&http, &root, params, &parent, &name)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn renamable(&self, name: &str) -> Result<(), String> {
        quince_icloud::drive::typed_name(name.trim()).map_err(|e| e.to_string())
    }

    fn rename(&self, item: &DriveItem, name: &str) -> Fut<()> {
        let (app, item, name) = (self.app.clone(), item.clone(), name.to_string());
        Box::pin(async move {
            let (http, root, params) = context(&app, "drivews").await?;
            quince_icloud::drive::rename(&http, &root, params, &item, &name)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn move_to(&self, item: &DriveItem, folder: &DriveItem) -> Fut<()> {
        let (app, item, to) = (self.app.clone(), item.clone(), folder.drivewsid.clone());
        Box::pin(async move {
            let (http, root, params) = context(&app, "drivews").await?;
            quince_icloud::drive::move_to(&http, &root, params, &item, &to)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn upload(&self, folder: &DriveItem, path: &std::path::Path) -> quince_vfs::Sends<DriveItem> {
        let (app, folder, path) = (
            self.app.clone(),
            folder.drivewsid.clone(),
            path.to_path_buf(),
        );
        Box::pin(async move {
            let (http, docws, params) = context(&app, "docws").await?;
            let drivews = context(&app, "drivews").await?.1;
            // iCloud with no room for it: said as that, and tried again as the folder retries,
            // so it goes up once space is freed — never an opaque refusal from Apple.
            let len = tokio::fs::metadata(&path).await.map_or(0, |m| m.len());
            let setup = app
                .state::<Auth>()
                .client
                .lock()
                .await
                .setup_url()
                .to_string();
            if let Ok(s) = quince_icloud::drive::storage(&http, &setup, params.clone()).await {
                if s.total_bytes > 0 && s.used_bytes.saturating_add(len) > s.total_bytes {
                    return Err(icloud_full());
                }
            }
            let progress: quince_icloud::drive::Progress = Arc::new(|_, _| {});
            let uploads = uploads(&app).await;
            quince_icloud::drive::upload(
                &http, &uploads, &docws, &drivews, params, &folder, &path, progress,
            )
            .await
            .map_err(failed)
        })
    }

    fn replace(
        &self,
        item: &DriveItem,
        path: &std::path::Path,
    ) -> quince_vfs::Sends<Option<DriveItem>> {
        let (app, item, path) = (self.app.clone(), item.clone(), path.to_path_buf());
        Box::pin(async move {
            let (http, docws, params) = context(&app, "docws").await?;
            let drivews = context(&app, "drivews").await?.1;
            // Only what it grows by needs room: the old contents are replaced, not kept beside.
            let len = tokio::fs::metadata(&path).await.map_or(0, |m| m.len());
            let grows =
                len.saturating_sub(item.size.and_then(|s| u64::try_from(s).ok()).unwrap_or(0));
            if grows > 0 {
                let setup = app
                    .state::<Auth>()
                    .client
                    .lock()
                    .await
                    .setup_url()
                    .to_string();
                if let Ok(s) = quince_icloud::drive::storage(&http, &setup, params.clone()).await {
                    if s.total_bytes > 0 && s.used_bytes.saturating_add(grows) > s.total_bytes {
                        return Err(icloud_full());
                    }
                }
            }
            let progress: quince_icloud::drive::Progress = Arc::new(|_, _| {});
            let uploads = uploads(&app).await;
            match quince_icloud::drive::replace_contents(
                &http, &uploads, &docws, &drivews, params, &item, &path, progress,
            )
            .await
            {
                Ok(now) => Ok(Some(now)),
                // Changed on another device first: nothing written, and the caller keeps both.
                Err(quince_icloud::Error::Conflict) => Ok(None),
                Err(e) => Err(failed(e)),
            }
        })
    }

    fn space(&self) -> Fut<(u64, u64)> {
        let app = self.app.clone();
        Box::pin(async move {
            let (http, setup, params) = {
                let auth = app.state::<Auth>();
                let client = auth.client.lock().await;
                (
                    client.http().clone(),
                    client.setup_url().to_string(),
                    client.service_params(),
                )
            };
            let s = quince_icloud::drive::storage(&http, &setup, params)
                .await
                .map_err(|e| e.to_string())?;
            Ok((s.used_bytes, s.total_bytes))
        })
    }

    fn delete(&self, item: &DriveItem) -> Fut<()> {
        let (app, item) = (self.app.clone(), item.clone());
        Box::pin(async move {
            let (http, root, params) = context(&app, "drivews").await?;
            quince_icloud::drive::delete(&http, &root, params, &item)
                .await
                .map_err(|e| e.to_string())
        })
    }

    /// Apple's own word that `item` is gone: missing from its folder, or the folder itself gone
    /// (a file deleted with its folder, here or on another device). Anything else is unknown.
    fn absent(&self, item: &DriveItem) -> Fut<bool> {
        let (app, item) = (self.app.clone(), item.clone());
        Box::pin(async move {
            let folder = item.parent_id.clone().ok_or("no folder")?;
            let (http, root, params) = context(&app, "drivews").await?;
            match quince_icloud::drive::fetch_folder(&http, &root, params, &folder).await {
                Ok(items) => Ok(!items.iter().any(|i| i.drivewsid == item.drivewsid)),
                Err(quince_icloud::Error::NotFound) => Ok(true),
                Err(e) => Err(e.to_string()),
            }
        })
    }

    fn thumbnails(&self, folder: &str) -> Fut<HashMap<String, Vec<u8>>> {
        let (app, folder) = (self.app.clone(), folder.to_string());
        Box::pin(async move { crate::commands::drive::folder_thumbnails(&app, &folder).await })
    }

    fn read(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
        let part = self.read_part(item, offset, len);
        Box::pin(async move { Ok(part.await?.bytes) })
    }

    fn read_part(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<quince_vfs::Part> {
        let (app, links, item) = (self.app.clone(), Arc::clone(&self.links), item.clone());
        Box::pin(async move {
            if len == 0 {
                return Ok(quince_vfs::Part::default());
            }
            let (http, docws, params) = context(&app, "docws").await?;
            let served = links
                .read(&http, &docws, params, &item, offset, len)
                .await
                .map_err(|e| e.to_string())?;
            Ok(quince_vfs::Part {
                bytes: served.bytes,
                total: served.total,
            })
        })
    }
}

struct AppStore {
    app: AppHandle,
    /// The folder's own read-only connection on the library: what it lists never waits on the
    /// lock a sync pass or the window holds, and its version says when a listing is stale.
    reader: Mutex<MountReader>,
}

#[derive(Default)]
struct MountReader {
    reader: Option<crate::library_lock::Reader>,
    /// Which reader this is (opened again on another file, its version starts over) and what
    /// its version last said; `version` moves whenever either does.
    opened: u64,
    seen: Option<(u64, i64)>,
    version: u64,
}

impl AppStore {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            reader: Mutex::new(MountReader::default()),
        }
    }

    /// Run `read` on the folder's reader, opened (again) as the library's file needs.
    fn with_reader<T>(
        &self,
        read: impl FnOnce(&mut MountReader, &crate::library_lock::Reader) -> Option<T>,
    ) -> Option<T> {
        let dir = crate::state::state_dir(&self.app);
        let mut held = self
            .reader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !held.reader.as_ref().is_some_and(|r| r.current(&dir)) {
            held.reader = crate::library_lock::Reader::open(&dir);
            held.opened += 1;
        }
        let reader = held.reader.take()?;
        let found = read(&mut held, &reader);
        held.reader = Some(reader);
        found
    }
}

impl Store for AppStore {
    fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
        // Called on the folder's own threads, never the async runtime's: waiting is allowed —
        // but a file manager's every look at a name came here, and waited out whole sync passes
        // on the library's lock. On the folder's own reader it never waits on one.
        // `None` for a folder this library was never told about (drive_children_known): it is
        // listed from Apple then, never answered as empty (#44).
        if let Some(Ok(items)) =
            self.with_reader(|_, r| Some(r.library().drive_children_known(folder)))
        {
            return items;
        }
        let data = self.app.state::<Data>();
        data.0
            .blocking_read(|library| library.drive_children_known(folder))
            .ok()
            .flatten()
    }

    fn version(&self) -> Option<u64> {
        self.with_reader(|held, r| {
            let now = (held.opened, r.data_version()?);
            if held.seen != Some(now) {
                held.seen = Some(now);
                held.version += 1;
            }
            Some(held.version)
        })
    }
}

/// The two folders: iCloud Drive and iCloud Photos, each its own switch and place, each
/// needing only its own service (someone with iCloud Photos off still has Drive).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Drive,
    Photos,
}

impl Which {
    fn on_key(self) -> &'static str {
        match self {
            Which::Drive => ON_KEY,
            Which::Photos => "photos_folder_on",
        }
    }
    fn path_key(self) -> &'static str {
        match self {
            Which::Drive => PATH_KEY,
            Which::Photos => "photos_folder_path",
        }
    }
    /// Its folder's name in the home folder, as iCloud for Windows names them.
    fn folder(self) -> &'static str {
        match self {
            Which::Drive => "iCloud Drive",
            Which::Photos => "iCloud Photos",
        }
    }
    fn other(self) -> Which {
        match self {
            Which::Drive => Which::Photos,
            Which::Photos => Which::Drive,
        }
    }
}

/// Where a folder goes: as moved, or its own name in the home folder.
fn place(app: &AppHandle, which: Which) -> PathBuf {
    let data = app.state::<Data>();
    let library = data.0.blocking_lock();
    place_by(app, &library, which)
}

/// The folders that are iCloud itself, on or off, by the `library` held: where each goes,
/// its place in the home folder when none was chosen (nothing is written down then).
pub fn synced(app: &AppHandle, library: &quince_core::Library) -> Vec<PathBuf> {
    [Which::Drive, Which::Photos]
        .map(|which| place_by(app, library, which))
        .to_vec()
}

fn place_by(app: &AppHandle, library: &quince_core::Library, which: Which) -> PathBuf {
    library
        .state(which.path_key())
        .ok()
        .flatten()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| app.path().home_dir().ok().map(|h| h.join(which.folder())))
        .unwrap_or_else(|| PathBuf::from(which.folder()))
}

/// Where a folder goes when the person chose `chosen` for it (#710): a folder of its own name
/// inside, as OneDrive and Dropbox do, so choosing a drive (D:) or a folder with things in it
/// puts `D:\iCloud Drive` there; a folder already named for it is taken as it is.
fn place_in(chosen: &std::path::Path, which: Which) -> PathBuf {
    let named = chosen
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(which.folder()));
    if named {
        chosen.to_path_buf()
    } else {
        chosen.join(which.folder())
    }
}

/// `p` with its links and `..` resolved, as far as it exists; the rest as written. A folder not
/// made yet is still compared by where it would be.
fn resolved(p: &std::path::Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = p;
    loop {
        if let Ok(mut real) = std::fs::canonicalize(at) {
            real.extend(rest.iter().rev());
            return real;
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                at = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

/// Why `at` can't be where a folder goes, or None when it can. `current` is where it is now
/// (its own files never refuse it), `other` the other folder's place, `backup` the folder
/// Back Up iCloud copies into, `data` Skykeep's own data. A folder inside a synced one would
/// sync itself; inside the backup, the backup would copy iCloud's files a second time; over a
/// folder with someone's files in it, a mount would hide them (Linux) and Explorer would mix
/// them with iCloud's (Windows).
fn refusal(
    at: &std::path::Path,
    current: &std::path::Path,
    other: (&std::path::Path, &str),
    backup: Option<&std::path::Path>,
    data: &std::path::Path,
) -> Option<String> {
    if !at.is_absolute() {
        return Some("Choose a folder on this computer.".into());
    }
    let real = resolved(at);
    let here = resolved(current);
    if real == here {
        return None;
    }
    let nested = |p: &std::path::Path| {
        let p = resolved(p);
        real.starts_with(&p) || p.starts_with(&real)
    };
    if real.starts_with(&here) {
        return Some("That’s inside the folder itself. Choose one outside it.".into());
    }
    if nested(other.0) {
        return Some(format!(
            "That’s inside the {} folder, or holds it. Choose a folder outside it.",
            other.1
        ));
    }
    if backup.is_some_and(nested) {
        return Some(
            "That’s inside the folder Back Up iCloud copies into, or holds it. Choose a folder outside it.".into(),
        );
    }
    if nested(data) {
        return Some("That folder holds Skykeep’s own data. Choose another one.".into());
    }
    if at.exists() && !at.is_dir() {
        return Some(format!("{} is a file. Choose a folder.", at.display()));
    }
    if std::fs::read_dir(at).is_ok_and(|mut e| e.next().is_some()) {
        return Some(format!(
            "{} already has files in it that aren’t Skykeep’s. Choose an empty folder.",
            at.display()
        ));
    }
    None
}

/// Where the person chose for a folder, when they did: said on its row while it is off.
fn chosen(app: &AppHandle, which: Which) -> bool {
    let data = app.state::<Data>();
    let library = data.0.blocking_lock();
    library
        .state(which.path_key())
        .ok()
        .flatten()
        .is_some_and(|p| !p.is_empty())
}

/// Where a folder last was, when it moved and left files behind there (files Windows had
/// downloaded): said on its row until Skykeep quits.
static LEFT: Mutex<[Option<PathBuf>; 2]> = Mutex::new([None, None]);

/// What Settings shows: whether it is up, where, and what stopped it if anything did.
#[derive(serde::Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FolderStatus {
    pub on: bool,
    pub path: String,
    pub problem: Option<String>,
    /// Files written into it and not yet at Apple (the Drive folder).
    pub waiting: Option<quince_vfs::writes::Waiting>,
    /// Whether this system can have the folder at all: Linux's FUSE only, until Windows has
    /// it through the Cloud Files API. Not offered where it cannot be, rather than offered and
    /// refused.
    pub available: bool,
    /// Whether the person chose its place (rather than the home folder): said while it is off.
    pub chosen: bool,
    /// Where it was before it moved, when files downloaded there were left behind.
    pub left: Option<String>,
    /// All of it kept on this computer: the choice, and how far it has come (the Drive folder,
    /// while it is up).
    pub keep_all: Option<KeepAll>,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepAll {
    pub on: bool,
    #[serde(flatten)]
    pub progress: quince_vfs::keeping::Progress,
}

/// Where the choice to keep all of iCloud Drive is kept in the library's state (Windows; on
/// Linux it is among what the folder's own cache keeps).
#[cfg(windows)]
const KEEP_ALL_KEY: &str = "drive_keep_all";

/// All of iCloud Drive kept on this computer, as the folder that is up has it.
fn keeps_all() -> Option<KeepAll> {
    #[cfg(target_os = "linux")]
    {
        let keeper = KEEPER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        keeper.as_ref().map(|k| KeepAll {
            on: k.keeps_all(),
            progress: k.progress(),
        })
    }
    #[cfg(windows)]
    {
        let cloud = CLOUD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cloud
            .iter()
            .find(|(which, ..)| *which == Which::Drive)
            .map(|(_, _, folder)| KeepAll {
                on: folder.keeps_all(),
                progress: folder.progress(),
            })
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    None
}

/// All of iCloud Drive kept on this computer, files added later on other devices too, or back to
/// files coming down as they are opened. Remembered for the next start.
#[tauri::command]
pub async fn drive_keep_all(on: bool, app: AppHandle) -> Result<FolderStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "linux")]
        if let Some(keeper) = KEEPER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            keeper.keep_all(on);
        }
        #[cfg(windows)]
        {
            // Written down first: a choice that cannot be remembered is not made.
            app.state::<Data>()
                .0
                .blocking_lock()
                .set_state(KEEP_ALL_KEY, if on { "1" } else { "0" })
                .map_err(|e| e.to_string())?;
            let cloud = CLOUD
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (_, _, folder) in cloud.iter().filter(|(w, ..)| *w == Which::Drive) {
                folder.keep_all(on);
            }
        }
        Ok(status(&app, Which::Drive, None))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(target_os = "linux")]
fn mounted(which: Which) -> Option<PathBuf> {
    SESSIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(w, ..)| *w == which)
        .map(|(_, p, _)| p.clone())
}

/// The most a cache may keep on this computer — the Drive folder's downloads, Photos' pictures:
/// 10 GB, or a fifth of the disk's free space when that is less — a full disk is never the price
/// of a cache.
pub(crate) fn budget(dir: &std::path::Path) -> u64 {
    const MOST: u64 = 10 * 1024 * 1024 * 1024;
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(path) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
            return MOST;
        };
        // SAFETY: statvfs fills the struct it is given and reads only the path.
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut s) } == 0 {
            // 64-bit here already, narrower on some systems: the conversion is for those.
            #[allow(clippy::useless_conversion)]
            let free = u64::from(s.f_bavail).saturating_mul(u64::from(s.f_frsize));
            return MOST.min(free / 5);
        }
    }
    MOST
}

/// Where every file manager looks for thumbnails (~/.cache/thumbnails).
fn thumbnail_cache(app: &AppHandle) -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| app.path().home_dir().ok().map(|h| h.join(".cache")))
        .map(|c| c.join("thumbnails"))
}

/// A folder brought up at `at`. Never over a folder with something in it: a mount would hide
/// what is there.
#[cfg(target_os = "linux")]
fn start(app: &AppHandle, which: Which, at: &std::path::Path) -> Result<(), String> {
    if mounted(which).is_some() {
        return Ok(());
    }
    if let Some(kind) = sandbox() {
        return Err(format!(
            "The folders aren’t part of the {kind} version of Skykeep."
        ));
    }
    if !std::path::Path::new("/dev/fuse").exists() {
        return Err("This computer has no FUSE, which the folder needs. Install your system's fuse3 package.".into());
    }
    // A person who is not root mounts through fuse3's fusermount3 (or fuse2's fusermount).
    // Without it the mount failed with "No such file or directory (os error 2)", which named
    // nothing; the .deb and .rpm only recommend fuse3, and a minimal install leaves it out.
    if !mount_helper_found(
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("FUSERMOUNT_PATH").is_some(),
    ) {
        return Err("The folder needs fusermount3, which isn’t installed. Install your system's fuse3 package.".into());
    }
    // Left mounted by a Skykeep that was killed (an out-of-memory kill, SIGKILL, a crash
    // the panic hook never saw): nothing answers there, every look at the folder fails with
    // "Transport endpoint is not connected", and mounting over it failed the same way on
    // every launch after, until someone ran fusermount by hand. Let go of here first.
    unstick(at, |p| std::fs::metadata(p).map(|_| ()), lazy_unmount);
    if let Ok(mut entries) = std::fs::read_dir(at) {
        if entries.next().is_some() {
            return Err(format!(
                "{} already has files in it. Choose an empty folder.",
                at.display()
            ));
        }
    }
    let rt = tauri::async_runtime::handle().inner().clone();
    let mut fs = match which {
        Which::Drive => {
            let dir = crate::state::state_dir(app).join("drive-cache");
            let cache = quince_vfs::Cache::new(&dir)
                .map_err(|e| e.to_string())?
                .with_budget(budget(&dir));
            // What earlier days left beyond the budget is let go of now, not first thing tomorrow.
            cache.evict();
            let cache = Arc::new(cache);
            let remote = Arc::new(AppRemote {
                app: app.clone(),
                links: Arc::new(quince_icloud::drive_parts::Links::new()),
            });
            // What is written here waits beside the library (owner-only) until Apple has it.
            quince_vfs::fuse::DriveFs::new(remote, Arc::new(AppStore::new(app.clone())), cache, rt)
                .with_writes(&crate::state::state_dir(app).join("drive-writes"))
                .map_err(|e| e.to_string())?
        }
        Which::Photos => {
            // Read through the app's own photo cache; the folder keeps no second copy.
            let unused = crate::state::state_dir(app).join("photos-folder-cache");
            let cache = Arc::new(quince_vfs::Cache::new(&unused).map_err(|e| e.to_string())?);
            // Photos added here wait beside the library (owner-only) until Photos has them.
            quince_vfs::fuse::DriveFs::new(
                Arc::new(crate::mount_photos::PhotosRemote(app.clone())),
                Arc::new(crate::mount_photos::PhotosStore(app.clone())),
                cache,
                rt,
            )
            .add_only()
            .with_writes(&crate::state::state_dir(app).join("photos-folder-writes"))
            .map_err(|e| e.to_string())?
        }
    };
    // Pictures go where every file manager looks for thumbnails, so none of them downloads a
    // file to draw one.
    if let Some(thumbs) = thumbnail_cache(app) {
        fs = fs.with_thumbnails(at.to_path_buf(), thumbs);
    }
    if which == Which::Drive {
        *WRITES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = fs.writes();
        *KEEPER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(fs.keeper());
    }
    let session = quince_vfs::fuse::mount(fs, at)
        .map_err(|e| format!("The folder could not be mounted: {e}"))?;
    SESSIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((which, at.to_path_buf(), session));
    Ok(())
}

#[cfg(target_os = "linux")]
fn stop(which: Which) {
    let gone: Vec<_> = {
        let mut sessions = SESSIONS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (go, keep): (Vec<_>, Vec<_>) = sessions.drain(..).partition(|(w, ..)| *w == which);
        *sessions = keep;
        go
    };
    if which == Which::Drive {
        let writes = WRITES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(writes) = writes {
            writes.let_closes_land();
        }
        let keeper = KEEPER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(keeper) = keeper {
            keeper.stop();
        }
    }
    for (_, at, session) in gone {
        drop(session);
        // The empty folder the mount stood on is put away too, as it was made for it.
        let _ = std::fs::remove_dir(at);
    }
}

/// The folders in File Explorer (Cloud Files): each connected while Skykeep runs. Registered
/// once and kept registered across restarts, so Explorer keeps them and every file already
/// downloaded stays a plain file; unregistered only when turned off or at sign-out (`forget`).
#[cfg(windows)]
static CLOUD: Mutex<Vec<(Which, PathBuf, quince_vfs::cloud::CloudFolder)>> = Mutex::new(Vec::new());

/// Explorer's id for a folder, per Windows user (its SID) and kind.
#[cfg(windows)]
fn cloud_id(which: Which) -> Result<String, String> {
    quince_vfs::cloud::sync_root_id(match which {
        Which::Drive => "iCloudDrive",
        Which::Photos => "iCloudPhotos",
    })
}

#[cfg(windows)]
fn start(app: &AppHandle, which: Which, at: &std::path::Path) -> Result<(), String> {
    if mounted(which).is_some() {
        return Ok(());
    }
    let id = cloud_id(which)?;
    let icon = std::env::current_exe()
        .map(|exe| format!("{},0", exe.display()))
        .unwrap_or_default();
    let rt = tauri::async_runtime::handle().inner().clone();
    let (provider, name) = match which {
        Which::Drive => (
            quince_vfs::cloud::Provider::new(
                Arc::new(AppRemote {
                    app: app.clone(),
                    links: Arc::new(quince_icloud::drive_parts::Links::new()),
                }),
                Arc::new(AppStore::new(app.clone())),
                rt,
                // Saved files are copied here before they are sent, beside the library.
                crate::state::state_dir(app).join("drive-sending"),
            ),
            "iCloud Drive",
        ),
        // The same tree as the Photos folder on Linux (mount_photos): read through the app's
        // own photo cache, and only ever added to or deleted from.
        Which::Photos => (
            quince_vfs::cloud::Provider::new(
                Arc::new(crate::mount_photos::PhotosRemote(app.clone())),
                Arc::new(crate::mount_photos::PhotosStore(app.clone())),
                rt,
                crate::state::state_dir(app).join("photos-sending"),
            )
            .add_only(),
            "iCloud Photos",
        ),
    };
    if quince_vfs::cloud::left_over(at) {
        set_aside(at)?;
    }
    let folder = quince_vfs::cloud::start(
        at,
        &quince_vfs::cloud::Shown {
            id: &id,
            name,
            icon: &icon,
        },
        provider,
    )
    .map_err(|e| format!("{name} could not be added to File Explorer: {e}"))?;
    if which == Which::Photos {
        crate::thumbs::serve(app);
        // An MSIX package names its provider in its manifest; an installed copy here, from the
        // DLL beside it. Without it the photos are all there, drawn with Windows' own icons.
        if !crate::package::packaged() {
            let dll = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|d| d.join("quince_thumbs.dll")))
                .filter(|dll| dll.exists());
            if let Some(dll) = dll {
                let clsid = format!("{:?}", quince_thumbs::CLSID);
                if let Err(e) = quince_vfs::cloud::add_thumbnails(&id, &clsid, &dll) {
                    eprintln!("Photos thumbnails in File Explorer: {e}");
                }
            }
        }
    }
    if which == Which::Drive {
        let kept = app
            .state::<Data>()
            .0
            .blocking_read(|l| l.state(KEEP_ALL_KEY));
        folder.keep_all(matches!(kept, Ok(Some(v)) if v == "1"));
    }
    CLOUD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((which, at.to_path_buf(), folder));
    Ok(())
}

/// What an earlier account, or the folder before it was turned off, left at `at` moved beside it
/// under a name of its own ("iCloud Drive (before 2026-12-28)"): nothing of it is sent, and
/// nothing of it is lost.
#[cfg(windows)]
fn set_aside(at: &std::path::Path) -> Result<(), String> {
    let name = at.file_name().map(|n| n.to_string_lossy().into_owned());
    let name = name.unwrap_or_else(|| "iCloud".into());
    let today = jiff::Zoned::now().date();
    let free = (1..100)
        .map(|n| match n {
            1 => at.with_file_name(format!("{name} (before {today})")),
            n => at.with_file_name(format!("{name} (before {today}) {n}")),
        })
        .find(|p| !p.exists());
    free.and_then(|to| std::fs::rename(at, to).ok())
        .ok_or_else(|| {
            format!(
                "{} already has files in it. Choose an empty folder.",
                at.display()
            )
        })
}

/// Disconnected (quit, a library handed over): Explorer keeps the folder, and its files.
#[cfg(windows)]
fn stop(which: Which) {
    CLOUD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|(w, ..)| *w != which);
}

/// Skykeep being uninstalled: its cloud folders unregistered, from where they are by default
/// (the shell's registration is by id; the bare one, where the shell refused, by path).
#[cfg(windows)]
pub fn forget_on_uninstall() {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_default();
    for which in [Which::Drive, Which::Photos] {
        if let Ok(id) = cloud_id(which) {
            quince_vfs::cloud::unregister(&home.join(which.folder()), &id);
        }
    }
    quince_vfs::cloud::remove_thumbnails(&format!("{:?}", quince_thumbs::CLSID));
}

/// Turned off, or signed out: no longer a cloud folder in Explorer at all.
#[cfg(windows)]
fn forget_folder(app: &AppHandle, which: Which) {
    stop(which);
    if let Ok(id) = cloud_id(which) {
        quince_vfs::cloud::unregister(&place(app, which), &id);
    }
    if which == Which::Photos {
        quince_vfs::cloud::remove_thumbnails(&format!("{:?}", quince_thumbs::CLSID));
    }
}

#[cfg(windows)]
fn mounted(which: Which) -> Option<PathBuf> {
    CLOUD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(w, ..)| *w == which)
        .map(|(_, at, _)| at.clone())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn start(_app: &AppHandle, _which: Which, _at: &std::path::Path) -> Result<(), String> {
    Err("These folders are not on this system yet.".into())
}
#[cfg(not(any(target_os = "linux", windows)))]
fn stop(_which: Which) {}
#[cfg(not(any(target_os = "linux", windows)))]
fn mounted(_which: Which) -> Option<PathBuf> {
    None
}
#[cfg(not(windows))]
fn forget_folder(_app: &AppHandle, which: Which) {
    stop(which);
}

/// Drive folders this computer's library has just stored afresh, however they were read — the
/// regular pass's top of iCloud Drive, a folder the window opened or listed again: File
/// Explorer's copies follow (Windows), off the async threads. Only the change feed's folders
/// reached Explorer before, and an app's new folder (Obsidian's, #319) is a zone of its own the
/// feed never names under the top: the window showed it from the library, Explorer never did.
/// A folder whose contents are as Explorer last drew them costs one comparison.
pub fn drive_stored(folders: Vec<String>) {
    #[cfg(windows)]
    tauri::async_runtime::spawn_blocking(move || {
        update_explorer(&folders);
    });
    #[cfg(not(windows))]
    let _ = folders;
}

/// Drive folders Apple changed (the change feed's): brought up to date in File Explorer, and
/// what is kept on this computer looked over again. On Linux the mount reads the library afresh
/// by itself.
pub fn drive_changed(folders: &[String]) {
    #[cfg(windows)]
    update_explorer(folders);
    #[cfg(target_os = "linux")]
    if !folders.is_empty() {
        let keeper = KEEPER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(keeper) = keeper {
            keeper.settle();
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = folders;
}

#[cfg(windows)]
fn update_explorer(folders: &[String]) {
    let cloud = CLOUD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (which, _, folder) in cloud.iter() {
        if *which == Which::Drive {
            for id in folders {
                folder.refresh(id);
            }
            folder.settle();
        }
    }
}

/// Photos changed at Apple: every Photos folder File Explorer has listed brought up to date
/// (Windows). Its folders are views of the library (years, months, albums), so all of them are
/// looked at again, not one named folder.
pub fn photos_changed() {
    #[cfg(windows)]
    {
        let cloud = CLOUD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (which, _, folder) in cloud.iter() {
            if *which == Which::Photos {
                folder.refresh_all();
            }
        }
    }
}

/// At sign-out: each folder gone with the account — on Windows no longer in Explorer either.
pub fn forget(app: &AppHandle) {
    take_down(app, Which::Drive);
    take_down(app, Which::Photos);
}

/// The folder turned off for good (switched off, signed out): after any start on its way has
/// finished, so that start can never put it back up behind the switch (`STARTING`).
fn take_down(app: &AppHandle, which: Which) {
    let _one = STARTING[slot(which)]
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    forget_folder(app, which);
}

/// Whether the folder is still wanted: what the person last chose, as kept in the library.
fn wanted(app: &AppHandle, which: Which) -> bool {
    let data = app.state::<Data>();
    let library = data.0.blocking_lock();
    library.state(which.on_key()).ok().flatten().as_deref() == Some("1")
}

fn status(app: &AppHandle, which: Which, problem: Option<String>) -> FolderStatus {
    let at = mounted(which).unwrap_or_else(|| place(app, which));
    let coming = COMING_UP[slot(which)].load(std::sync::atomic::Ordering::SeqCst) > 0;
    let up = mounted(which).is_some();
    let on = up || coming;
    // Up now, or a new answer: whatever went wrong at start is no longer the news.
    let launch = &mut LAUNCH_PROBLEM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)[slot(which)];
    if up || problem.is_some() {
        *launch = None;
    }
    let problem = problem.or_else(|| launch.clone());
    let waiting = if which == Which::Drive && up {
        WRITES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|w| w.waiting())
            .or_else(held_waiting)
    } else {
        None
    };
    FolderStatus {
        on,
        path: at.to_string_lossy().into_owned(),
        problem,
        waiting,
        // Linux (not in the Flatpak or the Snap, which have no FUSE), and Windows.
        available: (cfg!(target_os = "linux") && sandbox().is_none()) || cfg!(windows),
        chosen: chosen(app, which),
        left: LEFT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)[slot(which)]
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned()),
        keep_all: (which == Which::Drive).then(keeps_all).flatten(),
    }
}

/// The sandbox Skykeep runs in, where the folders are left out: "Flatpak" or "Snap". Neither
/// lets it mount: the Flatpak has no `/dev/fuse`, and the Snap's strict confinement denies the
/// mount (FUSE there needs an interface the store must grant), so installing fuse3 on the host
/// — what the error said — could not change either. In the Snap the folders were still offered
/// in Settings and failed when turned on; snapcraft.yaml says they are left out there, as here.
fn sandbox() -> Option<&'static str> {
    sandbox_from(
        std::env::var_os("FLATPAK_ID").as_deref(),
        std::env::var_os("SNAP_NAME").as_deref(),
    )
}

fn sandbox_from(
    flatpak_id: Option<&std::ffi::OsStr>,
    snap_name: Option<&std::ffi::OsStr>,
) -> Option<&'static str> {
    if flatpak_id.is_some() {
        Some("Flatpak")
    } else if snap_name.is_some_and(|n| n == "skykeep") {
        Some("Snap")
    } else {
        None
    }
}

/// Whether the helper a person who is not root mounts through is there: `fusermount3` or
/// `fusermount` on `path` or in /bin, /sbin and /usr/bin, where fuser looks for it too; or one
/// named by `FUSERMOUNT_PATH`, which fuser uses as it is.
fn mount_helper_found(path: Option<&std::ffi::OsStr>, named: bool) -> bool {
    let fixed = ["/bin", "/sbin", "/usr/bin"].map(PathBuf::from);
    named
        || path
            .into_iter()
            .flat_map(std::env::split_paths)
            .chain(fixed)
            .any(|dir| {
                ["fusermount3", "fusermount"]
                    .iter()
                    .any(|t| dir.join(t).is_file())
            })
}

/// A mount left behind by a run that ended without letting go of it: let go of now, lazily
/// (`-z`, as at quit). Answers whether there was one.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn unstick(
    at: &std::path::Path,
    look: impl Fn(&std::path::Path) -> std::io::Result<()>,
    mut unmount: impl FnMut(&std::path::Path) -> bool,
) -> bool {
    let stale = matches!(look(at), Err(e) if e.raw_os_error() == Some(ENOTCONN));
    stale && unmount(at)
}

/// "Transport endpoint is not connected": what a FUSE mount whose process is gone answers.
const ENOTCONN: i32 = 107;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn lazy_unmount(at: &std::path::Path) -> bool {
    ["fusermount3", "fusermount"].iter().any(|tool| {
        std::process::Command::new(tool)
            .arg("-uz")
            .arg(at)
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// Why a folder that was on could not come back when Skykeep started, kept to be said on its
/// row in Settings. A folder that failed here used to show as simply off, with nothing said,
/// and on Windows File Explorer then refused every folder not yet opened, "The cloud operation
/// is invalid" (#44, #45). It stays on in the library: the next start tries again.
static LAUNCH_PROBLEM: Mutex<[Option<String>; 2]> = Mutex::new([None, None]);

fn slot(which: Which) -> usize {
    match which {
        Which::Drive => 0,
        Which::Photos => 1,
    }
}

/// At start: each brought up if it was on. A folder that can't come up at once is tried twice
/// more, a few seconds apart, behind the start (at login the system's file manager may not be
/// ready to take a folder yet); launch never waits on those.
pub fn resume(app: &AppHandle) {
    for which in [Which::Drive, Which::Photos] {
        if !wanted(app, which) || try_up(app, which) {
            continue;
        }
        let app = app.clone();
        std::thread::spawn(move || {
            for wait in [2, 5] {
                std::thread::sleep(std::time::Duration::from_secs(wait));
                // Turned off meanwhile: never brought back up behind the switch.
                if !wanted(&app, which) || try_up(&app, which) {
                    break;
                }
            }
        });
    }
}

/// Each folder brought up by one start at a time. The start at launch takes a while on Windows
/// (registering with the shell, connecting); a second begun beside it — the switch turned on
/// in Settings meanwhile — connected to the same folder again (#45). One asked for while
/// another is on its way waits for it, and finds the folder up.
static STARTING: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];
/// How many starts of each folder are on their way: the folder reads as on meanwhile, so
/// Settings opened during the start at launch never shows its switch off (#45).
static COMING_UP: [std::sync::atomic::AtomicUsize; 2] = [
    std::sync::atomic::AtomicUsize::new(0),
    std::sync::atomic::AtomicUsize::new(0),
];

/// `start`, one at a time per folder (`STARTING`), said as on while it runs (`COMING_UP`).
fn bring_up(app: &AppHandle, which: Which, at: &std::path::Path) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    COMING_UP[slot(which)].fetch_add(1, SeqCst);
    let result = {
        let _one = STARTING[slot(which)]
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        start(app, which, at)
    };
    COMING_UP[slot(which)].fetch_sub(1, SeqCst);
    result
}

/// One try at bringing a folder up; what went wrong kept for its row, and the log.
fn try_up(app: &AppHandle, which: Which) -> bool {
    let result = bring_up(app, which, &place(app, which));
    if let Err(e) = &result {
        crate::diagnostics::note(&format!("folder {which:?} could not come up: {e}"));
    }
    LAUNCH_PROBLEM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)[slot(which)] = result.err();
    LAUNCH_PROBLEM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)[slot(which)]
    .is_none()
}

/// Files written in the iCloud Drive folder and not yet sent: from the folder while it is up,
/// from what it wrote down when it went away while it is not. With them, the deletes and renames
/// made in the folders and not yet at Apple (quince_vfs::ops), read from what they wrote down,
/// which is current whether or not a folder is up: Linux keeps them beside the files written,
/// Windows in the folder's sending place.
///
/// `on_the_way`: only those that will go, what an update waits for. On Windows a file that never
/// will (put in a Photos view, refused for good) is counted only for leaving the account.
pub fn unsent_files(data_dir: &std::path::Path, on_the_way: bool) -> usize {
    #[cfg(not(windows))]
    let _ = on_the_way;
    let journal = |name: &str| {
        let dir = data_dir.join(name);
        if !dir.exists() {
            return 0;
        }
        quince_vfs::writes::Writes::new(&dir)
            .map(|w| {
                w.load()
                    .iter()
                    .filter(|(_, p)| !quince_vfs::writes::stays_local(&p.name))
                    .count()
            })
            .unwrap_or(0)
    };
    let drive = WRITES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|w| w.waiting().files as usize);
    // The Photos folder's are counted from what it wrote down; once sending, they are in
    // Photos' upload queue as well, and counted there.
    let changes: usize = [
        "drive-writes",
        "photos-folder-writes",
        "drive-sending",
        "photos-sending",
    ]
    .iter()
    .map(|dir| quince_vfs::ops::Ops::count_in(&data_dir.join(dir)))
    .sum();
    // Windows keeps a file not yet sent in the folder itself, marked so.
    #[cfg(windows)]
    let changes = changes
        + CLOUD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|(_, at, _)| quince_vfs::unsent(at, on_the_way))
            .sum::<usize>();
    drive.unwrap_or_else(|| journal("drive-writes")) + journal("photos-folder-writes") + changes
}

/// Files made in the iCloud Drive folder under a scratch-like name ("clip.part", "notes~"),
/// which never go to Apple and are kept on this computer only: lost if the account's copy here
/// is removed, so a sign-out says so.
pub fn local_only_files(data_dir: &std::path::Path) -> usize {
    let live = WRITES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|w| w.local_only());
    live.unwrap_or_else(|| {
        let dir = data_dir.join("drive-writes");
        if !dir.exists() {
            return 0;
        }
        quince_vfs::writes::Writes::new(&dir)
            .map(|w| {
                w.load()
                    .iter()
                    .filter(|(_, p)| {
                        quince_vfs::writes::stays_local(&p.name) && p.replaces.is_none()
                    })
                    .count()
            })
            .unwrap_or(0)
    })
}

/// Every thumbnail the folders left where file managers look for them, removed — with the
/// account they pictured, on a sign-out that keeps nothing. Only Quince's own; no other app's.
pub fn forget_thumbnails(app: &AppHandle) {
    let Some(root) = thumbnail_cache(app) else {
        return;
    };
    for size in ["normal", "large", "x-large", "xx-large"] {
        for f in std::fs::read_dir(root.join(size))
            .into_iter()
            .flatten()
            .flatten()
        {
            if std::fs::read(f.path()).is_ok_and(|b| quince_media::thumbnail_is_ours(&b)) {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}

/// Both folders let go of, waiting at most `limit`: a folder whose program is stuck in it (a
/// file manager mid-read on a lost connection) is detached instead (`fusermount3 -uz`), so
/// quitting never hangs on it and nothing is left answering "Transport endpoint is not
/// connected".
pub fn release_within(limit: std::time::Duration) {
    #[cfg(target_os = "linux")]
    let places: Vec<PathBuf> = SESSIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .map(|(_, at, _)| at.clone())
        .collect();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        release();
        let _ = tx.send(());
    });
    if rx.recv_timeout(limit).is_err() {
        #[cfg(target_os = "linux")]
        for at in places {
            let _ = std::process::Command::new("fusermount3")
                .arg("-uz")
                .arg(&at)
                .status();
        }
    }
}

/// When signing out or quitting: both folders go with the session.
pub fn release() {
    stop(Which::Drive);
    stop(Which::Photos);
}

async fn set(app: AppHandle, which: Which, on: bool) -> Result<FolderStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let problem = if on {
            bring_up(&app, which, &place(&app, which)).err()
        } else {
            take_down(&app, which);
            None
        };
        let data = app.state::<Data>();
        let mut library = data.0.blocking_lock();
        let _ = library.set_state(
            which.on_key(),
            if on && problem.is_none() { "1" } else { "0" },
        );
        drop(library);
        status(&app, which, problem)
    })
    .await
    .map_err(|e| e.to_string())
}

/// The folder's place set to `chosen` (#710). Off, it is only remembered, and the folder comes
/// up there when turned on. On, it is taken down where it is and brought up at the new place;
/// one that cannot come up there goes back up where it was, with the reason. A place it can't
/// have is refused with the reason, and nothing changes. Files downloaded at the old place stay
/// there (on Windows; on Linux the downloads live in Skykeep's cache and follow the folder).
fn relocate(
    app: &AppHandle,
    which: Which,
    chosen: &std::path::Path,
) -> Result<FolderStatus, String> {
    // Windows keeps cloud folders on a local NTFS drive only (cloud::start refuses the rest too,
    // but only after the folder already left its old place).
    #[cfg(windows)]
    if let Some(why) = quince_vfs::cloud::volume_refusal(chosen) {
        return Err(why);
    }
    let at = place_in(chosen, which);
    let current = mounted(which).unwrap_or_else(|| place(app, which));
    let other = mounted(which.other()).unwrap_or_else(|| place(app, which.other()));
    let backup = {
        let data = app.state::<Data>();
        let library = data.0.blocking_lock();
        library
            .state("backup.folder")
            .ok()
            .flatten()
            .filter(|f| !f.is_empty())
            .map(PathBuf::from)
    };
    let other_name = match which.other() {
        Which::Drive => "iCloud Drive",
        Which::Photos => "iCloud Photos",
    };
    if let Some(why) = refusal(
        &at,
        &current,
        (&other, other_name),
        backup.as_deref(),
        &crate::state::state_dir(app),
    ) {
        return Err(why);
    }
    let keep = |path: &std::path::Path| {
        let data = app.state::<Data>();
        let mut library = data.0.blocking_lock();
        library
            .set_state(which.path_key(), &path.to_string_lossy())
            .map_err(|e| e.to_string())
    };
    let on = wanted(app, which) || mounted(which).is_some();
    if resolved(&at) == resolved(&current) {
        return Ok(status(app, which, None));
    }
    // Somewhere Skykeep can make the folder: asked now, not at the next start.
    let made = !at.exists();
    std::fs::create_dir_all(&at)
        .map_err(|e| format!("Skykeep can’t make a folder in {}: {e}", chosen.display()))?;
    if !on {
        if made {
            let _ = std::fs::remove_dir(&at);
        }
        keep(&at)?;
        return Ok(status(app, which, None));
    }
    take_down(app, which);
    keep(&at)?;
    let problem = match bring_up(app, which, &at) {
        Ok(()) => {
            let left = std::fs::read_dir(&current)
                .is_ok_and(|mut e| e.next().is_some())
                .then_some(current);
            LEFT.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)[slot(which)] = left;
            None
        }
        Err(e) => {
            // Back where it was, and said why.
            if made {
                let _ = std::fs::remove_dir(&at);
            }
            keep(&current)?;
            if let Err(back) = bring_up(app, which, &current) {
                crate::diagnostics::note(&format!("folder {which:?} could not come back: {back}"));
                let data = app.state::<Data>();
                let mut library = data.0.blocking_lock();
                let _ = library.set_state(which.on_key(), "0");
            }
            Some(e)
        }
    };
    Ok(status(app, which, problem))
}

/// `relocate` for a folder the person just chose in the dialog (its grant spent here).
async fn moved(app: AppHandle, which: Which, path: String) -> Result<FolderStatus, String> {
    crate::grants::take_write(&path)?;
    tauri::async_runtime::spawn_blocking(move || relocate(&app, which, std::path::Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

fn open(app: &AppHandle, which: Which) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let at = mounted(which).ok_or("That folder is off.")?;
    app.opener()
        .open_path(at.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn drive_folder_status(app: AppHandle) -> Result<FolderStatus, String> {
    tauri::async_runtime::spawn_blocking(move || status(&app, Which::Drive, None))
        .await
        .map_err(|e| e.to_string())
}

/// Turn the iCloud Drive folder on or off, remembered for the next start.
#[tauri::command]
pub async fn drive_folder_set(on: bool, app: AppHandle) -> Result<FolderStatus, String> {
    set(app, Which::Drive, on).await
}

/// The iCloud Drive folder opened in the system's file manager.
#[tauri::command]
pub async fn drive_folder_open(app: AppHandle) -> Result<(), String> {
    open(&app, Which::Drive)
}

#[tauri::command]
pub async fn photos_folder_status(app: AppHandle) -> Result<FolderStatus, String> {
    tauri::async_runtime::spawn_blocking(move || status(&app, Which::Photos, None))
        .await
        .map_err(|e| e.to_string())
}

/// Turn the iCloud Photos folder on or off, remembered for the next start.
#[tauri::command]
pub async fn photos_folder_set(on: bool, app: AppHandle) -> Result<FolderStatus, String> {
    set(app, Which::Photos, on).await
}

/// The iCloud Photos folder opened in the system's file manager.
#[tauri::command]
pub async fn photos_folder_open(app: AppHandle) -> Result<(), String> {
    open(&app, Which::Photos)
}

/// Where the iCloud Drive folder goes: a folder chosen in the dialog (#710).
#[tauri::command]
pub async fn drive_folder_move(path: String, app: AppHandle) -> Result<FolderStatus, String> {
    moved(app, Which::Drive, path).await
}

/// Where the iCloud Photos folder goes: a folder chosen in the dialog (#710).
#[tauri::command]
pub async fn photos_folder_move(path: String, app: AppHandle) -> Result<FolderStatus, String> {
    moved(app, Which::Photos, path).await
}

/// What the iCloud Drive folder keeps on this computer (Keep on This Computer): the files and
/// folders chosen, and the files inside a chosen folder. `None` while the folder is off —
/// there is nothing to keep downloaded without it.
#[tauri::command]
pub fn drive_kept() -> Option<Vec<String>> {
    #[cfg(target_os = "linux")]
    {
        KEEPER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(quince_vfs::fuse::Keeper::kept)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// A file or folder kept on this computer — fetched whole behind, never trimmed — or let go
/// of, as Finder's Keep Downloaded. Answers what is kept now.
#[tauri::command]
pub fn drive_keep(drivewsid: String, on: bool) -> Result<Vec<String>, String> {
    #[cfg(target_os = "linux")]
    {
        let keeper = KEEPER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .ok_or("Turn on the Drive folder in Settings to keep files on this computer.")?;
        keeper.set(&drivewsid, on);
        Ok(keeper.kept())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (drivewsid, on);
        Err("Keeping files on this computer needs the iCloud Drive folder.".into())
    }
}

#[cfg(test)]
mod stale_tests {
    use super::*;

    /// A dead mount is let go of before a new one is made over it; a folder that answers, or
    /// is not there, is left as it is.
    #[test]
    fn a_mount_left_by_a_killed_run_is_let_go_of() {
        let at = std::path::Path::new("/somewhere/iCloud Drive");
        let dead = |_: &std::path::Path| Err(std::io::Error::from_raw_os_error(ENOTCONN));
        let mut asked = Vec::new();
        assert!(unstick(at, dead, |p| {
            asked.push(p.to_path_buf());
            true
        }));
        assert_eq!(asked, [at]);

        let fine = |_: &std::path::Path| Ok(());
        let missing = |_: &std::path::Path| Err(std::io::ErrorKind::NotFound.into());
        for look in [
            &fine as &dyn Fn(&std::path::Path) -> std::io::Result<()>,
            &missing,
        ] {
            assert!(!unstick(at, look, |_| panic!("nothing to let go of")));
        }
    }
}

#[cfg(test)]
mod sandbox_tests {
    use super::*;
    use std::ffi::OsStr;

    /// The Flatpak and Skykeep's own Snap leave the folders out; another snap's name in the
    /// environment (Skykeep started from inside one) does not.
    #[test]
    fn the_flatpak_and_the_snap_leave_the_folders_out() {
        let id = Some(OsStr::new("io.github.yashwanthkamireddi.Skykeep"));
        assert_eq!(sandbox_from(id, None), Some("Flatpak"));
        assert_eq!(
            sandbox_from(None, Some(OsStr::new("skykeep"))),
            Some("Snap")
        );
        assert_eq!(sandbox_from(None, Some(OsStr::new("code"))), None);
        assert_eq!(sandbox_from(None, None), None);
    }

    /// fusermount3 found on PATH, or named outright; an empty PATH with nothing in the fixed
    /// places is told apart (checked against a PATH of a folder with nothing in it).
    #[test]
    fn the_mount_helper_is_looked_for_on_path() {
        let dir = std::env::temp_dir().join(format!("sk-fusermount-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let tools = dir.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::write(tools.join("fusermount3"), "").unwrap();
        assert!(mount_helper_found(Some(tools.as_os_str()), false));
        assert!(mount_helper_found(Some(empty.as_os_str()), true));
        // Only where no system folder has one either: the build machine may have fuse3.
        let in_system = ["/bin", "/sbin", "/usr/bin"].iter().any(|d| {
            ["fusermount3", "fusermount"]
                .iter()
                .any(|t| std::path::Path::new(d).join(t).is_file())
        });
        assert_eq!(
            mount_helper_found(Some(empty.as_os_str()), false),
            in_system
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;

    /// A chosen folder gets the folder's own name inside it, unless it is already named so.
    #[test]
    fn a_chosen_folder_holds_one_of_its_own_name() {
        let d = std::path::Path::new("/mnt/big");
        assert_eq!(place_in(d, Which::Drive), d.join("iCloud Drive"));
        assert_eq!(place_in(d, Which::Photos), d.join("iCloud Photos"));
        let named = d.join("icloud drive");
        assert_eq!(place_in(&named, Which::Drive), named);
    }

    /// Where a folder may go (#710): never inside the other synced folder, the backup, Skykeep's
    /// data or itself, nor over someone's files; an empty folder, a new one, or where it already
    /// is, may.
    #[test]
    fn a_folder_goes_only_where_nothing_is_hidden_or_synced_twice() {
        let root = tempfile::tempdir().unwrap();
        let r = root.path();
        let current = r.join("home/iCloud Drive");
        let photos = r.join("home/iCloud Photos");
        let backup = r.join("backup");
        let data = r.join("data");
        for d in [&current, &photos, &backup, &data, &r.join("empty")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::create_dir_all(r.join("full")).unwrap();
        std::fs::write(r.join("full/note.txt"), b"theirs").unwrap();
        std::fs::write(r.join("plain"), b"a file").unwrap();
        let check = |at: &std::path::Path| {
            refusal(
                at,
                &current,
                (&photos, "iCloud Photos"),
                Some(&backup),
                &data,
            )
        };
        // Allowed: an empty folder, one not made yet, where it is now (with its own files).
        assert_eq!(check(&r.join("empty")), None);
        assert_eq!(check(&r.join("disk/iCloud Drive")), None);
        std::fs::write(current.join("mine.txt"), b"ours").unwrap();
        assert_eq!(check(&current), None);
        assert_eq!(check(&r.join("home/../home/iCloud Drive")), None);
        // Refused.
        for at in [
            photos.join("iCloud Drive"),
            r.join("home/iCloud Photos"),
            backup.join("iCloud Drive"),
            r.to_path_buf(),
            data.join("iCloud Drive"),
            current.join("inner"),
            r.join("full"),
            r.join("plain"),
            std::path::PathBuf::from("relative/iCloud Drive"),
        ] {
            assert!(check(&at).is_some(), "{} was allowed", at.display());
        }
        // A link to the other folder is the other folder.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&photos, r.join("link")).unwrap();
            assert!(check(&r.join("link/iCloud Drive")).is_some());
        }
        // No backup set: only the rest is checked.
        assert_eq!(
            refusal(
                &r.join("empty"),
                &current,
                (&photos, "iCloud Photos"),
                None,
                &data
            ),
            None
        );
    }
}
