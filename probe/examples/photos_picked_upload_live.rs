//! Live check of Android's Upload button: the photos in iCloud named "Skykeep test gps…", each
//! with its name and where it was taken, as Apple keeps them (read-only). With `delete`, those
//! not yet deleted are sent to Recently Deleted; nothing else is ever touched.
//!
//!   cargo run -p quince-probe --example photos_picked_upload_live [-- delete]
use anyhow::{anyhow, Result};

const PREFIX: &str = "Skykeep test gps";

#[tokio::main]
async fn main() -> Result<()> {
    let delete = std::env::args().nth(1).as_deref() == Some("delete");
    let dir = std::path::PathBuf::from(std::env::var("HOME")?).join(".local/share/quince-probe");
    let mut client = quince_auth::Client::new(&dir)?;
    if !client.resume().await? {
        return Err(anyhow!("no session"));
    }
    let ck = client
        .session()
        .service_url("ckdatabasews")
        .ok_or_else(|| anyhow!("no ck"))?;
    let (http, p) = (client.http().clone(), client.service_params());
    let zc = quince_icloud::cloudkit::ZoneClient::new(
        &http,
        &ck,
        quince_icloud::photos::CONTAINER,
        p.clone(),
    );
    let zone = quince_icloud::photos::library_zone(&zc).await;
    // The whole library from its change feed: a few hundred records, read in seconds.
    let records = zc.all_records(&zone, None).await?.records;
    let masters: std::collections::HashMap<&str, &serde_json::Value> = records
        .iter()
        .filter(|r| r["recordType"] == "CPLMaster")
        .filter_map(|r| Some((r["recordName"].as_str()?, r)))
        .collect();
    let mut found = 0;
    for asset in records.iter().filter(|r| r["recordType"] == "CPLAsset") {
        let Some(master) = asset
            .pointer("/fields/masterRef/value/recordName")
            .and_then(serde_json::Value::as_str)
            .and_then(|m| masters.get(m))
        else {
            continue;
        };
        let Some(photo) = quince_icloud::photos::photo_of(asset, master) else {
            continue;
        };
        let name = photo.filename.clone().unwrap_or_default();
        if !name.starts_with(PREFIX) {
            continue;
        }
        found += 1;
        println!(
            "{} {name:?} location={:?},{:?} deleted={}",
            photo.id, photo.latitude, photo.longitude, photo.deleted
        );
        if delete && !photo.deleted {
            quince_icloud::photos::set_flag(
                &http,
                &ck,
                p.clone(),
                None,
                &photo.id,
                asset["recordChangeTag"].as_str(),
                quince_icloud::photos::Flag::Deleted,
                true,
            )
            .await?;
            println!("  sent to Recently Deleted");
        }
    }
    println!("{found} named {PREFIX:?} among {} records", records.len());
    Ok(())
}
