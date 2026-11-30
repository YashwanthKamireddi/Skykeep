//! Live, on a throwaway list only: Undo of a delete, as the outbox sends it. Makes "Skykeep
//! test undo" with one reminder, deletes it with the call the outbox sends for a delete, then
//! restores it with the call it sends for Undo, reading the record back from Apple after each
//! (and from the zone's change feed, as a pass reads it). Then deletes the list and reads it
//! back.
use anyhow::{anyhow, Result};
use quince_core::reminders::Reminder;
use quince_icloud::cloudkit::ZoneClient;
use serde_json::Value;

async fn deleted(zc: &ZoneClient<'_>, guid: &str) -> Result<Value> {
    Ok(zc
        .lookup_record("Reminders", guid)
        .await?
        .map_or(Value::from("record gone"), |b| {
            b["fields"]["Deleted"]["value"].clone()
        }))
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
        .service_url("ckdatabasews")
        .ok_or_else(|| anyhow!("no ckdatabasews"))?;
    let (http, p) = (client.http().clone(), client.service_params());
    let zc = ZoneClient::new(&http, &root, "com.apple.reminders", p.clone());
    use quince_icloud::reminders as r;
    let list = r::create_list_cloudkit(&http, &root, p.clone(), "Skykeep test undo").await?;
    println!("made {list}");
    let guid = r::new_reminder_name();
    let title = "Skykeep test undo one";
    r::create_cloudkit_named(&http, &root, p.clone(), &guid, &list, title).await?;
    let made = Reminder {
        guid: guid.clone(),
        list_guid: list.clone(),
        title: title.into(),
        ..Default::default()
    };
    r::delete_cloudkit(&http, &root, p.clone(), &made).await?;
    println!("after delete: Deleted = {}", deleted(&zc, &guid).await?);
    r::restore_cloudkit(&http, &root, p.clone(), &made).await?;
    let after = deleted(&zc, &guid).await?;
    println!("after undo:   Deleted = {after}");
    let walk = zc.all_records("Reminders", None).await?;
    let live = walk.records.iter().any(|x| {
        x["recordName"] == guid.as_str()
            && x["fields"]["Deleted"]["value"] == 0
            && x["fields"]["List"]["value"]["recordName"] == list.as_str()
    });
    println!("the change feed has it live in its list: {live}");
    r::delete_list_cloudkit(&http, &root, p.clone(), &list).await?;
    println!(
        "after the list is deleted: list Deleted = {}, reminder Deleted = {}",
        deleted(&zc, &list).await?,
        deleted(&zc, &guid).await?
    );
    if after != 0 || !live {
        return Err(anyhow!("not brought back"));
    }
    Ok(())
}
