//! Live, on a throwaway list only: where Skykeep's delete puts a cleared reminder. Makes
//! "Skykeep test clear" with two reminders, ticks both off, deletes them with the call the
//! outbox sends for every delete (Clear included), and reads each back from Apple: still
//! there and marked `Deleted`, with its fields whole, is how Apple keeps its own deleted
//! reminders (reminders_deleted_census: kept, `Deleted` 1, for Recently Deleted's 30 days,
//! then gone for good). Then deletes the list and reads it back.
use anyhow::{anyhow, Result};
use quince_core::reminders::Reminder;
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
    let zc =
        quince_icloud::cloudkit::ZoneClient::new(&http, &root, "com.apple.reminders", p.clone());
    use quince_icloud::reminders as r;
    let list = r::create_list_cloudkit(&http, &root, p.clone(), "Skykeep test clear").await?;
    println!("made {list}");
    let mut outcome = Ok(());
    for title in ["Skykeep test clear one", "Skykeep test clear two"] {
        let guid = r::new_reminder_name();
        r::create_cloudkit_named(&http, &root, p.clone(), &guid, &list, title).await?;
        let made = Reminder {
            guid: guid.clone(),
            list_guid: list.clone(),
            title: title.into(),
            ..Default::default()
        };
        r::set_completed_cloudkit(&http, &root, p.clone(), &made, true).await?;
        r::delete_cloudkit(&http, &root, p.clone(), &made).await?;
        match zc.lookup_record("Reminders", &guid).await? {
            Some(back) => {
                let f = &back["fields"];
                println!(
                    "{guid}: kept by Apple, Deleted {}, Completed {}, title kept {}, list kept {}",
                    f["Deleted"]["value"],
                    f["Completed"]["value"],
                    f.get("TitleDocument").is_some(),
                    f["List"]["value"]["recordName"] == list.as_str(),
                );
                if f["Deleted"]["value"] != 1 {
                    outcome = Err(anyhow!("{guid} not marked deleted"));
                }
            }
            None => {
                println!("{guid}: gone from Apple altogether");
                outcome = Err(anyhow!("{guid} gone, not kept"));
            }
        }
    }
    r::delete_list_cloudkit(&http, &root, p.clone(), &list).await?;
    let gone = zc.lookup_record("Reminders", &list).await?;
    println!(
        "list after delete: Deleted = {}",
        gone.map_or("record gone".to_string(), |g| g["fields"]["Deleted"]
            ["value"]
            .to_string())
    );
    outcome
}
