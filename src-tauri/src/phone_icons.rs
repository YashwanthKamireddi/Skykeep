//! The iPhone's apps' own icons on their notifications here, as a Mac shows them. Bluetooth's
//! notification service names only the app (its bundle id), never its icon; the icon comes
//! from Apple's App Store, where every app's is published — Apple's own apps' too:
//! `itunes.apple.com/lookup` for where it is, then the picture from Apple's image servers
//! (`*.mzstatic.com`). Each by a client that reaches only that one host
//! (`quince_auth::listed_only`), and Apple's iCloud client is not widened by them. What is sent
//! is the app's bundle id and nothing about the person; Settings lists both hosts while the
//! iPhone is on (`HOSTS`).
//!
//! The same two hosts give what the iPhone plays its picture (`cover`): a song's own cover from
//! Apple's catalogue, looked for by its title, artist and album — sent, as the bundle id is, and
//! nothing about the person — or else the icon of the app playing it.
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

/// Whether `key` was looked for within `RETRY_AFTER`; marked as looked for now when not. Also
/// what keeps two notifications from one new app, or two updates of one song, from fetching
/// the same picture twice.
fn tried_lately(key: &str) -> bool {
    static TRIED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
    let mut tried = TRIED.lock().unwrap_or_else(|e| e.into_inner());
    let tried = tried.get_or_insert_with(HashMap::new);
    let now = Instant::now();
    tried.retain(|_, t| now.duration_since(*t) < RETRY_AFTER);
    if tried.contains_key(key) {
        return true;
    }
    tried.insert(key.to_string(), now);
    false
}

/// A picture kept as `name` in `dir`, or the App Store's "none" for it: whichever `found` gave.
async fn keep(dir: &Path, name: &str, found: Result<Option<Vec<u8>>, String>) {
    let unknown = dir.join(format!("{name}.none"));
    match found {
        Ok(Some(bytes)) => {
            let _ = tokio::fs::create_dir_all(dir).await;
            let part = dir.join(format!("{name}.part"));
            if tokio::fs::write(&part, bytes).await.is_ok()
                && tokio::fs::rename(&part, dir.join(name)).await.is_ok()
            {
                let _ = tokio::fs::remove_file(&unknown).await;
            }
        }
        Ok(None) => {
            let _ = tokio::fs::create_dir_all(dir).await;
            let _ = tokio::fs::write(&unknown, b"").await;
        }
        Err(_) => {}
    }
}

/// Whether `name` in `dir` is kept and fresh, or known to be missing lately.
fn settled(dir: &Path, name: &str) -> bool {
    age(&dir.join(name)).is_some_and(|a| a < FRESH)
        || age(&dir.join(format!("{name}.none"))).is_some_and(|a| a < UNKNOWN_FOR)
}

/// The app's icon fetched, unless it is here and fresh, or was looked for lately.
pub async fn ensure(app: &AppHandle, app_id: &str) {
    let (Some(dir), Some(name)) = (dir(app), file_name(app_id)) else {
        return;
    };
    let png = format!("{name}.png");
    if settled(&dir, &png) || tried_lately(app_id) {
        return;
    }
    keep(&dir, &png, fetch(app_id).await).await;
}

/// The App Store's answers, asked in the United States' store, which has nearly everything,
/// then in this computer's region's, for what is sold in one country only: the first that
/// `pick` finds something in.
async fn ask<T>(
    path_and_query: &[(&str, &str)],
    endpoint: &str,
    pick: impl Fn(&serde_json::Value) -> Option<T>,
) -> Result<Option<T>, String> {
    let mut stores = vec![None];
    if let Some(region) = region().filter(|r| r != "US") {
        stores.push(Some(region));
    }
    let client = quince_auth::listed_only(&[LOOKUP_HOST.to_string()])
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    for store in stores {
        let mut query: Vec<(&str, &str)> = path_and_query.to_vec();
        if let Some(country) = store.as_deref() {
            query.push(("country", country));
        }
        let url =
            reqwest::Url::parse_with_params(&format!("https://{LOOKUP_HOST}/{endpoint}"), &query)
                .map_err(|e| e.to_string())?;
        let body = client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| e.to_string())?
            .bytes()
            .await
            .map_err(|e| e.to_string())?;
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else {
            continue;
        };
        if let Some(found) = pick(&v) {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// A picture from Apple's image servers, by a client that reaches only its host.
async fn picture(at: reqwest::Url) -> Result<Vec<u8>, String> {
    let host = at.host_str().ok_or("no host")?.to_string();
    let bytes = quince_auth::listed_only(&[host])
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?
        .get(at)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    if bytes.len() > MOST_BYTES {
        return Err("too large".into());
    }
    Ok(bytes.to_vec())
}

/// The icon as a rounded PNG; `None` when the App Store has no such app.
async fn fetch(app_id: &str) -> Result<Option<Vec<u8>>, String> {
    let found = ask(&[("bundleId", app_id)], "lookup", |v| artwork(v, app_id)).await?;
    let Some(art) = found else { return Ok(None) };
    let bytes = picture(art).await?;
    crate::cpu::run(move || rounded(&bytes))
        .await?
        .ok_or_else(|| "not a picture".to_string())
        .map(Some)
}

/// An https address on Apple's image servers, asked for at `size` pixels in `format`: the last
/// part of the address (".../512x512bb.jpg") names what the server makes. Anything else, none.
fn apples_picture(at: &str, size: u32, format: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(at).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if url.scheme() != "https" || !host.ends_with(ART_DOMAIN) {
        return None;
    }
    let path = url.path().to_string();
    let (folder, last) = path.rsplit_once('/')?;
    if last.contains('x') && last.contains("bb.") {
        url.set_path(&format!("{folder}/{size}x{size}bb.{format}"));
    }
    Some(url)
}

/// Where the App Store's answer says the app's icon is: only for this very app.
fn artwork(v: &serde_json::Value, app_id: &str) -> Option<reqwest::Url> {
    let found = v["results"]
        .as_array()?
        .iter()
        .find(|r| r["bundleId"].as_str() == Some(app_id))?;
    let at = found["artworkUrl512"]
        .as_str()
        .or_else(|| found["artworkUrl100"].as_str())?;
    apples_picture(at, SIZE, "png")
}

/// Covers for the iPhone's player on the desktop's media controls (phone_media.rs on Linux,
/// phone_media_win.rs on Windows).
pub use covers::{look_for_cover, track_of, Track};

mod covers {
    use super::*;

    /// What the iPhone plays, as its player names it: the cover is looked for by these.
    #[derive(Clone, Debug, PartialEq, Eq, Hash)]
    pub struct Track {
        pub title: String,
        pub artist: String,
        pub album: String,
        /// The app playing it ("YouTube", "Spotify"): its icon stands in for a cover the
        /// catalogue doesn't have.
        pub player: String,
    }

    /// The track the iPhone's player is on, as its cover is looked for.
    pub fn track_of(n: &quince_phone::ams::NowPlaying) -> Track {
        Track {
            title: n.title.clone(),
            artist: n.artist.clone(),
            album: n.album.clone(),
            player: n.player.clone(),
        }
    }

    /// A new track's cover looked for, once per track however often the iPhone updates it;
    /// `found` is handed it when it comes, to show if that track still plays.
    pub fn look_for_cover(
        app: &AppHandle,
        track: &Track,
        found: impl FnOnce(Track, PathBuf) + Send + 'static,
    ) {
        static LOOKED: Mutex<Option<Track>> = Mutex::new(None);
        {
            let mut looked = LOOKED.lock().unwrap_or_else(|e| e.into_inner());
            if looked.as_ref() == Some(track) {
                return;
            }
            *looked = Some(track.clone());
        }
        if track.title.is_empty() {
            return;
        }
        let (app, track) = (app.clone(), track.clone());
        tauri::async_runtime::spawn(async move {
            if let Some(path) = cover(&app, &track).await {
                found(track, path);
            }
        });
    }

    const COVER: u32 = 600;

    fn cover_dir(app: &AppHandle) -> Option<PathBuf> {
        app.path()
            .app_cache_dir()
            .ok()
            .map(|d| d.join("iphone-covers"))
    }

    fn cover_name(t: &Track) -> String {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&t.title, &t.artist, &t.album).hash(&mut h);
        format!("{:016x}.jpg", h.finish())
    }

    /// The picture for what the iPhone plays: a song's own cover from Apple's catalogue, found by its
    /// title, artist and album — only one that matches them, never a near one — or else the icon of
    /// the app playing it. Fetched once and kept.
    pub async fn cover(app: &AppHandle, t: &Track) -> Option<PathBuf> {
        if t.title.is_empty() {
            return None;
        }
        if let Some(dir) = cover_dir(app) {
            let name = cover_name(t);
            if !settled(&dir, &name) && !tried_lately(&name) {
                keep(&dir, &name, song_cover(t).await).await;
            }
            let kept = dir.join(&name);
            if kept.is_file() {
                return Some(kept);
            }
        }
        let app_id = app_named(&t.player).await?;
        ensure(app, &app_id).await;
        cached(app, &app_id)
    }

    async fn song_cover(t: &Track) -> Result<Option<Vec<u8>>, String> {
        if t.artist.is_empty() {
            return Ok(None);
        }
        let term = format!("{} {}", t.artist, t.title);
        let found = ask(
            &[
                ("term", term.as_str()),
                ("media", "music"),
                ("entity", "song"),
                ("limit", "25"),
            ],
            "search",
            |v| song_match(v, t),
        )
        .await?;
        let Some(art) = found else { return Ok(None) };
        let bytes = picture(art).await?;
        // Only a picture is kept: what the player is pointed at must open as one.
        let is_picture = bytes.starts_with(&[0xFF, 0xD8, 0xFF]) || bytes.starts_with(b"\x89PNG");
        Ok(is_picture.then_some(bytes))
    }

    /// Words compared as letters and digits only: "Song - Remastered 2011" and
    /// "Song (Remastered 2011)" are one title.
    fn same_words(a: &str, b: &str) -> bool {
        let norm = |s: &str| -> String {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        };
        let (a, b) = (norm(a), norm(b));
        !a.is_empty() && a == b
    }

    /// The catalogue's song that is this one: the same title by the same artist, the same album
    /// first when there is one.
    pub(super) fn song_match(v: &serde_json::Value, t: &Track) -> Option<reqwest::Url> {
        let songs: Vec<&serde_json::Value> = v["results"]
            .as_array()?
            .iter()
            .filter(|r| {
                same_words(r["trackName"].as_str().unwrap_or_default(), &t.title)
                    && same_words(r["artistName"].as_str().unwrap_or_default(), &t.artist)
            })
            .collect();
        let song = songs
            .iter()
            .find(|r| same_words(r["collectionName"].as_str().unwrap_or_default(), &t.album))
            .or_else(|| songs.first())?;
        apples_picture(song["artworkUrl100"].as_str()?, COVER, "jpg")
    }

    /// The bundle id of the iPhone app with this name, as the App Store names it ("YouTube"): only
    /// an app named exactly so.
    async fn app_named(name: &str) -> Option<String> {
        static KNOWN: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
        if name.is_empty() {
            return None;
        }
        if let Some(known) = KNOWN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|k| k.get(name).cloned())
        {
            return known;
        }
        let found = ask(
            &[("term", name), ("entity", "software"), ("limit", "10")],
            "search",
            |v| {
                v["results"]
                    .as_array()?
                    .iter()
                    .find(|r| r["trackName"].as_str() == Some(name))
                    .and_then(|r| r["bundleId"].as_str())
                    .map(str::to_string)
            },
        )
        .await
        .ok()?;
        KNOWN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(name.to_string(), found.clone());
        found
    }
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
        (r.len() == 2 && r.bytes().all(|b| b.is_ascii_alphabetic())).then(|| r.to_ascii_uppercase())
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

    fn json(s: String) -> serde_json::Value {
        serde_json::from_str(&s).unwrap()
    }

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
                &json(answer("net.whatsapp.WhatsApp", good)),
                "net.whatsapp.WhatsApp"
            )
            .unwrap()
            .as_str(),
            "https://is1-ssl.mzstatic.com/image/thumb/a/b/AppIcon.png/128x128bb.png"
        );
        assert!(artwork(&json(answer("other.app", good)), "net.whatsapp.WhatsApp").is_none());
        for bad in [
            "http://is1-ssl.mzstatic.com/x/512x512bb.jpg",
            "https://evil.example/x/512x512bb.jpg",
            "https://mzstatic.com.evil.example/x/512x512bb.jpg",
        ] {
            assert!(artwork(&json(answer("a.b", bad)), "a.b").is_none(), "{bad}");
        }
    }
}
