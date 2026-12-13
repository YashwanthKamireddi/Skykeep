//! Writes only its own test event. Makes "Skykeep test attachment" tomorrow in a calendar of
//! this account, attaches a small text file the way icloud.com does (`ca/attachment`), reads
//! back what Apple holds for it (key names, types, the link's shape — never a value), downloads
//! the file through its link and compares the bytes, takes the attachment off again with an
//! ordinary event save, and deletes the event.
//!
//!   cargo run -p quince-probe --example calendar_attachment_roundtrip
use anyhow::{anyhow, Result};
use quince_icloud::calendar::CalendarClient;
use serde_json::{json, Value};

const BYTES: &[u8] = b"Skykeep test attachment\n";

fn q(p: &[(String, String)], day: &str, extra: &[(&str, String)]) -> Vec<(String, String)> {
    let mut q = p.to_vec();
    for (k, v) in [
        ("clientVersion", "5.1"),
        ("requestID", "4"),
        ("startDate", day),
        ("endDate", day),
        ("lang", "en-us"),
        ("usertz", "Asia/Kolkata"),
    ] {
        q.push((k.into(), v.into()));
    }
    for (k, v) in extra {
        q.push(((*k).into(), v.clone()));
    }
    q
}

fn shape(label: &str, detail: &Value) -> Vec<Value> {
    let atts: Vec<Value> = detail
        .pointer("/Event/0/attachments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    println!(
        "{label}: hasAttachments={:?}, {} attachments",
        detail.pointer("/Event/0/hasAttachments"),
        atts.len()
    );
    for a in &atts {
        let keys: Vec<(String, &'static str)> = a
            .as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            match v {
                                Value::String(_) => "string",
                                Value::Number(_) => "number",
                                Value::Bool(_) => "bool",
                                Value::Null => "null",
                                _ => "other",
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        println!("    keys {keys:?}");
        println!(
            "    name is ours: {}, type {:?}, size {:?}",
            a.get("name").and_then(Value::as_str) == Some("skykeep-test.txt"),
            a.get("type"),
            a.get("size")
        );
        if let Some(u) = a.get("url").and_then(Value::as_str) {
            let host = u.split('/').nth(2).unwrap_or("");
            let parts: Vec<&str> = host.split('.').collect();
            println!(
                "    url: scheme {}, host first label pattern {:?}, domain {}, path segments {}, query {}",
                u.split(':').next().unwrap_or(""),
                parts.first().map(|f| f.chars().map(|c| if c.is_ascii_digit() { '9' } else { c }).collect::<String>()),
                parts.iter().rev().take(2).rev().cloned().collect::<Vec<_>>().join("."),
                u.split('?').next().unwrap_or("").split('/').count().saturating_sub(3),
                u.contains('?')
            );
        }
    }
    atts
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
    let dsid = p.iter().find(|(k, _)| k == "dsid").map(|(_, v)| v.clone());
    println!("service params carry dsid: {}", dsid.is_some());
    let cal = CalendarClient::new(&http, &root, p.clone());
    let kolkata = jiff::tz::TimeZone::get("Asia/Kolkata")?;
    let tomorrow = jiff::Zoned::now()
        .with_time_zone(kolkata.clone())
        .date()
        .checked_add(jiff::Span::new().days(1))?;
    let day = tomorrow.to_string();
    let ctag_now = || async {
        let s = cal.startup(&day, &day, "Asia/Kolkata").await.ok()?;
        s.calendars.into_iter().find(|c| c.writable)
    };
    let calendar = ctag_now()
        .await
        .ok_or_else(|| anyhow!("no writable calendar"))?;
    let start = tomorrow
        .at(15, 0, 0, 0)
        .to_zoned(kolkata)?
        .timestamp()
        .as_second();
    let guid = uuid::Uuid::new_v4().to_string().to_uppercase();
    let event = quince_core::calendar::Event {
        guid: guid.clone(),
        calendar_guid: calendar.guid.clone(),
        title: "Skykeep test attachment".into(),
        starts_at: start,
        ends_at: start + 1800,
        timezone: Some("Asia/Kolkata".into()),
        ..Default::default()
    };
    cal.put_event(&event, calendar.ctag.as_deref()).await?;
    let detail = cal
        .event_detail_body(&event, &day)
        .await?
        .ok_or_else(|| anyhow!("not kept"))?;
    shape("after create", &detail);
    let etag = detail
        .pointer("/Event/0/etag")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let ctag = ctag_now().await.and_then(|c| c.ctag).unwrap_or_default();
    let r = http
        .post(format!("{root}/ca/attachment/{}/{guid}", calendar.guid))
        .query(&q(
            &p,
            &day,
            &[
                ("X-name", "skykeep-test.txt".into()),
                ("X-type", "text/plain".into()),
                ("ctag", ctag),
                ("ifMatch", etag),
            ],
        ))
        .header("content-type", "text/plain")
        .body(BYTES.to_vec())
        .send()
        .await?;
    let status = r.status();
    let answer: Value = serde_json::from_str(&r.text().await?).unwrap_or(Value::Null);
    println!(
        "upload: {status}; answer keys {:?}; ChangeSet keys {:?}; updates keys {:?}; attachments in answer {}",
        answer.as_object().map(|o| o.keys().collect::<Vec<_>>()),
        answer.pointer("/ChangeSet").and_then(Value::as_object).map(|o| o.keys().collect::<Vec<_>>()),
        answer.pointer("/ChangeSet/updates").and_then(Value::as_object).map(|o| o.keys().collect::<Vec<_>>()),
        answer.pointer("/ChangeSet/updates/Event/0/attachments").and_then(Value::as_array).map_or(0, Vec::len),
    );

    let detail = cal
        .event_detail_body(&event, &day)
        .await?
        .ok_or_else(|| anyhow!("gone"))?;
    let atts = shape("after upload", &detail);
    if let Some(url) = atts
        .first()
        .and_then(|a| a.get("url"))
        .and_then(Value::as_str)
    {
        for (label, u) in [
            ("as given", url.to_string()),
            (
                "with ?dsid",
                format!(
                    "{url}{}dsid={}",
                    if url.contains('?') { "&" } else { "?" },
                    dsid.clone().unwrap_or_default()
                ),
            ),
        ] {
            let r = http.get(&u).send().await?;
            let status = r.status();
            let ctype = r
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let disp = r.headers().get("content-disposition").is_some();
            let body = r.bytes().await?;
            println!("download {label}: {status}, content-type {ctype:?}, disposition {disp}, {} bytes, same bytes {}", body.len(), body.as_ref() == BYTES);
        }
    }

    // Take it off: the event saved with no attachments, as icloud.com's remove marks the event
    // dirty and saves it.
    let mut ev = detail
        .pointer("/Event/0")
        .cloned()
        .ok_or_else(|| anyhow!("no event"))?;
    ev["attachments"] = json!([]);
    let body = json!({ "Event": ev, "ClientState": { "Collection": [{ "guid": calendar.guid, "ctag": ctag_now().await.and_then(|c| c.ctag) }] } });
    let r = http
        .post(format!("{root}/ca/events/{}/{guid}", calendar.guid))
        .query(&q(&p, &day, &[]))
        .json(&body)
        .send()
        .await?;
    println!("remove by save: {}", r.status());
    let detail = cal
        .event_detail_body(&event, &day)
        .await?
        .ok_or_else(|| anyhow!("gone"))?;
    shape("after remove", &detail);

    let current = cal
        .current_event(&event)
        .await?
        .ok_or_else(|| anyhow!("gone"))?;
    cal.delete_event(&current, ctag_now().await.and_then(|c| c.ctag).as_deref())
        .await?;
    println!("deleted the test event");
    Ok(())
}
