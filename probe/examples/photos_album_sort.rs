//! Read-only: how each of the owner's albums is sorted, as Apple keeps it on the CPLAlbum record
//! (`sortType`: 0 Manual, 1 CreationDate, 2 LastModifiedDate, 3 ImportDate, 5 Title, 100 Custom;
//! `sortAscending`). Asks the album list the way icloud.com does (`CPLAlbumByPositionLive`)
//! and prints only counts and the raw sort fields, never names. Nothing is written.
use anyhow::{anyhow, Result};
use quince_icloud::cloudkit::ZoneClient;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[tokio::main]
async fn main() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("HOME")?).join(".local/share/quince-probe");
    let mut client = quince_auth::Client::new(&dir)?;
    if !client.resume().await? {
        return Err(anyhow!("no session"));
    }
    let root = client
        .session()
        .service_url("ckdatabasews")
        .ok_or_else(|| anyhow!("no ck"))?;
    let http = client.http().clone();
    let zc = ZoneClient::new(
        &http,
        &root,
        quince_icloud::photos::CONTAINER,
        client.service_params(),
    );
    let zone = quince_icloud::photos::library_zone(&zc).await;
    let records = zc
        .records_query(&zone, json!({ "recordType": "CPLAlbumByPositionLive" }))
        .await?;
    let mut by_sort: BTreeMap<String, usize> = BTreeMap::new();
    let (mut albums, mut non_manual) = (0, 0);
    for r in records.iter().filter(|r| r["recordType"] == "CPLAlbum") {
        let f = &r["fields"];
        let kind = f["albumType"]["value"].as_i64().unwrap_or(0);
        let id = r["recordName"].as_str().unwrap_or("");
        if kind != 0 || id.starts_with("----") || f["isDeleted"]["value"].as_i64() == Some(1) {
            continue;
        }
        albums += 1;
        let sort = f
            .get("sortType")
            .map(|v| v["value"].clone())
            .unwrap_or(Value::Null);
        let asc = f
            .get("sortAscending")
            .map(|v| v["value"].clone())
            .unwrap_or(Value::Null);
        // No sortType at all is CreationDate, as icloud.com reads an album (its default).
        if sort != json!(0) {
            non_manual += 1;
        }
        *by_sort
            .entry(format!("sortType={sort} sortAscending={asc}"))
            .or_default() += 1;
    }
    println!("zone {zone}: {} records, {albums} albums", records.len());
    for (k, n) in &by_sort {
        println!("  {k}: {n}");
    }
    println!("albums with a non-manual sort: {non_manual} of {albums}");
    Ok(())
}
