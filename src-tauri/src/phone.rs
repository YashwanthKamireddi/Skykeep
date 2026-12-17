//! The iPhone on this computer (crates/quince-phone): its notifications shown as this desktop's
//! own, as a Mac shows an iPhone's — with the iPhone's own buttons (Answer, Decline, Clear), a
//! Copy button for a one-time code that also clears it on the iPhone, and taken away here when
//! they go from the iPhone. Nothing is installed on the iPhone. Off until the person turns it on
//! (Settings), kept on across restarts.
//!
//! Linux first (BlueZ, proven on a real iPhone on 16 Dec 2026); elsewhere the commands answer
//! that it isn't here yet.

use crate::Data;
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
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{PhoneView, ENABLED};
    use crate::{notices, words, Data};
    use quince_phone::linux::{Command, Event, Status};
    use quince_phone::{Action, Notification, Update};
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    use tauri::{AppHandle, Emitter, Manager};
    use tokio::sync::mpsc;

    struct Running {
        app: AppHandle,
        commands: mpsc::UnboundedSender<Command>,
        view: PhoneView,
        /// The desktop notification each iPhone notification is shown as: its id and the
        /// server that gave it.
        shown: HashMap<u64, (u32, String)>,
    }

    fn running() -> &'static Mutex<Option<Running>> {
        static R: OnceLock<Mutex<Option<Running>>> = OnceLock::new();
        R.get_or_init(|| Mutex::new(None))
    }

    pub fn view() -> PhoneView {
        let r = running().lock().unwrap_or_else(|e| e.into_inner());
        let mut v = r.as_ref().map_or_else(
            || PhoneView {
                supported: true,
                ..PhoneView::default()
            },
            |r| r.view.clone(),
        );
        v.snap = std::env::var_os("SNAP_NAME").is_some();
        v
    }

    fn tell(app: &AppHandle) {
        let _ = app.emit("quince://phone", view());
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
                app: app.clone(),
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
        tauri::async_runtime::spawn(quince_phone::linux::run(crx, etx));
        let events_app = app.clone();
        tauri::async_runtime::spawn(async move {
            while let Some(e) = erx.recv().await {
                if let Event::Update(Update::Posted(n) | Update::Changed(n)) = &e {
                    if alerted_here(&events_app, &n.app_id).await {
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
            for (id, server) in r.shown.values() {
                notices::close(*id, server);
            }
        }
        tell(app);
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
                Event::Update(Update::Removed { key }) => {
                    if let Some((id, server)) = r.shown.remove(key) {
                        notices::close(id, &server);
                    }
                    changed = false;
                }
                Event::Update(_) => changed = false,
            }
        }
        match e {
            Event::Update(Update::Posted(n)) => show(&n),
            Event::Update(Update::Changed(n)) => {
                let old = running()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_mut()
                    .and_then(|r| r.shown.remove(&n.key));
                if let Some((id, server)) = old {
                    notices::close(id, &server);
                }
                show(&n);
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

    /// One iPhone notification shown as this desktop's own: from its app, its title and words,
    /// the iPhone's own buttons, and Copy for a one-time code.
    fn show(n: &Notification) {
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
        let copy_label = code
            .as_deref()
            .map(|c| words::COPY_CODE.get().replace("{code}", c));
        let mut actions: Vec<(&str, &str)> = Vec::new();
        if let Some(label) = copy_label.as_deref() {
            actions.push(("copy", label));
        }
        if let Some(label) = n.positive.as_deref() {
            actions.push(("pos", label));
        }
        if let Some(label) = n.negative.as_deref() {
            actions.push(("neg", label));
        }
        let notice = notices::Notice {
            app_name: &app,
            summary: &summary,
            body: &body,
            icon: "phone",
            actions,
            category: n.is_call().then_some("call.incoming"),
            desktop_entry: None,
            sound: if n.silent {
                notices::Sound::PlayedHere
            } else {
                notices::Sound::Default
            },
            // A call stays until it is answered or declined, here or on the iPhone.
            resident: n.is_call(),
        };
        let key = n.key;
        let answer = move |action: &str| match action {
            "pos" => send(Command::Act {
                key,
                action: Action::Positive,
            }),
            "neg" => send(Command::Act {
                key,
                action: Action::Negative,
            }),
            "copy" => {
                if let Some(code) = code {
                    copy(code);
                }
                // Copied: done with on the iPhone too, as a code is once it is used.
                send(Command::Act {
                    key,
                    action: Action::Negative,
                });
            }
            _ => {}
        };
        let Some(id) = notices::show(&notice, answer) else {
            return;
        };
        if let (Some(server), Some(r)) = (
            notices::server(),
            running().lock().unwrap_or_else(|e| e.into_inner()).as_mut(),
        ) {
            r.shown.insert(key, (id, server));
        }
    }

    /// Text on the desktop's clipboard, through GTK on its own thread (Wayland and X11 alike).
    fn copy(text: String) {
        let app = running()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|r| r.app.clone());
        let Some(app) = app else { return };
        let _ = app.run_on_main_thread(move || {
            gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(&text);
        });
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

/// Turned on at start when the person had it on.
pub fn resume(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { imp::resume(&app).await });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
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
    #[cfg(not(target_os = "linux"))]
    let _ = &app;
    let _ = app.emit("quince://phone", phone_view());
    Ok(phone_view())
}

/// Look for an iPhone with its Settings › Bluetooth open, and pair it.
#[tauri::command]
pub fn phone_pair() {
    #[cfg(target_os = "linux")]
    imp::send(quince_phone::linux::Command::Pair);
}

#[tauri::command]
pub fn phone_cancel_pair() {
    #[cfg(target_os = "linux")]
    imp::send(quince_phone::linux::Command::CancelPair);
}
