//! The iPhone's player in Windows' own media controls: what it plays shown where Windows shows
//! a player (the volume flyout, the lock screen), with its cover, and the keyboard's media keys
//! and those controls' buttons playing, pausing and skipping on the iPhone (Apple Media Service,
//! crates/quince-phone ams.rs). Linux's is phone_media.rs.
//!
//! The controls are a `MediaPlayer`'s with its own command handling turned off: the way a
//! desktop app with no media of its own gets them, window or not. Everything WinRT runs on one
//! thread of its own, told what plays now over a channel, newest first.

use crate::phone_icons::{look_for_cover, track_of, Track};
use quince_phone::ams::{NowPlaying, Playback, Remote};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::Instant;
use tauri::AppHandle;
use windows::core::{Ref, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Playback::MediaPlayer;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;

enum Told {
    Now(NowPlaying),
    Cover(Track, PathBuf),
}

fn teller() -> &'static mpsc::Sender<Told> {
    static TX: OnceLock<mpsc::Sender<Told>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || run(&rx));
        tx
    })
}

/// What the iPhone is playing now: shown, or the controls taken away when nothing is loaded.
pub fn show(app: &AppHandle, playing: NowPlaying) {
    look_for_cover(app, &track_of(&playing), |track, path| {
        let _ = teller().send(Told::Cover(track, path));
    });
    let _ = teller().send(Told::Now(playing));
}

fn run(rx: &mpsc::Receiver<Told>) {
    // Without the controls nothing here can be shown: what is told is let go of.
    let Some((_player, controls)) = controls() else {
        while rx.recv().is_ok() {}
        return;
    };
    let mut now = NowPlaying::default();
    let mut cover: Option<(Track, PathBuf)> = None;
    let mut drawn: Option<(Track, Option<PathBuf>)> = None;
    while let Ok(first) = rx.recv() {
        // A burst (artist, title, length milliseconds apart) drawn once, as it ends.
        for told in std::iter::once(first).chain(rx.try_iter()) {
            match told {
                Told::Now(n) => now = n,
                Told::Cover(t, p) => cover = Some((t, p)),
            }
        }
        let _ = draw(&controls, &now, &cover, &mut drawn);
    }
}

fn controls() -> Option<(MediaPlayer, SystemMediaTransportControls)> {
    let player = MediaPlayer::new().ok()?;
    player.CommandManager().ok()?.SetIsEnabled(false).ok()?;
    let controls = player.SystemMediaTransportControls().ok()?;
    let pressed = TypedEventHandler::new(
        |_: Ref<SystemMediaTransportControls>,
         args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            if let Some(remote) = remote(args.ok()?.Button()?) {
                crate::phone::media(remote);
            }
            Ok(())
        },
    );
    controls.ButtonPressed(&pressed).ok()?;
    Some((player, controls))
}

fn remote(button: SystemMediaTransportControlsButton) -> Option<Remote> {
    Some(match button {
        SystemMediaTransportControlsButton::Play => Remote::Play,
        SystemMediaTransportControlsButton::Pause => Remote::Pause,
        SystemMediaTransportControlsButton::Next => Remote::Next,
        SystemMediaTransportControlsButton::Previous => Remote::Previous,
        SystemMediaTransportControlsButton::FastForward => Remote::SkipForward,
        SystemMediaTransportControlsButton::Rewind => Remote::SkipBackward,
        _ => return None,
    })
}

fn span(seconds: f64) -> TimeSpan {
    #[allow(clippy::cast_possible_truncation)]
    TimeSpan {
        Duration: (seconds.max(0.0) * 10_000_000.0) as i64,
    }
}

fn draw(
    c: &SystemMediaTransportControls,
    n: &NowPlaying,
    cover: &Option<(Track, PathBuf)>,
    drawn: &mut Option<(Track, Option<PathBuf>)>,
) -> windows::core::Result<()> {
    if !n.has_track() {
        if drawn.take().is_some() {
            c.DisplayUpdater()?.ClearAll()?;
        }
        c.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        return c.SetIsEnabled(false);
    }
    let takes = |r: Remote| n.commands.is_empty() || n.commands.contains(&r);
    c.SetIsEnabled(true)?;
    c.SetIsPlayEnabled(takes(Remote::Play) || takes(Remote::TogglePlayPause))?;
    c.SetIsPauseEnabled(takes(Remote::Pause) || takes(Remote::TogglePlayPause))?;
    c.SetIsNextEnabled(takes(Remote::Next))?;
    c.SetIsPreviousEnabled(takes(Remote::Previous))?;
    c.SetPlaybackStatus(match n.playback {
        Playback::Playing | Playback::Rewinding | Playback::FastForwarding => {
            MediaPlaybackStatus::Playing
        }
        Playback::Paused => MediaPlaybackStatus::Paused,
    })?;

    // The words and the picture, only when they changed: Windows redraws the flyout for each.
    let track = track_of(n);
    let picture = cover
        .as_ref()
        .filter(|(t, _)| *t == track)
        .map(|(_, p)| p.clone());
    if drawn.as_ref() != Some(&(track.clone(), picture.clone())) {
        let d = c.DisplayUpdater()?;
        d.SetType(MediaPlaybackType::Music)?;
        let m = d.MusicProperties()?;
        m.SetTitle(&HSTRING::from(n.title.as_str()))?;
        m.SetArtist(&HSTRING::from(n.artist.as_str()))?;
        m.SetAlbumTitle(&HSTRING::from(n.album.as_str()))?;
        if let Some(path) = &picture {
            let file =
                StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
            d.SetThumbnail(&RandomAccessStreamReference::CreateFromFile(&file)?)?;
        }
        d.Update()?;
        *drawn = Some((track, picture));
    }

    // Where in the track it is, as of now; Windows moves it on while it plays.
    if let Some(length) = n.duration.filter(|d| *d > 0.0) {
        let t = SystemMediaTransportControlsTimelineProperties::new()?;
        t.SetStartTime(span(0.0))?;
        t.SetEndTime(span(length))?;
        t.SetMinSeekTime(span(0.0))?;
        t.SetMaxSeekTime(span(length))?;
        t.SetPosition(span(n.position(Instant::now())))?;
        c.UpdateTimelineProperties(&t)?;
    }
    Ok(())
}
