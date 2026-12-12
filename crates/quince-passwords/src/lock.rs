//! When the passwords lock on their own: after a while away, when the screen locks, and before
//! the computer sleeps.
//!
//! This is the rule alone, fed events and the time, so it is tested without a desktop. Where the
//! events come from is the app's part, and the other password apps' bug trackers say where it
//! goes wrong:
//!
//! - **Screen blanked is not screen locked.** Bitwarden locked when GNOME only blanked the screen
//!   (bitwarden/clients #5501). [`Event::ScreenBlanked`] is accepted and does nothing.
//! - **Not every desktop says it locked the same way.** GNOME never sends logind's `Lock` signal
//!   (gnome-shell #741), some lockers set only the session's `LockedHint`, and on Wayland a
//!   client has no way to see the lock itself; KeePassXC missed all three (keepassxc #8194,
//!   #13745). The app maps each one it can hear — logind `Lock`, `LockedHint` turning true,
//!   the desktop's screensaver `ActiveChanged`, Windows' session lock, Android's screen off —
//!   to [`Event::ScreenLocked`]. Where none is heard (a bare Wayland compositor), the idle timer
//!   and sleep still lock.
//! - **Sleep and hibernate lock first.** logind's `PrepareForSleep` comes before either. Locked,
//!   the secrets are not in memory to be written into a hibernation image, and nothing holds
//!   memory that blocks the hibernate (Bitwarden's locked-in-RAM secrets did:
//!   bitwarden/clients #21661).
//! - **A lock can't be refused or lost.** KeePassXC's lock silently did nothing when an autosave
//!   was cancelled (keepassxc #13732, #13757). Locking here is only forgetting; an edit open at
//!   the time is kept sealed in the system's secret store ([`crate::vault::Draft`]) and offered
//!   back after unlocking, rather than kept in memory or thrown away (bitwarden/clients #2634).
//! - **Events, never polling.** Bitwarden's lock screen polled the keyring every second and
//!   flooded the journal (bitwarden/clients #24514).

use std::time::{Duration, Instant};

/// How long with nothing done before the passwords lock. Five minutes: long enough to look up
/// a password and type it into another app, short enough that a computer left open in a café
/// does not hand them over.
pub const LOCK_AFTER: Duration = Duration::from_secs(5 * 60);

/// Something that happened, as the app hears it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The person did something: in the window, or anywhere on the computer as the system's
    /// idle notifications tell it.
    Activity,
    /// The session or the screen locked.
    ScreenLocked,
    /// The computer is about to sleep or hibernate.
    Sleeping,
    /// The screen only turned off or dimmed. Not a lock.
    ScreenBlanked,
}

/// What the app should do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Already locked: nothing to time.
    Locked,
    /// Still open; look again after this long.
    Wait(Duration),
    /// Lock now.
    Lock,
}

/// Whether the passwords are open, and since when nothing has been done.
#[derive(Debug, Clone)]
pub struct AutoLock {
    after: Duration,
    last_activity: Option<Instant>,
}

impl AutoLock {
    /// Locked, to lock again `after` this long idle once unlocked.
    #[must_use]
    pub fn new(after: Duration) -> Self {
        Self {
            after,
            last_activity: None,
        }
    }

    #[must_use]
    pub fn is_locked(&self) -> bool {
        self.last_activity.is_none()
    }

    /// The person unlocked at `now`.
    pub fn unlocked(&mut self, now: Instant) {
        self.last_activity = Some(now);
    }

    /// The person locked by hand.
    pub fn lock(&mut self) {
        self.last_activity = None;
    }

    /// Take an event; whether to lock now.
    pub fn on(&mut self, event: Event, now: Instant) -> bool {
        if self.is_locked() {
            return false;
        }
        match event {
            Event::Activity => {
                self.last_activity = Some(now);
                false
            }
            Event::ScreenLocked | Event::Sleeping => {
                self.lock();
                true
            }
            Event::ScreenBlanked => false,
        }
    }

    /// What to do at `now`. A clock that went backwards (an `Instant` before the last activity)
    /// is treated as no time passed.
    pub fn tick(&mut self, now: Instant) -> Tick {
        let Some(last) = self.last_activity else {
            return Tick::Locked;
        };
        let idle = now.saturating_duration_since(last);
        if idle >= self.after {
            self.lock();
            Tick::Lock
        } else {
            Tick::Wait(self.after - idle)
        }
    }
}

impl Default for AutoLock {
    fn default() -> Self {
        Self::new(LOCK_AFTER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn starts_locked_and_locks_after_idle() {
        let (mut l, t0) = (AutoLock::default(), Instant::now());
        assert!(l.is_locked());
        assert_eq!(l.tick(t0), Tick::Locked);
        l.unlocked(t0);
        assert_eq!(l.tick(t0 + 2 * MIN), Tick::Wait(3 * MIN));
        assert_eq!(l.tick(t0 + 5 * MIN), Tick::Lock);
        assert!(l.is_locked());
        assert_eq!(l.tick(t0 + 6 * MIN), Tick::Locked);
    }

    #[test]
    fn activity_puts_the_lock_off() {
        let (mut l, t0) = (AutoLock::default(), Instant::now());
        l.unlocked(t0);
        assert!(!l.on(Event::Activity, t0 + 4 * MIN));
        assert_eq!(l.tick(t0 + 5 * MIN), Tick::Wait(4 * MIN));
        assert_eq!(l.tick(t0 + 9 * MIN), Tick::Lock);
    }

    #[test]
    fn screen_lock_and_sleep_lock_at_once() {
        for event in [Event::ScreenLocked, Event::Sleeping] {
            let (mut l, t0) = (AutoLock::default(), Instant::now());
            l.unlocked(t0);
            assert!(l.on(event, t0));
            assert!(l.is_locked());
            assert!(!l.on(event, t0), "said once");
        }
    }

    #[test]
    fn a_blanked_screen_is_not_a_lock() {
        let (mut l, t0) = (AutoLock::default(), Instant::now());
        l.unlocked(t0);
        assert!(!l.on(Event::ScreenBlanked, t0 + MIN));
        assert!(!l.is_locked());
        // ...nor activity: idle time keeps counting through it.
        assert_eq!(l.tick(t0 + 5 * MIN), Tick::Lock);
    }

    #[test]
    fn activity_while_locked_does_not_unlock() {
        let (mut l, t0) = (AutoLock::default(), Instant::now());
        assert!(!l.on(Event::Activity, t0));
        assert!(l.is_locked());
    }
}
