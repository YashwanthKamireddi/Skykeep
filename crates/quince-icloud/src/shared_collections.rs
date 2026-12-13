//! Shared Albums as Apple keeps them since iOS 27: "shared collections", each a CloudKit zone
//! of its own in Photos' container (`SharedCollection-<UUID>`), holding the same photo records
//! as the library (a `CPLAsset` and its `CPLMaster` per photo) and a `cloudkit.share` naming
//! the album — its title, when it expires, how it may be viewed. An album this account made is
//! in its private database; one it was invited to is in the shared database, in a zone the
//! other account owns. The older `sharedstreams` service (`shared_albums`) knows none of them:
//! it answers an empty list for an album icloud.com shows. Mapped live 2026-11-05 (see
//! docs/icloud-web/photos.md).
//!
//! An album is small (Apple caps one at a few thousand photos), so it is read whole whenever
//! its change feed says it changed: what Apple has now is what the album holds, nothing kept
//! from an older read can linger, and no half-read album is ever shown.

use crate::cloudkit::{field, Database, ZoneClient};
use crate::photos::{links_with_edit, photo_of, Links, CONTAINER};
use crate::Result;
use quince_core::photos::Photo;
use serde_json::Value;
use std::collections::HashMap;

/// The zones of the new Shared Albums are named so.
pub const ZONE_PREFIX: &str = "SharedCollection-";

/// Where one shared album lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub database: Database,
    pub zone: String,
    /// The account that owns it, for one shared with this account.
    pub owner: Option<String>,
}

impl Place {
    /// Made by this account (in its own database), rather than joined.
    #[must_use]
    pub fn owned(&self) -> bool {
        self.database == Database::Private
    }
}

/// A shared album, as its `cloudkit.share` describes it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    pub title: Option<String>,
    /// When Apple ends the album, unix seconds ("Expires November 19").
    pub expires_at: Option<i64>,
}

/// One whole read of a shared album.
pub struct Read {
    pub about: About,
    pub photos: Vec<Photo>,
    /// Every photo's picture links, by master, as the library keeps them for its own photos.
    pub links: HashMap<String, Links>,
    /// Where the album's change feed stands now: asked next time whether anything changed.
    pub token: Option<String>,
}

fn client<'a>(
    http: &'a reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    place: &Place,
) -> ZoneClient<'a> {
    ZoneClient::new(http, ckdatabasews_root, CONTAINER, params)
        .in_database(place.database)
        .owned_by(place.owner.clone())
}

/// Every shared album this account made or was invited to.
pub async fn places(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
) -> Result<Vec<Place>> {
    let mut out = Vec::new();
    for database in [Database::Private, Database::Shared] {
        let ids = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params.clone())
            .in_database(database)
            .zone_ids()
            .await?;
        out.extend(
            ids.into_iter()
                .filter(|(name, _)| name.starts_with(ZONE_PREFIX))
                .map(|(zone, owner)| Place {
                    database,
                    zone,
                    owner,
                }),
        );
    }
    Ok(out)
}

/// Whether the album changed since `token`, and the token to keep. With no token held, or one
/// Apple no longer takes, it has (it is to be read whole).
pub async fn changed(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    place: &Place,
    token: Option<&str>,
) -> Result<bool> {
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return Ok(true);
    };
    match client(http, ckdatabasews_root, params, place)
        .changes(&place.zone, Some(token))
        .await
    {
        Ok(page) => Ok(!page.records.is_empty() || page.more_coming),
        Err(crate::Error::ReauthRequired) => Err(crate::Error::ReauthRequired),
        // A cursor Apple refuses (expired) or anything odd about it: read whole, which is
        // always right.
        Err(_) => Ok(true),
    }
}

/// The album read whole: what it is called, every photo in it, and their links.
pub async fn read(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    place: &Place,
) -> Result<Read> {
    let walk = client(http, ckdatabasews_root, params, place)
        .all_records(&place.zone, None)
        .await?;
    let (about, photos, links) = parse(&walk.records);
    Ok(Read {
        about,
        photos,
        links,
        token: walk.token,
    })
}

/// An album's records as its title, expiry, photos and their links. A photo's asset without
/// its master (or a master without an asset) is no photo yet, and is left out; deleted records
/// are simply absent from a whole read.
#[must_use]
pub fn parse(records: &[Value]) -> (About, Vec<Photo>, HashMap<String, Links>) {
    let live = || {
        records
            .iter()
            .filter(|r| r.get("deleted").and_then(Value::as_bool) != Some(true))
    };
    let masters: HashMap<String, &Value> = live()
        .filter(|r| field::record_type(r).as_deref() == Some("CPLMaster"))
        .filter_map(|r| Some((field::record_name(r)?, r)))
        .collect();
    let mut about = About::default();
    let mut photos = Vec::new();
    let mut links = HashMap::new();
    for r in live() {
        match field::record_type(r).as_deref() {
            Some("cloudkit.share") => {
                about.title = field::string(r, "cloudkit.title").filter(|t| !t.trim().is_empty());
                about.expires_at = field::timestamp_seconds(r, "expiryDate");
            }
            Some("CPLAsset") => {
                let Some(master) = field::reference(r, "masterRef").and_then(|m| masters.get(&m))
                else {
                    continue;
                };
                if let Some(photo) = photo_of(r, master) {
                    links.insert(photo.master.clone(), links_with_edit(Some(r), master));
                    photos.push(photo);
                }
            }
            _ => {}
        }
    }
    // Newest first, as an album shows them; ties by id so the order is the same every read.
    photos.sort_by(|a, b| b.taken_at.cmp(&a.taken_at).then(a.id.cmp(&b.id)));
    (about, photos, links)
}

/// The share every album's zone carries (`cloudkit.zoneshare`): what a copy into an album is
/// shared under.
pub const SHARE_NAME: &str = "cloudkit.zoneshare";

/// Where a copy of photos into an album stands, as `records/copy/status` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copying {
    /// Apple still copying: how many records it has done.
    Working(i64),
    Done,
    /// It couldn't: Apple's reason (`QUOTA_EXCEEDED` when out of iCloud storage).
    Failed(String),
}

/// Photos of the library copied into an album, as icloud.com's Add to Shared Album does it: one
/// `records/copy/start` on the album's database naming the photos' assets in their own zone
/// (`source_zone`, the library's), the album's zone, its share, and the batch — the album's
/// post the photos arrive in, named the same ([`post`]). Apple copies them behind; answers the
/// job to ask about ([`copy_status`]). Each copy keeps its asset's and master's names.
///
/// Both zones are named with their owner, as icloud.com names every zone it knows: measured
/// live 13 Dec 2026, without `ownerRecordName` Apple answers 500 INTERNAL_ERROR.
pub async fn copy_into(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    place: &Place,
    source_zone: &str,
    assets: &[String],
    batch: &str,
) -> Result<String> {
    let album = client(http, ckdatabasews_root, params.clone(), place);
    let source = ZoneClient::new(http, ckdatabasews_root, CONTAINER, params);
    let me = own_record_name(&source, source_zone).await?;
    let named = |zone: &str, owner: &str| serde_json::json!({ "zoneName": zone, "ownerRecordName": owner, "zoneType": "REGULAR_CUSTOM_ZONE" });
    let body = serde_json::json!({
        "sourceZoneID": named(source_zone, &me),
        "targetZoneID": named(&place.zone, place.owner.as_deref().unwrap_or(&me)),
        "targetShareName": SHARE_NAME,
        "batchId": batch,
        "includeRecords": assets,
    });
    let answer = album.call("records/copy/start", &body).await?;
    copy_job(&answer)
}

/// This account's own name in CloudKit (`ownerRecordName`), as `zones/list` names the owner
/// of `zone`, one of its own.
async fn own_record_name(client: &ZoneClient<'_>, zone: &str) -> Result<String> {
    let listed = client.call("zones/list", &serde_json::json!({})).await?;
    owner_in(&listed, zone).ok_or_else(|| {
        crate::Error::Protocol("CloudKit didn\u{2019}t say whose library this is".into())
    })
}

/// The owner `zones/list` gives `zone`.
fn owner_in(listed: &Value, zone: &str) -> Option<String> {
    listed
        .get("zones")?
        .as_array()?
        .iter()
        .find(|z| z.pointer("/zoneID/zoneName").and_then(Value::as_str) == Some(zone))?
        .pointer("/zoneID/ownerRecordName")?
        .as_str()
        .filter(|o| !o.is_empty())
        .map(str::to_string)
}

/// The job a `records/copy/start` answer names (`{jobID}`).
pub fn copy_job(answer: &Value) -> Result<String> {
    answer
        .get("jobID")
        .and_then(Value::as_str)
        .filter(|j| !j.is_empty())
        .map(str::to_string)
        .ok_or_else(|| crate::Error::Protocol("Apple started no copy into the album".into()))
}

/// Where a copy into an album stands.
pub async fn copy_status(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    place: &Place,
    job: &str,
) -> Result<Copying> {
    let answer = client(http, ckdatabasews_root, params, place)
        .call("records/copy/status", &serde_json::json!({ "jobID": job }))
        .await?;
    Ok(copying(&answer))
}

/// A `records/copy/status` answer: `{status, itemsProcessed, reason, serverErrorCode?,
/// estimatedTotalItems?, jobID}`, status one of NOT_STARTED, PREPARING, SUBMITTED,
/// IN_PROGRESS, COMPLETED, FAILED (or UNKNOWN). Anything but the last two is still working.
#[must_use]
pub fn copying(answer: &Value) -> Copying {
    let done = answer
        .get("itemsProcessed")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    match answer.get("status").and_then(Value::as_str) {
        Some("COMPLETED") => Copying::Done,
        Some("FAILED") => Copying::Failed(
            ["serverErrorCode", "reason"]
                .iter()
                .find_map(|k| {
                    answer
                        .get(*k)
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("FAILED")
                .to_string(),
        ),
        _ => Copying::Working(done),
    }
}

/// The album's post for a batch of photos added to it (`CPLPost`, named as the batch, its
/// `postTimestamp` the moment, in milliseconds): what the album shows them under, as
/// icloud.com makes one once the first photo of the batch is in. Made already (sent again
/// after a quit) is as good as made.
pub async fn post(
    http: &reqwest::Client,
    ckdatabasews_root: &str,
    params: Vec<(String, String)>,
    place: &Place,
    batch: &str,
    at_ms: i64,
) -> Result<()> {
    let album = client(http, ckdatabasews_root, params, place);
    let made = album
        .create_record(
            &place.zone,
            batch,
            "CPLPost",
            serde_json::json!({ "postTimestamp": { "value": at_ms } }),
        )
        .await;
    match made {
        Ok(_) => Ok(()),
        Err(crate::Error::Protocol(why)) if already_there(&why) => Ok(()),
        Err(crate::Error::Conflict) => Ok(()),
        Err(e) => Err(e),
    }
}

/// CloudKit's words for a record made already under that name.
fn already_there(why: &str) -> bool {
    let why = why.to_ascii_lowercase();
    why.contains("already exists") || why.contains("record to insert already exists")
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use serde_json::json;

    fn master(name: &str) -> Value {
        json!({"recordName": name, "recordType": "CPLMaster", "fields": {
            "itemType": {"value": "public.jpeg"},
            "filenameEnc": {"value": base64::engine::general_purpose::STANDARD.encode(format!("{name}.JPG"))},
            "resOriginalWidth": {"value": 1200}, "resOriginalHeight": {"value": 2600},
            "resJPEGThumbRes": {"value": {"downloadURL": "https://cvws.example/thumb/${f}"}},
            "resOriginalRes": {"value": {"downloadURL": "https://cvws.example/orig/${f}"}}
        }})
    }

    fn asset(name: &str, master: &str, taken_ms: i64) -> Value {
        json!({"recordName": name, "recordType": "CPLAsset", "fields": {
            "masterRef": {"value": {"recordName": master}},
            "assetDate": {"value": taken_ms}
        }})
    }

    /// What Apple sent for his "Wallpapers" album, cut down: the share names it and says when
    /// it ends; each asset with its master is a photo with links; newest first.
    #[test]
    fn an_albums_records_are_its_title_expiry_and_photos() {
        let records = vec![
            json!({"recordName": "share", "recordType": "cloudkit.share", "fields": {
                "cloudkit.title": {"value": "Wallpapers"},
                "expiryDate": {"value": 1_795_498_444_000_i64}
            }}),
            master("M1"),
            asset("A1", "M1", 1_790_000_000_000),
            master("M2"),
            asset("A2", "M2", 1_791_000_000_000),
            json!({"recordName": "q", "recordType": "CPLSharedCollectionQuota", "fields": {}}),
        ];
        let (about, photos, links) = parse(&records);
        assert_eq!(about.title.as_deref(), Some("Wallpapers"));
        assert_eq!(about.expires_at, Some(1_795_498_444));
        let ids: Vec<&str> = photos.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["A2", "A1"], "newest first");
        assert!(links["M1"].thumb.is_some() && links["M1"].original.is_some());
    }

    /// `records/copy/start` and `records/copy/status` as Apple answered them live (13 Dec
    /// 2026, a test photo copied into a throwaway album): the job, then COMPLETED; anything
    /// short of COMPLETED or FAILED is still working; a failure says Apple's code.
    #[test]
    fn a_copy_is_read_as_apple_answers_it() {
        let started = json!({"jobID": "70e5058e-7e71-4c45-aa19-8d38b5232262"});
        assert_eq!(
            copy_job(&started).unwrap(),
            "70e5058e-7e71-4c45-aa19-8d38b5232262"
        );
        assert!(copy_job(&json!({})).is_err());
        let done = json!({"estimatedTotalItems": 2, "itemsProcessed": 3,
            "jobID": "70e5058e-7e71-4c45-aa19-8d38b5232262", "reason": "", "status": "COMPLETED"});
        assert_eq!(copying(&done), Copying::Done);
        for still in [
            "NOT_STARTED",
            "PREPARING",
            "SUBMITTED",
            "IN_PROGRESS",
            "UNKNOWN",
        ] {
            let working = json!({"itemsProcessed": 1, "jobID": "j", "reason": "", "status": still});
            assert_eq!(copying(&working), Copying::Working(1), "{still}");
        }
        let full = json!({"itemsProcessed": 0, "jobID": "j", "reason": "over", "status": "FAILED",
            "serverErrorCode": "QUOTA_EXCEEDED"});
        assert_eq!(copying(&full), Copying::Failed("QUOTA_EXCEEDED".into()));
        let failed = json!({"itemsProcessed": 0, "jobID": "j", "reason": "", "status": "FAILED"});
        assert_eq!(copying(&failed), Copying::Failed("FAILED".into()));
    }

    /// The account's own name is the owner `zones/list` gives its library's zone: what a copy
    /// must name both zones with (without it Apple answered 500).
    #[test]
    fn the_owner_is_read_from_the_zone_list() {
        let listed = json!({"zones": [
            {"zoneID": {"zoneName": "SharedSync-1", "ownerRecordName": "_other", "zoneType": "REGULAR_CUSTOM_ZONE"}},
            {"zoneID": {"zoneName": "PrimarySync", "ownerRecordName": "_1b1e", "zoneType": "REGULAR_CUSTOM_ZONE"}}
        ]});
        assert_eq!(owner_in(&listed, "PrimarySync").as_deref(), Some("_1b1e"));
        assert_eq!(owner_in(&listed, "Elsewhere"), None);
    }

    /// The copy names both zones with their owner, the album's share and the batch, and the
    /// post is the batch's CPLPost; the copy's job is what is asked about.
    #[tokio::test]
    async fn a_copy_and_its_post_are_sent_as_icloud_com_sends_them() {
        use wiremock::matchers::{body_partial_json, method, path_regex};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path_regex(r"/private/zones/list$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"zones": [
                {"zoneID": {"zoneName": "PrimarySync", "ownerRecordName": "_me", "zoneType": "REGULAR_CUSTOM_ZONE"}}]})))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"/private/records/copy/start$"))
            .and(body_partial_json(json!({
                "sourceZoneID": {"zoneName": "PrimarySync", "ownerRecordName": "_me"},
                "targetZoneID": {"zoneName": "SharedCollection-A", "ownerRecordName": "_me"},
                "targetShareName": "cloudkit.zoneshare", "batchId": "B", "includeRecords": ["a1"]})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"jobID": "J"})))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r"/private/records/modify$"))
            .and(body_partial_json(json!({"operations": [{"operationType": "create",
                "record": {"recordName": "B", "recordType": "CPLPost", "fields": {"postTimestamp": {"value": 5}}}}]})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"records": [{"recordName": "B"}]})))
            .expect(1)
            .mount(&server)
            .await;
        let http = reqwest::Client::new();
        let place = Place {
            database: Database::Private,
            zone: "SharedCollection-A".into(),
            owner: None,
        };
        let job = copy_into(
            &http,
            &server.uri(),
            vec![],
            &place,
            "PrimarySync",
            &["a1".into()],
            "B",
        )
        .await
        .unwrap();
        assert_eq!(job, "J");
        post(&http, &server.uri(), vec![], &place, "B", 5)
            .await
            .unwrap();
    }

    /// An asset whose master hasn't come (or was deleted), a deleted asset, and a master with
    /// no asset are no photos: an album never shows a photo it can't draw.
    #[test]
    fn only_whole_photos_are_shown() {
        let mut gone = asset("A3", "M3", 1);
        gone["deleted"] = json!(true);
        let records = vec![
            asset("A1", "M-missing", 1),
            master("M3"),
            gone,
            master("M4"),
        ];
        let (about, photos, _) = parse(&records);
        assert!(photos.is_empty(), "{photos:?}");
        assert_eq!(about, About::default());
    }
}
