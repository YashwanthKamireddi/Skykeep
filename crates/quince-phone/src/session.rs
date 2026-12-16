//! One connection's worth of ANCS, apart from any Bluetooth stack: Notification Source events and
//! Data Source bytes come in, Control Point requests go out one at a time (an answer carries no
//! request id, so a second request in flight could not be told from the first), and what
//! happened comes out as [`Update`]s for whoever shows it. Nothing here prints, waits or touches a
//! radio: the stack for each system calls in with bytes and the time, and writes what it is given.
//!
//! What a real iPhone taught the probe this comes from (16 Dec 2026, iOS 27.3):
//! - Sharing has to be allowed on the iPhone first; until then every request is refused. The
//!   check is a request with no notification in it: the Messages app's name.
//! - On every connect the iPhone sends again what is already in its Notification Center, flagged
//!   pre-existing. Those are never posted again; and one that comes back after a reconnect
//!   without the flag is recognised by its [`Notification::key`] and not posted twice either.
//! - Notification numbers (`uid`) start over on every connection; the key does not.

use crate::ancs::{self, Action, Answer, Asked, Assembler, Attr, Category, Fed, Flags, Kind};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

/// The app asked about to learn whether the iPhone shares notifications: every iPhone has it, and
/// the request names no notification and carries no text.
const MESSAGES: &str = "com.apple.MobileSMS";
/// How long a request may wait for its write and its answer.
const ANSWER_WAIT: Duration = Duration::from_secs(10);
/// Until sharing is allowed, how often to ask again: often at first, while the person is likely
/// at the switch, then rarely.
const CONSENT_RETRY_SOON: Duration = Duration::from_secs(5);
const CONSENT_RETRY_LATER: Duration = Duration::from_secs(30);
const CONSENT_SOON_FOR: Duration = Duration::from_secs(180);
/// How many keys of notifications already shown are remembered across connections.
const REMEMBERED: usize = 2048;

/// A Control Point write that failed: the ATT error code when there is one, and the stack's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteError {
    pub att: Option<u8>,
    pub text: String,
}

impl WriteError {
    pub fn describe(&self) -> String {
        match self.att {
            Some(code) => format!(
                "ATT 0x{code:02x}, {} ({})",
                ancs::att_error(code),
                self.text
            ),
            None => self.text.clone(),
        }
    }
}

/// One notification as the iPhone holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// Stable across connections (its app and the moment it was posted): what a shown
    /// notification is known by here.
    pub key: u64,
    /// This connection's number for it: what an action names.
    pub uid: u32,
    pub app_id: String,
    /// The app's own name, once the iPhone has said it.
    pub app_name: Option<String>,
    pub category: Category,
    pub title: String,
    pub subtitle: String,
    pub message: String,
    /// When the iPhone posted it, on the iPhone's clock.
    pub posted: Option<jiff::civil::DateTime>,
    pub silent: bool,
    pub important: bool,
    /// The iPhone's own words for its actions ("Answer", "Decline", "Clear"), where it has them.
    pub positive: Option<String>,
    pub negative: Option<String>,
}

impl Notification {
    pub fn is_call(&self) -> bool {
        self.category.0 == Category::INCOMING_CALL
    }
}

/// What happened, for whoever shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The iPhone shares its notifications (true), or still refuses: sharing is off for this
    /// computer on the iPhone (Settings › Bluetooth › ⓘ › Share System Notifications), or the
    /// person hasn't answered its question yet.
    Sharing(bool),
    /// A new notification, to show.
    Posted(Notification),
    /// One already shown, changed on the iPhone.
    Changed(Notification),
    /// Gone from the iPhone: cleared there, read, or acted on here.
    Removed { key: u64 },
    /// An app's own name, learnt: kept by the caller across connections if it likes.
    AppNamed { app_id: String, name: String },
    /// An action sent from here that the iPhone refused.
    ActionRefused { key: u64, why: String },
}

enum Job {
    Consent,
    /// A notification's details: everything when `full`, else only its app and date (for what
    /// was already on the phone when the connection began, which is not shown again).
    Details {
        uid: u32,
        full: bool,
    },
    AppName {
        app_id: String,
    },
    Act {
        uid: u32,
        action: Action,
    },
}

struct InFlight {
    job: Job,
    assembler: Option<Assembler>,
    sent: Instant,
    written: bool,
    answer: Option<Answer>,
}

struct Note {
    category: Category,
    flags: Flags,
    /// Set once its app and date are read.
    key: Option<u64>,
    /// Posted (or changed) here, so a later change or removal is said.
    shown: bool,
}

/// One connection's ANCS. Made once and kept: [`Session::start`] and [`Session::end`] mark each
/// connection, and what was shown is remembered across them.
pub struct Session {
    live: bool,
    started: Option<Instant>,
    consented: bool,
    consent_retry: Option<Instant>,
    notes: HashMap<u32, Note>,
    queue: VecDeque<Job>,
    inflight: Option<InFlight>,
    /// Display names, across connections (an app's name, never a notification's text).
    apps: HashMap<String, String>,
    asked_apps: HashSet<String>,
    /// Keys of notifications shown (or found already on the phone), oldest first.
    seen: VecDeque<u64>,
    seen_set: HashSet<u64>,
    /// Notifications waiting for their app's name, asked just before: a notification is never
    /// shown under a bundle id ("com.apple.reminders") when its name is a moment away.
    held: HashMap<String, Vec<Update>>,
    updates: Vec<Update>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            live: false,
            started: None,
            consented: false,
            consent_retry: None,
            notes: HashMap::new(),
            queue: VecDeque::new(),
            inflight: None,
            apps: HashMap::new(),
            asked_apps: HashSet::new(),
            seen: VecDeque::new(),
            seen_set: HashSet::new(),
            held: HashMap::new(),
            updates: Vec::new(),
        }
    }

    /// Subscribed to both sources: a new connection, whose notification numbers start over.
    pub fn start(&mut self, now: Instant) {
        self.live = true;
        self.started = Some(now);
        self.consented = false;
        self.consent_retry = None;
        self.notes.clear();
        self.queue.clear();
        self.inflight = None;
        self.queue.push_back(Job::Consent);
    }

    /// The connection is gone: what waited for it is dropped; what was shown is remembered.
    pub fn end(&mut self) {
        // Whatever still waits for its app's name is shown as it is, never lost.
        let waiting: Vec<String> = self.held.keys().cloned().collect();
        for app_id in waiting {
            self.release(&app_id, None);
        }
        self.live = false;
        self.started = None;
        self.notes.clear();
        self.queue.clear();
        self.inflight = None;
    }

    /// A connection is up and subscribed.
    pub fn live(&self) -> bool {
        self.live
    }

    /// The iPhone is sharing on this connection: notifications are arriving.
    pub fn sharing(&self) -> bool {
        self.live && self.consented
    }

    /// What happened since the last call, in order.
    pub fn drain(&mut self) -> Vec<Update> {
        std::mem::take(&mut self.updates)
    }

    /// An app's name known from an earlier run, so it is not asked for again.
    pub fn know_app(&mut self, app_id: &str, name: &str) {
        self.apps.insert(app_id.to_string(), name.to_string());
    }

    /// A Notification Source event.
    pub fn on_event(&mut self, bytes: &[u8], now: Instant) {
        if !self.live {
            return;
        }
        let Ok(e) = ancs::parse_event(bytes) else {
            return;
        };
        // Events flowing means sharing is allowed: ask again now rather than at the next retry.
        if !self.consented && self.consent_retry.is_some() {
            self.consent_retry = Some(now);
        }
        let uid = e.uid;
        match e.kind {
            Kind::Added | Kind::Modified => {
                if let Some(note) = self.notes.get_mut(&uid) {
                    note.flags = e.flags;
                    if note.shown {
                        self.queue.push_back(Job::Details { uid, full: true });
                    }
                    return;
                }
                let pre = e.flags.has(Flags::PRE_EXISTING);
                self.notes.insert(
                    uid,
                    Note {
                        category: e.category,
                        flags: e.flags,
                        key: None,
                        shown: false,
                    },
                );
                self.queue.push_back(Job::Details { uid, full: !pre });
            }
            Kind::Removed => {
                self.queue
                    .retain(|j| !matches!(j, Job::Details { uid: u, .. } if *u == uid));
                if let Some(note) = self.notes.remove(&uid) {
                    if let (true, Some(key)) = (note.shown, note.key) {
                        self.updates.push(Update::Removed { key });
                    }
                }
            }
            Kind::Unknown(_) => {}
        }
    }

    /// Data Source bytes: part of the answer to the request in flight.
    pub fn on_data(&mut self, bytes: &[u8], now: Instant) {
        let Some(f) = self.inflight.as_mut() else {
            return;
        };
        let Some(assembler) = f.assembler.as_mut() else {
            return;
        };
        match assembler.feed(bytes) {
            Fed::More | Fed::Foreign(_) => {}
            Fed::Done { answer, .. } => {
                if f.written {
                    let f = self.inflight.take().expect("in flight");
                    self.complete(f.job, &answer, now);
                } else {
                    // The answer can beat the write's own acknowledgement.
                    f.answer = Some(answer);
                }
            }
        }
    }

    /// The next Control Point request to write, when none is out. Its result goes to
    /// [`Session::write_done`].
    pub fn next_write(&mut self, now: Instant) -> Option<Vec<u8>> {
        if !self.live || self.inflight.is_some() {
            return None;
        }
        if let Some(at) = self.consent_retry {
            if now < at {
                if !self.queue.iter().any(|j| matches!(j, Job::Act { .. })) {
                    return None;
                }
            } else {
                self.consent_retry = None;
                self.queue.push_front(Job::Consent);
            }
        }
        loop {
            // Until sharing is allowed, only the check (and an action asked for) can go.
            let at = if self.consented {
                0
            } else {
                self.queue
                    .iter()
                    .position(|j| matches!(j, Job::Consent | Job::Act { .. }))?
            };
            let job = self.queue.remove(at)?;
            let (bytes, asked) = match &job {
                Job::Consent => (
                    ancs::app_attributes(MESSAGES),
                    Some(Asked::App {
                        app_id: MESSAGES.into(),
                    }),
                ),
                Job::AppName { app_id } => (
                    ancs::app_attributes(app_id),
                    Some(Asked::App {
                        app_id: app_id.clone(),
                    }),
                ),
                Job::Details { uid, full } => {
                    // Gone before its turn came: nothing to ask.
                    let Some(note) = self.notes.get(uid) else {
                        continue;
                    };
                    let mut attrs = vec![Attr::AppId];
                    if *full {
                        attrs.extend([Attr::Title, Attr::Subtitle, Attr::Message]);
                    }
                    attrs.push(Attr::Date);
                    if *full && note.flags.has(Flags::POSITIVE_ACTION) {
                        attrs.push(Attr::PositiveLabel);
                    }
                    if *full && note.flags.has(Flags::NEGATIVE_ACTION) {
                        attrs.push(Attr::NegativeLabel);
                    }
                    let bytes = ancs::notification_attributes(*uid, &attrs);
                    (bytes, Some(Asked::Notification { uid: *uid, attrs }))
                }
                Job::Act { uid, action } => (ancs::perform_action(*uid, *action), None),
            };
            self.inflight = Some(InFlight {
                job,
                assembler: asked.map(Assembler::new),
                sent: now,
                written: false,
                answer: None,
            });
            return Some(bytes);
        }
    }

    /// The result of writing what [`Session::next_write`] gave.
    pub fn write_done(&mut self, result: Result<(), WriteError>, now: Instant) {
        let Some(mut f) = self.inflight.take() else {
            return;
        };
        if let Err(e) = result {
            self.failed(f.job, &e, now);
            return;
        }
        if matches!(f.job, Job::Act { .. }) {
            // Taken: the iPhone removes the notification, and its removal is what is said.
            return;
        }
        match f.answer.take() {
            Some(answer) => self.complete(f.job, &answer, now),
            None => {
                f.written = true;
                self.inflight = Some(f);
            }
        }
    }

    /// The passing of time: a request that got no answer is given up on.
    pub fn tick(&mut self, now: Instant) {
        let late = self
            .inflight
            .as_ref()
            .is_some_and(|f| now - f.sent > ANSWER_WAIT);
        if late {
            let f = self.inflight.take().expect("in flight");
            match f.job {
                Job::Consent => self.consent_retry = Some(now + CONSENT_RETRY_SOON),
                Job::AppName { app_id } => self.release(&app_id, None),
                _ => {}
            }
        }
    }

    /// The notification shown under `key` acted on: its positive action (a call's Answer) or its
    /// negative one (Decline, Clear). Ahead of everything waiting. False when it is no longer on
    /// the iPhone in this connection.
    pub fn act(&mut self, key: u64, action: Action) -> bool {
        let Some(uid) = self
            .notes
            .iter()
            .find(|(_, n)| n.key == Some(key))
            .map(|(uid, _)| *uid)
        else {
            return false;
        };
        self.queue.push_front(Job::Act { uid, action });
        true
    }

    fn failed(&mut self, job: Job, e: &WriteError, now: Instant) {
        match job {
            Job::Consent => {
                let soon = self.started.is_some_and(|s| now - s < CONSENT_SOON_FOR);
                self.consent_retry = Some(
                    now + if soon {
                        CONSENT_RETRY_SOON
                    } else {
                        CONSENT_RETRY_LATER
                    },
                );
                self.updates.push(Update::Sharing(false));
            }
            Job::Act { uid, .. } => {
                if let Some(key) = self.notes.get(&uid).and_then(|n| n.key) {
                    self.updates.push(Update::ActionRefused {
                        key,
                        why: e.describe(),
                    });
                }
            }
            Job::AppName { app_id } => self.release(&app_id, None),
            Job::Details { .. } => {}
        }
    }

    fn complete(&mut self, job: Job, answer: &Answer, _now: Instant) {
        match job {
            Job::Consent => {
                self.consented = true;
                self.consent_retry = None;
                if let Some(name) = answer.text(0).filter(|n| !n.is_empty()) {
                    self.apps.insert(MESSAGES.into(), name);
                }
                self.updates.push(Update::Sharing(true));
            }
            Job::AppName { app_id } => {
                let name = clean(&answer.text(0).unwrap_or_default());
                if name.is_empty() {
                    self.release(&app_id, None);
                    return;
                }
                self.apps.insert(app_id.clone(), name.clone());
                self.updates.push(Update::AppNamed {
                    app_id: app_id.clone(),
                    name: name.clone(),
                });
                self.release(&app_id, Some(name));
            }
            Job::Details { uid, full } => self.details(uid, full, answer),
            Job::Act { .. } => {}
        }
    }

    fn details(&mut self, uid: u32, full: bool, answer: &Answer) {
        let app_id = answer.text(Attr::AppId as u8).unwrap_or_default();
        let date = answer.text(Attr::Date as u8).unwrap_or_default();
        let key = key_of(&app_id, &date);
        // An app not named yet is asked about next, ahead of the rest: what is shown waits for it.
        let unnamed = !app_id.is_empty() && !self.apps.contains_key(&app_id);
        if unnamed && self.asked_apps.insert(app_id.clone()) {
            self.queue.push_front(Job::AppName {
                app_id: app_id.clone(),
            });
        }
        let Some(note) = self.notes.get_mut(&uid) else {
            return;
        };
        let changed = note.shown;
        note.key = Some(key);
        // Already on the phone when the connection began, or shown in an earlier one: known,
        // never posted again.
        let known = self.seen_set.contains(&key);
        if !full || (known && !changed) {
            remember(&mut self.seen, &mut self.seen_set, key);
            return;
        }
        note.shown = true;
        let n = Notification {
            key,
            uid,
            app_name: self.apps.get(&app_id).cloned(),
            app_id: app_id.clone(),
            category: note.category,
            title: answer.text(Attr::Title as u8).unwrap_or_default(),
            subtitle: answer.text(Attr::Subtitle as u8).unwrap_or_default(),
            message: answer.text(Attr::Message as u8).unwrap_or_default(),
            posted: ancs::parse_date(&date),
            silent: note.flags.has(Flags::SILENT),
            important: note.flags.has(Flags::IMPORTANT),
            positive: answer.text(Attr::PositiveLabel as u8),
            negative: answer.text(Attr::NegativeLabel as u8),
        };
        remember(&mut self.seen, &mut self.seen_set, key);
        let update = if changed {
            Update::Changed(n)
        } else {
            Update::Posted(n)
        };
        let waiting_for_name = unnamed
            && (self.held.contains_key(&app_id)
                || self
                    .queue
                    .iter()
                    .any(|j| matches!(j, Job::AppName { app_id: a } if *a == app_id))
                || self
                    .inflight
                    .as_ref()
                    .is_some_and(|f| matches!(&f.job, Job::AppName { app_id: a } if *a == app_id)));
        if waiting_for_name {
            self.held.entry(app_id).or_default().push(update);
        } else {
            self.updates.push(update);
        }
    }

    /// What waited for `app_id`'s name, shown now: under the name, or as it is when none came.
    fn release(&mut self, app_id: &str, name: Option<String>) {
        for mut update in self.held.remove(app_id).unwrap_or_default() {
            if let (Update::Posted(n) | Update::Changed(n), Some(name)) = (&mut update, &name) {
                n.app_name = Some(name.clone());
            }
            self.updates.push(update);
        }
    }
}

/// A name as it is shown: the direction marks some apps put round it (WhatsApp's is sent as
/// "\u{200e}WhatsApp") taken off, and the spaces at its ends.
fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// What a notification is known by across connections: its app and the moment it was posted.
fn key_of(app_id: &str, date: &str) -> u64 {
    let mut h = DefaultHasher::new();
    (app_id, date).hash(&mut h);
    h.finish()
}

fn remember(order: &mut VecDeque<u64>, set: &mut HashSet<u64>, key: u64) {
    if set.insert(key) {
        order.push_back(key);
        if order.len() > REMEMBERED {
            if let Some(old) = order.pop_front() {
                set.remove(&old);
            }
        }
    }
}
