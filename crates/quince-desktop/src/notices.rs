//! Desktop notifications on Linux, sent and answered over one session-bus connection.
//!
//! Each alert used to be shown through notify-rust on a thread of its own, blocked in
//! `wait_for_action` — with a connection of its own — until the notification closed. A reminder
//! alert stays (resident, no timeout) and GNOME and KDE keep it in their list indefinitely; a
//! notification server that restarts never says it closed. A tray app left running for weeks
//! with daily reminders gathered a thread and a D-Bus connection for every alert it had ever
//! shown. Now there is one connection, one thread listening on it, and the answer to each
//! notification is looked up by its id. The answers are listened for on the connection that
//! sent the notifications: a server may say which button was pressed to the sender alone.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use zbus::zvariant::Value;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// What a press on a notification does, given the action's key.
type Answer = Box<dyn FnOnce(&str) + Send>;

/// The answer's key when the person dismissed the notification (closed it, swiped it away),
/// for a notice that asked to hear it (`Notice::hears_dismissal`).
pub const DISMISSED: &str = "\u{0}dismissed";

/// The spec's reason for a notification closed by the person.
const CLOSED_BY_PERSON: u32 = 2;

/// One notification to show.
pub struct Notice<'a> {
    /// Who it is from, as the server names it: the app's own name ("Skykeep Reminders").
    pub app_name: &'a str,
    pub summary: &'a str,
    pub body: &'a str,
    pub icon: &'a str,
    /// (key, label) pairs; "default" is a click on the notification itself.
    pub actions: Vec<(&'a str, &'a str)>,
    pub category: Option<&'a str>,
    pub desktop_entry: Option<String>,
    pub sound: Sound,
    /// Kept in the server's list after a press, and never timed out (a reminder).
    pub resident: bool,
    /// Its answer is told [`DISMISSED`] when the person dismisses it: an iPhone's notification,
    /// dismissed here, is dismissed there.
    pub hears_dismissal: bool,
}

/// What an alert sounds like, and who plays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// The server's own choice, or none.
    Default,
    /// The server plays this sound from the desktop's sound theme.
    Named(&'static str),
    /// Played here already: the server is asked to add none of its own. A server that says
    /// it plays no sounds may still play one for every notification (Quickshell's does), and
    /// the alert sounded twice.
    PlayedHere,
}

/// How long an answer is waited for: a notification still unanswered after this was dismissed
/// unseen, or lost with a server that restarted.
const KEPT: Duration = Duration::from_secs(7 * 24 * 3600);

/// The answers waiting, by notification id, and the server that gave out those ids (its
/// unique bus name).
#[derive(Default)]
struct Waiting {
    answers: HashMap<u32, (Instant, Answer)>,
    /// The ids whose answers are told a dismissal.
    hear_dismissal: std::collections::HashSet<u32>,
    server: Option<String>,
}

impl Waiting {
    fn add(&mut self, id: u32, now: Instant, answer: Answer) {
        self.answers
            .retain(|_, (at, _)| now.duration_since(*at) < KEPT);
        let answers = &self.answers;
        self.hear_dismissal.retain(|id| answers.contains_key(id));
        self.answers.insert(id, (now, answer));
    }
    /// The answer for `id`, once: a second press finds nothing.
    fn take(&mut self, id: u32) -> Option<Answer> {
        self.hear_dismissal.remove(&id);
        self.answers.remove(&id).map(|(_, answer)| answer)
    }
    /// What a closed notification's answer is told: [`DISMISSED`] when the person closed one
    /// that asked to hear it; otherwise nothing, and the answer is let go of.
    fn closed(&mut self, id: u32, reason: u32) -> Option<Answer> {
        let hears = self.hear_dismissal.contains(&id);
        let answer = self.take(id);
        (hears && reason == CLOSED_BY_PERSON)
            .then_some(answer)
            .flatten()
    }
    /// A signal from `sender` is about our notifications only when it comes from the server
    /// that showed them.
    fn sent_by_ours(&self, sender: Option<&str>) -> bool {
        self.server.is_some() && self.server.as_deref() == sender
    }
    /// The notification server is now `owner` (`None`: gone). A server that went took every
    /// notification it showed with it, and the next one counts its ids from the start again:
    /// kept, a click on another app's notification that happened to get one of those ids
    /// (kestrel's restart from 1) was taken for a press on Skykeep's, and opened or even
    /// completed a reminder. Whether anything was let go of.
    fn server_now(&mut self, owner: Option<String>) -> bool {
        if self.server == owner {
            return false;
        }
        self.server = owner;
        let had = !self.answers.is_empty();
        self.answers.clear();
        self.hear_dismissal.clear();
        had
    }
}

fn waiting() -> &'static Mutex<Waiting> {
    static WAITING: OnceLock<Mutex<Waiting>> = OnceLock::new();
    WAITING.get_or_init(Mutex::default)
}

fn lock_waiting() -> std::sync::MutexGuard<'static, Waiting> {
    waiting()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Told when a notification server takes the name (started, or back after a restart): what
/// could not be shown while none was there can be shown now.
static ON_SERVER: OnceLock<fn()> = OnceLock::new();

/// Told when one of our notifications closed, by its id: dismissed, pressed or taken back.
static ON_CLOSED: OnceLock<fn(u32)> = OnceLock::new();

/// Call `then` with the id of each of our notifications that closes.
pub fn on_closed(then: fn(u32)) {
    let _ = ON_CLOSED.set(then);
}

/// Call `then` whenever a notification server appears.
pub fn on_server(then: fn()) {
    let _ = ON_SERVER.set(then);
    // The watch starts with the connection.
    let _ = bus();
}

/// The one connection, and its listeners started the first time it is asked for.
fn bus() -> Option<&'static zbus::blocking::Connection> {
    static BUS: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
    BUS.get_or_init(|| {
        let conn = zbus::blocking::Connection::session().ok()?;
        // The server now, before any notification is sent: every id is that server's.
        lock_waiting().server_now(owner_on(&conn));
        let listening = conn.clone();
        std::thread::Builder::new()
            .name("notices".into())
            .spawn(move || listen(&listening))
            .ok()?;
        let watching = conn.clone();
        std::thread::Builder::new()
            .name("notices-server".into())
            .spawn(move || watch_server(&watching))
            .ok()?;
        Some(conn)
    })
    .as_ref()
}

/// The unique bus name of the notification server now, if one is running.
fn owner_on(conn: &zbus::blocking::Connection) -> Option<String> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetNameOwner",
            &SERVICE,
        )
        .ok()?;
    reply.body().deserialize::<String>().ok()
}

/// The notification server now, as `bus` names it: alerts.rs keeps it beside the alerts it
/// shows, so a Skykeep started again knows whether they are still on screen.
pub fn server() -> Option<String> {
    let _ = bus()?;
    lock_waiting().server.clone()
}

/// Follow the notification server's name: a server that quits or restarts (kestrel does on
/// every update) takes its notifications and their ids with it.
fn watch_server(conn: &zbus::blocking::Connection) {
    let rule = || -> zbus::Result<zbus::MatchRule<'static>> {
        Ok(zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")?
            .interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .add_arg(SERVICE)?
            .build())
    };
    let Ok(rule) = rule() else {
        return;
    };
    let Ok(messages) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(16)) else {
        return;
    };
    for message in messages.flatten() {
        let Ok((name, _old, new)) = message.body().deserialize::<(String, String, String)>() else {
            continue;
        };
        if name != SERVICE {
            continue;
        }
        let owner = (!new.is_empty()).then_some(new);
        let appeared = owner.is_some();
        lock_waiting().server_now(owner);
        if appeared {
            if let Some(then) = ON_SERVER.get() {
                then();
            }
        }
    }
}

/// Answer presses on a notification this server showed before Skykeep started again (its id
/// kept by alerts.rs): an alert left on screen by the last run still does what it says.
pub fn adopt(id: u32, answer: impl FnOnce(&str) + Send + 'static) {
    lock_waiting().add(id, Instant::now(), Box::new(answer));
}

fn listen(conn: &zbus::blocking::Connection) {
    let rule = || -> zbus::Result<zbus::MatchRule<'static>> {
        Ok(zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(SERVICE)?
            .path(PATH)?
            .build())
    };
    let Ok(rule) = rule() else {
        return;
    };
    let Ok(messages) = zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(64)) else {
        return;
    };
    for message in messages.flatten() {
        let header = message.header();
        // Only the server that showed our notifications speaks for them: any other program
        // may send a signal by these names.
        let sender = header.sender().map(|s| s.as_str().to_string());
        if !lock_waiting().sent_by_ours(sender.as_deref()) {
            continue;
        }
        match header.member().map(zbus::names::MemberName::as_str) {
            Some("ActionInvoked") => {
                if let Ok((id, key)) = message.body().deserialize::<(u32, String)>() {
                    let answer = lock_waiting().take(id);
                    // On a thread of its own while it works (a tick waits on the library): the
                    // next signal is not held up behind it.
                    if let Some(answer) = answer {
                        std::thread::spawn(move || answer(&key));
                    }
                }
            }
            Some("NotificationClosed") => {
                if let Ok((id, reason)) = message.body().deserialize::<(u32, u32)>() {
                    let answer = lock_waiting().closed(id, reason);
                    if let Some(answer) = answer {
                        std::thread::spawn(move || answer(DISMISSED));
                    }
                    if let Some(then) = ON_CLOSED.get() {
                        then(id);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Whether the server reads markup in a body (`body-markup`: dunst, KDE, GNOME).
fn reads_markup(conn: &zbus::blocking::Connection) -> bool {
    static MARKUP: OnceLock<bool> = OnceLock::new();
    *MARKUP.get_or_init(|| {
        conn.call_method(Some(SERVICE), PATH, Some(SERVICE), "GetCapabilities", &())
            .ok()
            .and_then(|r| r.body().deserialize::<Vec<String>>().ok())
            // Not said: taken as read, as most do.
            .is_none_or(|all| all.iter().any(|c| c == "body-markup"))
    })
}

/// `&`, `<` and `>` as entities.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Show `notice`; `answer` is called with the action's key when one is pressed. Its id, to
/// take it back with `close`.
pub fn show(notice: &Notice<'_>, answer: impl FnOnce(&str) + Send + 'static) -> Option<u32> {
    let conn = bus()?;
    let actions: Vec<&str> = notice
        .actions
        .iter()
        .flat_map(|(key, label)| [*key, *label])
        .collect();
    let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
    if let Some(category) = notice.category {
        hints.insert("category", Value::from(category));
    }
    if let Some(entry) = &notice.desktop_entry {
        hints.insert("desktop-entry", Value::from(entry.as_str()));
    }
    match notice.sound {
        Sound::Default => {}
        Sound::Named(name) => {
            hints.insert("sound-name", Value::from(name));
        }
        Sound::PlayedHere => {
            hints.insert("suppress-sound", Value::from(true));
        }
    }
    if notice.resident {
        hints.insert("resident", Value::from(true));
    }
    // Every body is other people's words (a message, an invitation, what an AI app wrote): shown
    // as written, never drawn as the server's markup or followed as a link in it.
    let body = if reads_markup(conn) {
        std::borrow::Cow::Owned(escaped(notice.body))
    } else {
        std::borrow::Cow::Borrowed(notice.body)
    };
    // 0: never times out. -1: the server's own choice.
    let timeout: i32 = if notice.resident { 0 } else { -1 };
    // Registered before the reply is read, under the lock the listener takes: a press can
    // never arrive for an id not yet known.
    let mut held = waiting()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let reply = conn.call_method(
        Some(SERVICE),
        PATH,
        Some(SERVICE),
        "Notify",
        &(
            notice.app_name,
            0u32,
            notice.icon,
            notice.summary,
            body.as_ref(),
            actions,
            hints,
            timeout,
        ),
    );
    let reply = reply.ok()?;
    let id = reply.body().deserialize::<u32>().ok()?;
    // The server that answered gave the id; known here, before its name change is heard on
    // the watching thread, so that news can't let go of this answer.
    held.server_now(reply.header().sender().map(|s| s.as_str().to_string()));
    held.add(id, Instant::now(), Box::new(answer));
    if notice.hears_dismissal {
        held.hear_dismissal.insert(id);
    }
    Some(id)
}

/// Take back a notification shown with `show`: gone from the screen and the server's list.
/// The server says it closed, and its answer is let go of then (`listen`).
/// `server` is the server that showed it: after a restart that id may be another app's.
pub fn close(id: u32, server: &str) {
    if let Some(conn) = bus() {
        if lock_waiting().server.as_deref() != Some(server) {
            return;
        }
        let _ = conn.call_method(Some(SERVICE), PATH, Some(SERVICE), "CloseNotification", &id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text another program chose is never read as a notification server's markup.
    #[test]
    fn markup_is_written_as_text() {
        assert_eq!(
            escaped("<a href=\"x\">Pay</a> & go"),
            "&lt;a href=\"x\"&gt;Pay&lt;/a&gt; &amp; go"
        );
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// Each answer reaches its own notification once; one never answered is let go of after a
    /// week, so nothing gathers however long Skykeep runs.
    #[test]
    fn answers_go_to_their_own_notification_once_and_none_gather() {
        let mut w = Waiting::default();
        let pressed = Arc::new(AtomicUsize::new(0));
        let start = Instant::now();
        for id in 1..=3 {
            let pressed = Arc::clone(&pressed);
            w.add(
                id,
                start,
                Box::new(move |key| {
                    assert_eq!(key, "complete");
                    pressed.fetch_add(id as usize, Ordering::SeqCst);
                }),
            );
        }
        w.take(2).unwrap()("complete");
        assert_eq!(pressed.load(Ordering::SeqCst), 2);
        assert!(w.take(2).is_none(), "a second press finds nothing");
        // A week on, a new alert finds the old unanswered ones gone.
        w.add(9, start + KEPT, Box::new(|_| {}));
        assert_eq!(w.answers.len(), 1);
    }

    /// A notification server that restarts gives out ids from the start again (kestrel's from
    /// 1): the answers kept for the old server's ids are let go of, and its signals, or any
    /// other program's, are not taken for presses on ours.
    #[test]
    fn a_restarted_server_cannot_press_an_old_alert() {
        let mut w = Waiting::default();
        assert!(!w.server_now(Some(":1.40".into())));
        let pressed = Arc::new(AtomicUsize::new(0));
        let counting = Arc::clone(&pressed);
        w.add(
            1,
            Instant::now(),
            Box::new(move |_| {
                counting.fetch_add(1, Ordering::SeqCst);
            }),
        );
        assert!(w.sent_by_ours(Some(":1.40")));
        assert!(!w.sent_by_ours(Some(":1.99")), "another program's signal");
        assert!(!w.sent_by_ours(None));
        // The same server, said again: nothing changes.
        assert!(!w.server_now(Some(":1.40".into())));
        assert_eq!(w.answers.len(), 1);
        // It restarts: its notification 1 is gone with it, and the new server's 1 (another
        // app's) is not ours.
        assert!(w.server_now(None));
        assert!(!w.server_now(Some(":1.77".into())));
        assert!(w.take(1).is_none());
        assert!(!w.sent_by_ours(Some(":1.40")));
        assert_eq!(pressed.load(Ordering::SeqCst), 0);
    }
}
