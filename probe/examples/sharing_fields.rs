//! Read-only: the names of the fields Apple uses for sharing on this account's calendars,
//! reminder lists and Notes folders and notes, to confirm what quince-core's sharing.rs reads
//! (`isPrivatelyShared`, `isPublished`, `participants`, `delegator`, `objectType`; a CloudKit
//! record's `share`; a `cloudkit.share`'s `participants`, `publicPermission`, and any root
//! reference). Prints key names, counts and JSON types only — never a value, a name or an id.
//!
//!   cargo run -p quince-probe --example sharing_fields
use anyhow::{anyhow, Result};
use quince_icloud::cloudkit::ZoneClient;
use serde_json::Value;
use std::collections::BTreeMap;

/// A key's JSON type, never its value.
fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(s) if s.is_empty() => "empty string",
        Value::String(_) => "string",
        Value::Array(a) if a.is_empty() => "empty array",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn about_sharing(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    [
        "share",
        "deleg",
        "particip",
        "invit",
        "publish",
        "family",
        "objecttype",
        "root",
        "parent",
    ]
    .iter()
    .any(|w| k.contains(w))
}

/// Every key seen across `items`, how many carry it, and the types it came as.
fn keys<'a>(
    items: impl Iterator<Item = &'a Value>,
) -> BTreeMap<String, (usize, Vec<&'static str>)> {
    let mut seen: BTreeMap<String, (usize, Vec<&'static str>)> = BTreeMap::new();
    for item in items {
        for (k, v) in item.as_object().into_iter().flatten() {
            let entry = seen.entry(k.clone()).or_default();
            entry.0 += 1;
            if !entry.1.contains(&kind(v)) {
                entry.1.push(kind(v));
            }
        }
    }
    seen
}

fn print_keys(label: &str, total: usize, seen: &BTreeMap<String, (usize, Vec<&'static str>)>) {
    println!("{label}: {total}");
    for (k, (n, kinds)) in seen {
        let mark = if about_sharing(k) { "  <- sharing" } else { "" };
        println!("    {k}: {n}/{total} {kinds:?}{mark}");
    }
}

async fn cloudkit(
    http: &reqwest::Client,
    root: &str,
    p: &[(String, String)],
    container: &str,
    zone: &str,
    kinds: &[&str],
) {
    let walk = match ZoneClient::new(http, root, container, p.to_vec())
        .all_records(zone, None)
        .await
    {
        Ok(w) => w,
        Err(e) => {
            println!("{container}: not read ({e})");
            return;
        }
    };
    println!(
        "\n== {container} / {zone}: {} records (whole walk: {})",
        walk.records.len(),
        walk.whole()
    );
    let of = |t: &str| -> Vec<&Value> {
        walk.records
            .iter()
            .filter(|r| r.get("recordType").and_then(Value::as_str) == Some(t))
            .collect()
    };
    for t in kinds.iter().copied().chain(["cloudkit.share"]) {
        let rs = of(t);
        print_keys(
            &format!("{t} records, top-level keys"),
            rs.len(),
            &keys(rs.iter().copied()),
        );
        let fields: Vec<&Value> = rs.iter().filter_map(|r| r.get("fields")).collect();
        let named: Vec<String> = keys(fields.iter().copied())
            .into_keys()
            .filter(|k| about_sharing(k))
            .collect();
        println!("    field names about sharing: {named:?}");
        if t == "cloudkit.share" {
            let people: Vec<&Value> = rs
                .iter()
                .filter_map(|r| r.get("participants")?.as_array())
                .flatten()
                .collect();
            print_keys(
                "    participant keys",
                people.len(),
                &keys(people.iter().copied()),
            );
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("HOME")?).join(".local/share/quince-probe");
    let mut client = quince_auth::Client::new(&dir)?;
    if !client.resume().await? {
        return Err(anyhow!("no session"));
    }
    let http = client.http().clone();
    let p = client.service_params();

    // Calendar: the collections as /ca/startup lists them, with the web client's own query.
    let cal = client
        .session()
        .service_url("calendar")
        .ok_or_else(|| anyhow!("no calendar service"))?;
    let today = jiff::Zoned::now().date().to_string();
    let mut query = p.clone();
    for (k, v) in [
        ("clientVersion", "5.1"),
        ("requestID", "4"),
        ("startDate", today.as_str()),
        ("endDate", today.as_str()),
        ("lang", "en-us"),
        ("usertz", "UTC"),
    ] {
        query.push((k.into(), v.into()));
    }
    let body: Value = http
        .get(format!("{}/ca/startup", cal.trim_end_matches('/')))
        .query(&query)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    println!(
        "== calendar /ca/startup top-level keys: {:?}",
        body.as_object().map(|o| o.keys().collect::<Vec<_>>())
    );
    let collections: Vec<&Value> = body
        .get("Collection")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    print_keys(
        "Collection entries, keys",
        collections.len(),
        &keys(collections.iter().copied()),
    );
    // The calendar kinds and sharing flags as values: an enum and booleans, nothing personal.
    let mut kinds: Vec<String> = collections
        .iter()
        .map(|c| {
            let s = |k: &str| c.get(k).map_or("absent".to_string(), |v| v.to_string());
            format!(
                "objectType={} isPrivatelyShared={} isPublished={} isFamily={}",
                s("objectType"),
                s("isPrivatelyShared"),
                s("isPublished"),
                s("isFamily")
            )
        })
        .collect();
    kinds.sort();
    kinds.dedup();
    println!("    kinds: {kinds:?}");
    let participants: Vec<&Value> = body
        .get("Participant")
        .and_then(Value::as_array)
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    print_keys(
        "Participant entries, keys",
        participants.len(),
        &keys(participants.iter().copied()),
    );

    let ck = client
        .session()
        .service_url("ckdatabasews")
        .ok_or_else(|| anyhow!("no ckdatabasews"))?;
    cloudkit(
        &http,
        &ck,
        &p,
        "com.apple.reminders",
        "Reminders",
        &["List"],
    )
    .await;
    cloudkit(
        &http,
        &ck,
        &p,
        "com.apple.notes",
        "Notes",
        &["Folder", "Note"],
    )
    .await;
    Ok(())
}
