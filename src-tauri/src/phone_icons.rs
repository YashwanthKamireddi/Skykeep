//! The iPhone's apps' own icons on their notifications here, as a Mac shows them. Bluetooth's
//! notification service names only the app (its bundle id), never its icon; the icon comes
//! from Apple's App Store, where every app's is published — Apple's own apps' too:
//! `itunes.apple.com/lookup` for where it is, then the picture from Apple's image servers
//! (`*.mzstatic.com`). Each by a client that reaches only that one host
//! (`quince_auth::listed_only`), and Apple's iCloud client is not widened by them. What is sent
//! is the app's bundle id and nothing about the person; Settings lists both hosts while the
//! iPhone is on (`HOSTS`).
//!
//! Each icon is fetched once and kept (128 px, its corners rounded as the iPhone draws them),
//! looked at again after a month; an app the App Store doesn't know is asked about again after
//! a week, and a failed fetch after ten minutes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Manager};

/// What Settings › What Skykeep Reaches lists while the iPhone is on.
pub const HOSTS: [&str; 2] = ["itunes.apple.com", "mzstatic.com"];
const LOOKUP_HOST: &str = "itunes.apple.com";
const ART_DOMAIN: &str = ".mzstatic.com";

const SIZE: u32 = 128;
const FRESH: Duration = Duration::from_secs(30 * 24 * 3600);
const UNKNOWN_FOR: Duration = Duration::from_secs(7 * 24 * 3600);
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
const MOST_BYTES: usize = 2 * 1024 * 1024;

fn dir(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_cache_dir()
        .ok()
        .map(|d| d.join("iphone-app-icons"))
}

/// A bundle id as a file name: only what bundle ids are made of, so it can name nothing else.
fn file_name(app_id: &str) -> Option<&str> {
    (!app_id.is_empty()
        && app_id.len() <= 200
        && !app_id.starts_with('.')
        && app_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')))
    .then_some(app_id)
}

fn age(path: &Path) -> Option<Duration> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(
        SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default(),
    )
}

/// The app's icon, when it is here.
pub fn cached(app: &AppHandle, app_id: &str) -> Option<PathBuf> {
    let path = dir(app)?.join(format!("{}.png", file_name(app_id)?));
    path.is_file().then_some(path)
}

/// The app's icon fetched, unless it is here and fresh, or was looked for lately.
pub async fn ensure(app: &AppHandle, app_id: &str) {
    let (Some(dir), Some(name)) = (dir(app), file_name(app_id)) else {
        return;
    };
    let png = dir.join(format!("{name}.png"));
    let unknown = dir.join(format!("{name}.none"));
    if age(&png).is_some_and(|a| a < FRESH) || age(&unknown).is_some_and(|a| a < UNKNOWN_FOR) {
        return;
    }
    {
        static TRIED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
        let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
        let tried = tried.get_or_insert_with(HashMap::new);
        let now = Instant::now();
        // Also what keeps two notifications from one new app from fetching it twice.
        if tried
            .get(app_id)
            .is_some_and(|t| now.duration_since(*t) < RETRY_AFTER)
        {
            return;
        }
        tried.insert(app_id.to_string(), now);
    }
    match fetch(app_id).await {
        Ok(Some(bytes)) => {
            let _ = tokio::fs::create_dir_all(&dir).await;
            let part = dir.join(format!("{name}.png.part"));
            if tokio::fs::write(&part, bytes).await.is_ok()
                && tokio::fs::rename(&part, &png).await.is_ok()
            {
                let _ = tokio::fs::remove_file(&unknown).await;
            }
        }
        Ok(None) => {
            let _ = tokio::fs::create_dir_all(&dir).await;
            let _ = tokio::fs::write(&unknown, b"").await;
        }
        Err(_) => {}
    }
}

/// The icon as a rounded PNG; `None` when the App Store has no such app.
async fn fetch(app_id: &str) -> Result<Option<Vec<u8>>, String> {
    // The App Store of the United States has nearly every app; one sold in a single country
    // only is found in the store of this computer's region.
    let mut stores = vec![None];
    if let Some(region) = region().filter(|r| r != "US") {
        stores.push(Some(region));
    }
    let lookup = quince_auth::listed_only(&[LOOKUP_HOST.to_string()])
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    let mut art = None;
    for store in stores {
        let mut url = format!("https://{LOOKUP_HOST}/lookup?bundleId={app_id}");
        if let Some(country) = store {
            url.push_str(&format!("&country={country}"));
        }
        let body = lookup
            .get(&url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        art = artwork(&body, app_id);
        if art.is_some() {
            break;
        }
    }
    let Some(art) = art else { return Ok(None) };
    let host = art.host_str().ok_or("no host")?.to_string();
    let picture = quince_auth::listed_only(&[host])
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?
        .get(art)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    if picture.len() > MOST_BYTES {
        return Err("too large".into());
    }
    crate::cpu::run(move || rounded(&picture))
        .await?
        .ok_or_else(|| "not a picture".to_string())
        .map(Some)
}

/// Where the App Store's answer says the app's icon is, asked for at this size as a PNG: only an
/// https address on Apple's image servers, and only for this very app.
fn artwork(body: &[u8], app_id: &str) -> Option<reqwest::Url> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let found = v["results"]
        .as_array()?
        .iter()
        .find(|r| r["bundleId"].as_str() == Some(app_id))?;
    let at = found["artworkUrl512"]
        .as_str()
        .or_else(|| found["artworkUrl100"].as_str())?;
    let mut url = reqwest::Url::parse(at).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if url.scheme() != "https" || !host.ends_with(ART_DOMAIN) {
        return None;
    }
    // ".../512x512bb.jpg": the last part names the size and the format the server makes.
    let path = url.path().to_string();
    let (folder, last) = path.rsplit_once('/')?;
    if last.contains('x') && last.contains("bb.") {
        url.set_path(&format!("{folder}/{SIZE}x{SIZE}bb.png"));
    }
    Some(url)
}

/// The icon at `SIZE`, its corners rounded as the iPhone's home screen draws them: a
/// superellipse (|x|⁵ + |y|⁵ ≤ 1), its edge smoothed by sampling each pixel sixteen times.
fn rounded(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut img = image::load_from_memory(bytes).ok()?.to_rgba8();
    if img.dimensions() != (SIZE, SIZE) {
        img = image::imageops::resize(&img, SIZE, SIZE, image::imageops::FilterType::Lanczos3);
    }
    #[allow(clippy::cast_precision_loss)]
    let half = SIZE as f32 / 2.0;
    for (x, y, px) in img.enumerate_pixels_mut() {
        let mut inside = 0u8;
        for sy in 0..4u8 {
            for sx in 0..4u8 {
                #[allow(clippy::cast_precision_loss)]
                let (fx, fy) = (
                    (x as f32 + (f32::from(sx) + 0.5) / 4.0 - half) / half,
                    (y as f32 + (f32::from(sy) + 0.5) / 4.0 - half) / half,
                );
                if fx.abs().powi(5) + fy.abs().powi(5) <= 1.0 {
                    inside += 1;
                }
            }
        }
        if inside < 16 {
            px[3] = (u16::from(px[3]) * u16::from(inside) / 16) as u8;
        }
    }
    use image::ImageEncoder as _;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(img.as_raw(), SIZE, SIZE, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// This computer's region, as the App Store names countries ("IN").
fn region() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::GetUserDefaultGeoName;
        let mut buf = [0u16; 16];
        let n = unsafe { GetUserDefaultGeoName(&mut buf) };
        let n = usize::try_from(n).ok()?.checked_sub(1)?;
        let r = String::from_utf16(buf.get(..n)?).ok()?;
        (r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic()))
            .then(|| r.to_ascii_uppercase())
    }
    #[cfg(not(windows))]
    {
        // en_IN.UTF-8 → IN
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.is_empty())
            .and_then(|v| {
                let tag = v.split(['.', '@']).next()?.to_string();
                let r = tag.split_once('_')?.1.to_string();
                (r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic()))
                    .then(|| r.to_ascii_uppercase())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only Apple's image servers over https, for the very app asked about: an answer naming
    /// another host, or another app, fetches nothing.
    #[test]
    fn artwork_is_only_apples_and_only_this_apps() {
        let answer = |id: &str, url: &str| {
            format!(
                r#"{{"resultCount":1,"results":[{{"bundleId":"{id}","artworkUrl512":"{url}"}}]}}"#
            )
        };
        let good = "https://is1-ssl.mzstatic.com/image/thumb/a/b/AppIcon.png/512x512bb.jpg";
        assert_eq!(
            artwork(
                answer("net.whatsapp.WhatsApp", good).as_bytes(),
                "net.whatsapp.WhatsApp"
            )
            .unwrap()
            .as_str(),
            "https://is1-ssl.mzstatic.com/image/thumb/a/b/AppIcon.png/128x128bb.png"
        );
        assert!(artwork(
            answer("other.app", good).as_bytes(),
            "net.whatsapp.WhatsApp"
        )
        .is_none());
        for bad in [
            "http://is1-ssl.mzstatic.com/x/512x512bb.jpg",
            "https://evil.example/x/512x512bb.jpg",
            "https://mzstatic.com.evil.example/x/512x512bb.jpg",
        ] {
            assert!(
                artwork(answer("a.b", bad).as_bytes(), "a.b").is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_bundle_id_names_only_its_own_file() {
        assert_eq!(
            file_name("net.whatsapp.WhatsApp"),
            Some("net.whatsapp.WhatsApp")
        );
        for bad in ["", "../x", "a/b", ".hidden", "a\\b", "a b"] {
            assert!(file_name(bad).is_none(), "{bad}");
        }
    }
}
