//! Live, throwaway note only: files of each kind added to a new note one after another, as a
//! drop of several files adds them, each outcome printed; the note then sent to Recently
//! Deleted. Args: the files. KEEP=1 leaves the note (to look at it on a phone) and prints its
//! id; `DELETE=<id>` with no files sends that note to Recently Deleted.
use anyhow::{anyhow, Result};
#[tokio::main]
async fn main() -> Result<()> {
    let files: Vec<String> = std::env::args().skip(1).collect();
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
    let uploads = client.uploads().clone();
    let guid = if let Ok(guid) = std::env::var("DELETE") {
        guid
    } else {
        quince_icloud::notes::create_cloudkit(
            &http,
            &root,
            p.clone(),
            None,
            "Skykeep attach test\nsafe to delete",
            None,
        )
        .await?
    };
    println!("note {guid}");
    for f in &files {
        let r = quince_icloud::notes::attach::attach_file_cloudkit(
            &http,
            &uploads,
            &root,
            p.clone(),
            &guid,
            std::path::Path::new(f),
            None,
            0,
        )
        .await;
        match r {
            Ok(a) => println!("{f}: ok {} uti {}", a.attachment, a.uti),
            Err(e) => println!("{f}: FAILED {e}"),
        }
    }
    if std::env::var("KEEP").is_ok() {
        println!("kept: DELETE={guid} to send it to Recently Deleted");
        return Ok(());
    }
    let zc = quince_icloud::cloudkit::ZoneClient::new(&http, &root, "com.apple.notes", p.clone());
    let rec = zc
        .lookup_record("Notes", &guid)
        .await?
        .ok_or_else(|| anyhow!("gone"))?;
    let note = quince_core::notes::Note {
        guid: guid.clone(),
        folder_guid: None,
        title: "Skykeep attach test".into(),
        snippet: None,
        body: None,
        locked: false,
        pinned: false,
        created_at: None,
        modified_at: None,
        editable: true,
        etag: rec["recordChangeTag"].as_str().map(String::from),
        runs: None,
        shared_by: None,
    };
    quince_icloud::notes::delete_cloudkit(&http, &root, p, &note).await?;
    println!("sent to Recently Deleted");
    Ok(())
}
