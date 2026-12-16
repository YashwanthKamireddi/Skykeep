//! Copies kept where other apps see them (#590), as iCloud for Windows keeps them on a PC: each
//! photo's original in `Pictures/Skykeep` and each iCloud Drive file in `Download/Skykeep`,
//! written by the app through MediaStore (no storage permission) and added to as iCloud changes.
//! The engine keeps the record of what was copied where (`backup_files`, the desktop backup's
//! own table, under the phone's own sources), so a copy is made once and a Drive file changed in
//! iCloud is written again in place. The app does the copying; nothing here touches storage.

use crate::{failed, Account, EngineError};
use quince_core::backup::{Copied, ORIGINAL, PHONE_DRIVE, PHONE_PHOTOS};
use quince_core::photos::Kind;

/// A photo whose original is not kept on the phone yet.
#[derive(uniffi::Record)]
pub struct KPhoto {
    pub id: String,
    /// The original's own name (`IMG_0001.HEIC`), or one made from its id and type.
    pub name: String,
    /// When it was taken, Unix seconds.
    pub taken_at: i64,
    /// A film: kept beside the photos, in Android's list of videos.
    pub video: bool,
    pub size: Option<i64>,
}

/// One copy kept: what it is a copy of, where it is (its MediaStore address), and which
/// version of it (a Drive file's etag).
#[derive(uniffi::Record)]
pub struct KCopy {
    pub item: String,
    pub uri: String,
    pub version: Option<String>,
}

/// How many photos have a copy kept on the phone, of how many there are to keep.
#[derive(uniffi::Record)]
pub struct KCount {
    pub kept: u64,
    pub total: u64,
}

/// Which copies: the photos', or iCloud Drive's.
#[derive(uniffi::Enum, Clone, Copy)]
pub enum KKind {
    Photos,
    Drive,
}

impl KKind {
    fn source(self) -> &'static str {
        match self {
            KKind::Photos => PHONE_PHOTOS,
            KKind::Drive => PHONE_DRIVE,
        }
    }
}

/// The original's own name, or one made from the photo's id and type: never empty, never a
/// path (whoever shared the photo chose its name).
fn name_of(p: &quince_core::photos::Photo) -> String {
    let given: String = p
        .filename
        .as_deref()
        .unwrap_or_default()
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '\0') && !c.is_control())
        .collect();
    let given = given.trim().trim_start_matches('.');
    if !given.is_empty() {
        return given.to_string();
    }
    let ext = match p.uti.as_deref() {
        Some("public.heic") => "HEIC",
        Some("public.png") => "PNG",
        Some("com.apple.quicktime-movie") => "MOV",
        Some("public.mpeg-4") => "MP4",
        _ if p.kind == Kind::Video => "MOV",
        _ => "JPG",
    };
    let stem: String =
        p.id.chars()
            .filter(char::is_ascii_alphanumeric)
            .take(16)
            .collect();
    format!("IMG_{stem}.{ext}")
}

#[uniffi::export]
impl Account {
    /// Up to `limit` photos with no copy kept on the phone, newest first (what was just taken is
    /// kept soonest): the library's, the Shared Library's too, none hidden or in Recently
    /// Deleted. `skip`: photos left for a later run.
    pub fn keep_photos_due(
        &self,
        limit: u32,
        skip: Vec<String>,
    ) -> Result<Vec<KPhoto>, EngineError> {
        let (lock, _) = self.library()?;
        let photos = crate::runtime()
            .block_on(async {
                let mut l = lock.lock().await;
                l.keep_phone_own()?;
                l.pending_for(PHONE_PHOTOS, false, limit as usize, &skip)
            })
            .map_err(failed)?;
        Ok(photos
            .iter()
            .map(|p| KPhoto {
                name: name_of(p),
                id: p.id.clone(),
                taken_at: p.taken_at,
                video: p.kind == Kind::Video,
                size: p.size,
            })
            .collect())
    }

    /// How many photos have a copy kept on the phone, of all there are to keep.
    pub fn keep_photos_count(&self) -> Result<KCount, EngineError> {
        let (lock, _) = self.library()?;
        let p = crate::runtime()
            .block_on(async { lock.lock().await.progress_for(PHONE_PHOTOS, false) })
            .map_err(failed)?;
        Ok(KCount {
            kept: u64::try_from(p.copied).unwrap_or(0),
            total: u64::try_from(p.total).unwrap_or(0),
        })
    }

    /// Every copy recorded of `kind`.
    pub fn keep_copies(&self, kind: KKind) -> Result<Vec<KCopy>, EngineError> {
        let (lock, _) = self.library()?;
        let copies = crate::runtime()
            .block_on(async { lock.lock().await.copied_of(kind.source()) })
            .map_err(failed)?;
        Ok(copies
            .into_iter()
            .map(|c| KCopy {
                item: c.item,
                uri: c.path,
                version: c.version,
            })
            .collect())
    }

    /// A copy made (or written again) at `uri`: recorded the moment it is whole, so it is never
    /// made twice.
    pub fn keep_done(
        &self,
        kind: KKind,
        item: String,
        uri: String,
        size: i64,
        version: Option<String>,
    ) -> Result<(), EngineError> {
        let (lock, _) = self.library()?;
        crate::runtime()
            .block_on(async {
                lock.lock().await.backup_copied(&[Copied {
                    source: kind.source().to_string(),
                    item,
                    part: ORIGINAL.to_string(),
                    path: uri,
                    size,
                    version,
                }])
            })
            .map_err(failed)
    }

    /// Copies let go of: made again on the next run (the setting turned on again after the
    /// person removed some).
    pub fn keep_forget(&self, kind: KKind, items: Vec<String>) -> Result<(), EngineError> {
        let (lock, _) = self.library()?;
        let items: Vec<(String, String)> = items
            .into_iter()
            .map(|i| (kind.source().to_string(), i))
            .collect();
        crate::runtime()
            .block_on(async { lock.lock().await.backup_forget(&items) })
            .map_err(failed)
    }
}
