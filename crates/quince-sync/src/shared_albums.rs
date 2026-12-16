//! Photos added to a Shared Album, as icloud.com's Add to Shared Album adds them: shown in the
//! album at once (`record_add`), laid back over every read of the album until Apple has them
//! (`lay`), and sent behind (`send`) through the outbox, so an add made offline, or cut off by a
//! quit, is never lost and never shown undone by a read.
//!
//! Apple copies a library's photos into an album itself: one `records/copy/start` naming the
//! photos, the job asked about until it is done, then the album's post for them (a `CPLPost`
//! named as the batch) made. Each copy keeps its photo's name, so a photo shown in the album
//! before Apple has copied it is the very one Apple's copy becomes.

use crate::library_lock::LibraryLock;
use crate::queue::{json, unreadable};
use quince_core::Library;
use quince_icloud::cloudkit::Database;
use quince_icloud::shared_collections::{Copying, Place};
use quince_icloud::Error;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// The outbox's word for photos being added to a shared album.
pub const SHARED_ADD: &str = "sharedAdd";

/// The outbox's word for a shared album's post still to be made for photos uploaded into it.
pub const SHARED_POST: &str = "sharedPost";

/// A post owed to a shared album: photos uploaded straight into it (as `batch`, at `at`
/// milliseconds) are in its zone, but show to the people it is shared with only under a post.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedPost {
    pub zone: String,
    pub batch: String,
    pub at: i64,
}

/// A post that could not be made at once, queued: sent again until Apple has it.
pub fn record_post(l: &mut Library, post: &SharedPost) -> quince_core::Result<()> {
    l.outbox_append(crate::photos::PHOTOS, &post.zone, SHARED_POST, &json(post)?)?;
    Ok(())
}

/// A queued post sent. A post made already is as good; an album gone since needs none.
pub async fn send_post(
    library: &LibraryLock,
    pending: &quince_core::outbox::Pending,
    apple: &impl Apple,
) -> Result<(), Error> {
    let post: SharedPost = serde_json::from_str(&pending.payload).map_err(|e| unreadable(&e))?;
    let Some(album) = library
        .lock()
        .await
        .shared_albums()?
        .into_iter()
        .find(|a| a.zone == post.zone)
    else {
        return Ok(());
    };
    apple.post(&place_of(&album), &post.batch, post.at).await
}

/// Where a shared album lives: this account's own database for one it made, the shared one
/// for one it joined.
#[must_use]
pub fn place_of(album: &quince_core::shared::SharedAlbum) -> Place {
    Place {
        database: if album.owned() {
            Database::Private
        } else {
            Database::Shared
        },
        zone: album.zone.clone(),
        owner: album.owner.clone(),
    }
}

/// The most photos one add carries, one copy job each: as many as icloud.com's selection
/// limit lets one add hold.
const AT_ONCE: usize = 200;

/// One add waiting for Apple: these library photos into the album in `zone`, as the batch
/// `batch` (the post they arrive in). `job` is Apple's copy once started, kept so an add cut
/// off after Apple took it is asked about rather than copied again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedAdd {
    pub zone: String,
    pub batch: String,
    /// When it was made, milliseconds: the post's time.
    pub at: i64,
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}

/// Photos of the library put in an album this account made, shown there at once and queued for
/// Apple. Photos the album holds already, ones not in the library (or in a Shared Library, whose
/// photos Apple copies another way, not proven here) are left out. Answers the photos added.
pub fn record_add(
    l: &mut Library,
    zone: &str,
    ids: &[String],
    at_ms: i64,
) -> quince_core::Result<Vec<quince_core::photos::Photo>> {
    l.atomically(|l| {
        let owned = l
            .shared_albums()?
            .into_iter()
            .any(|a| a.zone == zone && a.owned());
        if !owned {
            return Ok(Vec::new());
        }
        let there = l.in_shared_album(zone, ids)?;
        let mut added = Vec::new();
        for id in ids {
            if there.contains(id)
                || added
                    .iter()
                    .any(|p: &quince_core::photos::Photo| p.id == *id)
            {
                continue;
            }
            if l.shared_library_of(id)?.is_some() {
                continue;
            }
            if let Some(p) = l.photo(id)?.filter(|p| !p.deleted) {
                added.push(p);
            }
        }
        for chunk in added.chunks(AT_ONCE) {
            let change = SharedAdd {
                zone: zone.to_string(),
                batch: uuid::Uuid::new_v4().to_string(),
                at: at_ms,
                ids: chunk.iter().map(|p| p.id.clone()).collect(),
                job: None,
            };
            l.outbox_append(crate::photos::PHOTOS, zone, SHARED_ADD, &json(&change)?)?;
        }
        l.put_shared_album_photos(zone, &added)?;
        Ok(added)
    })
}

/// Every add still waiting laid over the albums as a read stored them: its photos shown in the
/// album until Apple's copy of them is read there in their place.
/// An album gone since (deleted, or ended) has nothing laid in it.
pub fn lay(l: &mut Library) -> quince_core::Result<()> {
    let albums = l.shared_albums()?;
    for w in l.outbox_pending(crate::photos::PHOTOS)? {
        if w.kind != SHARED_ADD {
            continue;
        }
        let Ok(change) = serde_json::from_str::<SharedAdd>(&w.payload) else {
            continue;
        };
        if !albums.iter().any(|a| a.zone == change.zone) {
            continue;
        }
        let mut photos = Vec::new();
        for id in &change.ids {
            if let Some(p) = l.photo(id)? {
                photos.push(p);
            }
        }
        l.put_shared_album_photos(&change.zone, &photos)?;
    }
    Ok(())
}

/// What `send` asks of Apple: in the real app, the album's database through
/// `quince_icloud::shared_collections`; in tests, a stand-in.
pub trait Apple {
    /// The zone the library's own photos are in.
    fn library_zone(&self) -> impl std::future::Future<Output = String> + Send;
    fn start(
        &self,
        place: &Place,
        source_zone: &str,
        ids: &[String],
        batch: &str,
    ) -> impl std::future::Future<Output = Result<String, Error>> + Send;
    fn status(
        &self,
        place: &Place,
        job: &str,
    ) -> impl std::future::Future<Output = Result<Copying, Error>> + Send;
    fn post(
        &self,
        place: &Place,
        batch: &str,
        at_ms: i64,
    ) -> impl std::future::Future<Output = Result<(), Error>> + Send;
}

/// Apple itself, with the session `(http, root, params)`.
pub struct Live<'a> {
    pub http: &'a reqwest::Client,
    pub root: &'a str,
    pub params: Vec<(String, String)>,
}

impl Apple for Live<'_> {
    async fn library_zone(&self) -> String {
        quince_icloud::photos::library_zone(&quince_icloud::cloudkit::ZoneClient::new(
            self.http,
            self.root,
            quince_icloud::photos::CONTAINER,
            self.params.clone(),
        ))
        .await
    }
    async fn start(
        &self,
        place: &Place,
        source_zone: &str,
        ids: &[String],
        batch: &str,
    ) -> Result<String, Error> {
        quince_icloud::shared_collections::copy_into(
            self.http,
            self.root,
            self.params.clone(),
            place,
            source_zone,
            ids,
            batch,
        )
        .await
    }
    async fn status(&self, place: &Place, job: &str) -> Result<Copying, Error> {
        quince_icloud::shared_collections::copy_status(
            self.http,
            self.root,
            self.params.clone(),
            place,
            job,
        )
        .await
    }
    async fn post(&self, place: &Place, batch: &str, at_ms: i64) -> Result<(), Error> {
        quince_icloud::shared_collections::post(
            self.http,
            self.root,
            self.params.clone(),
            place,
            batch,
            at_ms,
        )
        .await
    }
}

/// How often a copy is asked about, and for how long before the queue comes back to it.
const ASK_EVERY: Duration = Duration::from_millis(1500);
const ASK_FOR: u32 = 40;

/// One queued add sent: the copy started (and its job kept at once, so a quit after Apple took
/// it never copies the photos twice), asked about until Apple has copied them, then their post
/// made. A copy still going after a minute is left to the queue's next round. Apple turning it
/// down takes the photos back out of the album and says why; an album gone since has nothing
/// left to add to.
pub async fn send(
    library: &LibraryLock,
    pending: quince_core::outbox::Pending,
    apple: &impl Apple,
) -> Result<(), Error> {
    let mut change: SharedAdd =
        serde_json::from_str(&pending.payload).map_err(|e| unreadable(&e))?;
    let Some(album) = library
        .lock()
        .await
        .shared_albums()?
        .into_iter()
        .find(|a| a.zone == change.zone)
    else {
        return Ok(());
    };
    let place = place_of(&album);
    let job = match change.job.clone() {
        Some(job) => job,
        None => {
            let source = apple.library_zone().await;
            let job = match apple
                .start(&place, &source, &change.ids, &change.batch)
                .await
            {
                Ok(job) => job,
                Err(e) if crate::queue::transient(&e, pending.faults) => return Err(e),
                Err(e) => return refuse(library, &change, &e.to_string()).await,
            };
            change.job = Some(job.clone());
            library
                .lock()
                .await
                .outbox_narrow(pending.id, &json(&change)?)?;
            job
        }
    };
    for _ in 0..ASK_FOR {
        match apple.status(&place, &job).await? {
            Copying::Working(_) => tokio::time::sleep(ASK_EVERY).await,
            Copying::Done => {
                return apple.post(&place, &change.batch, change.at).await;
            }
            Copying::Failed(why) => {
                let words = if why == "QUOTA_EXCEEDED" {
                    "There isn\u{2019}t enough iCloud storage to add these photos.".to_string()
                } else {
                    format!("iCloud couldn\u{2019}t add these photos to the album ({why}).")
                };
                return refuse(library, &change, &words).await;
            }
        }
    }
    Err(Error::Busy(Some(Duration::from_secs(10))))
}

/// Turned down: the photos shown in the album taken out again, and Apple's reason said.
async fn refuse(library: &LibraryLock, change: &SharedAdd, why: &str) -> Result<(), Error> {
    library
        .lock()
        .await
        .forget_shared_album_photos(&change.zone, &change.ids)?;
    Err(Error::Refused(why.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::drain;
    use quince_core::photos::{Kind, Photo};
    use quince_core::shared::SharedAlbum;
    use std::sync::Mutex as Plain;

    fn photo(id: &str) -> Photo {
        Photo {
            id: id.into(),
            master: format!("m-{id}"),
            taken_at: 1_700_000_000,
            added_at: None,
            kind: Kind::Image,
            width: 4032,
            height: 3024,
            duration: None,
            filename: Some(format!("{id}.jpg")),
            size: Some(1),
            uti: Some("public.jpeg".into()),
            favorite: false,
            hidden: false,
            deleted: false,
            deleted_at: None,
            subtype: 0,
            change_tag: None,
            expunge_at: None,
            title: None,
            caption: None,
            rating: 0,
            keywords: Vec::new(),
            latitude: None,
            longitude: None,
            rendered: 0,
            burst: None,
            burst_pick: false,
            burst_count: 0,
            live_size: None,
        }
    }

    fn album(zone: &str, database: &str) -> SharedAlbum {
        SharedAlbum {
            zone: zone.into(),
            database: database.into(),
            owner: (database == "shared").then(|| "_other".into()),
            title: Some("Trip".into()),
            expires_at: None,
            count: 0,
            cover: None,
        }
    }

    /// His library (a, b, and c in Recently Deleted), an album he made holding x, and one he
    /// was invited to.
    fn library() -> LibraryLock {
        let mut l = Library::in_memory().unwrap();
        let mut c = photo("c");
        c.deleted = true;
        l.put_photos(&[photo("a"), photo("b"), c, photo("x")])
            .unwrap();
        l.put_shared_album(&album("SC-MINE", "private"), &[photo("x")], None)
            .unwrap();
        l.put_shared_album(&album("SC-THEIRS", "shared"), &[], None)
            .unwrap();
        LibraryLock::new(l, None)
    }

    fn shown(l: &Library, zone: &str) -> Vec<String> {
        let mut ids: Vec<String> = l
            .shared_album_photos(zone)
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        ids.sort();
        ids
    }

    /// A pretend Apple: notes each request; its copy answers as `copying` says, after
    /// `unreachable` status requests that could not reach it.
    struct Fake {
        calls: Plain<Vec<String>>,
        copying: Copying,
        unreachable: Plain<u32>,
    }

    impl Fake {
        fn new(copying: Copying) -> Self {
            Self {
                calls: Plain::new(Vec::new()),
                copying,
                unreachable: Plain::new(0),
            }
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Apple for Fake {
        async fn library_zone(&self) -> String {
            "PrimarySync".into()
        }
        async fn start(
            &self,
            place: &Place,
            source_zone: &str,
            ids: &[String],
            _batch: &str,
        ) -> Result<String, Error> {
            self.calls.lock().unwrap().push(format!(
                "start {source_zone}->{} {}",
                place.zone,
                ids.join(",")
            ));
            Ok("JOB".into())
        }
        async fn status(&self, _place: &Place, job: &str) -> Result<Copying, Error> {
            self.calls.lock().unwrap().push(format!("status {job}"));
            let mut left = self.unreachable.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                return Err(Error::Busy(None));
            }
            Ok(self.copying.clone())
        }
        async fn post(&self, place: &Place, batch: &str, _at: i64) -> Result<(), Error> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("post {} {}", place.zone, batch.len()));
            Ok(())
        }
    }

    async fn drained(lib: &LibraryLock, apple: &Fake) -> crate::queue::Report {
        let pass = tokio::sync::Mutex::new(());
        drain(lib, crate::photos::PHOTOS, &pass, |p| send(lib, p, apple)).await
    }

    /// Photos added to an album he made show there at once, stay shown over a read of the album
    /// that doesn't have them yet, and go to Apple as one copy and its post. Ones the album has
    /// already, ones in Recently Deleted, and any album he was only invited to are left out.
    #[tokio::test]
    async fn an_add_shows_at_once_and_stays_until_apple_has_it() {
        let lib = library();
        {
            let mut l = lib.lock().await;
            let ids = ["a", "b", "c", "x"].map(String::from);
            let added = record_add(&mut l, "SC-MINE", &ids, 1).unwrap();
            assert_eq!(
                added.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
                ["a", "b"]
            );
            assert!(record_add(&mut l, "SC-THEIRS", &ids, 1).unwrap().is_empty());
            assert_eq!(shown(&l, "SC-MINE"), ["a", "b", "x"]);
            // A read of the album from before Apple copied them, then what is waiting laid over.
            l.put_shared_album(&album("SC-MINE", "private"), &[photo("x")], None)
                .unwrap();
            lay(&mut l).unwrap();
            assert_eq!(shown(&l, "SC-MINE"), ["a", "b", "x"]);
        }
        let apple = Fake::new(Copying::Done);
        let report = drained(&lib, &apple).await;
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert_eq!(
            apple.calls(),
            [
                "start PrimarySync->SC-MINE a,b",
                "status JOB",
                "post SC-MINE 36"
            ]
        );
        assert!(lib
            .lock()
            .await
            .outbox_pending(crate::photos::PHOTOS)
            .unwrap()
            .is_empty());
    }

    /// A copy Apple has started is asked about again after Apple was out of reach, never
    /// started a second time: the photos would be copied twice.
    #[tokio::test]
    async fn a_copy_started_is_never_started_again() {
        let lib = library();
        record_add(&mut *lib.lock().await, "SC-MINE", &["a".to_string()], 1).unwrap();
        let apple = Fake::new(Copying::Done);
        *apple.unreachable.lock().unwrap() = 1;
        drained(&lib, &apple).await;
        let kept: SharedAdd = serde_json::from_str(
            &lib.lock()
                .await
                .outbox_pending(crate::photos::PHOTOS)
                .unwrap()[0]
                .payload,
        )
        .unwrap();
        assert_eq!(
            kept.job.as_deref(),
            Some("JOB"),
            "the job is kept as soon as Apple names it"
        );
        drained(&lib, &apple).await;
        let starts = apple
            .calls()
            .iter()
            .filter(|c| c.starts_with("start"))
            .count();
        assert_eq!(starts, 1, "{:?}", apple.calls());
        assert!(apple.calls().last().unwrap().starts_with("post"));
    }

    /// Apple turning the copy down (out of storage) takes the photos back out of the album and
    /// says why, in words.
    #[tokio::test]
    async fn a_refused_copy_takes_the_photos_back_out() {
        let lib = library();
        record_add(&mut *lib.lock().await, "SC-MINE", &["a".to_string()], 1).unwrap();
        let apple = Fake::new(Copying::Failed("QUOTA_EXCEEDED".into()));
        let report = drained(&lib, &apple).await;
        assert_eq!(report.refused.len(), 1);
        assert!(
            report.refused[0].1.contains("iCloud storage"),
            "{:?}",
            report.refused
        );
        let l = lib.lock().await;
        assert_eq!(shown(&l, "SC-MINE"), ["x"]);
        assert!(!apple.calls().iter().any(|c| c.starts_with("post")));
    }
}
