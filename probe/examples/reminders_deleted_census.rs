//! Live, read-only: how Apple keeps a deleted reminder. Counts the fields Reminder records
//! carry, deleted (`Deleted` 1) beside not, and how old the deleted ones are — whether Apple's
//! own delete leaves the record in place (Recently Deleted) or takes it, and whether it marks
//! anything besides `Deleted`. Prints field names and counts only, never a title.
use anyhow::{anyhow, Result};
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
        .ok_or_else(|| anyhow!("no ckdatabasews"))?;
    let zc = quince_icloud::cloudkit::ZoneClient::new(
        client.http(),
        &root,
        "com.apple.reminders",
        client.service_params(),
    );
    let walk = zc.all_records("Reminders", None).await?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as i64;
    let mut fields: [BTreeMap<String, usize>; 2] = [BTreeMap::new(), BTreeMap::new()];
    let mut count = [0usize; 2];
    let mut ages: Vec<i64> = Vec::new();
    let mut tombstones = 0;
    for r in &walk.records {
        if r.get("recordType").is_none() || r["deleted"] == true {
            tombstones += 1;
            continue;
        }
        if r["recordType"] != "Reminder" {
            continue;
        }
        let deleted = usize::from(r["fields"]["Deleted"]["value"].as_i64() == Some(1));
        count[deleted] += 1;
        if let Some(f) = r["fields"].as_object() {
            for k in f.keys() {
                *fields[deleted].entry(k.clone()).or_default() += 1;
            }
        }
        if deleted == 1 {
            if let Some(m) = r["fields"]["LastModifiedDate"]["value"].as_i64() {
                ages.push((now - m) / 86_400_000);
            }
        }
    }
    println!("tombstones (records gone for good): {tombstones}");
    println!(
        "reminders kept: {} live, {} marked Deleted",
        count[0], count[1]
    );
    let all: std::collections::BTreeSet<_> = fields[0].keys().chain(fields[1].keys()).collect();
    for k in all {
        println!(
            "{k:32} live {:5}  deleted {:5}",
            fields[0].get(k).unwrap_or(&0),
            fields[1].get(k).unwrap_or(&0)
        );
    }
    ages.sort_unstable();
    println!(
        "days since a deleted one was last changed: {:?}",
        ages.iter().rev().take(15).collect::<Vec<_>>()
    );
    println!(
        "deleted more than 40 days ago: {}",
        ages.iter().filter(|d| **d > 40).count()
    );
    Ok(())
}
