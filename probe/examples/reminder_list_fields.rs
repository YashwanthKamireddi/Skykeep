//! Live, read-only: every field name the account's Reminders List records carry, with its
//! type and how many lists have it, plus the values of fields outside the known set (finds
//! where the Mac and iPhone keep a list's Sort By choice).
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
    let known = [
        "Name",
        "Color",
        "BadgeEmblem",
        "Deleted",
        "Imported",
        "IsGroup",
        "IsLinkedToAccount",
        "ParentList",
        "ReminderIDs",
        "ReminderIDsAsset",
        "ResolutionTokenMap",
        "Account",
        "PinnedDate",
        "ManualSortHint",
    ];
    let walk = zc.all_records("Reminders", None).await?;
    let mut seen: BTreeMap<String, (String, usize)> = BTreeMap::new();
    for r in walk.records.iter().filter(|r| r["recordType"] == "List") {
        let Some(f) = r["fields"].as_object() else {
            continue;
        };
        for (k, v) in f {
            let e = seen
                .entry(k.clone())
                .or_insert((v["type"].as_str().unwrap_or("").to_string(), 0));
            e.1 += 1;
            if !known.contains(&k.as_str()) {
                let s = v["value"].to_string();
                println!("{k}: {}", &s[..s.len().min(300)]);
            }
            if k == "ResolutionTokenMap" {
                if let Some(m) = v["value"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                {
                    let keys: Vec<_> = m["map"]
                        .as_object()
                        .map(|o| o.keys().cloned().collect())
                        .unwrap_or_default();
                    println!("tokens: {keys:?}");
                }
            }
        }
    }
    for (k, (t, n)) in &seen {
        println!("{k:30} {t:20} {n}");
    }
    Ok(())
}
