//! A copied password leaves the clipboard on its own, and stays out of clipboard history.
//!
//! A password left on the clipboard is pasted into the wrong chat, read by any program that
//! looks, and kept by clipboard history. So a copy from Passwords is marked secret, for the
//! history keepers that honour the mark ([`marks`]), and cleared after a while — but only if it
//! is still what the clipboard holds: whatever the person copied since is theirs, and wiping it
//! would lose their work (a third-party Proton Pass bar widget cleared with a blind
//! `wl-copy --clear`: omacom/omarchy-plugin-marketplace #2790).
//!
//! This is the timer's logic alone, with time and the clipboard passed in, so it is tested
//! without either. The app copies, then calls [`Clipboard::tick`] when the returned wait is up.
//! What the other apps' trackers say the app's part must get right:
//!
//! - **Clear in one step.** Replace the whole offer with an empty one; never take the secret
//!   mark off before the text. CopyQ saved KeePassXC's passwords in the moment between the two
//!   (hluk/CopyQ #2802).
//! - **Serve nothing once due, even unfocused.** GNOME on Wayland won't let a window without
//!   focus set the clipboard, so KeePassXC's timed clear failed in the background (keepassxc
//!   #8171, #10048). While this app still owns the clipboard it is the one asked for the bytes,
//!   and after the time it answers with nothing.
//! - **Every copy goes through here.** Bitwarden cleared what its copy button copied but not a
//!   password selected and copied by hand from the revealed field (bitwarden/clients #5857):
//!   the revealed field's own Copy goes through [`Clipboard::copied`] too.
//! - **The newest copy wins, at once.** A slow copy let a later "copy user name" land first and
//!   the password after it (bitwarden/clients #24011); copies here are local and immediate.
//! - **History keepers that ignore the mark keep the password.** Nothing an app can do; said
//!   plainly in the app's help rather than promised away.

/// How each system is told a copy is secret, for its clipboard history and sync to skip.
pub mod marks {
    /// KDE's mark (Klipper), honoured by wl-clipboard 2.3+ (`CLIPBOARD_STATE=sensitive`, so
    /// cliphist) and others: this MIME type offered beside the text, with this content. Not a
    /// valid MIME type to GTK, so GTK history keepers can't see it (keepassxc #12696).
    pub const KDE_MIME: &str = "x-kde-passwordManagerHint";
    pub const KDE_VALUE: &[u8] = b"secret";
    /// Windows: any data in this registered format keeps the copy out of clipboard history and
    /// cloud sync (learn.microsoft.com, "Clipboard Formats").
    pub const WINDOWS_EXCLUDE: &str = "ExcludeClipboardContentFromMonitorProcessing";
    /// Windows: a DWORD 0 in each keeps it out of history and out of sync, for history tools that
    /// read only these two (CopyQ reads all three).
    pub const WINDOWS_NO_HISTORY: &str = "CanIncludeInClipboardHistory";
    pub const WINDOWS_NO_CLOUD: &str = "CanUploadToCloudClipboard";
    /// Android 13+: a `true` boolean extra on the `ClipDescription`
    /// (`ClipDescription.EXTRA_IS_SENSITIVE`), so the copy preview shows dots instead.
    pub const ANDROID_EXTRA: &str = "android.content.extra.IS_SENSITIVE";
    /// macOS: the pasteboard type history apps skip (nspasteboard.org).
    pub const MAC_CONCEALED: &str = "org.nspasteboard.ConcealedType";
}

use crate::Secret;
use std::time::{Duration, Instant};

/// How long a copied password stays: long enough to switch windows, find the field and paste,
/// short enough that it is gone before the person has moved on to something else.
pub const CLEAR_AFTER: Duration = Duration::from_secs(90);

/// What the app should do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Nothing of ours is on the clipboard: no timer to keep.
    Idle,
    /// Ours is still there; look again after this long.
    Wait(Duration),
    /// Ours is still there and its time is up: empty the clipboard.
    Clear,
}

#[derive(Debug)]
struct Held {
    value: Secret,
    due: Instant,
}

/// The one secret this app last put on the clipboard, and when it goes.
#[derive(Debug, Default)]
pub struct Clipboard {
    held: Option<Held>,
}

impl Clipboard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `value` was just copied at `now`, to go after `after`. A copy before an earlier one's
    /// time is up replaces it, timer and all: only the newest can still be on the clipboard.
    /// Returns how long to wait before the first [`Clipboard::tick`].
    pub fn copied(&mut self, value: Secret, now: Instant, after: Duration) -> Duration {
        self.held = Some(Held {
            value,
            due: now + after,
        });
        after
    }

    /// What to do at `now`, given what the clipboard holds: `Some(text)`, or `None` when it
    /// can't be read (on Wayland a window without focus can't). Unknown is cleared when due:
    /// losing something copied since is a nuisance, a password left behind is not.
    pub fn tick(&mut self, now: Instant, showing: Option<&str>) -> Tick {
        let Some(held) = &self.held else {
            return Tick::Idle;
        };
        if showing.is_some_and(|text| text != held.value.expose()) {
            self.held = None;
            return Tick::Idle;
        }
        if now < held.due {
            return Tick::Wait(held.due - now);
        }
        self.held = None;
        Tick::Clear
    }

    /// Passwords locked, or the app quit: whether to empty the clipboard at once, rather than
    /// leave ours there with no app left to clear it. The same rule as [`Clipboard::tick`] for
    /// what counts as ours.
    pub fn leaving(&mut self, showing: Option<&str>) -> bool {
        let Some(held) = self.held.take() else {
            return false;
        };
        showing.is_none_or(|text| text == held.value.expose())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn cleared_when_due_and_not_before() {
        let (mut c, t0) = (Clipboard::new(), Instant::now());
        assert_eq!(c.copied("pw".into(), t0, CLEAR_AFTER), CLEAR_AFTER);
        assert_eq!(c.tick(t0 + 30 * S, Some("pw")), Tick::Wait(60 * S));
        assert_eq!(c.tick(t0 + 90 * S, Some("pw")), Tick::Clear);
        assert_eq!(c.tick(t0 + 91 * S, Some("pw")), Tick::Idle, "only once");
    }

    #[test]
    fn something_copied_since_is_left_alone() {
        let (mut c, t0) = (Clipboard::new(), Instant::now());
        c.copied("pw".into(), t0, CLEAR_AFTER);
        assert_eq!(c.tick(t0 + 90 * S, Some("a link")), Tick::Idle);
        // An empty clipboard has nothing of ours on it either.
        c.copied("pw".into(), t0, CLEAR_AFTER);
        assert_eq!(c.tick(t0 + 90 * S, Some("")), Tick::Idle);
    }

    #[test]
    fn an_unreadable_clipboard_is_cleared_when_due() {
        let (mut c, t0) = (Clipboard::new(), Instant::now());
        c.copied("pw".into(), t0, CLEAR_AFTER);
        assert_eq!(c.tick(t0 + 10 * S, None), Tick::Wait(80 * S));
        assert_eq!(c.tick(t0 + 90 * S, None), Tick::Clear);
    }

    #[test]
    fn a_newer_copy_restarts_the_timer() {
        let (mut c, t0) = (Clipboard::new(), Instant::now());
        c.copied("first".into(), t0, CLEAR_AFTER);
        c.copied("second".into(), t0 + 60 * S, CLEAR_AFTER);
        assert_eq!(c.tick(t0 + 90 * S, Some("second")), Tick::Wait(60 * S));
        assert_eq!(c.tick(t0 + 150 * S, Some("second")), Tick::Clear);
    }

    #[test]
    fn locking_clears_ours_at_once_and_only_ours() {
        let (mut c, t0) = (Clipboard::new(), Instant::now());
        assert!(!c.leaving(Some("pw")), "nothing copied");
        c.copied("pw".into(), t0, CLEAR_AFTER);
        assert!(c.leaving(Some("pw")));
        assert_eq!(c.tick(t0 + 90 * S, Some("pw")), Tick::Idle);
        c.copied("pw".into(), t0, CLEAR_AFTER);
        assert!(!c.leaving(Some("theirs")));
        c.copied("pw".into(), t0, CLEAR_AFTER);
        assert!(c.leaving(None));
    }
}
