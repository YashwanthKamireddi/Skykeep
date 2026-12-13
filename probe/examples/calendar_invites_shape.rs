//! Read-only: the shape of this account's calendar inbox (`ca/notifications`), the invitations
//! among its events, and its events' attachments. Prints key names, JSON types and counts only:
//! never a value, a name, an address or an id.
//!
//!   cargo run -p quince-probe --example calendar_invites_shape
use anyhow::{anyhow, Result};
use serde_json::Value;
use std::collections::BTreeMap;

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

fn keys<'a>(label: &str, items: impl Iterator<Item = &'a Value>) {
    let mut seen: BTreeMap<String, (usize, Vec<&'static str>)> = BTreeMap::new();
    let mut total = 0;
    for item in items {
        total += 1;
        for (k, v) in item.as_object().into_iter().flatten() {
            let e = seen.entry(k.clone()).or_default();
            e.0 += 1;
            if !e.1.contains(&kind(v)) {
                e.1.push(kind(v));
            }
        }
    }
    println!("{label}: {total}");
    for (k, (n, kinds)) in seen {
        println!("    {k}: {n}/{total} {kinds:?}");
    }
}

fn counts<'a>(label: &str, items: impl Iterator<Item = &'a Value>, key: &str) {
    let mut c: BTreeMap<String, usize> = BTreeMap::new();
    for i in items {
        let v = match i.get(key) {
            Some(Value::String(s)) => s.clone(),
            Some(v) => kind(v).to_string(),
            None => "-".into(),
        };
        *c.entry(v).or_default() += 1;
    }
    println!("{label} by {key}: {c:?}");
}

async fn get(
    http: &reqwest::Client,
    root: &str,
    p: &[(String, String)],
    path: &str,
    from: &str,
    to: &str,
) -> Result<Value> {
    let mut q = p.to_vec();
    for (k, v) in [
        ("clientVersion", "5.1"),
        ("requestID", "4"),
        ("startDate", from),
        ("endDate", to),
        ("lang", "en-us"),
        ("usertz", "Asia/Kolkata"),
    ] {
        q.push((k.into(), v.into()));
    }
    let r = http.get(format!("{root}{path}")).query(&q).send().await?;
    let status = r.status();
    let text = r.text().await?;
    println!("GET {path}: {status}, {} bytes", text.len());
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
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
    let root = root.trim_end_matches('/').to_string();
    let http = client.http().clone();
    let p = client.service_params();

    let st = get(&http, &root, &p, "/ca/startup", "2026-12-01", "2026-12-28").await?;
    println!(
        "startup keys: {:?}",
        st.as_object().map(|o| o
            .iter()
            .map(|(k, v)| (k.clone(), v.as_array().map_or(0, Vec::len)))
            .collect::<Vec<_>>())
    );
    let inbox = get(
        &http,
        &root,
        &p,
        "/ca/notifications",
        "2026-11-01",
        "2027-01-31",
    )
    .await?;
    println!(
        "notifications top-level keys: {:?}",
        inbox.as_object().map(|o| o.keys().collect::<Vec<_>>())
    );
    keys("InboxItem", arr(&inbox, "InboxItem").iter());
    counts("InboxItem", arr(&inbox, "InboxItem").iter(), "method");
    counts("InboxItem", arr(&inbox, "InboxItem").iter(), "objectType");
    keys("Inbox Event", arr(&inbox, "Event").iter());
    keys("Inbox Invitee", arr(&inbox, "Invitee").iter());

    let mut all_events = Vec::new();
    let mut all_invitees = Vec::new();
    let mut top = std::collections::BTreeSet::new();
    let mut day = jiff::civil::date(2025, 12, 1);
    while day < jiff::civil::date(2027, 4, 1) {
        let end = day.checked_add(jiff::Span::new().days(27))?;
        let events = get(
            &http,
            &root,
            &p,
            "/ca/events",
            &day.to_string(),
            &end.to_string(),
        )
        .await?;
        top.extend(
            events
                .as_object()
                .into_iter()
                .flat_map(|o| o.keys().cloned()),
        );
        all_events.extend(arr(&events, "Event").iter().cloned());
        all_invitees.extend(arr(&events, "Invitee").iter().cloned());
        day = end.checked_add(jiff::Span::new().days(1))?;
    }
    println!("events top-level keys: {top:?}");
    let events = serde_json::json!({ "Event": all_events, "Invitee": all_invitees });
    let evs = arr(&events, "Event");
    keys("Event", evs.iter());
    keys("Invitee", arr(&events, "Invitee").iter());
    let me_invited: Vec<&Value> = arr(&events, "Invitee")
        .iter()
        .filter(|i| {
            i.get("isMe") == Some(&Value::Bool(true))
                && i.get("isOrganizer") != Some(&Value::Bool(true))
        })
        .collect();
    counts(
        "Invitee isMe, not organizer",
        me_invited.iter().copied(),
        "inviteeStatus",
    );
    let with_att: Vec<&Value> = evs
        .iter()
        .filter(|e| e.get("hasAttachments") == Some(&Value::Bool(true)))
        .collect();
    println!("events with hasAttachments: {}", with_att.len());
    keys(
        "Event.attachments[] in events list",
        evs.iter().flat_map(|e| arr(e, "attachments").iter()),
    );
    if let Some(e) = with_att.first() {
        let (pg, g) = (
            e.get("pGuid").and_then(Value::as_str).unwrap_or(""),
            e.get("guid").and_then(Value::as_str).unwrap_or(""),
        );
        let day = e
            .pointer("/localStartDate/0")
            .and_then(Value::as_i64)
            .map(|d| format!("{}-{:02}-{:02}", d / 10000, d / 100 % 100, d % 100))
            .unwrap_or_default();
        let detail = get(
            &http,
            &root,
            &p,
            &format!("/ca/eventdetail/{pg}/{g}"),
            &day,
            &day,
        )
        .await?;
        println!(
            "detail top-level keys: {:?}",
            detail.as_object().map(|o| o.keys().collect::<Vec<_>>())
        );
        let atts: Vec<&Value> = arr(&detail, "Event")
            .iter()
            .flat_map(|e| arr(e, "attachments").iter())
            .collect();
        keys("detail Event.attachments[]", atts.iter().copied());
        for a in &atts {
            if let Some(u) = a.get("url").and_then(Value::as_str) {
                let host = u.split('/').nth(2).unwrap_or("");
                let tail: String = host
                    .chars()
                    .rev()
                    .take(14)
                    .collect::<String>()
                    .chars()
                    .rev()
                    .collect();
                println!(
                    "    url: scheme {} host …{tail}, path segments {}, has query {}",
                    u.split(':').next().unwrap_or(""),
                    u.split('/').count().saturating_sub(3),
                    u.contains('?')
                );
            }
        }
        keys("detail Attachment", arr(&detail, "Attachment").iter());
    }
    Ok(())
}
