//! Calendar and Reminders for the desktop's own widgets, on the session bus (docs/dbus.md).
//!
//! A shell — Quickshell, Waybar, a KDE or GNOME widget — draws today's events and reminders the
//! way an iPhone's widgets do: it asks once, is told when something changed, asks again. Nothing
//! is spawned and nothing polls. One object, [`PATH`], under its own name, [`BUS_NAME`]:
//! - reads, answered with the very JSON the `skykeep --events` / `--reminders-today` / … command
//!   line writes (cli.rs, one function per answer), so a widget can move between the two freely;
//! - a few actions, and only these: tick a reminder off or put it back (through the outbox, as
//!   Reminders' own tick goes, so it is shown at once and reaches iCloud), and open an app on an
//!   event, a reminder or a list (as the launcher and the desktop's search open one);
//! - `Changed(as services)`, said whenever the windows are told Calendar's or Reminders' rows
//!   changed: a sync pass storing something, an edit sent, a reminder ticked anywhere.
//!
//! Only while Skykeep runs: the name has no `.service` file, so a widget asking never starts
//! it; a widget watches the name come and go (NameOwnerChanged) instead. Without a session bus,
//! or with the name taken, Skykeep goes on exactly as before.
//!
//! Its own name rather than the bare app id: a GApplication or `org.freedesktop.Application`
//! owns that one, and a sandbox (Flatpak) may own `<app id>.*` names without asking.

use crate::search_provider::Reveal;
use quince_core::Library;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Listener, Manager};
use zbus::fdo;
use zbus::object_server::SignalEmitter;

/// The name a shell calls.
pub const BUS_NAME: &str = "io.github.yashwanthkamireddi.Skykeep.Today";
/// The one object.
pub const PATH: &str = "/io/github/yashwanthkamireddi/Skykeep/Today";
/// The services `Changed` names, in this order.
const SERVICES: [&str; 2] = ["calendar", "reminders"];
/// The apps `OpenApp` opens.
const APPS: [&str; 2] = ["calendar", "reminders"];
/// The longest id taken: Apple's record names are far shorter.
const LONGEST_ID: usize = 256;

/// A read a widget asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Events { days: i64 },
    RemindersToday,
    Reminders { list: String },
    ReminderLists,
    Calendars,
}

/// An action a widget asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Tick { id: String, done: bool },
    OpenEvent(String),
    OpenReminder(String),
    OpenList(String),
    OpenApp(&'static str),
}

/// What an action comes to once the library has been asked about it.
#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    /// Tick it off or put it back, as `skykeep --complete-reminder` does (apps::on_reminder).
    Tick { id: String, done: bool },
    /// Its app's window, showing it (search_provider::open_app, apps::reveal).
    Reveal(Reveal),
    /// The app's window as it is (apps::open).
    Open(&'static str),
}

/// Why something asked wasn't done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Asked wrongly: an id that names nothing, a days count out of range.
    Asked(String),
    /// The library couldn't be read.
    Library(String),
}

impl From<Refusal> for fdo::Error {
    fn from(r: Refusal) -> Self {
        match r {
            Refusal::Asked(why) => fdo::Error::InvalidArgs(why),
            Refusal::Library(why) => fdo::Error::Failed(why),
        }
    }
}

/// An id as given, if it can be one: not empty, not overlong, no control characters. Whether
/// it names anything is the library's to say.
fn id(raw: String) -> Result<String, Refusal> {
    if raw.is_empty() || raw.len() > LONGEST_ID || raw.chars().any(char::is_control) {
        return Err(Refusal::Asked("That isn't an id Skykeep gives.".into()));
    }
    Ok(raw)
}

/// The days of events asked for, if in range (cli::DAYS).
fn days(days: u32) -> Result<i64, Refusal> {
    Some(i64::from(days))
        .filter(|d| crate::cli::DAYS.contains(d))
        .ok_or_else(|| Refusal::Asked(format!("Days go from 1 to 366, not {days}.")))
}

/// One read's answer, from `library` at `now`: cli.rs's own JSON.
pub fn answer(library: &Library, ask: &Ask, now: i64) -> Result<String, Refusal> {
    let read = match ask {
        Ask::Events { days } => crate::cli::events(library, now, *days),
        Ask::RemindersToday => crate::cli::reminders_today(library, now),
        Ask::Reminders { list } => {
            if !crate::cli::list_in_use(library, list).map_err(Refusal::Library)? {
                return Err(Refusal::Asked(format!("No list in use has the id {list}.")));
            }
            crate::cli::reminders_in(library, list)
        }
        Ask::ReminderLists => crate::cli::reminder_lists(library),
        Ask::Calendars => crate::cli::calendars(library),
    };
    read.map_err(Refusal::Library)
}

/// What `act` comes to: only for what the library holds, so nothing is ever made up or written
/// beyond a tick of a reminder that exists.
pub fn judge(library: &Library, act: &Act) -> Result<Deed, Refusal> {
    let unread = |e: quince_core::Error| Refusal::Library(e.to_string());
    let none = |what: &str, id: &str| Refusal::Asked(format!("No {what} has the id {id}."));
    Ok(match act {
        Act::Tick { id, done } => {
            library
                .reminder(id)
                .map_err(unread)?
                .ok_or_else(|| none("reminder", id))?;
            Deed::Tick {
                id: id.clone(),
                done: *done,
            }
        }
        Act::OpenReminder(id) => {
            let r = library
                .reminder(id)
                .map_err(unread)?
                .ok_or_else(|| none("reminder", id))?;
            Deed::Reveal(Reveal {
                screen: "reminders".into(),
                id: r.guid,
                within: Some(r.list_guid),
                at: None,
                query: String::new(),
            })
        }
        Act::OpenEvent(id) => {
            let e = library
                .event(id)
                .map_err(unread)?
                .ok_or_else(|| none("event", id))?;
            Deed::Reveal(Reveal {
                screen: "calendar".into(),
                id: e.guid,
                within: Some(e.calendar_guid),
                at: Some(e.starts_at),
                query: String::new(),
            })
        }
        Act::OpenList(id) => {
            if !crate::cli::list_in_use(library, id).map_err(Refusal::Library)? {
                return Err(none("list in use", id));
            }
            // No reminder named: Reminders shows the list with nothing opened in it.
            Deed::Reveal(Reveal {
                screen: "reminders".into(),
                id: String::new(),
                within: Some(id.clone()),
                at: None,
                query: String::new(),
            })
        }
        Act::OpenApp(app) => Deed::Open(app),
    })
}

/// What the object needs of the app: the library, read off the bus's own thread, and the
/// window and the outbox to act through. A stand-in serves the tests.
pub trait Host: Send + Sync + 'static {
    fn answer(&self, ask: Ask) -> Reply<String>;
    fn judge(&self, act: Act) -> Reply<Deed>;
    fn perform(&self, deed: Deed);
}

/// A [`Host`]'s answer, awaited on the bus.
pub type Reply<T> = Pin<Box<dyn Future<Output = Result<T, Refusal>> + Send>>;

/// The object a shell calls.
pub struct Today(pub Arc<dyn Host>);

impl Today {
    async fn act(&self, act: Act) -> fdo::Result<()> {
        let deed = self.0.judge(act).await?;
        self.0.perform(deed);
        Ok(())
    }
}

/// Versioned: a change that is not an addition is a `Today2` beside it.
#[zbus::interface(name = "io.github.yashwanthkamireddi.Skykeep.Today1")]
impl Today {
    /// `skykeep --events --days <days>`: events from now for 1 to 366 days.
    async fn events(&self, days: u32) -> fdo::Result<String> {
        let days = self::days(days)?;
        Ok(self.0.answer(Ask::Events { days }).await?)
    }

    /// `skykeep --reminders-today`: due today or overdue.
    async fn reminders_today(&self) -> fdo::Result<String> {
        Ok(self.0.answer(Ask::RemindersToday).await?)
    }

    /// `skykeep --reminders <list>`: a list's reminders not done, dated or not.
    async fn reminders(&self, list: String) -> fdo::Result<String> {
        let list = id(list)?;
        Ok(self.0.answer(Ask::Reminders { list }).await?)
    }

    /// `skykeep --reminder-lists`.
    async fn reminder_lists(&self) -> fdo::Result<String> {
        Ok(self.0.answer(Ask::ReminderLists).await?)
    }

    /// `skykeep --calendars`.
    async fn calendars(&self) -> fdo::Result<String> {
        Ok(self.0.answer(Ask::Calendars).await?)
    }

    /// Ticks a reminder off. Asked for what is already so, nothing happens.
    async fn complete_reminder(&self, id: String) -> fdo::Result<()> {
        self.act(Act::Tick {
            id: self::id(id)?,
            done: true,
        })
        .await
    }

    /// Puts a ticked reminder back.
    async fn uncomplete_reminder(&self, id: String) -> fdo::Result<()> {
        self.act(Act::Tick {
            id: self::id(id)?,
            done: false,
        })
        .await
    }

    /// Calendar, on the event's day with the event open.
    async fn open_event(&self, id: String) -> fdo::Result<()> {
        self.act(Act::OpenEvent(self::id(id)?)).await
    }

    /// Reminders, in the reminder's list with it open.
    async fn open_reminder(&self, id: String) -> fdo::Result<()> {
        self.act(Act::OpenReminder(self::id(id)?)).await
    }

    /// Reminders, showing the list.
    async fn open_reminder_list(&self, id: String) -> fdo::Result<()> {
        self.act(Act::OpenList(self::id(id)?)).await
    }

    /// "calendar" or "reminders": the app's window as it is (a widget's header).
    async fn open_app(&self, app: String) -> fdo::Result<()> {
        let app = APPS
            .into_iter()
            .find(|a| *a == app)
            .ok_or_else(|| fdo::Error::InvalidArgs(format!("No app named \"{app}\" here.")))?;
        self.act(Act::OpenApp(app)).await
    }

    /// Calendar's or Reminders' rows changed: read again what is shown of those named.
    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>, services: &[&str]) -> zbus::Result<()>;
}

/// The services a `quince://synced` payload (refresh::Refresh) says changed, of those widgets
/// show. Without `changed`, every screen reads again (Refresh's own rule), so both are named.
fn told_by_sync(payload: &str) -> Vec<&'static str> {
    let Ok(refresh) = serde_json::from_str::<serde_json::Value>(payload) else {
        return Vec::new();
    };
    match refresh.get("changed") {
        None | Some(serde_json::Value::Null) => SERVICES.to_vec(),
        Some(changed) => named(changed),
    }
}

/// The services a `quince://outbox-changed` payload (outbox::Changed) names, of those widgets
/// show. Without any (a change discarded or tried again), what waits moved for any of them.
fn told_by_outbox(payload: &str) -> Vec<&'static str> {
    match serde_json::from_str::<serde_json::Value>(payload) {
        Ok(serde_json::Value::Null) => SERVICES.to_vec(),
        Ok(changed) => changed.get("services").map_or_else(Vec::new, named),
        Err(_) => Vec::new(),
    }
}

/// Which of [`SERVICES`] a JSON array of service names holds.
fn named(services: &serde_json::Value) -> Vec<&'static str> {
    let has = |s: &str| {
        services
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(s)))
    };
    SERVICES.into_iter().filter(|s| has(s)).collect()
}

/// Says `Changed(services)` from the object on `connection`.
pub async fn tell(connection: &zbus::Connection, services: &[&str]) -> zbus::Result<()> {
    let emitter = SignalEmitter::new(connection, PATH)?;
    Today::changed(&emitter, services).await
}

/// Serves the object at [`PATH`] on what `builder` connects to, under `name` when given (a
/// peer-to-peer connection in the tests has no names).
pub async fn serve_on(
    builder: zbus::connection::Builder<'_>,
    name: Option<&str>,
    host: Arc<dyn Host>,
) -> zbus::Result<zbus::Connection> {
    let builder = match name {
        Some(name) => builder.name(name.to_string())?,
        None => builder,
    };
    builder.serve_at(PATH, Today(host))?.build().await
}

/// The connection, held for as long as Skykeep runs.
static BUS: OnceLock<zbus::Connection> = OnceLock::new();

/// Says `Changed` on the bus, if Skykeep is on it and any of `services` is one widgets show.
fn changed(services: Vec<&'static str>) {
    let Some(connection) = BUS.get().filter(|_| !services.is_empty()) else {
        return;
    };
    let connection = connection.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = tell(&connection, &services).await {
            quiet!("widgets weren't told of a change: {e}");
        }
    });
}

/// The running app as the object's [`Host`].
struct App(AppHandle);

impl App {
    /// `read` on the library through the app's own read path (LibraryLock::blocking_read: on a
    /// read-only connection beside a sync pass, never waiting on one), on a blocking thread.
    fn on_library<T: Send + 'static>(
        &self,
        read: impl Fn(&Library) -> Result<T, Refusal> + Send + 'static,
    ) -> Reply<T> {
        let app = self.0.clone();
        Box::pin(async move {
            tauri::async_runtime::spawn_blocking(move || {
                let data = app
                    .try_state::<crate::Data>()
                    .ok_or_else(|| Refusal::Library("The library isn't open yet.".into()))?;
                data.0
                    .blocking_read(|library| Ok(read(library)))
                    .map_err(|e| Refusal::Library(e.to_string()))?
            })
            .await
            .map_err(|e| Refusal::Library(e.to_string()))?
        })
    }
}

impl Host for App {
    fn answer(&self, ask: Ask) -> Reply<String> {
        self.on_library(move |library| answer(library, &ask, jiff::Timestamp::now().as_second()))
    }

    fn judge(&self, act: Act) -> Reply<Deed> {
        self.on_library(move |library| judge(library, &act))
    }

    fn perform(&self, deed: Deed) {
        use crate::apps::{on_reminder, ReminderAsk};
        match deed {
            // Taken up as a command line's tick is: the session resumed if need be, the tick
            // shown and queued (crate::set_done), the windows told — and with them, the widgets.
            Deed::Tick { id, done: true } => on_reminder(&self.0, ReminderAsk::Complete(id), false),
            Deed::Tick { id, done: false } => {
                on_reminder(&self.0, ReminderAsk::Uncomplete(id), false);
            }
            Deed::Reveal(reveal) => crate::search_provider::open_app(&self.0, reveal),
            Deed::Open(app) => crate::apps::open(&self.0, app),
        }
    }
}

/// Puts Calendar and Reminders on the session bus for the desktop's widgets, for as long as
/// Skykeep runs: in the background, so the window never waits on the bus.
pub fn serve(app: AppHandle) {
    // Told what the windows are told, the moment they are: every place a change to the rows
    // is announced (a service of a sync pass landing, an edit made through a command line or
    // an alert, a calendar account's pass) says it through these two.
    app.listen_any(crate::SYNCED, |event| {
        changed(told_by_sync(event.payload()))
    });
    app.listen_any(crate::outbox::CHANGED, |event| {
        changed(told_by_outbox(event.payload()));
    });
    let host: Arc<dyn Host> = Arc::new(App(app));
    tauri::async_runtime::spawn(async move {
        crate::timing::mark("widgets' bus asked");
        let built = match zbus::connection::Builder::session() {
            Ok(builder) => serve_on(builder, Some(BUS_NAME), host).await,
            Err(e) => Err(e),
        };
        match built {
            Ok(connection) => {
                BUS.set(connection).ok();
                crate::timing::mark("widgets' bus served");
            }
            Err(e) => quiet!("no widgets on the session bus: {e}"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use quince_core::calendar::{Calendar, Event};
    use quince_core::reminders::{Reminder, ReminderList};
    use std::sync::Mutex;

    const NOW: i64 = 1_795_000_000;
    /// The interface as `#[zbus::interface]` above names it and docs/dbus.md documents it.
    /// Versioned: a change that is not an addition is a `Today2` beside it.
    const INTERFACE: &str = "io.github.yashwanthkamireddi.Skykeep.Today1";

    fn library() -> Library {
        let mut library = Library::in_memory().unwrap();
        let list = |guid: &str, enabled: bool| ReminderList {
            guid: guid.into(),
            title: guid.into(),
            enabled,
            ..Default::default()
        };
        library
            .put_reminder_lists(&[list("L1", true), list("off", false)])
            .unwrap();
        let r = |guid: &str, due: Option<i64>| Reminder {
            guid: guid.into(),
            list_guid: "L1".into(),
            title: guid.into(),
            due_at: due,
            ..Default::default()
        };
        library
            .put_reminders(&[r("overdue", Some(NOW - 86_400)), r("someday", None)])
            .unwrap();
        library
            .put_calendars(&[Calendar {
                guid: "C".into(),
                title: "Home".into(),
                enabled: true,
                writable: true,
                ..Default::default()
            }])
            .unwrap();
        library
            .put_events(&[Event {
                guid: "E".into(),
                calendar_guid: "C".into(),
                title: "Standup".into(),
                starts_at: NOW + 3600,
                ends_at: NOW + 7200,
                timezone: Some("UTC".into()),
                ..Default::default()
            }])
            .unwrap();
        library
    }

    /// Every read answers with the command line's own JSON, byte for byte: one contract.
    #[test]
    fn reads_are_the_command_lines_json() {
        let library = library();
        let cli = |a: &[&str]| {
            let a: Vec<String> = a.iter().map(ToString::to_string).collect();
            crate::cli::read(&library, &a[1], &a, NOW).unwrap()
        };
        for (ask, line) in [
            (Ask::Events { days: 7 }, cli(&["skykeep", "--events"])),
            (
                Ask::Events { days: 1 },
                cli(&["skykeep", "--events", "--days", "1"]),
            ),
            (Ask::RemindersToday, cli(&["skykeep", "--reminders-today"])),
            (
                Ask::Reminders { list: "L1".into() },
                cli(&["skykeep", "--reminders", "L1"]),
            ),
            (Ask::ReminderLists, cli(&["skykeep", "--reminder-lists"])),
            (Ask::Calendars, cli(&["skykeep", "--calendars"])),
        ] {
            assert_eq!(answer(&library, &ask, NOW).unwrap(), line, "{ask:?}");
        }
        assert!(matches!(
            answer(&library, &Ask::Reminders { list: "off".into() }, NOW),
            Err(Refusal::Asked(_))
        ));
    }

    /// Actions only for what the library holds; an id that can't be one is refused before it.
    #[test]
    fn actions_only_for_what_exists() {
        let library = library();
        assert_eq!(
            judge(
                &library,
                &Act::Tick {
                    id: "someday".into(),
                    done: true
                }
            ),
            Ok(Deed::Tick {
                id: "someday".into(),
                done: true
            })
        );
        let Ok(Deed::Reveal(event)) = judge(&library, &Act::OpenEvent("E".into())) else {
            panic!("an event is opened in Calendar");
        };
        assert_eq!(
            (event.screen.as_str(), event.within.as_deref(), event.at),
            ("calendar", Some("C"), Some(NOW + 3600))
        );
        let Ok(Deed::Reveal(list)) = judge(&library, &Act::OpenList("L1".into())) else {
            panic!("a list is opened in Reminders");
        };
        assert_eq!((list.id.as_str(), list.within.as_deref()), ("", Some("L1")));
        for act in [
            Act::Tick {
                id: "nobody".into(),
                done: true,
            },
            Act::OpenReminder("nobody".into()),
            Act::OpenEvent("nobody".into()),
            Act::OpenList("off".into()),
        ] {
            assert!(
                matches!(judge(&library, &act), Err(Refusal::Asked(_))),
                "{act:?}"
            );
        }
        for bad in [String::new(), "a\nb".into(), "x".repeat(LONGEST_ID + 1)] {
            assert!(id(bad).is_err());
        }
        assert!(days(0).is_err() && days(367).is_err() && days(366).is_ok());
    }

    /// `Changed` follows what the windows are told, read from the real payload types: nothing
    /// for a pass that changed nothing or only another app's rows.
    #[test]
    fn changed_follows_what_the_windows_are_told() {
        let data = quince_sync::library_lock::LibraryLock::new(Library::in_memory().unwrap(), None);
        let landed = |service, changed| {
            let r = tauri::async_runtime::block_on(crate::refresh::status_landed(
                &data, service, changed, None,
            ));
            serde_json::to_string(&r).unwrap()
        };
        assert_eq!(told_by_sync(&landed("reminders", true)), ["reminders"]);
        assert_eq!(told_by_sync(&landed("calendar", true)), ["calendar"]);
        assert!(told_by_sync(&landed("reminders", false)).is_empty());
        assert!(told_by_sync(&landed("notes", true)).is_empty());
        // Without `changed`, every screen reads again; so does every widget.
        let all = tauri::async_runtime::block_on(crate::refresh::status(&data));
        assert_eq!(
            told_by_sync(&serde_json::to_string(&all).unwrap()),
            ["calendar", "reminders"]
        );
        let sent = |services| serde_json::to_string(&crate::outbox::Changed { services }).unwrap();
        assert_eq!(
            told_by_outbox(&sent(vec!["reminders", "notes", "calendar"])),
            ["calendar", "reminders"]
        );
        assert!(told_by_outbox(&sent(vec!["photos"])).is_empty());
        assert_eq!(told_by_outbox("null"), ["calendar", "reminders"]);
        assert!(told_by_sync("not json").is_empty());
    }

    /// A stand-in app: the library in memory, and what it was asked to do.
    struct Stand {
        library: Mutex<Library>,
        done: Mutex<Vec<Deed>>,
    }

    impl Host for Stand {
        fn answer(&self, ask: Ask) -> Reply<String> {
            let found = answer(&self.library.lock().unwrap(), &ask, NOW);
            Box::pin(async move { found })
        }
        fn judge(&self, act: Act) -> Reply<Deed> {
            let found = judge(&self.library.lock().unwrap(), &act);
            Box::pin(async move { found })
        }
        fn perform(&self, deed: Deed) {
            self.done.lock().unwrap().push(deed);
        }
    }

    /// One method of the object, called over `client`.
    async fn call<B>(
        client: &zbus::Connection,
        method: &str,
        body: &B,
    ) -> zbus::Result<zbus::Message>
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        client
            .call_method(None::<&str>, PATH, Some(INTERFACE), method, body)
            .await
    }

    /// The object over a real D-Bus connection (peer to peer on a socket pair, so no bus and no
    /// running Skykeep): its methods called as a shell calls them, refusals as D-Bus errors,
    /// and `Changed` received with the services named.
    #[test]
    fn served_over_a_real_connection() {
        use futures_util::StreamExt;
        let stand = Arc::new(Stand {
            library: Mutex::new(library()),
            done: Mutex::new(Vec::new()),
        });
        let host: Arc<dyn Host> = stand.clone();
        let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        tauri::async_runtime::block_on(async move {
            let guid = zbus::Guid::generate();
            let server = zbus::connection::Builder::async_io_unix_stream(ours)
                .server(guid)
                .unwrap()
                .p2p();
            let client = zbus::connection::Builder::async_io_unix_stream(theirs)
                .p2p()
                .build();
            let (served, client) =
                futures_util::future::join(serve_on(server, None, host), client).await;
            let (served, client) = (served.unwrap(), client.unwrap());
            let text = |reply: zbus::Message| reply.body().deserialize::<String>().unwrap();
            let events = text(call(&client, "Events", &(7u32,)).await.unwrap());
            let v: serde_json::Value = serde_json::from_str(&events).unwrap();
            assert_eq!(v[0]["id"], "E");
            assert_eq!(v[0]["calendar"], "C");
            let today = text(call(&client, "RemindersToday", &()).await.unwrap());
            assert!(today.contains("\"overdue\""));
            let wrong = call(&client, "Events", &(0u32,)).await.unwrap_err();
            assert!(
                matches!(&wrong, zbus::Error::MethodError(name, _, _)
                    if name.as_str() == "org.freedesktop.DBus.Error.InvalidArgs"),
                "{wrong:?}"
            );
            call(&client, "CompleteReminder", &("someday",))
                .await
                .unwrap();
            call(&client, "OpenReminderList", &("L1",)).await.unwrap();
            call(&client, "OpenApp", &("calendar",)).await.unwrap();
            assert!(call(&client, "CompleteReminder", &("nobody",))
                .await
                .is_err());
            assert!(call(&client, "OpenApp", &("notes",)).await.is_err());

            let mut signals = zbus::MessageStream::from(&client);
            tell(&served, &["reminders"]).await.unwrap();
            let heard = loop {
                let m = signals.next().await.unwrap().unwrap();
                let h = m.header();
                if h.member().is_some_and(|n| n.as_str() == "Changed") {
                    assert_eq!(h.interface().unwrap().as_str(), INTERFACE);
                    assert_eq!(h.path().unwrap().as_str(), PATH);
                    break m.body().deserialize::<Vec<String>>().unwrap();
                }
            };
            assert_eq!(heard, ["reminders"]);
        });
        let done = stand.done.lock().unwrap();
        assert_eq!(done.len(), 3, "{done:?}");
        assert_eq!(
            done[0],
            Deed::Tick {
                id: "someday".into(),
                done: true
            }
        );
        assert_eq!(done[2], Deed::Open("calendar"));
    }
}
