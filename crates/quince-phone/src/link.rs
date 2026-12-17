//! What every system's Bluetooth side says and is told, the same everywhere: the app drives
//! Linux, Windows and Android through these alone.

use crate::ams::{NowPlaying, Remote};
use crate::ancs::Action;
use crate::session::Update;

/// Where the iPhone stands, for the status a person sees. Only [`Status::Live`] means
/// notifications are arriving: a link alone is never shown as working.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// No Bluetooth adapter, or it is off.
    NoBluetooth,
    /// No iPhone paired with this computer.
    NotPaired,
    /// Looking for an iPhone to pair: its Settings › Bluetooth should be open.
    Pairing,
    /// Paired; the iPhone is out of reach or its Bluetooth is off.
    Away,
    /// Linked; reading the iPhone's services.
    Connecting,
    /// Linked, but the iPhone doesn't share its notifications with this computer yet.
    NeedsSharing,
    /// Notifications are arriving.
    Live,
    /// The Bluetooth service stopped answering properly; it is being reset.
    Recovering,
}

/// What the person asks for.
#[derive(Debug)]
pub enum Command {
    /// The notification shown under `key` acted on (Answer, Decline, Clear).
    Act { key: u64, action: Action },
    /// Find an iPhone and pair it.
    Pair,
    /// Stop looking for one to pair.
    CancelPair,
    /// Play, pause, next… on the iPhone's player (Apple Media Service).
    Media(Remote),
    /// The paired iPhone forgotten: its pairing removed from this computer, as Bluetooth
    /// settings' Forget This Device does.
    Forget,
    /// A reply to a message the iPhone showed (Message Access Profile): `text` sent to whoever
    /// `from` is, found by what they `said`. Answered on `done`: Err "notAllowed" when the
    /// iPhone keeps its messages to itself, "unknownSender" when the sender can't be told, else
    /// why it failed.
    Reply {
        from: String,
        said: String,
        text: String,
        done: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
    /// This computer's Bluetooth turned on, as the system's own switch does.
    PowerOn,
    /// Stop altogether.
    Stop,
}

/// What happened, for the app.
#[derive(Clone, Debug)]
pub enum Event {
    Status(Status),
    Update(Update),
    /// The pairing code to compare with the one on the iPhone.
    PairingCode(String),
    /// The iPhone's battery, in percent.
    Battery(u8),
    /// The iPhone's name.
    Named(String),
    /// What the iPhone is playing, changed (Apple Media Service).
    Media(NowPlaying),
}
