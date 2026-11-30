//! Live: the default calendar moved to another of the account's own calendars and read back,
//! then the original default put back exactly and read back. Every calendar's order and
//! visibility are compared before and after, so nothing but the default may change. Prints
//! short hashes, never calendar names.
use anyhow::{anyhow, Result};
use serde_json::Value;

fn tag(guid: &str) -> String {
    use sha2::Digest;
    format!("{:x}", sha2::Sha256::digest(guid))[..8].to_string()
}

#[tokio::main]
async fn main() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("HOME")?).join(".local/share/quince-probe");
    let mut client = quince_auth::Client::new(&dir)?;
    if !client.resume().await? {
        return Err(anyhow!("no session"));
    }
    let root = client
        .session()
        .service_url("calendar")
        .ok_or_else(|| anyhow!("no calendar"))?;
    let (http, p) = (client.http().clone(), client.service_params());
    let cal = quince_icloud::calendar::CalendarClient::new(&http, &root, p);
    // Each calendar's order and visibility as Apple holds them: the body's two maps.
    let read = || async {
        let all = cal.collections_now("2026-12-01").await?;
        let mut shape = quince_icloud::calendar::default_setting(&all, "");
        shape["DefaultCalendar"] = Value::Null;
        anyhow::Ok((all, shape))
    };
    let guid = |c: &Value| {
        c.get("guid")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let default_of = |cs: &[Value]| {
        cs.iter()
            .find(|c| c.get("isDefault").and_then(Value::as_bool) == Some(true))
            .map(guid)
    };
    let (before, shape_before) = read().await?;
    let original = default_of(&before).ok_or_else(|| anyhow!("Apple names no default"))?;
    let other = before
        .iter()
        .find(|c| {
            c.get("readOnly").and_then(Value::as_bool) != Some(true)
                && c.get("supportedType")
                    .and_then(Value::as_str)
                    .is_none_or(|t| t == "Event")
                && guid(c) != original
        })
        .map(guid)
        .ok_or_else(|| anyhow!("no second writable calendar to try"))?;
    println!("calendars {}, default {}", before.len(), tag(&original));
    let has = |k: &str| {
        before
            .iter()
            .filter(|c| c.get(k).is_some_and(|v| !v.is_null()))
            .count()
    };
    println!(
        "with order {}, visible {}, supportedType {:?}",
        has("order"),
        has("visible"),
        before
            .iter()
            .map(|c| c.get("supportedType").cloned().unwrap_or(Value::Null))
            .collect::<Vec<_>>()
    );
    // DRY=1: read only, change nothing.
    if std::env::var("DRY").is_ok() {
        return Ok(());
    }

    let moved = cal.set_default_calendar(&other).await;
    let (during, shape_during) = read().await?;
    println!(
        "set to {}: {:?}; Apple's default now {:?}; order/visibility unchanged: {}",
        tag(&other),
        moved.as_ref().map_err(ToString::to_string),
        default_of(&during).map(|g| tag(&g)),
        shape_during == shape_before
    );

    // Put back, whatever happened above.
    let restored = cal.set_default_calendar(&original).await;
    let (after, shape_after) = read().await?;
    let back = default_of(&after);
    println!(
        "restored to {}: {:?}; Apple's default now {:?}; order/visibility as before: {}",
        tag(&original),
        restored.as_ref().map_err(ToString::to_string),
        back.as_deref().map(tag),
        shape_after == shape_before
    );
    if back.as_deref() != Some(original.as_str()) {
        return Err(anyhow!(
            "THE ORIGINAL DEFAULT IS NOT BACK — restore by hand"
        ));
    }
    moved.map_err(Into::into)
}
