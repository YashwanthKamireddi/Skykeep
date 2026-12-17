//! The iPhone's player on this desktop's own media controls (Linux, MPRIS): what it plays shown
//! wherever the desktop shows a player — a panel's media widget, the lock screen — and the media
//! keys and those widgets' buttons playing, pausing and skipping on the iPhone (Apple Media
//! Service, crates/quince-phone ams.rs). There as a player named "iPhone" only while the iPhone
//! has something to play: never an empty player.

use crate::phone_icons::Track;
use quince_phone::ams::{NowPlaying, Playback, Remote};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, Once};
use std::time::Instant;
use tauri::AppHandle;
use tokio::sync::{Notify, OnceCell};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const NAME: &str = "org.mpris.MediaPlayer2.skykeep_iphone";
const PATH: &str = "/org/mpris/MediaPlayer2";
/// One track at a time: its id never needs to change.
const TRACK: &str = "/io/github/yashwanthkamireddi/Skykeep/iPhone/Track";

static NOW: Mutex<Option<NowPlaying>> = Mutex::new(None);
static BUS: OnceCell<Option<zbus::Connection>> = OnceCell::const_new();
/// The picture of what plays now (phone_icons.rs `cover`), for the track it was found for.
static ART: Mutex<Option<(Track, PathBuf)>> = Mutex::new(None);
/// The track whose picture was last looked for.
static LOOKED: Mutex<Option<Track>> = Mutex::new(None);

fn track_of(n: &NowPlaying) -> Track {
    Track {
        title: n.title.clone(),
        artist: n.artist.clone(),
        album: n.album.clone(),
        player: n.player.clone(),
    }
}

/// Something new to tell the desktop: wakes the one task that does (`publish`).
static CHANGED: Notify = Notify::const_new();

fn now() -> Option<NowPlaying> {
    NOW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn owned(v: Value<'_>) -> Option<OwnedValue> {
    v.try_to_owned().ok()
}

struct Root;

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {}
    fn quit(&self) {}
    #[zbus(property)]
    fn identity(&self) -> String {
        "iPhone".into()
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Player;

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play(&self) {
        crate::phone::media(Remote::Play);
    }
    fn pause(&self) {
        crate::phone::media(Remote::Pause);
    }
    fn play_pause(&self) {
        crate::phone::media(Remote::TogglePlayPause);
    }
    fn stop(&self) {
        crate::phone::media(Remote::Pause);
    }
    fn next(&self) {
        crate::phone::media(Remote::Next);
    }
    fn previous(&self) {
        crate::phone::media(Remote::Previous);
    }
    fn seek(&self, _offset: i64) {}
    fn set_position(&self, _track: ObjectPath<'_>, _position: i64) {}
    fn open_uri(&self, _uri: String) {}

    #[zbus(property)]
    fn playback_status(&self) -> String {
        match now() {
            Some(n) if n.has_track() => match n.playback {
                Playback::Paused => "Paused",
                _ => "Playing",
            },
            _ => "Stopped",
        }
        .into()
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let mut m = HashMap::new();
        let Some(n) = now() else { return m };
        if let Some(v) = ObjectPath::try_from(TRACK)
            .ok()
            .and_then(|p| owned(Value::from(p)))
        {
            m.insert("mpris:trackid".into(), v);
        }
        for (key, text) in [("xesam:title", &n.title), ("xesam:album", &n.album)] {
            if !text.is_empty() {
                if let Some(v) = owned(Value::from(text.as_str())) {
                    m.insert(key.into(), v);
                }
            }
        }
        if !n.artist.is_empty() {
            if let Some(v) = owned(Value::from(vec![n.artist.clone()])) {
                m.insert("xesam:artist".into(), v);
            }
        }
        // Its picture, once found, and only while the same track plays.
        let art = ART.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some((_, path)) = art.filter(|(t, _)| *t == track_of(&n)) {
            if let Some(v) = reqwest::Url::from_file_path(&path)
                .ok()
                .and_then(|u| owned(Value::from(u.as_str())))
            {
                m.insert("mpris:artUrl".into(), v);
            }
        }
        if let Some(d) = n.duration.filter(|d| *d > 0.0) {
            #[allow(clippy::cast_possible_truncation)]
            if let Some(v) = owned(Value::from((d * 1_000_000.0) as i64)) {
                m.insert("mpris:length".into(), v);
            }
        }
        m
    }
    /// Microseconds into the track now: worked out from the iPhone's last report and its rate,
    /// as Apple's specification says, so it moves without the iPhone sending every second.
    #[zbus(property)]
    fn position(&self) -> i64 {
        #[allow(clippy::cast_possible_truncation)]
        now().map_or(0, |n| (n.position(Instant::now()) * 1_000_000.0) as i64)
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        now().and_then(|n| n.volume).unwrap_or(1.0)
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        takes(Remote::Next)
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        takes(Remote::Previous)
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        now().is_some_and(|n| n.has_track())
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        now().is_some_and(|n| n.has_track())
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

/// Whether the iPhone's player takes this command now (it says so itself); unknown counts as yes.
fn takes(remote: Remote) -> bool {
    now().is_some_and(|n| n.commands.is_empty() || n.commands.contains(&remote))
}

async fn bus() -> Option<&'static zbus::Connection> {
    BUS.get_or_init(|| async {
        let built = zbus::connection::Builder::session()
            .and_then(|b| b.serve_at(PATH, Root))
            .and_then(|b| b.serve_at(PATH, Player));
        match built {
            Ok(b) => b.build().await.ok(),
            Err(_) => None,
        }
    })
    .await
    .as_ref()
}

/// What the iPhone is playing now: shown, or the player taken away when nothing is loaded.
///
/// Kept here in the order the iPhone sent it, at once: its artist, title and length come
/// milliseconds apart, and each update published by a task of its own let an older one land
/// last — a player with an artist and no title, which a desktop's widget skips. One task then
/// tells the desktop, as often as it can keep up, what is here now.
pub fn show(app: &AppHandle, playing: NowPlaying) {
    let track = track_of(&playing);
    *NOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(playing);
    // A new track: its picture looked for, and shown when found if it still plays then.
    let new = {
        let mut looked = LOOKED.lock().unwrap_or_else(|e| e.into_inner());
        let new = looked.as_ref() != Some(&track);
        if new {
            *looked = Some(track.clone());
        }
        new
    };
    if new && !track.title.is_empty() {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Some(path) = crate::phone_icons::cover(&app, &track).await {
                *ART.lock().unwrap_or_else(|e| e.into_inner()) = Some((track, path));
                CHANGED.notify_one();
            }
        });
    }
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        tauri::async_runtime::spawn(publish());
    });
    CHANGED.notify_one();
}

async fn publish() {
    let Some(conn) = bus().await else { return };
    let mut named = false;
    loop {
        CHANGED.notified().await;
        let has = now().is_some_and(|n| n.has_track());
        if has != named {
            named = if has {
                conn.request_name(NAME).await.is_ok()
            } else {
                let _ = conn.release_name(NAME).await;
                false
            };
        }
        if !named {
            continue;
        }
        if let Ok(iface) = conn.object_server().interface::<_, Player>(PATH).await {
            let emitter = iface.signal_emitter();
            let player = iface.get().await;
            let _ = player.playback_status_changed(emitter).await;
            let _ = player.metadata_changed(emitter).await;
            let _ = player.can_go_next_changed(emitter).await;
            let _ = player.can_go_previous_changed(emitter).await;
            let _ = player.can_play_changed(emitter).await;
            let _ = player.can_pause_changed(emitter).await;
        }
    }
}
