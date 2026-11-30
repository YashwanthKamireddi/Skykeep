//! Live, throwaway event only: Show As set to Free, read back as Apple holds it, kept through an
//! edit, set to Busy, read back; then deleted. Prints the raw `transparent` Apple returns.
use anyhow::{anyhow, Result};
use serde_json::Value;

fn raw(body: Option<Value>) -> Option<Value> {
    body.and_then(|b| {
        b.pointer("/Event/0")
            .or_else(|| b.pointer("/Event"))
            .and_then(|e| e.get("transparent").cloned())
    })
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
    let snap = cal
        .startup("2026-12-01", "2026-12-31", "Asia/Kolkata")
        .await?;
    let home = snap
        .calendars
        .iter()
        .find(|c| c.writable && c.is_default)
        .or_else(|| snap.calendars.iter().find(|c| c.writable))
        .ok_or_else(|| anyhow!("no writable calendar"))?;
    let event = quince_core::calendar::Event {
        guid: uuid::Uuid::new_v4().to_string().to_uppercase(),
        calendar_guid: home.guid.clone(),
        title: "Skykeep test free-busy".into(),
        starts_at: 1_796_100_000,
        ends_at: 1_796_103_600,
        timezone: Some("Asia/Kolkata".into()),
        ..Default::default()
    };
    let day = quince_icloud::calendar::day_of(event.starts_at, Some("Asia/Kolkata"));
    let result = async {
        cal.put_event(&event, None).await?;
        println!(
            "made:  transparent={:?} free_of={}",
            raw(cal.event_detail_body(&event, &day).await?),
            cal.free_of(&event).await?
        );
        cal.put_event_moved(&event, None, None, None, None, None, Some(true))
            .await?;
        println!(
            "free:  transparent={:?} free_of={}",
            raw(cal.event_detail_body(&event, &day).await?),
            cal.free_of(&event).await?
        );
        let mut renamed = event.clone();
        renamed.title = "Skykeep test free-busy, renamed".into();
        cal.put_event(&renamed, None).await?;
        println!(
            "edit:  transparent={:?} free_of={}",
            raw(cal.event_detail_body(&event, &day).await?),
            cal.free_of(&event).await?
        );
        cal.put_event_moved(&renamed, None, None, None, None, None, Some(false))
            .await?;
        println!(
            "busy:  transparent={:?} free_of={}",
            raw(cal.event_detail_body(&event, &day).await?),
            cal.free_of(&event).await?
        );
        anyhow::Ok(())
    }
    .await;
    cal.delete_event(&event, None).await?;
    println!(
        "deleted: still there = {}",
        cal.event_detail_body(&event, &day).await?.is_some()
    );
    result?;
    // An all-day event made with no Show As: what Apple makes of it.
    let whole_day = quince_core::calendar::Event {
        guid: uuid::Uuid::new_v4().to_string().to_uppercase(),
        title: "Skykeep test free-busy all-day".into(),
        starts_at: 1_796_083_200,
        ends_at: 1_796_169_600,
        all_day: true,
        timezone: None,
        ..event.clone()
    };
    let made = cal.put_event(&whole_day, None).await;
    let zone = quince_icloud::calendar::event_zone(&whole_day);
    let all_day = quince_icloud::calendar::day_of(whole_day.starts_at, zone.as_deref());
    if made.is_ok() {
        println!(
            "all-day made: transparent={:?} free_of={}",
            raw(cal.event_detail_body(&whole_day, &all_day).await?),
            cal.free_of(&whole_day).await?
        );
    }
    cal.delete_event(&whole_day, None).await?;
    println!(
        "all-day deleted: still there = {}",
        cal.event_detail_body(&whole_day, &all_day).await?.is_some()
    );
    made.map(|_| ()).map_err(Into::into)
}
