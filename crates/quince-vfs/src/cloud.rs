//! iCloud Drive in Windows File Explorer, through the Cloud Files API — the system OneDrive is
//! built on. Every file and folder is a placeholder made from the library, with no network; a
//! file's bytes come from Apple the first time something opens it, and from then on it is a
//! plain NTFS file at full speed. No driver of ours, nothing in the kernel, nothing to install.
//!
//! How it is kept from the bugs other clients shipped (docs/windows-drive.md):
//! - Windows' callbacks only copy what they are told and hand the work to the runtime; nothing
//!   is ever waited on inside one (a callback that blocked deadlocked Nextcloud, PR #2778).
//! - Each request is answered exactly once, whole: every byte asked for in pieces Windows
//!   accepts (`transfer::pieces`), or one failure for the whole range. A request said to be
//!   done before its last byte left a small file waiting for good (Nextcloud #10845).
//! - A long fetch from Apple reports progress, which keeps Windows' 60 s limit from cutting it.
//! - A folder's placeholders are made one per call: batches of them came back "done" and then
//!   would not open (ERROR_CLOUD_FILE_METADATA_CORRUPT, Microsoft Q&A 6057324).
//! - Names Windows can't hold are shown as their look-alikes (`named_on`), never dropped.
//! - Every callback is caught: a panic fails its request rather than taking Explorer's request,
//!   and Skykeep, down with it (Nextcloud #8608).
//! - Population is FULL (never PARTIAL, which Microsoft says is not supported), and a folder
//!   already listed is brought up to date when the library changes, never left stale (#10871).

use crate::ops::{self, Change, Done, Op, Ops};
use crate::vacated::{same_place, stamp, Left, Vacated};
use crate::{
    named_on, served_size_differs, transfer, Arriving, Landing, Names, Remote, Store, CHUNK, ROOT,
};
use quince_core::drive::DriveItem;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    ERROR_CLOUD_FILE_REQUEST_CANCELED, NTSTATUS, STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE,
    STATUS_CLOUD_FILE_UNSUCCESSFUL, STATUS_SUCCESS,
};
use windows::Win32::Storage::CloudFilters::*;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_BASIC_INFO,
};

/// What Explorer's folder is made from and fetched with, and where its requests are answered.
pub struct Provider {
    pub remote: Arc<dyn Remote>,
    pub store: Arc<dyn Store>,
    /// The app's async runtime: every request is answered there, never on Windows' thread.
    pub rt: tokio::runtime::Handle,
    /// Where a file saved here is copied before it is sent (never inside the folder itself).
    pub staging: PathBuf,
    /// Each folder Explorer has listed, by Apple's id: where it is, so a change at Apple is
    /// brought to it (`CloudFolder::refresh`).
    listed: Arc<std::sync::Mutex<HashMap<String, PathBuf>>>,
    /// Only adding and deleting (iCloud Photos): a photo has no name or folder of its own to
    /// change, so renames are declined and an added photo is never taken for a replacement of
    /// one with the same name (iPhones reuse IMG_ numbers).
    add_only: bool,
    /// What each listed folder last showed, as a fingerprint: a folder whose items at Apple are
    /// the same is not looked at again, so one new photo touches its month and nothing else.
    shown: std::sync::Mutex<HashMap<String, u64>>,
    /// Cleared just before the folder disconnects (Skykeep quitting, or restarting for an
    /// update): an answer still on its way then is for a connection that is gone.
    connected: Arc<std::sync::atomic::AtomicBool>,
    /// What each path a placeholder was just deleted or renamed away from stood for, so a save
    /// that replaces the file goes into the same Apple file (crate::vacated, #265). Filled by
    /// the delete and rename notices, taken from by the watcher sending changes (cloud_local).
    vacated: Arc<Vacated>,
    /// Deletes and renames made here not yet at Apple, written down in `staging` (crate::ops):
    /// tried until Apple has them, after a restart too, never forgotten after so many tries.
    ops: Arc<Ops>,
}

impl Provider {
    /// Only adding and deleting, as iCloud Photos is.
    #[must_use]
    pub fn add_only(mut self) -> Provider {
        self.add_only = true;
        self
    }

    pub fn new(
        remote: Arc<dyn Remote>,
        store: Arc<dyn Store>,
        rt: tokio::runtime::Handle,
        staging: PathBuf,
    ) -> Provider {
        Provider {
            remote,
            store,
            rt,
            listed: Arc::default(),
            add_only: false,
            shown: std::sync::Mutex::default(),
            connected: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            vacated: Arc::default(),
            ops: Arc::new(Ops::open(&staging)),
            staging,
        }
    }

    /// A folder renamed or moved: it and every folder in it are known where they are now, and
    /// each is looked at again at its next change. Kept at the old place, nothing Apple added to
    /// a renamed folder appeared in it until Skykeep started again.
    fn folder_moved(&self, folder: &str, from: Option<&Path>, to: &Path) {
        let moved = {
            let mut listed = self
                .listed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // As it was listed, and as Windows says it was: the two may be spelled differently.
            let listed_at = listed.get(folder).cloned();
            let mut moved = Vec::new();
            for old in listed_at.as_deref().into_iter().chain(from) {
                moved.extend(rehome(&mut listed, old, to));
            }
            moved
        };
        let mut shown = self
            .shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for id in moved {
            shown.remove(&id);
        }
    }
}

/// Every folder known at `from` or inside it, put at the same place under `to`; which they were.
fn rehome(listed: &mut HashMap<String, PathBuf>, from: &Path, to: &Path) -> Vec<String> {
    if from == to {
        return Vec::new();
    }
    let mut moved = Vec::new();
    for (id, path) in listed.iter_mut() {
        if let Ok(rest) = path.strip_prefix(from) {
            *path = if rest.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(rest)
            };
            moved.push(id.clone());
        }
    }
    moved
}

/// The folder, connected: its requests come in until it is dropped.
pub struct CloudFolder {
    key: CF_CONNECTION_KEY,
    provider: *const Provider,
    pub root: PathBuf,
    /// Registered with the shell (in Explorer's navigation pane), or as the bare filter.
    pub shell: bool,
    /// The watcher sending what changes here, and how to stop it.
    watcher: Option<std::thread::JoinHandle<()>>,
    /// The guard keeping room on the disk (crate::room), stopped with the watcher.
    room: Option<std::thread::JoinHandle<()>>,
    /// All of it kept on this PC (crate::cloud_keep), and what brings it down.
    keep_all: Arc<std::sync::atomic::AtomicBool>,
    keeping: Arc<crate::keeping::Runner>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

// SAFETY: the connection key is a plain handle Windows hands out for any thread to use, and the
// provider behind the pointer is Send + Sync, owned here until the drop disconnects.
unsafe impl Send for CloudFolder {}
// SAFETY: as for Send: nothing in it is touched through `&self` but atomics and handles that
// Windows and the provider allow from any thread.
unsafe impl Sync for CloudFolder {}

impl Drop for CloudFolder {
    fn drop(&mut self) {
        // The watcher first: told to stop, and woken from its wait for changes.
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.keep_all
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.keeping.stop();
        if let Some(watcher) = self.watcher.take() {
            use std::os::windows::io::AsRawHandle;
            // SAFETY: the thread's own handle, alive until joined.
            unsafe {
                let _ = windows::Win32::System::IO::CancelSynchronousIo(
                    windows::Win32::Foundation::HANDLE(watcher.as_raw_handle()),
                );
            }
            let _ = watcher.join();
        }
        if let Some(room) = self.room.take() {
            // Woken from its wait, to see `stop`.
            room.thread().unpark();
            let _ = room.join();
        }
        // SAFETY: the key is this folder's; once disconnected no callback holds the provider.
        unsafe {
            // Said first, so an answer still on its way knows its connection is going.
            (*self.provider)
                .connected
                .store(false, std::sync::atomic::Ordering::SeqCst);
            let _ = CfDisconnectSyncRoot(self.key);
            drop(Box::from_raw(self.provider.cast_mut()));
        }
    }
}

impl CloudFolder {
    /// All of the folder kept on this PC, or back to files coming down as they are opened (the
    /// ones here stay until the disk needs the room).
    pub fn keep_all(&self, on: bool) {
        self.keep_all.store(on, std::sync::atomic::Ordering::SeqCst);
        if let Some(all) = self.all_here() {
            self.keeping.ask(move |runner| runner.pass(&all));
        }
    }

    #[must_use]
    pub fn keeps_all(&self) -> bool {
        self.keep_all.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// How far keeping has come.
    #[must_use]
    pub fn progress(&self) -> crate::keeping::Progress {
        self.keeping.progress()
    }

    /// What is kept looked over again: something changed at Apple.
    pub fn settle(&self) {
        if let Some(all) = self.all_here() {
            self.keeping.look_again(move |runner| runner.pass(&all));
        }
    }

    /// All of the folder, for a pass of keeping; `None` while it is not kept.
    fn all_here(&self) -> Option<crate::cloud_keep::AllHere> {
        if !self.keeps_all() {
            return None;
        }
        // SAFETY: the provider lives as long as this folder; what is taken from it is its own.
        let filler = Filler::of(unsafe { &*self.provider });
        Some(crate::cloud_keep::AllHere {
            filler,
            root: self.root.clone(),
            on: Arc::clone(&self.keep_all),
        })
    }

    /// Every folder Explorer has listed brought up to date: for a tree made of views (Photos'
    /// years, months and albums), where one change at Apple can touch any of them.
    pub fn refresh_all(&self) {
        // SAFETY: the provider lives as long as this folder.
        let provider = unsafe { &*self.provider };
        let listed: Vec<String> = provider
            .listed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keys()
            .cloned()
            .collect();
        for folder in listed {
            self.refresh(&folder);
        }
    }

    /// A folder Apple changed, brought up to date here if Explorer has listed it (one never
    /// listed is made fresh when it is first opened): what is new appears, what changed at
    /// Apple is updated and its old bytes let go, what was renamed is renamed, and what is gone
    /// from Apple goes from here. A file changed here too is never touched: it goes to Apple as
    /// a conflicted copy (cloud_local). Nothing is ever sent to Apple as a delete for being
    /// missing here (Nextcloud #3444), and a folder once listed is never left stale (#10871).
    pub fn refresh(&self, folder: &str) {
        // SAFETY: the provider lives as long as this folder.
        let provider = unsafe { &*self.provider };
        let Some(dir) = provider
            .listed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(folder)
            .cloned()
        else {
            return;
        };
        // Only ever the folder it is: another one at its old place (this one renamed, a new one
        // made under the name) would be filled with its items and emptied of its own.
        if folder != ROOT && identity_of(&dir).is_none_or(|i| i.drivewsid != folder) {
            crate::note_about("a folder is not where it was", &dir.display().to_string());
            return;
        }
        let Some(items) = provider.store.children(folder) else {
            return;
        };
        // A listing a moment behind this computer's own saves (#593) shows them as they made
        // them: a file just saved here is never renewed back to the version before that save,
        // which the next save, made over it, would find refused and send beside it as a
        // conflicted copy.
        let wrote = &provider.vacated.written;
        let items: Vec<DriveItem> = items
            .into_iter()
            .map(|i| wrote.newer(&i).unwrap_or(i))
            .collect();
        let print = fingerprint(&items);
        let mut shown = provider
            .shown
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if shown.get(folder) == Some(&print) {
            return;
        }
        shown.insert(folder.to_string(), print);
        drop(shown);
        // Something left as it was (a file open in Word, held by an antivirus, still settling):
        // the same listing brings it up to date next time, rather than reading as shown.
        let mut left = false;
        let mut here: HashMap<String, PathBuf> = HashMap::new();
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if let Some(item) = identity_of(&entry.path()) {
                here.insert(item.drivewsid, entry.path());
            }
        }
        let in_sync =
            |p: &Path| placeholder_state(p).is_some_and(|(s, _)| s == CF_IN_SYNC_STATE_IN_SYNC);
        let named = named_on(&items, Names::Windows);
        let at_apple: std::collections::HashSet<&str> =
            named.iter().map(|(_, i)| i.drivewsid.as_str()).collect();
        for (name, item) in &named {
            let want = dir.join(name);
            // Just deleted or renamed away here, its Apple side waiting for the save it may be
            // part of to settle, or for Apple to take it (crate::ops): neither brought back nor
            // renamed back meanwhile, which would undo a delete or take the name a save is about
            // to put its new file at.
            let settling = provider
                .vacated
                .holds(&item.drivewsid, std::time::Instant::now())
                || provider.ops.holds(&item.drivewsid);
            match here.get(&item.drivewsid) {
                None if !want.exists() && !settling => {
                    let size = u64::try_from(item.size.unwrap_or(0)).unwrap_or(0);
                    let made = Placeholder::of(name, item, size);
                    let mut one = [made.info()];
                    // SAFETY: the name and identity are alive for the call.
                    let created = unsafe {
                        CfCreatePlaceholders(&long_path(&dir), &mut one, CF_CREATE_FLAG_NONE, None)
                    };
                    if let Err(e) = created {
                        left = true;
                        crate::note_about(
                            &format!("an item could not be added to a folder: {e}"),
                            &format!("{name} in {}", dir.display()),
                        );
                    }
                }
                None => left |= settling,
                Some(path) if in_sync(path) => {
                    let mut path = path.clone();
                    if path != want
                        && !want.exists()
                        && !settling
                        && std::fs::rename(&path, &want).is_ok()
                    {
                        if item.is_container() {
                            provider.folder_moved(&item.drivewsid, Some(&path), &want);
                        }
                        path = want;
                    }
                    let known = identity_of(&path);
                    if known.is_some_and(|k| k.etag != item.etag || k.size != item.size) {
                        if let Err(e) = renew(&path, item) {
                            // Open in a program now: brought up to date the next time round.
                            left = true;
                            crate::note_about(
                                &format!("an item not yet updated: {e}"),
                                &path.display().to_string(),
                            );
                        }
                    }
                }
                Some(_) => {}
            }
        }
        for (id, path) in &here {
            // Gone from Apple (deleted, or moved to a folder of its own here): gone from here,
            // unless it holds a change of ours not yet sent, or this computer sent it a moment
            // ago and the listing is behind (#593).
            if !at_apple.contains(id.as_str()) && in_sync(path) && !wrote.just_sent(id) {
                if !path.is_dir() {
                    left |= std::fs::remove_file(path).is_err();
                } else if all_in_sync(path) {
                    left |= std::fs::remove_dir_all(path).is_err();
                } else {
                    // A folder's own in-sync mark says nothing of what is in it: a file made in
                    // it and not sent yet is a plain file that exists nowhere else. The folder
                    // stays, with everything in it, rather than take that file with it.
                    crate::note_about(
                        "a folder deleted at Apple was kept here: it holds files not sent yet",
                        &path.display().to_string(),
                    );
                }
            }
        }
        if left {
            provider
                .shown
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(folder);
        }
    }
}

/// Fills a folder no program has opened yet, as `fetch_placeholders` does when one is: Windows
/// asks for a folder's items for other programs only, never for a look by Skykeep itself, which
/// is told the folder is empty. Its own handles on what it needs, so a pass of keeping may
/// outlive the folder it runs for.
pub(crate) struct Filler {
    remote: Arc<dyn Remote>,
    store: Arc<dyn Store>,
    rt: tokio::runtime::Handle,
    listed: Arc<std::sync::Mutex<HashMap<String, PathBuf>>>,
    vacated: Arc<Vacated>,
    ops: Arc<Ops>,
}

impl Filler {
    fn of(provider: &Provider) -> Self {
        Self {
            remote: Arc::clone(&provider.remote),
            store: Arc::clone(&provider.store),
            rt: provider.rt.clone(),
            listed: Arc::clone(&provider.listed),
            vacated: Arc::clone(&provider.vacated),
            ops: Arc::clone(&provider.ops),
        }
    }

    /// Whether `dir` is Apple's folder and has not been filled, by this or by a program opening
    /// it, since Skykeep started.
    pub(crate) fn unfilled(&self, dir: &Path) -> bool {
        identity_of(dir).is_some_and(|item| {
            !self
                .listed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .contains_key(&item.drivewsid)
        })
    }

    /// The items of the folder at `dir` that are not in it yet put there, and the folder then
    /// held whole, so Windows never asks for it again. Called off the runtime's threads.
    ///
    /// # Errors
    /// When what is in it is not known (no answer from Apple, an item Windows refused): it is
    /// left for Windows to ask for, and to be tried again.
    pub(crate) fn fill(&self, dir: &Path, root: bool) -> Result<(), String> {
        let id = if root {
            ROOT.to_string()
        } else {
            identity_of(dir)
                .ok_or("a folder that is not Apple's")?
                .drivewsid
        };
        let items = match self.store.children(&id) {
            Some(items) => items,
            None => self
                .rt
                .block_on(async { tokio::time::timeout(LIST_WAIT, self.remote.list(&id)).await })
                .map_err(|_| "Apple did not answer in time".to_string())??,
        };
        let now = std::time::Instant::now();
        let missing: Vec<Placeholder> = named_on(&items, Names::Windows)
            .into_iter()
            // Deleted or renamed away here and not yet at Apple: never brought back.
            .filter(|(_, i)| {
                !self.ops.holds(&i.drivewsid) && !self.vacated.holds(&i.drivewsid, now)
            })
            .filter(|(name, _)| std::fs::symlink_metadata(dir.join(name)).is_err())
            .map(|(name, item)| {
                let size = self
                    .rt
                    .block_on(placeholder_size(self.remote.as_ref(), &item));
                Placeholder::of(&name, &item, size)
            })
            .collect();
        for chunk in missing.chunks(256) {
            let mut infos: Vec<_> = chunk.iter().map(Placeholder::info).collect();
            // SAFETY: the names and identities are alive for the call.
            unsafe { CfCreatePlaceholders(&long_path(dir), &mut infos, CF_CREATE_FLAG_NONE, None) }
                .map_err(|e| format!("a folder's items could not be put in it: {e}"))?;
        }
        self.listed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, dir.to_path_buf());
        // The folder itself is no placeholder: a program opening it first still asks, and is
        // answered with what is there already.
        if !root {
            if let Err(e) = disable_population(dir) {
                // Asked for again when a program opens it, and answered with what is there.
                crate::note_about(
                    &format!("a filled folder could not be marked whole: {e}"),
                    &dir.display().to_string(),
                );
            }
        }
        Ok(())
    }
}

/// Whether everything inside `dir`, all the way down, is a placeholder in sync with Apple: only
/// then is nothing lost by deleting it. A file or folder that can't be read counts as not.
fn all_in_sync(dir: &Path) -> bool {
    let Ok(mut entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.all(|entry| {
        let Ok(entry) = entry else {
            return false;
        };
        let path = entry.path();
        let synced = placeholder_state(&path).is_some_and(|(s, _)| s == CF_IN_SYNC_STATE_IN_SYNC);
        synced && (!entry.file_type().is_ok_and(|t| t.is_dir()) || all_in_sync(&path))
    })
}

/// What a folder's items are, in one number: their ids, names, sizes and versions.
fn fingerprint(items: &[DriveItem]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for i in items {
        (&i.drivewsid, &i.name, &i.extension, i.size, &i.etag).hash(&mut h);
    }
    h.finish()
}

/// A placeholder made to stand for `item`'s new version at Apple: its size and dates, its
/// identity, and its old bytes let go so the next open fetches the new ones. Opened alone (no
/// sharing): a file open in a program is left until it is closed, never changed under it.
fn renew(path: &Path, item: &DriveItem) -> windows::core::Result<()> {
    renew_unless_changed(path, item, || true).map(|_| ())
}

/// `renew`, only if `still()` holds once the file is held alone (nothing else can write it then,
/// so the answer can't go stale before the update). `Ok(false)`: it didn't, nothing was changed.
pub(crate) fn renew_unless_changed(
    path: &Path,
    item: &DriveItem,
    still: impl FnOnce() -> bool,
) -> windows::core::Result<bool> {
    use windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS;
    use windows::Win32::Storage::FileSystem::*;
    // SAFETY: a path string alive for the call.
    let handle = Handle(unsafe {
        CreateFileW(
            &long_path(path),
            (FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES).0 | GENERIC_ACCESS_RIGHTS(0x4000_0000).0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }?);
    if !still() {
        return Ok(false);
    }
    let size = u64::try_from(item.size.unwrap_or(0)).unwrap_or(0);
    let made = Placeholder::of("", item, size);
    let flags = if item.is_container() {
        CF_UPDATE_FLAG_MARK_IN_SYNC
    } else {
        CF_UPDATE_FLAG_MARK_IN_SYNC | CF_UPDATE_FLAG_DEHYDRATE
    };
    // SAFETY: the metadata and identity are alive for the call.
    unsafe {
        CfUpdatePlaceholder(
            handle.0,
            Some(&made.meta),
            Some(made.identity.as_ptr().cast()),
            made.identity.len() as u32,
            None,
            flags,
            None,
            None,
        )
    }
    .map(|_| true)
}

/// File Explorer's thumbnails in the folder registered `id` drawn by the COM class `clsid`, the
/// DLL at `dll` (crates/quince-thumbs): the class registered for this user, and named in the
/// folder's own key, where Explorer looks for it (the shell keeps that key machine-wide; it
/// has no per-user copy). Only for a folder registered by path, outside an MSIX package; a
/// package declares the same in its manifest.
pub fn add_thumbnails(id: &str, clsid: &str, dll: &Path) -> Result<(), String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    // Hosted by Windows' own DLL surrogate (dllhost), as the shell asks a cloud folder's
    // thumbnail provider to be, never loaded into Explorer: an AppID that says DllSurrogate,
    // and the class pointing at it. Nextcloud registers its provider the same way, per user.
    let app_id = format!(r"Software\Classes\AppID\{{{clsid}}}");
    reg_set(HKEY_CURRENT_USER, &app_id, None, "Skykeep thumbnails")?;
    reg_set(HKEY_CURRENT_USER, &app_id, Some("DllSurrogate"), "")?;
    let class = format!(r"Software\Classes\CLSID\{{{clsid}}}");
    reg_set(HKEY_CURRENT_USER, &class, None, "Skykeep thumbnails")?;
    reg_set(
        HKEY_CURRENT_USER,
        &class,
        Some("AppID"),
        &format!("{{{clsid}}}"),
    )?;
    let server = format!(r"{class}\InprocServer32");
    reg_set(HKEY_CURRENT_USER, &server, None, &dll.display().to_string())?;
    reg_set(
        HKEY_CURRENT_USER,
        &server,
        Some("ThreadingModel"),
        "Apartment",
    )?;
    reg_set(
        HKEY_LOCAL_MACHINE,
        &format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager\{id}"),
        Some("ThumbnailProvider"),
        &format!("{{{clsid}}}"),
    )
}

/// The thumbnail class's own registration let go (its naming in a folder's key goes with the
/// folder, when it is unregistered).
pub fn remove_thumbnails(clsid: &str) {
    use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
    for key in [
        format!(r"Software\Classes\CLSID\{{{clsid}}}"),
        format!(r"Software\Classes\AppID\{{{clsid}}}"),
    ] {
        // SAFETY: a predefined key and a path string alive for the call.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
    }
}

fn reg_set(
    root: windows::Win32::System::Registry::HKEY,
    key: &str,
    name: Option<&str>,
    value: &str,
) -> Result<(), String> {
    use windows::Win32::System::Registry::*;
    let mut opened = HKEY::default();
    // SAFETY: a predefined root and strings alive for the calls; the key is closed below.
    unsafe {
        RegCreateKeyExW(
            root,
            &HSTRING::from(key),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut opened,
            None,
        )
        .ok()
        .map_err(|e| format!("{key}: {e}"))?;
        let name = name.map(HSTRING::from);
        let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
        let wide: Vec<u8> = value
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let set = RegSetValueExW(opened, name, None, REG_SZ, Some(&wide));
        let _ = RegCloseKey(opened);
        set.ok().map_err(|e| format!("{key}: {e}"))
    }
}

/// How Explorer shows the folder: its name in the navigation pane, its icon, and the id it is
/// registered under (`Skykeep!<user's SID>!<account>`, at most 174 characters).
pub struct Shown<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// `C:\path\skykeep.exe,0`
    pub icon: &'a str,
}

/// Register `root` as a cloud folder (Explorer's navigation pane through the shell's own
/// registration, or the bare filter where that is refused) and connect to it.
pub fn start(root: &Path, shown: &Shown, provider: Provider) -> Result<CloudFolder, String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    if let Some(why) = volume_refusal(root) {
        return Err(why);
    }
    // Tried twice: the shell's registry of cloud folders can refuse one made the moment after
    // another (Element not found, seen registering iCloud Photos right after iCloud Drive).
    let shell = match register_with_shell(root, shown).or_else(|_| {
        std::thread::sleep(std::time::Duration::from_millis(800));
        register_with_shell(root, shown)
    }) {
        Ok(()) => true,
        Err(e) => {
            // Refused by the shell (an unpackaged copy, where Windows wants package identity):
            // the folder still works, without its entry in the navigation pane. The shell route
            // is tried again every start.
            crate::note(&format!(
                "Explorer registration: {e}; registering the folder alone"
            ));
            register_bare(root, shown)?;
            false
        }
    };
    let (remote, staging, rt, vacated, journal) = (
        Arc::clone(&provider.remote),
        provider.staging.clone(),
        provider.rt.clone(),
        Arc::clone(&provider.vacated),
        Arc::clone(&provider.ops),
    );
    provider
        .listed
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(ROOT.to_string(), root.to_path_buf());
    let listed = Arc::clone(&provider.listed);
    let looked_in = Arc::clone(&provider.listed);
    let mut folder = connect(root, provider)?;
    // The folders Explorer listed in an earlier run, known again: Windows never asks for a
    // folder it has whole, so without this every folder opened before a restart was never
    // brought up to date again — a note changed on the Mac never reached it here. Found behind
    // the start, so the folder is up at once (#45).
    let walked = root.to_path_buf();
    let _ = std::thread::Builder::new()
        .name("quince:cloud-known".into())
        .spawn(move || {
            let found = listed_before(&walked);
            listed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend(found);
        });
    folder.shell = shell;
    // Deletes and renames made before Skykeep last stopped and not yet at Apple: each taken up
    // where it was, in the order made (crate::ops).
    for (id, op) in journal.pending() {
        let (remote, ops, vacated) = (
            Arc::clone(&remote),
            Arc::clone(&journal),
            Arc::clone(&vacated),
        );
        let item = op.change.item().drivewsid.clone();
        if op.change.is_delete() {
            rt.spawn(
                async move { delete_at_apple(remote.as_ref(), &ops, &vacated, id, false).await },
            );
        } else {
            rt.spawn(
                async move { renamed(remote.as_ref(), &ops, &vacated, (id, item), false).await },
            );
        }
    }
    // What changed here while Skykeep was closed, then what changes from now on.
    // SAFETY: the provider lives as long as the folder.
    let add_only = unsafe { (*folder.provider).add_only };
    folder.watcher = crate::cloud_local::watch(
        root.to_path_buf(),
        remote,
        staging,
        rt,
        Arc::clone(&folder.stop),
        add_only,
        vacated,
    );
    // Files brought down here given back when the disk runs low, from the folders Windows has
    // listed only (crate::room).
    let keep_all = Arc::clone(&folder.keep_all);
    folder.room = crate::room::guard(
        root.to_path_buf(),
        move || {
            if keep_all.load(std::sync::atomic::Ordering::SeqCst) {
                return Vec::new();
            }
            looked_in
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .values()
                .cloned()
                .collect()
        },
        Arc::clone(&folder.stop),
    );
    Ok(folder)
}

/// Why `root` cannot be a cloud folder, or None when it can: Windows keeps cloud folders on a
/// local NTFS drive only, as OneDrive's must be. Elsewhere (a USB stick in exFAT, a network
/// share) the registration failed with an error that named nothing a person could act on.
/// None too when the volume cannot be asked: the registration says what is wrong then.
pub fn volume_refusal(root: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetVolumeInformationW, GetVolumePathNameW,
    };
    // WinBase.h; its windows-crate home (System_WindowsProgramming) is not otherwise needed.
    const DRIVE_REMOTE: u32 = 4;
    let shown = root.display();
    let mut volume = [0u16; 1024];
    // SAFETY: the path is a valid wide string; the buffer's length is passed with it.
    unsafe { GetVolumePathNameW(&HSTRING::from(root.as_os_str()), &mut volume) }.ok()?;
    let at = PCWSTR(volume.as_ptr());
    // SAFETY: `volume` was just filled with a nul-terminated root path.
    if unsafe { GetDriveTypeW(at) } == DRIVE_REMOTE {
        return Some(format!(
            "{shown} is on a network drive. Windows keeps iCloud Drive in File Explorer on a drive of this PC: choose a folder on one (like C:)."
        ));
    }
    let mut kind = [0u16; 64];
    // SAFETY: as above; only the file system's name is asked for.
    unsafe { GetVolumeInformationW(at, None, None, None, None, Some(&mut kind)) }.ok()?;
    let kind =
        String::from_utf16_lossy(&kind[..kind.iter().position(|&c| c == 0).unwrap_or(kind.len())]);
    (!kind.eq_ignore_ascii_case("NTFS")).then(|| {
        format!(
            "{shown} is on a {kind} drive. Windows keeps iCloud Drive in File Explorer on an NTFS drive only: choose a folder on one (like C:)."
        )
    })
}

/// The shell's registration: the folder in Explorer's navigation pane, with its name and icon,
/// "Free up space" and "Always keep on this device" on every file.
fn register_with_shell(root: &Path, shown: &Shown) -> Result<(), String> {
    use windows::Storage::Provider::*;
    use windows::Storage::StorageFolder;
    let e = |e: windows::core::Error| e.to_string();
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(root.as_os_str()))
        .and_then(|op| op.join())
        .map_err(e)?;
    let info = StorageProviderSyncRootInfo::new().map_err(e)?;
    info.SetId(&HSTRING::from(shown.id)).map_err(e)?;
    info.SetPath(&folder).map_err(e)?;
    info.SetDisplayNameResource(&HSTRING::from(shown.name))
        .map_err(e)?;
    info.SetIconResource(&HSTRING::from(shown.icon))
        .map_err(e)?;
    info.SetHydrationPolicy(StorageProviderHydrationPolicy::Full)
        .map_err(e)?;
    info.SetHydrationPolicyModifier(StorageProviderHydrationPolicyModifier::None)
        .map_err(e)?;
    info.SetPopulationPolicy(StorageProviderPopulationPolicy::Full)
        .map_err(e)?;
    info.SetInSyncPolicy(
        StorageProviderInSyncPolicy::FileCreationTime
            | StorageProviderInSyncPolicy::DirectoryCreationTime,
    )
    .map_err(e)?;
    info.SetHardlinkPolicy(StorageProviderHardlinkPolicy::None)
        .map_err(e)?;
    info.SetShowSiblingsAsGroup(false).map_err(e)?;
    info.SetVersion(&HSTRING::from(env!("CARGO_PKG_VERSION")))
        .map_err(e)?;
    StorageProviderSyncRootManager::Register(&info).map_err(e)
}

/// The filter alone: the folder's files download on open, but it has no navigation-pane entry.
fn register_bare(root: &Path, shown: &Shown) -> Result<(), String> {
    let name = HSTRING::from(shown.name);
    let version = HSTRING::from(env!("CARGO_PKG_VERSION"));
    let identity = shown.id.as_bytes();
    let registration = CF_SYNC_REGISTRATION {
        StructSize: size_of::<CF_SYNC_REGISTRATION>() as u32,
        ProviderName: PCWSTR(name.as_ptr()),
        ProviderVersion: PCWSTR(version.as_ptr()),
        SyncRootIdentity: identity.as_ptr().cast(),
        SyncRootIdentityLength: identity.len() as u32,
        ..Default::default()
    };
    let policies = CF_SYNC_POLICIES {
        StructSize: size_of::<CF_SYNC_POLICIES>() as u32,
        Hydration: CF_HYDRATION_POLICY {
            Primary: CF_HYDRATION_POLICY_FULL,
            Modifier: CF_HYDRATION_POLICY_MODIFIER_NONE,
        },
        Population: CF_POPULATION_POLICY {
            Primary: CF_POPULATION_POLICY_FULL,
            Modifier: CF_POPULATION_POLICY_MODIFIER_NONE,
        },
        InSync: CF_INSYNC_POLICY_TRACK_ALL,
        HardLink: CF_HARDLINK_POLICY_NONE,
        PlaceholderManagement: CF_PLACEHOLDER_MANAGEMENT_POLICY_DEFAULT,
    };
    let path = HSTRING::from(root.as_os_str());
    // SAFETY: every pointer is to a value alive for the call.
    unsafe { CfRegisterSyncRoot(&path, &registration, &policies, CF_REGISTER_FLAG_UPDATE) }
        .map_err(|e| e.to_string())
}

fn connect(root: &Path, provider: Provider) -> Result<CloudFolder, String> {
    let table = [
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_FETCH_DATA,
            Callback: Some(on_fetch_data),
        },
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_FETCH_PLACEHOLDERS,
            Callback: Some(on_fetch_placeholders),
        },
        // A delete or rename in Explorer waits on these: answered at once, so no program ever
        // waits on Skykeep; Apple is told only once Windows has done it (the completions).
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_NOTIFY_DELETE,
            Callback: Some(on_delete),
        },
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_NOTIFY_RENAME,
            Callback: Some(on_rename),
        },
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_NOTIFY_DELETE_COMPLETION,
            Callback: Some(on_deleted),
        },
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_NOTIFY_RENAME_COMPLETION,
            Callback: Some(on_renamed),
        },
        CF_CALLBACK_REGISTRATION {
            Type: CF_CALLBACK_TYPE_NONE,
            Callback: None,
        },
    ];
    let provider = Box::into_raw(Box::new(provider));
    let path = HSTRING::from(root.as_os_str());
    // Our own reads of a placeholder (an indexer of ours, a copy) never fetch it: blocked here,
    // they can't wait on themselves.
    let flags =
        CF_CONNECT_FLAG_BLOCK_SELF_IMPLICIT_HYDRATION | CF_CONNECT_FLAG_REQUIRE_FULL_FILE_PATH;
    // SAFETY: the table lives for the call (Windows copies it); the provider lives until the
    // CloudFolder's drop disconnects.
    match unsafe { CfConnectSyncRoot(&path, table.as_ptr(), Some(provider.cast()), flags) } {
        Ok(key) => Ok(CloudFolder {
            key,
            provider,
            root: root.to_path_buf(),
            shell: false,
            watcher: None,
            room: None,
            keep_all: Arc::default(),
            keeping: Arc::default(),
            stop: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }),
        Err(e) => {
            // SAFETY: not handed to Windows after all.
            drop(unsafe { Box::from_raw(provider) });
            Err(e.to_string())
        }
    }
}

/// The id Windows wants a cloud folder registered under: `Skykeep!<this user's SID>!<account>`,
/// at most 174 characters (Microsoft's limit; longer is refused with ERROR_INSUFFICIENT_BUFFER).
pub fn sync_root_id(account: &str) -> Result<String, String> {
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: the token is closed and the SID string freed before returning; the buffer is
    // sized by the first call.
    let sid = unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|e| e.to_string())?;
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        let mut buf = vec![0u8; needed as usize];
        let got = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &mut needed,
        );
        let _ = CloseHandle(token);
        got.map_err(|e| e.to_string())?;
        let user = &*buf.as_ptr().cast::<TOKEN_USER>();
        let mut text = windows::core::PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).map_err(|e| e.to_string())?;
        let sid = text.to_string().map_err(|e| e.to_string());
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        sid?
    };
    // The account, as letters and digits only: `!` separates the parts.
    let account: String = account
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(40)
        .collect();
    let id = format!("Skykeep!{sid}!{account}");
    Ok(id.chars().take(174).collect())
}

/// Whether `root` holds files and is no cloud folder now: what an account signed out of, or the
/// folder turned off, left as plain files. Taken up again as it is, every one of them would go
/// up as new, into whichever account is signed in.
#[must_use]
pub fn left_over(root: &Path) -> bool {
    let holds = std::fs::read_dir(root).is_ok_and(|mut d| d.next().is_some());
    let mut info = CF_SYNC_ROOT_BASIC_INFO::default();
    // SAFETY: the buffer is ours, and as long as said.
    let ours = unsafe {
        CfGetSyncRootInfoByPath(
            &HSTRING::from(root.as_os_str()),
            CF_SYNC_ROOT_INFO_BASIC,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<CF_SYNC_ROOT_BASIC_INFO>() as u32,
            None,
        )
    };
    holds && ours.is_err()
}

/// Stop being the folder's provider for good: its placeholders go back to plain files the
/// shell no longer fetches. Only at sign-out or when the person turns the folder off.
pub fn unregister(root: &Path, id: &str) {
    let _ =
        windows::Storage::Provider::StorageProviderSyncRootManager::Unregister(&HSTRING::from(id));
    // SAFETY: a path string alive for the call.
    let _ = unsafe { CfUnregisterSyncRoot(&HSTRING::from(root.as_os_str())) };
}

/// What a request is for, copied out of Windows' callback so it can be answered elsewhere.
struct Request {
    connection: CF_CONNECTION_KEY,
    transfer: i64,
    request: i64,
    item: Option<DriveItem>,
    size: u64,
    /// The file's full path now ("C:\\Users\\…"), from the volume and Windows' path for it.
    path: PathBuf,
    /// Whether the folder is still connected (`Provider::connected`).
    connected: Arc<std::sync::atomic::AtomicBool>,
}

impl Request {
    /// Whether Windows can still take an answer to it: the folder still connected.
    fn live(&self) -> bool {
        self.connected.load(std::sync::atomic::Ordering::SeqCst)
    }
}

// SAFETY: plain values; the connection key is usable from any thread.
unsafe impl Send for Request {}

/// The callback's request, and our provider: read whole before the callback returns.
///
/// # Safety
/// `info` is Windows' own, valid for the callback it came with.
unsafe fn request(info: *const CF_CALLBACK_INFO) -> Option<(Request, &'static Provider)> {
    // SAFETY: the caller's promise: Windows' pointer, valid for this call (null answers None).
    let info = unsafe { info.as_ref()? };
    // SAFETY: the context is the Provider this folder registered with Windows, alive until
    // the folder disconnects, which ends every callback first.
    let provider = unsafe { info.CallbackContext.cast::<Provider>().as_ref()? };
    let identity = if info.FileIdentity.is_null() || info.FileIdentityLength == 0 {
        None
    } else {
        // SAFETY: Windows gives the identity we stored, for the length it says.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                info.FileIdentity.cast::<u8>(),
                info.FileIdentityLength as usize,
            )
        };
        serde_json::from_slice::<DriveItem>(bytes).ok()
    };
    Some((
        Request {
            connection: info.ConnectionKey,
            transfer: info.TransferKey,
            request: info.RequestKey,
            item: identity,
            size: u64::try_from(info.FileSize).unwrap_or(0),
            // SAFETY: Windows' strings, valid for this call (copied here).
            path: unsafe { full_path(info.VolumeDosName, info.NormalizedPath) },
            connected: Arc::clone(&provider.connected),
        },
        provider,
    ))
}

/// Who is reading the file: the program's path as Windows names it, or empty when it doesn't.
///
/// # Safety
/// `info` is Windows' own, valid for the call it came with.
unsafe fn requester(info: *const CF_CALLBACK_INFO) -> String {
    // SAFETY: the caller's promise; ProcessInfo and its ImagePath may each be null.
    unsafe {
        let p = (*info).ProcessInfo;
        if p.is_null() || (*p).ImagePath.is_null() {
            return String::new();
        }
        (*p).ImagePath.to_string().unwrap_or_default()
    }
}

/// A download, counted under the program that asked for it, and said in the diagnostics log as
/// the first from that program and every ten minutes after (crate::downloads).
fn tally_download(image_path: String, bytes: u64) {
    static TALLY: std::sync::Mutex<Option<crate::downloads::Tally>> = std::sync::Mutex::new(None);
    let notes = TALLY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_or_insert_with(Default::default)
        .add(
            &crate::downloads::program(&image_path),
            bytes,
            std::time::Instant::now(),
        );
    for n in notes {
        crate::note(&n);
    }
}

unsafe extern "system" fn on_fetch_data(
    info: *const CF_CALLBACK_INFO,
    params: *const CF_CALLBACK_PARAMETERS,
) {
    let caught = std::panic::catch_unwind(|| {
        // SAFETY: Windows' pointers, valid for this call; everything needed is copied out.
        let Some((req, provider)) = (unsafe { request(info) }) else {
            return;
        };
        // SAFETY: Windows' parameters for this FETCH_DATA callback, valid for the call; their
        // union holds FetchData for this callback type.
        let fetch = unsafe { (*params).Anonymous.FetchData };
        let offset = u64::try_from(fetch.RequiredFileOffset).unwrap_or(0);
        let len = u64::try_from(fetch.RequiredLength).unwrap_or(0);
        // SAFETY: as above; the program's path is copied out before this call ends.
        let asker = unsafe { requester(info) };
        // What this read makes Skykeep download is counted under the program's name
        // (quince_record), as the Linux folder's are.
        let why = quince_record::Why::Folder(crate::downloads::program(&asker));
        tally_download(asker, len);
        // The version a program is reading here: a save that replaces the file without a word
        // to us goes into it (crate::vacated, #265).
        if let Some(item) = req
            .item
            .as_ref()
            .filter(|i| !provider.add_only && !i.is_container())
        {
            provider.vacated.read(&req.path, item);
        }
        let (remote, rt) = (Arc::clone(&provider.remote), provider.rt.clone());
        rt.spawn(quince_record::because(why, async move {
            fetch_data(remote.as_ref(), req, offset, len).await;
        }));
    });
    if caught.is_err() {
        crate::note("a file request failed inside Skykeep; it is answered as failed");
    }
}

/// A file's bytes, `len` from `offset`, from Apple to Windows: every piece in order, then done;
/// or the whole range failed, once.
async fn fetch_data(remote: &dyn Remote, req: Request, offset: u64, len: u64) {
    let Some(item) = req.item.clone() else {
        fail_data(&req, offset, len, STATUS_CLOUD_FILE_UNSUCCESSFUL);
        return;
    };
    let pieces = transfer::pieces(req.size, offset, len, CHUNK);
    let Some(&(start, _)) = pieces.first() else {
        fail_data(&req, offset, len, STATUS_CLOUD_FILE_UNSUCCESSFUL);
        return;
    };
    let end = pieces.last().map_or(start, |&(at, n)| at + n);
    // Kept whole by the app (a photo in its photo cache): read from there, fetched once if
    // need be, never through Apple in pieces.
    if let Some(arriving) = remote.arriving(&item) {
        report(&req, end - start, 0);
        let path = match arriving.await {
            Ok(Arriving::Whole(path)) => path,
            Ok(Arriving::Landing(landing)) => {
                send_landing(&req, &item, landing.as_ref(), start, end).await;
                return;
            }
            Err(e) => {
                crate::note_about(&format!("fetching a file: {e}"), &item.drivewsid);
                fail_data(
                    &req,
                    start,
                    end - start,
                    STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE,
                );
                return;
            }
        };
        for (at, n) in pieces {
            let bytes = read_at(&path, at, n);
            match bytes {
                Some(bytes) if bytes.len() as u64 == n => {
                    if transfer_data(&req, at, &bytes, STATUS_SUCCESS).is_err() {
                        return;
                    }
                }
                _ => {
                    fail_data(&req, at, end - at, STATUS_CLOUD_FILE_UNSUCCESSFUL);
                    return;
                }
            }
        }
        return;
    }
    // Read from Apple in pieces sized to the line (transfer::next_piece): each one handed to
    // Windows resets the minute it waits, which a progress report does not.
    let mut step = transfer::FIRST_PIECE.min(CHUNK);
    let mut at = start;
    loop {
        let n = (end - at).min(step);
        report(&req, end - start, at - start);
        let began = std::time::Instant::now();
        let bytes = if n == 0 {
            Vec::new()
        } else {
            match remote.read_part(&item, at, n).await {
                Ok(part) if part.bytes.len() as u64 == n => part.bytes,
                Ok(part) => {
                    crate::note_about(
                        &format!("Apple answered {} of {n} bytes at {at}", part.bytes.len()),
                        &item.drivewsid,
                    );
                    fail_data(&req, at, end - at, STATUS_CLOUD_FILE_UNSUCCESSFUL);
                    return;
                }
                Err(e) => {
                    crate::note_about(&format!("fetching a file: {e}"), &item.drivewsid);
                    fail_data(&req, at, end - at, STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE);
                    return;
                }
            }
        };
        if let Err(e) = transfer_data(&req, at, &bytes, STATUS_SUCCESS) {
            // Windows took the request back (the reader closed it, it timed out): nothing more
            // is sent for it.
            crate::note_about(&format!("handing a file to Windows: {e}"), &item.drivewsid);
            return;
        }
        at += n;
        if at >= end {
            return;
        }
        step = transfer::next_piece(step, began.elapsed(), CHUNK);
    }
}

/// The bytes from `start` to `end` of a file still downloading, sent to Windows as they land.
///
/// Windows fails a request it hears nothing about for 60 seconds, and only a transfer counts:
/// "A valid operation on any pending requests from the sync provider resets the timers"
/// (CfExecute); progress reports don't. A long video fetched whole before its first byte was
/// sent never opened on a slow line. So every stretch that lands goes to Windows at once, in
/// whole 4 KB blocks (the last one may end at the file's end), from the file's start: bytes
/// before `start` are more than was asked for, which Windows takes ("It is also OK for a sync
/// provider to return more data than requested", CF_OPERATION_PARAMETERS), and they keep the
/// request alive while the download reaches `start`. Skipped once `start` has landed.
async fn send_landing(
    req: &Request,
    item: &DriveItem,
    landing: &dyn Landing,
    start: u64,
    end: u64,
) {
    let total = landing.total();
    if end == 0 {
        // An empty file: done with no bytes, as the whole-file path answers it.
        let _ = transfer_data(req, 0, &[], STATUS_SUCCESS);
        return;
    }
    // A failure fails what is left of the range asked for, never the bytes sent ahead of it.
    let fail = |sent: u64, status| {
        let from = sent.max(start);
        fail_data(req, from, end - from, status);
    };
    let mut sent = 0;
    while sent < end {
        let Some(have) = landing.wait_for((sent + transfer::BLOCK).min(total)).await else {
            crate::note_about("fetching a file: the download broke off", &item.drivewsid);
            fail(sent, STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE);
            return;
        };
        // Whole blocks only, but for the file's last bytes.
        let ready = if have >= total {
            total
        } else {
            have / transfer::BLOCK * transfer::BLOCK
        };
        if ready <= sent {
            if have >= total {
                // Whole, and still short of what was asked: Apple's size was wrong.
                crate::note_about(
                    &format!("the file ended at {total} bytes, before {end}"),
                    &item.drivewsid,
                );
                fail(sent, STATUS_CLOUD_FILE_UNSUCCESSFUL);
                return;
            }
            continue;
        }
        if sent < start && ready >= start {
            sent = start;
        }
        let until = ready.min(end);
        report(req, end - start, sent.saturating_sub(start));
        while sent < until {
            let n = (until - sent).min(CHUNK);
            let bytes = match crate::read_landing(landing, sent, n).await {
                Some(bytes) if bytes.len() as u64 == n => bytes,
                _ => {
                    fail(sent, STATUS_CLOUD_FILE_UNSUCCESSFUL);
                    return;
                }
            };
            if let Err(e) = transfer_data(req, sent, &bytes, STATUS_SUCCESS) {
                // Windows took the request back (the reader closed it): nothing more is sent.
                crate::note_about(&format!("handing a file to Windows: {e}"), &item.drivewsid);
                return;
            }
            sent += n;
        }
    }
}

/// `n` bytes of a file kept on this computer, from `at`.
fn read_at(path: &Path, at: u64, n: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    f.seek(SeekFrom::Start(at)).ok()?;
    let mut buf = vec![0u8; usize::try_from(n).ok()?];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn report(req: &Request, total: u64, done: u64) {
    // SAFETY: a plain call with keys Windows gave us.
    let _ = unsafe {
        CfReportProviderProgress(req.connection, req.transfer, total as i64, done as i64)
    };
}

/// One piece handed to Windows, or with a failure status the range it fails.
fn transfer_data(
    req: &Request,
    offset: u64,
    bytes: &[u8],
    status: NTSTATUS,
) -> windows::core::Result<()> {
    transfer_range(
        req,
        offset,
        bytes.len() as u64,
        bytes.as_ptr().cast(),
        status,
    )
}

fn fail_data(req: &Request, offset: u64, len: u64, status: NTSTATUS) {
    // Failed whole, over the very range the pieces would have covered: a short or empty failure
    // can be refused, leaving the reader waiting out the timeout (cloud-filter-rs notes).
    let whole = u64::MAX / transfer::BLOCK * transfer::BLOCK;
    let (start, n) = transfer::pieces(req.size, offset, len, whole)
        .first()
        .copied()
        .unwrap_or((offset / transfer::BLOCK * transfer::BLOCK, transfer::BLOCK));
    let _ = transfer_range(req, start, n, std::ptr::null(), status);
}

fn transfer_range(
    req: &Request,
    offset: u64,
    len: u64,
    buffer: *const c_void,
    status: NTSTATUS,
) -> windows::core::Result<()> {
    let info = CF_OPERATION_INFO {
        StructSize: size_of::<CF_OPERATION_INFO>() as u32,
        Type: CF_OPERATION_TYPE_TRANSFER_DATA,
        ConnectionKey: req.connection,
        TransferKey: req.transfer,
        RequestKey: req.request,
        ..Default::default()
    };
    let mut params = CF_OPERATION_PARAMETERS {
        ParamSize: size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            TransferData: CF_OPERATION_PARAMETERS_0_0 {
                Flags: CF_OPERATION_TRANSFER_DATA_FLAG_NONE,
                CompletionStatus: status,
                Buffer: buffer,
                Offset: offset as i64,
                Length: len as i64,
            },
        },
    };
    // SAFETY: the buffer (or null, on failure) is alive for the call.
    unsafe { CfExecute(&info, &mut params) }
}

unsafe extern "system" fn on_fetch_placeholders(
    info: *const CF_CALLBACK_INFO,
    _params: *const CF_CALLBACK_PARAMETERS,
) {
    let caught = std::panic::catch_unwind(|| {
        // SAFETY: as in on_fetch_data.
        let Some((req, provider)) = (unsafe { request(info) }) else {
            return;
        };
        let (remote, store, rt, ops) = (
            Arc::clone(&provider.remote),
            Arc::clone(&provider.store),
            provider.rt.clone(),
            Arc::clone(&provider.ops),
        );
        let folder = req
            .item
            .as_ref()
            .map_or(ROOT.to_string(), |i| i.drivewsid.clone());
        let listed = Arc::clone(&provider.listed);
        let new = listed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(folder.clone(), req.path.clone())
            .is_none();
        rt.spawn(async move {
            let filled = fetch_placeholders(remote.as_ref(), store.as_ref(), &ops, req).await;
            // Not listed after all: never taken for a folder with all its files in it.
            if !filled && new {
                listed
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&folder);
            }
        });
    });
    if caught.is_err() {
        crate::note("a folder request failed inside Skykeep; it is answered as failed");
    }
}

/// How long a folder's listing may take before the folder is answered as failed (and asked
/// again on the next open): inside the minute Windows waits for a request.
const LIST_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// A folder's items as placeholders, from the library (from Apple first when the folder was
/// never listed), one per call, the last marking the folder whole. Answers whether all of them
/// were handed over.
async fn fetch_placeholders(
    remote: &dyn Remote,
    store: &dyn Store,
    ops: &Ops,
    req: Request,
) -> bool {
    let folder = req
        .item
        .as_ref()
        .map_or(ROOT.to_string(), |i| i.drivewsid.clone());
    // The library may be busy: waited for off the runtime's own turn, where a wait panics.
    let known = tokio::task::block_in_place(|| store.children(&folder));
    let items = match known {
        Some(items) => items,
        // Bounded, as on Linux (fuse.rs): Windows gives up on a request after a minute, and an
        // answer that never comes left the folder failing with nothing said.
        None => match tokio::time::timeout(LIST_WAIT, remote.list(&folder))
            .await
            .unwrap_or_else(|_| Err("Apple did not answer in time".into()))
        {
            Ok(items) => items,
            Err(e) => {
                crate::note_about(&format!("listing a folder: {e}"), &folder);
                // Failed, and never marked whole: the next open asks again. Marked whole with
                // nothing in it, Windows would take the folder as empty for good.
                if let Err((e, _)) = transfer_placeholders(
                    &req,
                    &mut [],
                    0,
                    false,
                    STATUS_CLOUD_FILE_NETWORK_UNAVAILABLE,
                ) {
                    crate::note_about(
                        &format!("a folder's failed listing could not be told: {e}"),
                        &folder,
                    );
                }
                return false;
            }
        },
    };
    // Deleted or renamed away here and not yet at Apple (crate::ops): never brought back.
    let items: Vec<DriveItem> = items
        .into_iter()
        .filter(|i| !ops.holds(&i.drivewsid))
        .collect();
    let named = named_on(&items, Names::Windows);
    if named.is_empty() {
        mark_whole(&req, 0, &folder);
        return true;
    }
    // What Windows has taken so far for this request: the count a folder is marked whole at.
    let mut done: i64 = 0;
    // What needs no word from Apple first, in batches, so a folder of thousands opens at once;
    // then the few whose size Apple serves differently (Pages, Numbers, Keynote), one at a
    // time, each answer keeping Windows' request alive while the next is asked.
    let (plain, packages): (Vec<_>, Vec<_>) = named
        .into_iter()
        .partition(|(_, i)| !served_size_differs(i));
    const BATCH: usize = 256;
    let batches = plain.chunks(BATCH).count();
    let last_batch = |b: usize| packages.is_empty() && b + 1 == batches;
    for (b, chunk) in plain.chunks(BATCH).enumerate() {
        let made: Vec<Placeholder> = chunk
            .iter()
            .map(|(name, item)| Placeholder::of(name, item, listed_size(item)))
            .collect();
        if send(&req, &made, &mut done, last_batch(b), &folder).is_err() {
            return false;
        }
    }
    let last = packages.len().saturating_sub(1);
    for (i, (name, item)) in packages.into_iter().enumerate() {
        let size = placeholder_size(remote, &item).await;
        let one = [Placeholder::of(&name, &item, size)];
        if send(&req, &one, &mut done, i == last, &folder).is_err() {
            return false;
        }
    }
    true
}

/// Windows took a request back: the program listing the folder went away, or the folder was
/// disconnected (Skykeep quitting, or restarting for an update) part way through its listing.
#[derive(Debug)]
struct Cancelled;

/// Whether a refusal means the request is gone: Windows took it back ("canceled by user"), or
/// the folder disconnected, after which every answer is refused as "the parameter is
/// incorrect" — the same words as a refusal the folder recovers from (#44), so the connection
/// is asked, not the words.
fn taken_back(req: &Request, e: &windows::core::Error) -> bool {
    e.code() == ERROR_CLOUD_FILE_REQUEST_CANCELED.to_hresult() || !req.live()
}

/// Some of a folder's placeholders handed to Windows, `last` saying the folder is whole. One
/// that Windows refuses (a name already there: a folder of the same name made here, a run that
/// ended part way through filling it) never stops the rest: the batch is tried again one by
/// one, the refused one noted and left out, and the folder is still marked whole at the end.
///
/// Marked whole at the count Windows took (`done`), never at the count asked for. Windows
/// honours "whole" only when the total said is at most what it has processed for the request
/// (CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAGS); said at the full count after a refusal, the call
/// was refused as an invalid request, the request was left open, and File Explorer said "The
/// cloud operation is invalid" for that folder every time it was opened (#44).
fn send(
    req: &Request,
    made: &[Placeholder],
    done: &mut i64,
    last: bool,
    folder: &str,
) -> Result<(), Cancelled> {
    // Counted as Windows counts them (each call's EntriesProcessed, taken or refused): the
    // total its rule is checked against.
    let mut infos: Vec<CF_PLACEHOLDER_CREATE_INFO> = made.iter().map(Placeholder::info).collect();
    let all = *done + infos.len() as i64;
    match transfer_placeholders(req, &mut infos, all, last, STATUS_SUCCESS) {
        Ok(processed) => {
            *done += i64::from(processed);
            return Ok(());
        }
        Err((e, processed)) => {
            *done += i64::from(processed);
            if taken_back(req, &e) {
                return Err(gone(folder));
            }
            crate::note_about(
                &format!("a batch was refused, sent one by one: {e}"),
                folder,
            );
        }
    }
    for (one, p) in infos.iter().zip(made) {
        let (said, processed) =
            match transfer_placeholders(req, &mut [*one], *done + 1, false, STATUS_SUCCESS) {
                Ok(processed) => (None, processed),
                Err((e, processed)) => (Some(e), processed),
            };
        *done += i64::from(processed);
        if let Some(e) = said {
            if taken_back(req, &e) {
                return Err(gone(folder));
            }
            crate::note_about(
                &format!("an item Windows refused was left out: {e}"),
                &format!("{} in {folder}", p.name()),
            );
        }
    }
    if last {
        mark_whole(req, *done, folder);
    }
    Ok(())
}

/// Said once, as a listing taken back stops: nothing more is sent for it, and the folder is
/// never marked whole, so its next open lists it again.
fn gone(folder: &str) -> Cancelled {
    crate::note_about(
        "a folder's listing was taken back part way; it is listed again when next opened",
        folder,
    );
    Cancelled
}

/// The request answered with the folder marked whole at `total` (what Windows took for it).
/// Refused (Microsoft Q&A: an empty answer with the flag can be
/// refused as invalid), the folder is marked whole on the folder itself instead, and the
/// request answered without the flag: never left open, which File Explorer reports as "The
/// cloud operation is invalid" (#44).
///
/// Never for a listing Windows took back. One taken back part way (Skykeep
/// quitting or restarting for an update while File Explorer or the search indexer was listing
/// the folder) was marked whole on the folder all the same, with what had arrived: the folder
/// was never asked for again and showed some of its files for good (596 of 600, Windows runner).
fn mark_whole(req: &Request, total: i64, folder: &str) {
    let Err((e, _)) = transfer_placeholders(req, &mut [], total, true, STATUS_SUCCESS) else {
        return;
    };
    if taken_back(req, &e) {
        let _ = gone(folder);
        return;
    }
    crate::note_about(&format!("a folder could not be marked whole: {e}"), folder);
    if let Err(e) = disable_population(&req.path) {
        crate::note_about(
            &format!("a folder could not be marked whole on disk: {e}"),
            folder,
        );
    }
    if let Err((e, _)) = transfer_placeholders(req, &mut [], total, false, STATUS_SUCCESS) {
        crate::note_about(
            &format!("a folder's request could not be answered: {e}"),
            folder,
        );
    }
}

/// The folder at `path` held whole by Windows: no more requests for its items.
fn disable_population(path: &Path) -> windows::core::Result<()> {
    use windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS;
    use windows::Win32::Storage::FileSystem::*;
    // SAFETY: a path string alive for the call.
    let handle = Handle(unsafe {
        CreateFileW(
            &long_path(path),
            (FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES).0 | GENERIC_ACCESS_RIGHTS(0x4000_0000).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }?);
    // SAFETY: our handle; nothing else is changed.
    unsafe {
        CfUpdatePlaceholder(
            handle.0,
            None,
            None,
            0,
            None,
            CF_UPDATE_FLAG_DISABLE_ON_DEMAND_POPULATION,
            None,
            None,
        )
    }
}

/// The size the listing gives.
fn listed_size(item: &DriveItem) -> u64 {
    u64::try_from(item.size.unwrap_or(0)).unwrap_or(0)
}

/// The size a placeholder is made at: the listing's, except where Apple serves another (Pages,
/// Numbers and Keynote packages), which is asked once — a placeholder at the wrong size gives
/// the reader a broken file.
async fn placeholder_size(remote: &dyn Remote, item: &DriveItem) -> u64 {
    let listed = listed_size(item);
    if !served_size_differs(item) {
        return listed;
    }
    match remote.read_part(item, 0, 1).await {
        Ok(part) => part.total.unwrap_or(listed),
        Err(_) => listed,
    }
}

/// Answers how many entries Windows processed, with the error when it refused the call.
fn transfer_placeholders(
    req: &Request,
    array: &mut [CF_PLACEHOLDER_CREATE_INFO],
    total: i64,
    last: bool,
    status: NTSTATUS,
) -> Result<u32, (windows::core::Error, u32)> {
    let info = CF_OPERATION_INFO {
        StructSize: size_of::<CF_OPERATION_INFO>() as u32,
        Type: CF_OPERATION_TYPE_TRANSFER_PLACEHOLDERS,
        ConnectionKey: req.connection,
        TransferKey: req.transfer,
        RequestKey: req.request,
        ..Default::default()
    };
    let mut params = CF_OPERATION_PARAMETERS {
        ParamSize: size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            TransferPlaceholders: CF_OPERATION_PARAMETERS_0_4 {
                // The last says the folder is whole: no more requests for it, its updates come
                // from us (`refresh`).
                Flags: if last {
                    CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAG_DISABLE_ON_DEMAND_POPULATION
                } else {
                    CF_OPERATION_TRANSFER_PLACEHOLDERS_FLAG_NONE
                },
                CompletionStatus: status,
                PlaceholderTotalCount: total,
                // None at all for an empty answer: an empty slice's pointer is a made-up
                // address, never one Windows should be handed.
                PlaceholderArray: if array.is_empty() {
                    std::ptr::null_mut()
                } else {
                    array.as_mut_ptr()
                },
                PlaceholderCount: array.len() as u32,
                EntriesProcessed: 0,
            },
        },
    };
    // SAFETY: the array and the names and identities it points at are alive for the call.
    let result = unsafe { CfExecute(&info, &mut params) };
    // SAFETY: the union member written above, which Windows fills in.
    let processed = unsafe { params.Anonymous.TransferPlaceholders.EntriesProcessed };
    result.map(|()| processed).map_err(|e| (e, processed))
}

/// A path Windows gives as a volume ("C:") and a path on it ("\\Users\\…"), joined. One
/// given whole already ("C:\\…", "\\\\?\\…") is taken as it is.
///
/// # Safety
/// `volume` and `path` are null or NUL-ended strings Windows gives, valid for the call.
unsafe fn full_path(volume: PCWSTR, path: PCWSTR) -> PathBuf {
    let text = |p: PCWSTR| {
        if p.is_null() {
            String::new()
        } else {
            // SAFETY: the caller's promise: a NUL-ended string Windows gives, valid for the call.
            unsafe { p.to_string() }.unwrap_or_default()
        }
    };
    let path = text(path);
    if path.starts_with("\\\\") || path.as_bytes().get(1) == Some(&b':') {
        return PathBuf::from(path);
    }
    PathBuf::from(format!("{}{path}", text(volume)))
}

/// Answers a delete or rename notice: allowed, or (`status` not success) declined. Nothing is
/// waited on here.
fn ack(req: &Request, kind: CF_OPERATION_TYPE, status: NTSTATUS) {
    let info = CF_OPERATION_INFO {
        StructSize: size_of::<CF_OPERATION_INFO>() as u32,
        Type: kind,
        ConnectionKey: req.connection,
        TransferKey: req.transfer,
        RequestKey: req.request,
        ..Default::default()
    };
    let mut params = CF_OPERATION_PARAMETERS {
        ParamSize: size_of::<CF_OPERATION_PARAMETERS>() as u32,
        Anonymous: CF_OPERATION_PARAMETERS_0 {
            // AckDelete and AckRename share their layout: flags, then the status.
            AckRename: CF_OPERATION_PARAMETERS_0_6 {
                Flags: CF_OPERATION_ACK_RENAME_FLAG_NONE,
                CompletionStatus: status,
            },
        },
    };
    // SAFETY: a plain call with keys Windows gave us.
    if let Err(e) = unsafe { CfExecute(&info, &mut params) } {
        crate::note_about(
            &format!("answering Windows: {e}"),
            &req.path.display().to_string(),
        );
    }
}

unsafe extern "system" fn on_delete(
    info: *const CF_CALLBACK_INFO,
    _params: *const CF_CALLBACK_PARAMETERS,
) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: as in on_fetch_data.
        if let Some((req, _)) = unsafe { request(info) } {
            // Someone else's share, or anything in it: declined, and the file stays. Deleted
            // here it would go from Apple too, for them as well.
            let status = if req.item.as_ref().is_some_and(DriveItem::shared_with_me) {
                windows::Win32::Foundation::STATUS_CLOUD_FILE_ACCESS_DENIED
            } else {
                STATUS_SUCCESS
            };
            ack(&req, CF_OPERATION_TYPE_ACK_DELETE, status);
        }
    });
}

unsafe extern "system" fn on_rename(
    info: *const CF_CALLBACK_INFO,
    _params: *const CF_CALLBACK_PARAMETERS,
) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: as in on_fetch_data.
        if let Some((req, provider)) = unsafe { request(info) } {
            // A photo has no name of its own to change: declined, as the Photos folder on
            // Linux declines it, and the file stays as it was.
            let status = if provider.add_only {
                windows::Win32::Foundation::STATUS_CLOUD_FILE_NOT_SUPPORTED
            } else if req.item.as_ref().is_some_and(DriveItem::shared_with_me) {
                // Someone else's share, or anything in it: not renamed or moved from here.
                windows::Win32::Foundation::STATUS_CLOUD_FILE_ACCESS_DENIED
            } else {
                STATUS_SUCCESS
            };
            // Whether it is in sync, read while it still is: Windows marks a renamed placeholder
            // out of sync, and a file renamed in sync has nothing to send but the rename (#711).
            let file = req.item.as_ref().filter(|i| !i.is_container());
            if let Some(item) = file.filter(|_| status == STATUS_SUCCESS) {
                if let Some(stamp) = stamp(&req.path) {
                    let in_sync = placeholder_state(&req.path)
                        .is_some_and(|(s, _)| s == CF_IN_SYNC_STATE_IN_SYNC);
                    provider.vacated.renaming(
                        &item.drivewsid,
                        in_sync,
                        stamp,
                        std::time::Instant::now(),
                    );
                }
            }
            ack(&req, CF_OPERATION_TYPE_ACK_RENAME, status);
        }
    });
}

/// Deleted in Explorer, and done: into Apple's Recently Deleted, where it can be put back for
/// 30 days. Only for this notice from Windows, a person's own delete: Skykeep never deletes at
/// Apple because a file is missing here (a client that did lost people's files, Nextcloud #3444).
///
/// A file's delete can be half of a save that replaces it (deleted, then made again; renamed
/// over; Word deleting the ~WRL copy it renamed the original to): Apple's file is deleted only
/// once that has settled, and not at all if a new file has taken its name meanwhile — that file
/// is its new contents, and goes into it (crate::vacated, #265).
unsafe extern "system" fn on_deleted(
    info: *const CF_CALLBACK_INFO,
    _params: *const CF_CALLBACK_PARAMETERS,
) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: as in on_fetch_data.
        let Some((req, provider)) = (unsafe { request(info) }) else {
            return;
        };
        let Some(item) = req.item.clone() else { return };
        // Declined before it was done (on_delete); never sent should it get here all the same.
        if item.shared_with_me() {
            return;
        }
        // The version a program here had of it, which a save putting a new file at its name goes
        // over: the one last given to a program (`Vacated::as_read`), never one a refresh brought
        // since that no program read.
        let had = provider.vacated.as_read(&req.path, &item);
        provider.vacated.read_moved(&req.path, None);
        let (remote, rt, vacated, ops) = (
            Arc::clone(&provider.remote),
            provider.rt.clone(),
            Arc::clone(&provider.vacated),
            Arc::clone(&provider.ops),
        );
        // Photos has no saves that replace a photo, and a folder is never saved over.
        let settles = !provider.add_only && !item.is_container();
        // Written down here, before anything else can run: the new file a save puts at the name
        // is sent only once it has been left alone a while, so it always finds this.
        if settles && !named_scratch(&req.path) {
            vacated.leave(
                &req.path,
                Left {
                    item: had,
                    moved_to: None,
                },
                std::time::Instant::now(),
            );
        }
        // And on the disk, before Apple is asked: a crash, a quit or Apple out of reach for a
        // day never brings the file back (crate::ops). Only our own file, outside the folder,
        // is flushed here; nothing of Windows' is waited on.
        let folder = item.parent_id.clone().unwrap_or_default();
        let name = req
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let id = ops.record(Op::delete(item, &folder, &name).at(Some(req.path.clone()), None));
        rt.spawn(
            async move { delete_at_apple(remote.as_ref(), &ops, &vacated, id, settles).await },
        );
    });
}

/// A delete written down (`on_deleted`) made at Apple: once the save it may be part of has
/// settled (`settles`), and not at all if a new file took the name meanwhile — that file is the
/// Apple file's new contents (crate::vacated) — nor while a file here still stands for it. Then
/// tried until Apple has it (crate::ops), however long that takes. Taken up again at a start,
/// where nothing settles: a file found at the path then is a save that took it.
async fn delete_at_apple(
    remote: &dyn Remote,
    ops: &Ops,
    vacated: &Vacated,
    id: u64,
    settles: bool,
) {
    let Some(op) = ops.get(id) else { return };
    let item = op.change.item().clone();
    if settles {
        tokio::time::sleep(crate::writes::SETTLE).await;
        if !vacated.settle(&item.drivewsid, std::time::Instant::now(), Path::exists) {
            ops.finish(id);
            return;
        }
    }
    // Done means gone: a delete that was undone before it was done leaves the file. And never
    // while another file here stands for the same Apple file.
    if let Some(path) = &op.left {
        if path.exists() || held_elsewhere(&item, &[path]) {
            ops.finish(id);
            return;
        }
    }
    if ops::drive(remote, ops, id).await.is_some() {
        ops.finish(id);
    }
}

/// Renamed or moved in Explorer, and done: the same at Apple — moved into the folder it is in
/// now, then given its new name, each only if it changed.
unsafe extern "system" fn on_renamed(
    info: *const CF_CALLBACK_INFO,
    params: *const CF_CALLBACK_PARAMETERS,
) {
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: as in on_fetch_data.
        let Some((req, provider)) = (unsafe { request(info) }) else {
            return;
        };
        let Some(item) = req.item.clone() else { return };
        // Where it was: the notice's own path is where it is now.
        // SAFETY: Windows' pointers, valid for this call; the path is copied out here.
        let from = unsafe {
            let info = &*info;
            params.as_ref().and_then(|p| {
                let source = p.Anonymous.RenameCompletion.SourcePath;
                (!source.is_null()).then(|| full_path(info.VolumeDosName, source))
            })
        };
        // The version a program here had of it, as for a delete (on_deleted): read before the
        // record of it moves with the file.
        let had = from
            .as_ref()
            .map_or_else(|| item.clone(), |f| provider.vacated.as_read(f, &item));
        if let Some(f) = &from {
            provider.vacated.read_moved(f, Some(&req.path));
        }
        if item.is_container() {
            provider.folder_moved(&item.drivewsid, from.as_deref(), &req.path);
        }
        let (remote, rt, vacated, ops) = (
            Arc::clone(&provider.remote),
            provider.rt.clone(),
            Arc::clone(&provider.vacated),
            Arc::clone(&provider.ops),
        );
        // A file's name left by a rename may be taken by a save that replaces it (Word's dance,
        // a backup kept beside the save): written down at once, as for a delete.
        let from = from.filter(|f| {
            !provider.add_only
                && !item.is_container()
                && !same_place(f, &req.path)
                && !named_scratch(f)
        });
        vacated.forget(&req.path, &item.drivewsid, std::time::Instant::now());
        if let Some(from) = &from {
            vacated.leave(
                from,
                Left {
                    item: had,
                    moved_to: Some(req.path.clone()),
                },
                std::time::Instant::now(),
            );
        }
        match rename_to_send(&item, from.as_deref(), &req.path) {
            Some(op) => {
                // On the disk before Apple is asked, as for a delete (`on_deleted`).
                let id = (ops.record(op), item.drivewsid.clone());
                let settles = from.is_some();
                rt.spawn(
                    async move { renamed(remote.as_ref(), &ops, &vacated, id, settles).await },
                );
            }
            None => vacated.renamed(&item.drivewsid, None, std::time::Instant::now()),
        }
    });
}

/// The rename at Apple a placeholder renamed or moved here makes (`from`: the name it left, when
/// a save may take it), or `None` when it makes none. Never to a scratch name (Word's
/// ~WRLnnnn.tmp, an editor's backup "~") from a name a save may take: such a rename is a save
/// under way, never the file's new name at Apple. Nothing when moved out of the folder Skykeep
/// keeps (nothing at Apple changes until it is deleted), and nothing of someone else's share
/// renamed or moved at Apple, nor moved into one: declined before it was done where Windows asks
/// (`on_rename`), and not sent if it got here.
fn rename_to_send(item: &DriveItem, from: Option<&Path>, now: &Path) -> Option<Op> {
    let name = now.file_name().and_then(|n| n.to_str())?;
    let parent = now.parent().and_then(folder_item)?;
    if from.is_some() && named_scratch(now) {
        return None;
    }
    let moved = item.parent_id.as_deref() != Some(parent.drivewsid.as_str());
    if item.shared_with_me() || (moved && parent.shared_with_me()) {
        crate::note_about(quince_core::drive::SHARED_READ_ONLY, &item.drivewsid);
        return None;
    }
    let left = from
        .and_then(|f| f.file_name())
        .map_or_else(|| item.display_name(), |n| n.to_string_lossy().into_owned());
    let folder = item.parent_id.clone().unwrap_or_default();
    Some(
        Op::rename(item.clone(), parent, name, &folder, &left)
            .at(from.map(Path::to_path_buf), Some(now.to_path_buf())),
    )
}

/// A rename written down (`on_renamed`) made at Apple: once the save it may be part of has
/// settled (`settles`: it left a name a save may take), and not at all if a new file took the old
/// name — that file is the Apple file now, and this one goes up as a file of its own
/// (cloud_local). Then tried until Apple has it (crate::ops). Taken up again at a start, where
/// nothing settles.
///
/// What came of it is said to `vacated`, for a file renamed in sync: the watcher sends no bytes
/// for that file, and marks it in sync as the file Apple now has once the rename landed (#711).
async fn renamed(
    remote: &dyn Remote,
    ops: &Ops,
    vacated: &Vacated,
    (id, item): (u64, String),
    settles: bool,
) {
    let landed = rename_at_apple(remote, ops, vacated, id, settles).await;
    ops.finish(id);
    vacated.renamed(&item, landed, std::time::Instant::now());
}

/// `renamed`'s work: the file as Apple has it once renamed, `None` if it was not.
async fn rename_at_apple(
    remote: &dyn Remote,
    ops: &Ops,
    vacated: &Vacated,
    id: u64,
    settles: bool,
) -> Option<DriveItem> {
    let op = ops.get(id)?;
    if let (Change::Move { item, .. }, Some(from), Some(now)) = (&op.change, &op.left, &op.now) {
        if settles {
            tokio::time::sleep(crate::writes::SETTLE).await;
            if !vacated.settle(&item.drivewsid, std::time::Instant::now(), Path::exists) {
                return None;
            }
        }
        if held_elsewhere(item, &[from, now]) {
            return None;
        }
    }
    // As it stands when it goes: an earlier rename of it landed first has moved it on.
    let (op, ended) = ops::drive(remote, ops, id).await?;
    let Change::Move { item, to, name } = &op.change else {
        return None;
    };
    match ended {
        Ok(Done::Made) => Some(after_rename(remote, vacated, item, to, name).await),
        Ok(Done::Gone) | Err(_) => None,
    }
}

/// `item` as Apple has it after its rename to `name` in `parent`: read back for the version the
/// rename gave it, taken only once the listing shows the rename, and only as that rename's alone
/// (the same size and date; Apple renames over whatever version the file is at). Otherwise
/// `item` as it was, whose bytes the file here still holds: a refresh brings Apple's version.
/// Taken, it is this computer's own, so a listing still behind the rename never renames the
/// file back here (#593).
async fn after_rename(
    remote: &dyn Remote,
    vacated: &Vacated,
    item: &DriveItem,
    parent: &DriveItem,
    name: &str,
) -> DriveItem {
    let wanted = quince_core::fold::composed(name);
    for wait in [0u64, 1, 2] {
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        let Ok(listed) = remote.list(&parent.drivewsid).await else {
            continue;
        };
        let Some(now) = listed.into_iter().find(|i| {
            i.drivewsid == item.drivewsid
                && quince_core::fold::composed(&i.display_name()) == wanted
        }) else {
            continue;
        };
        if now.size != item.size || now.modified_at != item.modified_at {
            break;
        }
        vacated.written.sent(&now, &[Some(item)]);
        return now;
    }
    item.clone()
}

/// The placeholder at `path`, renamed here with its bytes untouched, made to stand for `item`
/// (Apple's file as the rename left it) and marked in sync, only if `still()` holds once it is
/// held (#711). Held alone where it can be, so no write slips in between the look and the mark;
/// open in a program (a viewer reading it), held beside it, looked at as near the mark as can be.
/// `Ok(false)`: it changed, nothing was done.
pub(crate) fn settle_rename(
    path: &Path,
    item: &DriveItem,
    still: impl FnOnce() -> bool,
) -> windows::core::Result<bool> {
    use windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS;
    use windows::Win32::Storage::FileSystem::*;
    let open = |share| {
        // SAFETY: a path string alive for the call.
        unsafe {
            CreateFileW(
                &long_path(path),
                (FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES).0
                    | GENERIC_ACCESS_RIGHTS(0x4000_0000).0,
                share,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }
        .map(Handle)
    };
    let handle = open(FILE_SHARE_NONE)
        .or_else(|_| open(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE))?;
    if !still() {
        return Ok(false);
    }
    let identity = serde_json::to_vec(item).unwrap_or_default();
    // SAFETY: the identity is alive for the call; the handle is ours.
    unsafe {
        CfUpdatePlaceholder(
            handle.0,
            None,
            Some(identity.as_ptr().cast()),
            identity.len() as u32,
            None,
            CF_UPDATE_FLAG_MARK_IN_SYNC,
            None,
            None,
        )
    }
    .map(|_| true)
}

/// Whether a path's name is one programs keep for their own scratch (never sent, cloud_local).
fn named_scratch(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(crate::cloud_local::scratch)
}

/// Whether a file here other than `besides` stands for Apple's `item`: one at its own name, in
/// the folder the first of `besides` is in. Then a delete or rename of the one in `besides` is
/// never done at Apple — it would delete or rename that file. A save that replaced the file
/// left it there (crate::vacated); this holds after the record of it is gone too.
fn held_elsewhere(item: &DriveItem, besides: &[&Path]) -> bool {
    let Some(dir) = besides.first().and_then(|p| p.parent()) else {
        return false;
    };
    named_on(std::slice::from_ref(item), Names::Windows)
        .into_iter()
        .any(|(name, _)| {
            let at = dir.join(name);
            !besides.iter().any(|b| same_place(b, &at))
                && identity_of(&at).is_some_and(|i| i.drivewsid == item.drivewsid)
        })
}

/// The Apple folder a folder here stands for: its placeholder's identity, or the root's (whose
/// registration carries none). `None` for a folder that is not one of ours.
pub(crate) fn folder_item(dir: &Path) -> Option<DriveItem> {
    match identity_of(dir) {
        Some(item) => Some(item),
        None if is_sync_root(dir) => Some(DriveItem {
            drivewsid: ROOT.to_string(),
            parent_id: None,
            name: String::new(),
            extension: None,
            kind: "FOLDER".into(),
            size: None,
            child_count: None,
            created_at: None,
            modified_at: None,
            etag: None,
            share: None,
        }),
        None => None,
    }
}

/// Every folder under `root` Windows holds whole (listed in an earlier run), by Apple's id: its
/// placeholder's identity, read without fetching anything. A folder still to be listed (recall
/// on open) is left alone: it is listed, and known, when it is first opened.
fn listed_before(root: &Path) -> Vec<(String, PathBuf)> {
    use std::os::windows::fs::MetadataExt;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_dir() || meta.file_attributes() & RECALL_ON_OPEN != 0 {
                continue;
            }
            let path = entry.path();
            if let Some(item) = identity_of(&path).filter(DriveItem::is_container) {
                out.push((item.drivewsid, path.clone()));
            }
            dirs.push(path);
        }
    }
    out
}

/// A placeholder's identity (the Apple item it was made from), read without fetching anything.
pub fn identity_of(path: &Path) -> Option<DriveItem> {
    let (state, identity) = placeholder_state(path)?;
    let _ = state;
    serde_json::from_slice(&identity?).ok()
}

/// `path` as Windows' own calls take it at any length: an absolute path gets the `\\?\` prefix
/// (`\\?\UNC\` for a share). Rust's own file functions add it themselves; the calls made
/// here directly (CreateFileW, CfCreatePlaceholders…) do not, and without it they refuse any
/// path past 260 characters — a deep folder (an Obsidian vault's plugins, say) then had its
/// files sent to iCloud but never marked in sync, "Sync pending" for good.
pub(crate) fn long_path(path: &Path) -> HSTRING {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let starts = |prefix: &str| {
        let p: Vec<u16> = prefix.encode_utf16().collect();
        wide.starts_with(&p)
    };
    let mut out: Vec<u16> = Vec::with_capacity(wide.len() + 8);
    if !path.is_absolute() || starts(r"\\?\") {
        out.extend_from_slice(&wide);
    } else if starts(r"\\") {
        // \\server\share\x → \\?\UNC\server\share\x
        out.extend(r"\\?\UNC".encode_utf16());
        out.extend_from_slice(&wide[1..]);
    } else {
        out.extend(r"\\?\".encode_utf16());
        out.extend_from_slice(&wide);
    }
    HSTRING::from_wide(&out)
}

/// Whether `path` is the cloud folder itself.
fn is_sync_root(path: &Path) -> bool {
    use windows::Storage::Provider::StorageProviderSyncRootManager;
    use windows::Storage::StorageFolder;
    StorageFolder::GetFolderFromPathAsync(&HSTRING::from(path.as_os_str()))
        .and_then(|op| op.join())
        .and_then(|f| StorageProviderSyncRootManager::GetSyncRootInformationForFolder(&f))
        .and_then(|info| info.Path())
        .and_then(|p| p.Path())
        .is_ok_and(|p| std::path::Path::new(&p.to_string_lossy()) == path)
}

/// A file or folder's placeholder state (whether it is in sync) and identity; `None` for a
/// plain file that is not a placeholder. Opened for its attributes only: nothing is fetched.
pub(crate) fn placeholder_state(path: &Path) -> Option<(CF_IN_SYNC_STATE, Option<Vec<u8>>)> {
    let handle = open_attributes(path).ok()?;
    let mut buf = vec![0u8; size_of::<CF_PLACEHOLDER_BASIC_INFO>() + 4096];
    let mut got = 0u32;
    // SAFETY: the buffer is as long as said; the handle is closed after.
    let read = unsafe {
        CfGetPlaceholderInfo(
            handle.0,
            CF_PLACEHOLDER_INFO_BASIC,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            Some(&mut got),
        )
    };
    if read.is_err() {
        return None;
    }
    // SAFETY: Windows wrote a CF_PLACEHOLDER_BASIC_INFO, its identity following it.
    let info = unsafe { &*buf.as_ptr().cast::<CF_PLACEHOLDER_BASIC_INFO>() };
    let len = info.FileIdentityLength as usize;
    let at = std::mem::offset_of!(CF_PLACEHOLDER_BASIC_INFO, FileIdentity);
    let identity = (len > 0 && at + len <= got as usize).then(|| buf[at..at + len].to_vec());
    Some((info.InSyncState, identity))
}

/// A handle that only reads attributes (folders too), closed when dropped.
pub(crate) struct Handle(pub windows::Win32::Foundation::HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: our own handle, closed once.
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

pub(crate) fn open_attributes(path: &Path) -> windows::core::Result<Handle> {
    use windows::Win32::Storage::FileSystem::*;
    // SAFETY: a path string alive for the call.
    unsafe {
        CreateFileW(
            &long_path(path),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map(Handle)
}

/// One placeholder's name, identity and metadata, kept alive while Windows reads them.
struct Placeholder {
    name: Vec<u16>,
    identity: Vec<u8>,
    meta: CF_FS_METADATA,
}

impl Placeholder {
    fn of(name: &str, item: &DriveItem, size: u64) -> Placeholder {
        let folder = item.is_container();
        let time = |secs: Option<i64>| secs.map_or(0, filetime);
        let modified = time(item.modified_at.or(item.created_at));
        Placeholder {
            name: name.encode_utf16().chain(Some(0)).collect(),
            // The item itself: a request for it is answered from this, with no lookup.
            identity: serde_json::to_vec(item).unwrap_or_default(),
            meta: CF_FS_METADATA {
                BasicInfo: FILE_BASIC_INFO {
                    CreationTime: time(item.created_at.or(item.modified_at)),
                    LastAccessTime: modified,
                    LastWriteTime: modified,
                    ChangeTime: modified,
                    FileAttributes: if folder {
                        FILE_ATTRIBUTE_DIRECTORY.0
                    } else {
                        FILE_ATTRIBUTE_NORMAL.0
                    },
                },
                FileSize: if folder { 0 } else { size as i64 },
            },
        }
    }

    /// The name as made, for a note.
    fn name(&self) -> String {
        String::from_utf16_lossy(self.name.strip_suffix(&[0]).unwrap_or(&self.name))
    }

    fn info(&self) -> CF_PLACEHOLDER_CREATE_INFO {
        CF_PLACEHOLDER_CREATE_INFO {
            RelativeFileName: PCWSTR(self.name.as_ptr()),
            FsMetadata: self.meta,
            FileIdentity: self.identity.as_ptr().cast(),
            FileIdentityLength: self.identity.len() as u32,
            // In sync as made. A folder is filled when it is first opened (FETCH_PLACEHOLDERS),
            // so it is never made as already populated.
            Flags: CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC,
            ..Default::default()
        }
    }
}

/// Seconds since 1970 as Windows' FILETIME: 100 ns ticks since 1601.
fn filetime(secs: i64) -> i64 {
    (secs + 11_644_473_600).saturating_mul(10_000_000)
}
