//! Live, on a throwaway list only: Sort By written as Skykeep writes it. Makes "Skykeep test
//! sort", sets each order Sort By offers through `set_list_sorting_cloudkit`, reads the list
//! back from Apple after each (its `SortingStyle` and the `sortingStyle` token), then deletes
//! the list and reads it back once more to show it gone.
use anyhow::{anyhow, Result};
use serde_json::Value;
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
    let guid = r::create_list_cloudkit(&http, &root, p.clone(), "Skykeep test sort").await?;
    println!("made {guid}");
    let read = |rec: &Value| {
        let tokens: Value = rec["fields"]["ResolutionTokenMap"]["value"]
            .as_str()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        (
            rec["fields"]["SortingStyle"]["value"].clone(),
            tokens["map"]["sortingStyle"]["counter"].clone(),
        )
    };
    let made = zc
        .lookup_record("Reminders", &guid)
        .await?
        .unwrap_or_default();
    println!("as made: {:?}", read(&made));
    let mut outcome = Ok(());
    for sorting in [
        "displayDate_desc",
        "creationDate_asc",
        "priority_desc",
        "title_asc",
        "manual",
    ] {
        if let Err(e) = r::set_list_sorting_cloudkit(&http, &root, p.clone(), &guid, sorting).await
        {
            outcome = Err(anyhow!("{sorting}: {e}"));
            break;
        }
        let back = zc
            .lookup_record("Reminders", &guid)
            .await?
            .unwrap_or_default();
        let (style, counter) = read(&back);
        println!("set {sorting:18} read back {style} (token counter {counter})");
        if style != sorting {
            outcome = Err(anyhow!("{sorting} read back as {style}"));
            break;
        }
    }
    let refused = r::set_list_sorting_cloudkit(&http, &root, p.clone(), &guid, "sideways_up").await;
    println!(
        "an unknown order is refused before it goes: {}",
        refused.is_err()
    );
    r::delete_list_cloudkit(&http, &root, p.clone(), &guid).await?;
    let gone = zc.lookup_record("Reminders", &guid).await?;
    println!(
        "after delete: Deleted = {}",
        gone.map_or(Value::from("record gone"), |g| g["fields"]["Deleted"]
            ["value"]
            .clone())
    );
    outcome
}
