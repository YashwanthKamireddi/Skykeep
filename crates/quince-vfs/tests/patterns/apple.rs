//! A stand-in for Apple's iCloud Drive, as the save tests (patterns) need it: every file's id,
//! version and bytes; a write over a version that is no longer the file's refused, as Apple
//! refuses it (OP_LOCK_FAILURE, probe drive_modify_in_place); a listing that can lag Apple's own
//! writes (#593); and the app's library as Apple's folder was last listed, so a change made on
//! another device reaches this computer only when something lists the folder.

use quince_core::drive::DriveItem;
use quince_vfs::{Fut, Remote, Store, ROOT};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The document's id at Apple, whatever the program calls it.
pub const DOC: &str = "FILE::com.apple.CloudDocs::doc";
/// A file beside it that no save may touch.
pub const OTHER: &str = "Other.txt";
/// What Apple holds of the document before any save here.
pub const BEFORE: &[u8] = b"as it was in iCloud\n";
/// Another device's save of it.
pub const THEIRS: &[u8] = b"saved on the iPhone meanwhile\n";

/// Apple's iCloud Drive (one folder, the top), and the library the app keeps of it.
#[derive(Default)]
pub struct Cloud {
    pub files: Mutex<Vec<DriveItem>>,
    pub bytes: Mutex<HashMap<String, Vec<u8>>>,
    /// Apple's folder as last listed: what the app's library holds, and the folder shows.
    pub library: Mutex<Vec<DriveItem>>,
    /// Every state Apple's folder was in, and since when: what a listing behind its writes shows.
    pub history: Mutex<Vec<(Instant, Vec<DriveItem>)>>,
    /// How far behind Apple's own writes its listing is (#593); none by default.
    pub lag: Mutex<Duration>,
    /// How long an upload or a write into a file takes.
    pub slow: Mutex<Duration>,
    /// Every change Apple made, in order: "upload <name>", "replace <name>", "rename <from> <to>",
    /// "delete <name>".
    pub log: Mutex<Vec<String>>,
    /// Writes Apple refused, the file being at another version by then: nothing changed.
    pub refused: Mutex<Vec<String>>,
    pub next: Mutex<u32>,
}

pub fn item(id: &str, name: &str, size: usize, etag: &str) -> DriveItem {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_string())),
        _ => (name.to_string(), None),
    };
    DriveItem {
        drivewsid: id.into(),
        parent_id: Some(ROOT.into()),
        name: stem,
        extension: ext,
        kind: "FILE".into(),
        size: Some(size as i64),
        child_count: None,
        created_at: Some(1_790_000_000),
        modified_at: Some(1_790_000_000),
        etag: Some(etag.into()),
        share: None,
    }
}

/// The date a file sent is filed under at Apple: the file's own, as add_file and modify_file
/// take it ("mtime", quince_icloud::drive), in whole seconds as the library lists it.
fn date_of(path: &Path) -> Option<i64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    let secs = at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

impl Cloud {
    /// Apple with `doc` holding `BEFORE` (when given), and `Other.txt`, the library in step.
    pub fn with(doc: Option<&str>) -> Arc<Cloud> {
        let cloud = Arc::new(Cloud::default());
        if let Some(name) = doc {
            cloud.put(item(DOC, name, BEFORE.len(), "v1"), BEFORE);
        }
        cloud.put(
            item("FILE::com.apple.CloudDocs::other", OTHER, 3, "v1"),
            b"hi\n",
        );
        cloud.sync();
        cloud
    }

    pub fn put(&self, it: DriveItem, bytes: &[u8]) {
        self.bytes
            .lock()
            .unwrap()
            .insert(it.drivewsid.clone(), bytes.to_vec());
        self.files.lock().unwrap().push(it);
        self.remember();
    }

    pub fn etag(&self) -> String {
        let mut n = self.next.lock().unwrap();
        *n += 1;
        format!("v{}", *n + 1)
    }

    /// Apple's folder as it is now, kept for a listing behind it.
    pub fn remember(&self) {
        let now = self.files.lock().unwrap().clone();
        self.history.lock().unwrap().push((Instant::now(), now));
    }

    /// What a listing shows: the newest state at least `lag` old.
    pub fn listed(&self) -> Vec<DriveItem> {
        let lag = *self.lag.lock().unwrap();
        let history = self.history.lock().unwrap();
        history
            .iter()
            .rev()
            .find(|(at, _)| at.elapsed() >= lag)
            .or(history.first())
            .map(|(_, files)| files.clone())
            .unwrap_or_default()
    }

    /// The app's own sync of the folder: the library brought up to Apple.
    pub fn sync(&self) {
        *self.library.lock().unwrap() = self.files.lock().unwrap().clone();
    }

    /// Another device saves the document: a new version at Apple, which this computer learns of
    /// only when it next lists the folder.
    pub fn saved_elsewhere(&self) {
        let etag = self.etag();
        let mut files = self.files.lock().unwrap();
        let doc = files.iter_mut().find(|f| f.drivewsid == DOC).unwrap();
        doc.etag = Some(etag);
        doc.size = Some(THEIRS.len() as i64);
        self.bytes
            .lock()
            .unwrap()
            .insert(DOC.into(), THEIRS.to_vec());
        drop(files);
        self.remember();
    }

    pub fn said(&self, what: String) {
        self.log.lock().unwrap().push(what);
    }

    pub fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    pub fn names(&self) -> Vec<String> {
        let mut n: Vec<String> = self
            .files
            .lock()
            .unwrap()
            .iter()
            .map(DriveItem::display_name)
            .collect();
        n.sort();
        n
    }

    pub fn file(&self, name: &str) -> Option<DriveItem> {
        self.files
            .lock()
            .unwrap()
            .iter()
            .find(|f| f.display_name() == name)
            .cloned()
    }

    pub fn bytes_of(&self, name: &str) -> Option<Vec<u8>> {
        let id = self.file(name)?.drivewsid;
        self.bytes.lock().unwrap().get(&id).cloned()
    }
}

pub struct Apple(pub Arc<Cloud>);
pub struct Library(pub Arc<Cloud>);

impl Store for Library {
    fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
        (folder == ROOT).then(|| self.0.library.lock().unwrap().clone())
    }
}

impl Remote for Apple {
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let items = if folder == ROOT {
            self.0.listed()
        } else {
            Vec::new()
        };
        // Kept, as the app keeps every listing: the folder shows it from now on.
        if folder == ROOT {
            *self.0.library.lock().unwrap() = items.clone();
        }
        Box::pin(async move { Ok(items) })
    }

    fn read(&self, it: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
        let all = self
            .0
            .bytes
            .lock()
            .unwrap()
            .get(&it.drivewsid)
            .cloned()
            .unwrap_or_default();
        let from = (offset as usize).min(all.len());
        let to = (offset.saturating_add(len) as usize).min(all.len());
        let part = all[from..to].to_vec();
        Box::pin(async move { Ok(part) })
    }

    fn upload(&self, _folder: &DriveItem, path: &Path) -> quince_vfs::Sends<DriveItem> {
        let bytes = std::fs::read(path).unwrap();
        let dated = date_of(path);
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        let (cloud, slow) = (Arc::clone(&self.0), *self.0.slow.lock().unwrap());
        quince_vfs::sends(async move {
            tokio::time::sleep(slow).await;
            // A name taken is filed as "name 2", as Apple files it.
            let mut filed = name.clone();
            if cloud.file(&filed).is_some() {
                filed = match name.rsplit_once('.') {
                    Some((s, e)) => format!("{s} 2.{e}"),
                    None => format!("{name} 2"),
                };
            }
            cloud.said(format!("upload {filed}"));
            let n = cloud.etag();
            let mut made = item(
                &format!("FILE::com.apple.CloudDocs::up-{n}"),
                &filed,
                bytes.len(),
                &n,
            );
            made.modified_at = dated;
            cloud.put(made.clone(), &bytes);
            Ok(made)
        })
    }

    /// New contents into the same file, at the version named, or refused (Apple's
    /// OP_LOCK_FAILURE) when the file is at another by the time the write lands.
    fn replace(&self, it: &DriveItem, path: &Path) -> quince_vfs::Sends<Option<DriveItem>> {
        let bytes = std::fs::read(path).unwrap();
        let dated = date_of(path);
        let (cloud, it, slow) = (
            Arc::clone(&self.0),
            it.clone(),
            *self.0.slow.lock().unwrap(),
        );
        quince_vfs::sends(async move {
            tokio::time::sleep(slow).await;
            let etag = cloud.etag();
            let mut files = cloud.files.lock().unwrap();
            let Some(now) = files.iter_mut().find(|f| f.drivewsid == it.drivewsid) else {
                return Err("no such file".to_string());
            };
            if now.etag != it.etag {
                cloud
                    .refused
                    .lock()
                    .unwrap()
                    .push(format!("replace {}", it.display_name()));
                return Ok(None);
            }
            now.etag = Some(etag);
            now.size = Some(bytes.len() as i64);
            now.modified_at = dated;
            let now = now.clone();
            drop(files);
            cloud
                .bytes
                .lock()
                .unwrap()
                .insert(now.drivewsid.clone(), bytes);
            cloud.said(format!("replace {}", now.display_name()));
            cloud.remember();
            Ok(Some(now))
        })
    }

    fn rename(&self, it: &DriveItem, name: &str) -> Fut<()> {
        // A name taken is refused, as Apple refuses it.
        if self
            .0
            .file(name)
            .is_some_and(|f| f.drivewsid != it.drivewsid)
        {
            return Box::pin(async { Err("name taken".to_string()) });
        }
        let etag = self.0.etag();
        let mut was = None;
        for f in self
            .0
            .files
            .lock()
            .unwrap()
            .iter_mut()
            .filter(|f| f.drivewsid == it.drivewsid)
        {
            was = Some(f.display_name());
            let renamed = item(&f.drivewsid, name, f.size.unwrap_or(0) as usize, &etag);
            *f = renamed;
        }
        if let Some(was) = was {
            self.0.said(format!("rename {was} {name}"));
            self.0.remember();
        }
        Box::pin(async { Ok(()) })
    }

    fn delete(&self, it: &DriveItem) -> Fut<()> {
        let mut files = self.0.files.lock().unwrap();
        let before = files.len();
        files.retain(|f| f.drivewsid != it.drivewsid);
        let gone = files.len() != before;
        drop(files);
        if gone {
            self.0.said(format!("delete {}", it.display_name()));
            self.0.remember();
        }
        Box::pin(async { Ok(()) })
    }
}
