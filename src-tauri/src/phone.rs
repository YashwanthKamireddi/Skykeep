//! The iPhone on this computer (crates/quince-phone): its notifications shown as this desktop's
//! own, as a Mac shows an iPhone's — with the iPhone's own buttons (Answer, Decline, Clear), a
//! Copy button for a one-time code that also clears it on the iPhone, and taken away here when
//! they go from the iPhone. Nothing is installed on the iPhone. Off until the person turns it on
//! (Settings), kept on across restarts.
//!
//! Linux only (BlueZ, proven on a real iPhone on 16 Dec 2026). Elsewhere Settings › iPhone says
//! it isn't available on this system.

use crate::state::Data;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

/// Whether it is on, kept in the library's app state.
const ENABLED: &str = "settings.phone";

/// What the window shows of the iPhone.
#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PhoneView {
    /// Built for this system.
    pub supported: bool,
    pub enabled: bool,
    /// noBluetooth · notPaired · pairing · away · connecting · needsSharing · live · recovering
    pub status: String,
    pub name: Option<String>,
    pub battery: Option<u8>,
    /// While pairing: the code to compare with the iPhone's.
    pub code: Option<String>,
    /// Installed as a Snap: Bluetooth is a permission connected once by hand
    /// (`snap connect skykeep:bluez`), and the window says so where it would say "off".
    pub snap: bool,
    /// What notifications say is shown (Show Previews); off, only the app's name.
    pub previews: bool,
}

/// Play, pause, next… sent to the iPhone's player (the desktop's media keys and widgets, through
/// phone_media.rs).
#[cfg(target_os = "linux")]
pub fn media(remote: quince_phone::ams::Remote) {
    imp::send(quince_phone::Command::Media(remote));
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{PhoneView, ENABLED};
    use crate::state::Data;
    use crate::words;
    use quince_phone::{Action, Command, Event, Notification, Status, Update};
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use tauri::{AppHandle, Emitter, Manager};
    use tokio::sync::mpsc;

    /// How long a new app's first notification waits for the app's icon.
    const ICON_WAIT: std::time::Duration = std::time::Duration::from_millis(1500);

    struct Running {
        commands: mpsc::UnboundedSender<Command>,
        view: PhoneView,
        /// How each iPhone notification shown here was shown, to take it away.
        shown: HashMap<u64, super::desk::Shown>,
    }

    fn running() -> &'static Mutex<Option<Running>> {
        static R: OnceLock<Mutex<Option<Running>>> = OnceLock::new();
        R.get_or_init(|| Mutex::new(None))
    }

    pub fn view() -> PhoneView {
        let r = running().lock().unwrap_or_else(|e| e.into_inner());
        let mut v = r
            .as_ref()
            .map_or_else(PhoneView::default, |r| r.view.clone());
        v.supported = true;
        v.snap = std::env::var_os("SNAP_NAME").is_some();
        v.previews = super::previews();
        v
    }

    fn tell(app: &AppHandle) {
        let _ = app.emit("quince://phone", view());
        // The tray's iPhone line, laid out again only when what it says changed.
        static SAID: Mutex<Option<String>> = Mutex::new(None);
        let line = super::tray_line();
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if *said != line {
            *said = line;
            let app = app.clone();
            tauri::async_runtime::spawn(async move { crate::tray::refresh_tray(&app).await });
        }
    }

    pub fn send(c: Command) {
        if let Some(r) = running().lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = r.commands.send(c);
        }
    }

    /// Started (when on and not already running).
    pub fn start(app: &AppHandle) {
        let (ctx, crx) = mpsc::unbounded_channel();
        let (etx, mut erx) = mpsc::unbounded_channel();
        {
            let mut r = running().lock().unwrap_or_else(|e| e.into_inner());
            if r.is_some() {
                return;
            }
            *r = Some(Running {
                commands: ctx,
                view: PhoneView {
                    supported: true,
                    enabled: true,
                    status: "away".into(),
                    ..PhoneView::default()
                },
                shown: HashMap::new(),
            });
        }
        // BlueZ's side runs on the app's runtime.
        tauri::async_runtime::spawn(quince_phone::run(crx, etx));
        let events_app = app.clone();
        tauri::async_runtime::spawn(async move {
            while let Some(e) = erx.recv().await {
                if let Event::Update(Update::Posted(n) | Update::Changed(n)) = &e {
                    if alerted_here(&events_app, &n.app_id).await {
                        continue;
                    }
                    // A new app's first notification waits a moment for its icon; from then on
                    // it is here at once. One that takes longer is shown without, and the
                    // fetch carries on for the next.
                    let (icon_app, app_id) = (events_app.clone(), n.app_id.clone());
                    let fetch = tauri::async_runtime::spawn(async move {
                        crate::phone_icons::ensure(&icon_app, &app_id).await;
                    });
                    let _ = tokio::time::timeout(ICON_WAIT, fetch).await;
                    // Turned off in Settings › iPhone; a new app is listed there, icon and all.
                    if !super::let_through(&events_app, &n.app_id, n.app_name.as_deref()).await {
                        continue;
                    }
                }
                on_event(&events_app, e);
            }
        });
        tell(app);
    }

    pub fn stop(app: &AppHandle) {
        let taken = running().lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(r) = taken {
            let _ = r.commands.send(Command::Stop);
            for shown in r.shown.values() {
                super::desk::close(app, shown);
            }
            crate::phone_media::show(app, Default::default());
        }
        tell(app);
    }

    fn take_shown(key: u64) -> Option<super::desk::Shown> {
        running()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .and_then(|r| r.shown.remove(&key))
    }

    fn on_event(app: &AppHandle, e: Event) {
        let mut changed = true;
        {
            let mut guard = running().lock().unwrap_or_else(|e| e.into_inner());
            let Some(r) = guard.as_mut() else { return };
            match &e {
                Event::Status(s) => {
                    r.view.status = status_word(s).into();
                    if *s != Status::Pairing {
                        r.view.code = None;
                    }
                }
                Event::Named(name) => r.view.name = Some(name.clone()),
                Event::Battery(level) => r.view.battery = Some(*level),
                Event::PairingCode(code) => r.view.code = Some(code.clone()),
                Event::Media(_) | Event::Update(_) => changed = false,
            }
        }
        match e {
            Event::Update(Update::Posted(n)) => show(app, &n),
            Event::Update(Update::Changed(n)) => {
                if let Some(old) = take_shown(n.key) {
                    super::desk::close(app, &old);
                }
                show(app, &n);
            }
            Event::Update(Update::Removed { key }) => {
                if let Some(old) = take_shown(key) {
                    super::desk::close(app, &old);
                }
            }
            // Said nowhere else: a button that did nothing on the iPhone has to show up somewhere.
            Event::Update(Update::ActionRefused { why, .. }) => {
                eprintln!("iPhone: refused a notification's action: {why}");
            }
            // What the iPhone plays, on the desktop's own media controls.
            Event::Media(playing) => {
                crate::phone_media::show(app, playing);
            }
            _ => {}
        }
        if changed {
            tell(app);
        }
    }

    fn status_word(s: &Status) -> &'static str {
        match s {
            Status::NoBluetooth => "noBluetooth",
            Status::NotPaired => "notPaired",
            Status::Pairing => "pairing",
            Status::Away => "away",
            Status::Connecting => "connecting",
            Status::NeedsSharing => "needsSharing",
            Status::Live => "live",
            Status::Recovering => "recovering",
        }
    }

    /// How an iPhone notification looks here, the same on every system: from its app, its
    /// title and words, then Copy for a one-time code and the iPhone's own buttons.
    pub struct Look {
        pub key: u64,
        pub app: String,
        pub summary: String,
        pub body: String,
        pub code: Option<String>,
        /// (pos · neg · copy, label)
        pub buttons: Vec<(&'static str, String)>,
        pub call: bool,
        pub silent: bool,
        /// The app's own icon, from the App Store (phone_icons.rs), once fetched.
        pub icon: Option<std::path::PathBuf>,
    }

    /// A message or a call: its title is the person it is from, as the iPhone names them.
    fn has_sender(n: &Notification) -> bool {
        // Incoming call, missed call, voicemail, social (ANCS's CategoryID).
        matches!(n.category.0, 1..=4) && !n.title.is_empty()
    }

    fn look(app_handle: &AppHandle, n: &Notification) -> Look {
        let app = n.app_name.clone().unwrap_or_else(|| n.app_id.clone());
        let body = [n.subtitle.as_str(), n.message.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        let summary = if n.title.is_empty() {
            app.clone()
        } else {
            n.title.clone()
        };
        let code = quince_phone::one_time_code(&body);
        // Show Previews off: the app's name and "Notification", as an iPhone's locked screen
        // shows it; a code is still one press away, without its digits on the button.
        let shown = super::previews();
        let (summary, body) = if shown {
            (summary, body)
        } else {
            (app.clone(), words::NOTIFICATION.get().to_string())
        };
        let mut buttons = Vec::new();
        if let Some(c) = code.as_deref() {
            buttons.push((
                "copy",
                if shown {
                    words::COPY_CODE.get().replace("{code}", c)
                } else {
                    words::COPY_CODE_HIDDEN.get().to_string()
                },
            ));
        }
        // A message, answered from here as a Mac answers it (Message Access Profile).
        if n.app_id == "com.apple.MobileSMS" && has_sender(n) && !n.is_call() {
            buttons.push(("reply", words::REPLY.get().to_string()));
        }
        if let Some(label) = n.positive.clone() {
            buttons.push(("pos", label));
        }
        if let Some(label) = n.negative.clone() {
            buttons.push(("neg", label));
        }
        Look {
            key: n.key,
            app,
            summary,
            body,
            code,
            buttons,
            call: n.is_call(),
            silent: n.silent,
            icon: crate::phone_icons::cached(app_handle, &n.app_id),
        }
    }

    /// A message a reply can be written to: who it is from and what it said, as the iPhone
    /// showed it, kept by its notification's key for the Reply window.
    #[derive(Clone)]
    pub struct Replyable {
        pub from: String,
        pub said: String,
    }

    fn replyable() -> &'static Mutex<Vec<(u64, Replyable)>> {
        static R: OnceLock<Mutex<Vec<(u64, Replyable)>>> = OnceLock::new();
        R.get_or_init(|| Mutex::new(Vec::new()))
    }

    pub fn reply_to(key: u64) -> Option<Replyable> {
        replyable()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, r)| r.clone())
    }

    /// `text` sent from the iPhone in reply to the message shown under `key`; once sent, the
    /// notification is cleared there and here, as answering it on a Mac does.
    pub async fn send_reply(key: u64, text: String) -> Result<(), String> {
        let to = reply_to(key).ok_or("gone")?;
        let (done, answer) = tokio::sync::oneshot::channel();
        if running()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_none()
        {
            return Err("off".into());
        }
        send(Command::Reply {
            from: to.from,
            said: to.said,
            text,
            done,
        });
        // Past every wait the Bluetooth side has of its own (connect, folders, listing, and the
        // iPhone's minute to answer a message it is sending): a reply is never said to have
        // failed while it may still go.
        let sent = tokio::time::timeout(std::time::Duration::from_secs(300), answer)
            .await
            .map_err(|_| "maybeSent".to_string())?
            .map_err(|_| "off".to_string())?;
        if sent.is_ok() {
            send(Command::Act {
                key,
                action: Action::Negative,
            });
        }
        sent
    }

    fn show(app: &AppHandle, n: &Notification) {
        let look = look(app, n);
        if look.buttons.iter().any(|(k, _)| *k == "reply") {
            let mut r = replyable().lock().unwrap_or_else(|e| e.into_inner());
            r.retain(|(k, _)| *k != look.key);
            r.push((
                look.key,
                Replyable {
                    from: n.title.clone(),
                    said: n.message.clone(),
                },
            ));
            let over = r.len().saturating_sub(32);
            r.drain(..over);
        }
        if let Some(shown) = super::desk::show(app, &look) {
            if let Some(r) = running().lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                r.shown.insert(look.key, shown);
            }
        }
    }

    /// A button pressed: the iPhone's own action, or the code copied and then cleared there, as
    /// a code is done with once it is used.
    pub fn answer(app: &AppHandle, key: u64, action: &str, code: Option<String>) {
        match action {
            "pos" => send(Command::Act {
                key,
                action: Action::Positive,
            }),
            "neg" => send(Command::Act {
                key,
                action: Action::Negative,
            }),
            "reply" => crate::phone_reply::open(app, key),
            "copy" => {
                if let Some(code) = code {
                    super::desk::copy(app, code);
                }
                send(Command::Act {
                    key,
                    action: Action::Negative,
                });
            }
            _ => {}
        }
    }

    /// Skykeep rings this app's alerts itself, from iCloud: its Reminders or Calendar alerts on,
    /// and that app synced. Its iPhone copy is then left out, as a Mac shows an app's own
    /// notification and not the iPhone's copy of it; without this, one reminder rang twice.
    async fn alerted_here(app: &AppHandle, app_id: &str) -> bool {
        let (setting, service) = match app_id {
            "com.apple.reminders" => (crate::alerts::REMINDER_ALERTS, "reminders"),
            "com.apple.mobilecal" => (crate::alerts::EVENT_ALERTS, "calendar"),
            _ => return false,
        };
        let data = app.state::<Data>();
        let l = data.0.lock().await;
        crate::alerts::allowed(&l, setting)
            && l.sync_health().ok().is_some_and(|h| {
                h.iter()
                    .any(|s| s.service == service && s.last_synced_at.is_some())
            })
    }

    /// On at start when it was on before.
    pub async fn resume(app: &AppHandle) {
        let on = {
            let data = app.state::<Data>();
            let l = data.0.lock().await;
            l.state(ENABLED).ok().flatten().as_deref() == Some("1")
        };
        if on {
            start(app);
        }
    }
}

/// Linux: desktop notifications over the session bus (crates/quince-desktop notices.rs), and the
/// clipboard through GTK.
#[cfg(target_os = "linux")]
mod desk {
    use super::imp::Look;
    use crate::notices;
    use tauri::AppHandle;

    /// The notification's id, and the server that gave it.
    pub type Shown = (u32, String);

    pub fn show(app: &AppHandle, look: &Look) -> Option<Shown> {
        let actions: Vec<(&str, &str)> =
            look.buttons.iter().map(|(k, l)| (*k, l.as_str())).collect();
        let notice = notices::Notice {
            app_name: &look.app,
            summary: &look.summary,
            body: &look.body,
            icon: look
                .icon
                .as_deref()
                .and_then(std::path::Path::to_str)
                .unwrap_or("phone"),
            actions,
            category: look.call.then_some("call.incoming"),
            desktop_entry: None,
            sound: if look.silent {
                notices::Sound::PlayedHere
            } else {
                notices::Sound::Default
            },
            // A call stays until it is answered or declined, here or on the iPhone.
            resident: look.call,
            // Dismissed here, it is dismissed on the iPhone too — a call's excepted, as closing
            // its notice must never decline the call.
            hears_dismissal: !look.call && look.buttons.iter().any(|(k, _)| *k == "neg"),
        };
        let (key, code, app) = (look.key, look.code.clone(), app.clone());
        // Dismissing is the iPhone's own Clear: only for a notification that has one.
        let clears = look.buttons.iter().any(|(k, _)| *k == "neg");
        let id = notices::show(&notice, move |action| {
            let action = match action {
                notices::DISMISSED if clears => "neg",
                notices::DISMISSED => return,
                other => other,
            };
            super::imp::answer(&app, key, action, code);
        })?;
        Some((id, notices::server()?))
    }

    pub fn close(_: &AppHandle, shown: &Shown) {
        notices::close(shown.0, &shown.1);
    }

    /// Text on the desktop's clipboard, through GTK on its own thread (Wayland and X11 alike).
    pub fn copy(app: &AppHandle, text: String) {
        // With no window of ours focused, Wayland takes a clipboard only from a clipboard
        // manager's protocol (wl_clipboard.rs); GTK's is for X11 and GNOME.
        if quince_desktop::wl_clipboard::set_text(text.clone()) {
            return;
        }
        let _ = app.run_on_main_thread(move || {
            gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(&text);
        });
    }
}

/// Turned on at start when the person had it on.
pub fn resume(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let hidden = {
                let data = tauri::Manager::state::<Data>(&app);
                let l = data.0.lock().await;
                l.state(PREVIEWS).ok().flatten().as_deref() == Some("0")
            };
            HIDE_PREVIEWS.store(hidden, std::sync::atomic::Ordering::Relaxed);
            imp::resume(&app).await
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// The iPhone in the tray's menu, as a Mac's Batteries widget shows it: its name and battery,
/// or that it is away. None while iPhone notifications are off.
pub fn tray_line() -> Option<String> {
    let view = phone_view();
    if !view.enabled || view.status == "notPaired" || view.status == "pairing" {
        return None;
    }
    let name = view.name.unwrap_or_else(|| "iPhone".into());
    Some(match (view.status.as_str(), view.battery) {
        ("live", Some(level)) => format!("{name} \u{2014} {level}%"),
        ("live" | "connecting" | "needsSharing", _) => name,
        _ => format!("{name} \u{2014} {}", crate::words::NOT_CONNECTED.get()),
    })
}

#[tauri::command]
pub fn phone_view() -> PhoneView {
    #[cfg(target_os = "linux")]
    return imp::view();
    #[cfg(not(target_os = "linux"))]
    PhoneView::default()
}

/// On or off, kept across restarts.
#[tauri::command]
pub async fn phone_set_enabled(
    on: bool,
    app: AppHandle,
    data: State<'_, Data>,
) -> Result<PhoneView, String> {
    if on && !cfg!(target_os = "linux") {
        return Err("iPhone notifications aren't available on this system yet.".into());
    }
    {
        let mut l = data.0.lock().await;
        l.set_state(ENABLED, if on { "1" } else { "0" })
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        if on {
            imp::start(&app);
        } else {
            imp::stop(&app);
        }
    }
    let _ = app.emit("quince://phone", phone_view());
    Ok(phone_view())
}

/// The message a Reply window answers: who from and what it said.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyView {
    from: String,
    said: String,
}

/// What the Reply window for notification `key` (hex) answers.
#[tauri::command]
pub fn phone_reply_info(key: String) -> Result<ReplyView, String> {
    #[cfg(target_os = "linux")]
    {
        let key = u64::from_str_radix(&key, 16).map_err(|_| "gone")?;
        let r = imp::reply_to(key).ok_or("gone")?;
        Ok(ReplyView {
            from: r.from,
            said: r.said,
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = key;
        Err("gone".into())
    }
}

/// The reply sent from the iPhone. Errors are words the window says: notAllowed, unknownSender,
/// notPaired, off, gone, timeout, unsupported; anything else is the iPhone's own why.
#[tauri::command]
pub async fn phone_reply_send(key: String, text: String) -> Result<(), String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("empty".into());
    }
    #[cfg(target_os = "linux")]
    {
        let key = u64::from_str_radix(&key, 16).map_err(|_| "gone")?;
        imp::send_reply(key, text).await
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = key;
        Err("unsupported".into())
    }
}

/// The Reply window, done with: closed.
#[tauri::command]
pub fn phone_reply_close(app: AppHandle) {
    if let Some(w) = tauri::Manager::get_webview_window(&app, "reply") {
        w.close().ok();
    }
}

/// Show Previews, kept in the library's app state: on unless turned off.
const PREVIEWS: &str = "settings.phone.previews";
static HIDE_PREVIEWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether what notifications say is shown, or only the app's name (Settings › iPhone).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn previews() -> bool {
    !HIDE_PREVIEWS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Show Previews on or off, kept across restarts: off, a notification says only which app it is
/// from ("Notification"), with no sender or code in it — what a shared screen shows.
#[tauri::command]
pub async fn phone_set_previews(
    on: bool,
    app: AppHandle,
    data: State<'_, Data>,
) -> Result<PhoneView, String> {
    data.0
        .lock()
        .await
        .set_state(PREVIEWS, if on { "1" } else { "0" })
        .map_err(|e| e.to_string())?;
    HIDE_PREVIEWS.store(!on, std::sync::atomic::Ordering::Relaxed);
    let _ = app.emit("quince://phone", phone_view());
    Ok(phone_view())
}

/// Each iPhone app that has notified here, by its bundle ID: its name, and whether it may
/// notify here (Settings › iPhone, as a Mac's Notifications settings list the iPhone's apps).
const APPS: &str = "phone.apps";

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Seen {
    name: String,
    allowed: bool,
}

type SeenApps = std::collections::BTreeMap<String, Seen>;

async fn seen_apps(data: &Data) -> SeenApps {
    edit_apps(data, |_| false).await
}

/// The apps kept, changed by `edit` under one hold of the library, so a switch pressed while a
/// new app arrives is never lost; stored when `edit` says it changed them.
async fn edit_apps(data: &Data, edit: impl FnOnce(&mut SeenApps) -> bool) -> SeenApps {
    let mut l = data.0.lock().await;
    let mut apps: SeenApps = l
        .state(APPS)
        .ok()
        .flatten()
        .and_then(|k| serde_json::from_str(&k).ok())
        .unwrap_or_default();
    if edit(&mut apps) {
        if let Ok(json) = serde_json::to_string(&apps) {
            let _ = l.set_state(APPS, &json);
        }
    }
    apps
}

/// Whether an app's notification is shown here: every app may until turned off. An app seen
/// for the first time (or newly named) is kept, and Settings told.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
async fn let_through(app: &AppHandle, app_id: &str, name: Option<&str>) -> bool {
    let data = tauri::Manager::state::<Data>(app);
    let name = name.filter(|n| !n.is_empty()).unwrap_or(app_id);
    let mut new = false;
    let apps = edit_apps(&data, |apps| {
        let seen = apps.entry(app_id.to_string()).or_insert_with(|| {
            new = true;
            Seen {
                name: name.to_string(),
                allowed: true,
            }
        });
        if seen.name != name {
            seen.name = name.to_string();
            new = true;
        }
        new
    })
    .await;
    if new {
        let _ = app.emit("quince://phone-apps", ());
    }
    apps.get(app_id).is_none_or(|s| s.allowed)
}

/// An iPhone app as Settings lists it, its icon as a picture the window shows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneApp {
    id: String,
    name: String,
    allowed: bool,
    icon: Option<String>,
}

async fn listed(app: &AppHandle, data: &Data) -> Vec<PhoneApp> {
    let mut list: Vec<PhoneApp> = seen_apps(data)
        .await
        .into_iter()
        .map(|(id, seen)| PhoneApp {
            icon: icon_picture(app, &id),
            id,
            name: seen.name,
            allowed: seen.allowed,
        })
        .collect();
    list.sort_by_key(|a| a.name.to_lowercase());
    list
}

fn icon_picture(app: &AppHandle, app_id: &str) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let bytes = std::fs::read(crate::phone_icons::cached(app, app_id)?).ok()?;
        Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, app_id);
        None
    }
}

/// The iPhone apps that have notified here, by name.
#[tauri::command]
pub async fn phone_apps(app: AppHandle, data: State<'_, Data>) -> Result<Vec<PhoneApp>, String> {
    Ok(listed(&app, &data).await)
}

/// One iPhone app's notifications allowed here, or not.
#[tauri::command]
pub async fn phone_app_set_allowed(
    id: String,
    allowed: bool,
    app: AppHandle,
    data: State<'_, Data>,
) -> Result<Vec<PhoneApp>, String> {
    edit_apps(&data, |apps| {
        apps.get_mut(&id)
            .map(|seen| seen.allowed = allowed)
            .is_some()
    })
    .await;
    Ok(listed(&app, &data).await)
}

/// Pair an iPhone: found while its Settings › Bluetooth is open.
#[tauri::command]
pub fn phone_pair() {
    #[cfg(target_os = "linux")]
    imp::send(quince_phone::Command::Pair);
}

/// The code on screen is the iPhone's: pair.
#[tauri::command]
pub fn phone_confirm_pair() {
    #[cfg(target_os = "linux")]
    imp::send(quince_phone::Command::ConfirmPair);
}

#[tauri::command]
pub fn phone_cancel_pair() {
    #[cfg(target_os = "linux")]
    imp::send(quince_phone::Command::CancelPair);
}
