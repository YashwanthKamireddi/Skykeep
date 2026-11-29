//! Live, throwaway: one new test JPEG ("Skykeep test duplicate") uploaded twice as the phone's
//! backup uploads; the second answer printed (is it refused as a duplicate?), then the photo sent
//! to Recently Deleted.
use anyhow::{anyhow, Result};
#[tokio::main]
async fn main() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("HOME")?).join(".local/share/quince-probe");
    let mut client = quince_auth::Client::new(&dir)?;
    if !client.resume().await? {
        return Err(anyhow!("no session"));
    }
    let ck = client
        .session()
        .service_url("ckdatabasews")
        .ok_or_else(|| anyhow!("no ck"))?;
    let up = client
        .session()
        .service_url("photosupload")
        .ok_or_else(|| anyhow!("no photosupload"))?;
    let (http, uploads, p) = (
        client.http().clone(),
        client.uploads().clone(),
        client.service_params(),
    );
    let dsid = p
        .iter()
        .find(|(k, _)| k == "dsid")
        .map(|(_, v)| v.clone())
        .ok_or_else(|| anyhow!("no dsid"))?;
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos() as u32;
    let img = image::RgbImage::from_fn(320, 240, |x, y| {
        image::Rgb([
            (x ^ seed) as u8,
            (y.wrapping_mul(seed)) as u8,
            (seed >> 8) as u8,
        ])
    });
    let path = std::env::temp_dir().join("Skykeep test duplicate.jpg");
    img.save(&path)?;
    let zc = quince_icloud::cloudkit::ZoneClient::new(
        &http,
        &ck,
        quince_icloud::photos::CONTAINER,
        p.clone(),
    );
    let zone = quince_icloud::photos::library_zone(&zc).await;
    let none: std::sync::Arc<dyn Fn(quince_icloud::photos_upload::Stage) + Send + Sync> =
        std::sync::Arc::new(|_| {});
    let mut made = None;
    for round in 1..=3 {
        if round > 1 {
            tokio::time::sleep(std::time::Duration::from_secs(45)).await;
        }
        let sent = quince_icloud::photos_upload::send(
            &http,
            &uploads,
            &up,
            &dsid,
            &zone,
            &path,
            "Skykeep test duplicate.jpg",
            0,
            "UTC",
            0,
            "skykeep-test",
            none.clone(),
        )
        .await?;
        match sent {
            quince_icloud::photos_upload::Sending::Sent(s) => {
                println!("round {round}: SENT asset {}", s.made.asset);
                made.get_or_insert(s.made.asset);
            }
            quince_icloud::photos_upload::Sending::Refused(r) => {
                println!("round {round}: REFUSED {}", r.words())
            }
        }
    }
    let _ = std::fs::remove_file(&path);
    if let Some(asset) = made {
        let rec = zc
            .lookup_record(&zone, &asset)
            .await?
            .ok_or_else(|| anyhow!("asset gone"))?;
        quince_icloud::photos::set_flag(
            &http,
            &ck,
            p.clone(),
            None,
            &asset,
            rec["recordChangeTag"].as_str(),
            quince_icloud::photos::Flag::Deleted,
            true,
        )
        .await?;
        println!("test photo {asset} sent to Recently Deleted");
    }
    Ok(())
}
