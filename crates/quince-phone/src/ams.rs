//! Apple Media Service: what the iPhone is playing, and its play, pause, next and volume, from
//! this computer — as a car or a watch controls it, with nothing installed on the iPhone. The
//! specification is Apple's, published for accessory makers ("Apple Media Service",
//! developer.apple.com, its Specification and Appendix pages, read 17 Dec 2026). Like
//! [`crate::session`], nothing here touches a radio: notifications come in, bytes to write go out.

use std::time::Instant;

pub const SERVICE: u128 = 0x89d3502b_0f36_433a_8ef4_c502ad55f8dc;
/// Written a command's id; notifies the commands the iPhone's player supports now.
pub const REMOTE_COMMAND: u128 = 0x9b3c81d8_57b1_4a8a_b8df_0e56f7ca51c2;
/// Written an entity and the attributes wanted of it; notifies each one as it changes.
pub const ENTITY_UPDATE: u128 = 0x2f7cabce_808d_411f_9a0c_bb92ba96c102;
/// Where a value cut short in a notification is read whole.
pub const ENTITY_ATTRIBUTE: u128 = 0xc6b2f38c_23ab_46d8_a6ab_a3a870bbd5d7;

const PLAYER: u8 = 0;
const QUEUE: u8 = 1;
const TRACK: u8 = 2;

const PLAYER_NAME: u8 = 0;
const PLAYER_PLAYBACK: u8 = 1;
const PLAYER_VOLUME: u8 = 2;
const QUEUE_SHUFFLE: u8 = 2;
const QUEUE_REPEAT: u8 = 3;
const TRACK_ARTIST: u8 = 0;
const TRACK_ALBUM: u8 = 1;
const TRACK_TITLE: u8 = 2;
const TRACK_DURATION: u8 = 3;

const TRUNCATED: u8 = 1;

/// The commands a player may take, by Apple's ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remote {
    Play = 0,
    Pause = 1,
    TogglePlayPause = 2,
    Next = 3,
    Previous = 4,
    VolumeUp = 5,
    VolumeDown = 6,
    AdvanceRepeat = 7,
    AdvanceShuffle = 8,
    SkipForward = 9,
    SkipBackward = 10,
}

impl Remote {
    /// The one byte written to Remote Command.
    pub fn byte(self) -> u8 {
        self as u8
    }
}

/// The writes to Entity Update that ask for everything shown: one per entity, each with Write
/// With Response, in this order.
pub fn subscriptions() -> [Vec<u8>; 3] {
    [
        vec![PLAYER, PLAYER_NAME, PLAYER_PLAYBACK, PLAYER_VOLUME],
        vec![
            TRACK,
            TRACK_ARTIST,
            TRACK_ALBUM,
            TRACK_TITLE,
            TRACK_DURATION,
        ],
        vec![QUEUE, QUEUE_SHUFFLE, QUEUE_REPEAT],
    ]
}

/// Whether the player is playing, by PlaybackState.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Playback {
    #[default]
    Paused,
    Playing,
    Rewinding,
    FastForwarding,
}

/// What the iPhone is playing, as it last said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NowPlaying {
    /// The app playing it ("Music", "Spotify").
    pub player: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Seconds.
    pub duration: Option<f64>,
    pub playback: Playback,
    pub rate: f64,
    /// Seconds into the track when `elapsed_at` was.
    pub elapsed: f64,
    pub elapsed_at: Option<Instant>,
    /// 0 to 1.
    pub volume: Option<f64>,
    /// The commands the player takes now.
    pub commands: Vec<Remote>,
}

impl NowPlaying {
    /// Seconds into the track now, from the last report and the rate since (Apple's formula).
    pub fn position(&self, now: Instant) -> f64 {
        let since = self
            .elapsed_at
            .map_or(0.0, |at| now.duration_since(at).as_secs_f64());
        let at = self.elapsed + since * self.rate;
        match self.duration {
            Some(d) if d > 0.0 => at.clamp(0.0, d),
            _ => at.max(0.0),
        }
    }

    /// Something is loaded to play.
    pub fn has_track(&self) -> bool {
        // An app's name alone is an app with nothing loaded (YouTube, paused a while, says only
        // "YouTube"): a player with no title is an empty one, and a desktop's widget skips it.
        !self.title.is_empty()
    }

    /// An Entity Update notification taken in. Answers whether anything changed, and — for a value
    /// cut short — the Entity Attribute write that asks for it whole (then read and given to
    /// [`NowPlaying::whole`]).
    pub fn update(&mut self, bytes: &[u8], now: Instant) -> (bool, Option<[u8; 2]>) {
        let [entity, attribute, flags, value @ ..] = bytes else {
            return (false, None);
        };
        let text = String::from_utf8_lossy(value).into_owned();
        let changed = self.set(*entity, *attribute, &text, now);
        let whole = (flags & TRUNCATED != 0).then_some([*entity, *attribute]);
        (changed, whole)
    }

    /// The whole value of an attribute that came cut short.
    pub fn whole(&mut self, asked: [u8; 2], value: &[u8], now: Instant) -> bool {
        let text = String::from_utf8_lossy(value).into_owned();
        self.set(asked[0], asked[1], &text, now)
    }

    /// The commands the player takes now, from a Remote Command notification.
    pub fn commands(&mut self, bytes: &[u8]) -> bool {
        let list: Vec<Remote> = bytes.iter().filter_map(|b| remote(*b)).collect();
        let changed = list != self.commands;
        self.commands = list;
        changed
    }

    fn set(&mut self, entity: u8, attribute: u8, text: &str, now: Instant) -> bool {
        let before = self.clone();
        match (entity, attribute) {
            (PLAYER, PLAYER_NAME) => text.clone_into(&mut self.player),
            (PLAYER, PLAYER_PLAYBACK) => {
                let mut parts = text.split(',');
                let state = parts.next().and_then(|s| s.trim().parse::<u8>().ok());
                self.playback = match state {
                    Some(1) => Playback::Playing,
                    Some(2) => Playback::Rewinding,
                    Some(3) => Playback::FastForwarding,
                    _ => Playback::Paused,
                };
                self.rate = parts
                    .next()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0.0);
                self.elapsed = parts
                    .next()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(0.0);
                self.elapsed_at = Some(now);
            }
            (PLAYER, PLAYER_VOLUME) => self.volume = text.trim().parse().ok(),
            (TRACK, TRACK_ARTIST) => text.clone_into(&mut self.artist),
            (TRACK, TRACK_ALBUM) => text.clone_into(&mut self.album),
            (TRACK, TRACK_TITLE) => text.clone_into(&mut self.title),
            (TRACK, TRACK_DURATION) => self.duration = text.trim().parse().ok(),
            _ => return false,
        }
        let mut compare = self.clone();
        compare.elapsed_at = before.elapsed_at;
        compare != before || (entity, attribute) == (PLAYER, PLAYER_PLAYBACK)
    }
}

fn remote(b: u8) -> Option<Remote> {
    Some(match b {
        0 => Remote::Play,
        1 => Remote::Pause,
        2 => Remote::TogglePlayPause,
        3 => Remote::Next,
        4 => Remote::Previous,
        5 => Remote::VolumeUp,
        6 => Remote::VolumeDown,
        7 => Remote::AdvanceRepeat,
        8 => Remote::AdvanceShuffle,
        9 => Remote::SkipForward,
        10 => Remote::SkipBackward,
        _ => return None,
    })
}
