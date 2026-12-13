//! Live, throwaways only: a private shared album "Skykeep test …" made as icloud.com makes one
//! (a `SharedCollection-<UUID>` zone and its `cloudkit.zoneshare`, no one invited), a generated
//! test photo "Skykeep test …" uploaded to the library and copied into the album
//! (`records/copy/start` + its post), a second test photo uploaded straight into the album
//! (`assetBatchId`), the album read back, and everything taken away again: the album's zone
//! deleted, the library's test photo deleted for good. Nothing of his is read or touched.
use anyhow::{anyhow, bail, Result};
use quince_icloud::cloudkit::{Database, ZoneClient};
use quince_icloud::photos::{Flag, CONTAINER};
use quince_icloud::photos_upload::{self, Outcome};
use quince_icloud::shared_collections::{self as sc, Copying, Place};
use serde_json::{json, Value};
use std::sync::Arc;

fn test_jpeg(path: &std::path::Path) -> Result<()> {
    let seed = uuid::Uuid::new_v4();
    let b = seed.as_bytes();
    let img = image::RgbImage::from_fn(64, 48, |x, y| {
        let i = ((x * 7 + y * 13) as usize) % 16;
        image::Rgb([b[i], b[(i + 5) % 16] ^ x as u8, b[(i + 9) % 16] ^ y as u8])
    });
    img.save_with_format(path, image::ImageFormat::Jpeg)?;
    Ok(())
}

fn keys(v: &Value) -> Vec<String> {
    v.as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

#[tokio::main]
async fn main() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("HOME")?).join(".local/share/quince-probe");
    let mut client = quince_auth::Client::new(&dir)?;
    if !client.resume().await? {
        return Err(anyhow!("no session"));
    }
    let s = client.session();
    let ck = s
        .service_url("ckdatabasews")
        .ok_or_else(|| anyhow!("no ck"))?;
    let up = s
        .service_url("photosupload")
        .ok_or_else(|| anyhow!("no photosupload"))?;
    let (http, uploads, p) = (
        client.http().clone(),
        client.uploads().clone(),
        client.service_params(),
    );
    let dsid = p
        .iter()
        .find(|(k, _)| k == "dsid")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    let zc = ZoneClient::new(&http, &ck, CONTAINER, p.clone());
    let library = quince_icloud::photos::library_zone(&zc).await;
    println!("library zone: {library}");

    // 1. The album, as icloud.com makes one.
    let zone = format!(
        "SharedCollection-{}",
        uuid::Uuid::new_v4().to_string().to_uppercase()
    );
    let title = format!("Skykeep test {}", &zone[17..25]);
    let made = zc
        .call("zones/modify", &json!({"operations": [{"operationType": "create", "zone": {"zoneID": {"zoneName": zone}}}]}))
        .await?;
    println!(
        "zones/modify create: {}",
        made.to_string().chars().take(300).collect::<String>()
    );
    let share = zc
        .call("records/modify", &json!({
            "atomic": true,
            "zoneID": zc.zone_ref(&zone),
            "operations": [{"operationType": "create", "record": {
                "recordName": sc::SHARE_NAME, "recordType": "cloudkit.share",
                "fields": {"cloudkit.title": {"value": title}, "cloudkit.type": {"value": "photos_sharedcollections"},
                           "sharedCollectionState": {"value": 0}},
                "publicPermission": "NONE", "publicCustomAccess": "",
                "participantSelfRemovalBehavior": "removeFromShare", "denyAccessRequests": true
            }}]
        }))
        .await;
    let place = Place {
        database: Database::Private,
        zone: zone.clone(),
        owner: None,
    };
    let outcome = run(
        &http, &uploads, &ck, &up, &dsid, &p, &library, &place, &title, share,
    )
    .await;

    // Cleanup, whatever happened.
    let gone = zc
        .call("zones/modify", &json!({"operations": [{"operationType": "delete", "zone": {"zoneID": zc.zone_ref(&zone)}}]}))
        .await;
    println!(
        "album zone deleted: {}",
        gone.map(|v| v.to_string().chars().take(200).collect::<String>())
            .unwrap_or_else(|e| e.to_string())
    );
    let names = zc.zone_names().await?;
    println!(
        "album zone still listed: {}",
        names.iter().any(|n| *n == zone)
    );
    if let Ok(Some(asset)) = &outcome {
        for flag in [Flag::Deleted, Flag::Expunged] {
            let now = zc
                .lookup_record(&library, asset)
                .await?
                .ok_or_else(|| anyhow!("gone"))?;
            let tag = now["recordChangeTag"].as_str().map(str::to_string);
            quince_icloud::photos::set_flag(
                &http,
                &ck,
                p.clone(),
                None,
                asset,
                tag.as_deref(),
                flag,
                true,
            )
            .await?;
        }
        println!("library test photo deleted for good");
    }
    outcome.map(|_| ())
}

#[allow(clippy::too_many_arguments)]
async fn run(
    http: &reqwest::Client,
    uploads: &reqwest::Client,
    ck: &str,
    up: &str,
    dsid: &str,
    p: &[(String, String)],
    library: &str,
    place: &Place,
    title: &str,
    share: quince_icloud::Result<Value>,
) -> Result<Option<String>> {
    let share = share?;
    println!("share record: {:?}", share.pointer("/records/0").map(keys));
    println!(
        "share shortGUID: {}",
        share.pointer("/records/0/shortGUID").is_some()
    );

    // 2. A test photo into the library.
    let file = std::path::PathBuf::from(std::env::var("HOME")?)
        .join(".cache/skykeep-probe/skykeep-test-copy.jpg");
    test_jpeg(&file)?;
    let none: Arc<dyn Fn(photos_upload::Stage) + Send + Sync> = Arc::new(|_| {});
    let now = jiff::Timestamp::now().as_millisecond();
    let made = photos_upload::upload(
        http,
        uploads,
        up,
        dsid,
        library,
        &file,
        "Skykeep test copy.jpg",
        now,
        "UTC",
        0,
        &uuid::Uuid::new_v4().to_string(),
        none.clone(),
    )
    .await?;
    let Outcome::Uploaded(made) = made else {
        bail!("library upload refused: {made:?}")
    };
    println!(
        "library test photo: asset {} master {}",
        made.asset, made.master
    );

    // 3. Copied into the album.
    let batch = uuid::Uuid::new_v4().to_string();
    // Both zones named with their owner: without, Apple answered 500 INTERNAL_ERROR (13 Dec).
    let job = match sc::copy_into(
        http,
        ck,
        p.to_vec(),
        place,
        library,
        std::slice::from_ref(&made.asset),
        &batch,
    )
    .await
    {
        Ok(job) => job,
        Err(e) => {
            println!("copy/start refused: {e}");
            return Ok(Some(made.asset));
        }
    };
    println!("copy job {job}");
    let mut state = Copying::Working(0);
    for _ in 0..60 {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let raw = ZoneClient::new(http, ck, CONTAINER, p.to_vec())
            .call("records/copy/status", &json!({"jobID": job}))
            .await?;
        println!("copy status: {raw}");
        state = sc::copying(&raw);
        if !matches!(state, Copying::Working(_)) {
            break;
        }
    }
    println!("copy ended: {state:?}");
    sc::post(
        http,
        ck,
        p.to_vec(),
        place,
        &batch,
        jiff::Timestamp::now().as_millisecond(),
    )
    .await?;
    sc::post(
        http,
        ck,
        p.to_vec(),
        place,
        &batch,
        jiff::Timestamp::now().as_millisecond(),
    )
    .await?;
    println!("post {batch} made (and made again: no error)");

    // 4. A second test photo straight into the album.
    let file2 = file.with_file_name("skykeep-test-direct.jpg");
    test_jpeg(&file2)?;
    let batch2 = uuid::Uuid::new_v4().to_string();
    let direct = photos_upload::upload(
        http,
        uploads,
        up,
        dsid,
        &place.zone,
        &file2,
        "Skykeep test direct.jpg",
        jiff::Timestamp::now().as_millisecond(),
        "UTC",
        0,
        &batch2,
        none,
    )
    .await;
    println!("direct upload into album: {direct:?}");
    if direct.is_ok() {
        sc::post(
            http,
            ck,
            p.to_vec(),
            place,
            &batch2,
            jiff::Timestamp::now().as_millisecond(),
        )
        .await?;
    }

    // 5. Read back.
    let read = sc::read(http, ck, p.to_vec(), place).await?;
    println!(
        "album read: title {:?} (want {title:?}), {} photos: {:?}",
        read.about.title,
        read.photos.len(),
        read.photos
            .iter()
            .map(|x| (x.id.clone(), x.filename.clone()))
            .collect::<Vec<_>>()
    );
    let walk = ZoneClient::new(http, ck, CONTAINER, p.to_vec())
        .all_records(&place.zone, None)
        .await?;
    for r in &walk.records {
        let t = r.get("recordType").and_then(Value::as_str).unwrap_or("");
        let f = r.get("fields").cloned().unwrap_or(Value::Null);
        let interesting: Vec<String> = [
            "assetBatchId",
            "postTimestamp",
            "masterRef",
            "sharedCollectionState",
            "cloudkit.type",
        ]
        .iter()
        .filter(|k| f.get(**k).is_some())
        .map(|k| format!("{k}={}", f[*k]["value"]))
        .collect();
        println!(
            "  record {t} {} {:?}",
            r.get("recordName").and_then(Value::as_str).unwrap_or(""),
            interesting
        );
    }
    Ok(Some(made.asset))
}
