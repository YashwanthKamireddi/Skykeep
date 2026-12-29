//! Connections in the app: the broker (crates/quince-connect) run in this process on the
//! library every window uses, its private channel served for as long as Skykeep runs, and the
//! commands the Settings › Connections screen calls. Those commands are the only way the
//! policy changes — no connected program can reach them — and `skykeep mcp`, the AI app's
//! side, is started from here too (`mcp`).
//!
//! What the screen hears, as events:
//! - [`APPROVAL`]: a change waiting for the person (the card), and [`SETTLED`] once it is not;
//! - [`USING`]: a connection used a service just now, for "Claude is using Notes";
//! - [`CHANGED`]: anything in the list or the activity changed: read again.

use crate::state::{Data, UiResult};
use quince_connect::broker::{self, ApprovalView, Broker, Host};
use quince_connect::channel::{Endpoint, Listener};
use quince_core::connections::{Activity, Client, Kind, Level, Options, Paused};
use quince_sync::library_lock::LibraryLock;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager};

/// A change waiting for the person: the card's contents ([`ApprovalView`]).
pub const APPROVAL: &str = "quince://connections-approval";
/// A change no longer waiting: `{ "id": … }`.
pub const SETTLED: &str = "quince://connections-settled";
/// A connection used a service: `{ "clientId", "name", "service", "at" }`. The line goes after
/// 30 seconds without another.
pub const USING: &str = "quince://connections-using";
/// The connections or their activity changed.
pub const CHANGED: &str = "quince://connections-changed";
/// A notification's Review, or a click on it: open Connections, on this change.
pub const REVIEW: &str = "quince://connections-review";

/// What `skykeep mcp` passes to start Skykeep when it isn't running: in the background, and,
/// handed to a Skykeep already running, nothing at all (intake.rs).
pub const WAKE: &str = "--connections";

/// How often the broker tidies (activity past 30 days, approvals past their time, connections
/// unused for three months).
const TIDY_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);

const DAV_USERNAME: &str = "skykeep";

static BROKER: OnceLock<Arc<Broker<AppHost>>> = OnceLock::new();

struct DavState {
    server: Option<quince_connect::dav_server::DavServer>,
    configured_port: u16,
    last_error: Option<String>,
}

static DAV: Mutex<DavState> = Mutex::new(DavState {
    server: None,
    configured_port: broker::DEFAULT_DAV_PORT,
    last_error: None,
});

/// Serializes CalDAV bind/shutdown transitions so startup, account claim, and port changes
/// cannot race each other into a spurious "port in use" error.
static DAV_LIFECYCLE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn dav_url(port: u16) -> String {
    format!(
        "http://127.0.0.1:{port}{}",
        quince_connect::dav_proto::DAV_ROOT
    )
}

fn read_dav_port(l: &quince_core::Library) -> u16 {
    l.state(broker::DAV_PORT_STATE_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|&p| p >= 1024)
        .unwrap_or(broker::DEFAULT_DAV_PORT)
}

fn dav_bind_error(port: u16, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::AddrInUse {
        format!("Port {port} is already in use by another program. Choose another port.")
    } else {
        format!("Could not listen on port {port}: {e}")
    }
}

async fn stop_dav_server() {
    let _lifecycle = DAV_LIFECYCLE.lock().await;
    let old = {
        let mut state = lock(&DAV);
        state.last_error = None;
        state.server.take()
    };
    if let Some(server) = old {
        server.shutdown().await;
    }
}

/// Bind the loopback CalDAV server iff at least one live `Kind::Dav` connection exists; stop it
/// otherwise. Safe to call on startup, add, remove, account switch, and port change.
async fn sync_dav_server(app: &AppHandle) -> DavStatus {
    let _lifecycle = DAV_LIFECYCLE.lock().await;
    let (port, has_live_dav) = library(app)
        .read(|l| {
            let port = read_dav_port(l);
            let live = l
                .connections()?
                .into_iter()
                .any(|c| c.kind == Kind::Dav && c.removed_at.is_none());
            Ok((port, live))
        })
        .await
        .unwrap_or((broker::DEFAULT_DAV_PORT, false));

    if !has_live_dav {
        let old = {
            let mut state = lock(&DAV);
            state.configured_port = port;
            state.last_error = None;
            state.server.take()
        };
        if let Some(old) = old {
            old.shutdown().await;
        }
        return DavStatus {
            port,
            running: false,
            url: dav_url(port),
            error: None,
        };
    }

    let old = {
        let mut state = lock(&DAV);
        state.configured_port = port;
        if state.server.as_ref().is_some_and(|s| s.port() == port) {
            state.last_error = None;
            return DavStatus {
                port,
                running: true,
                url: dav_url(port),
                error: None,
            };
        }
        state.server.take()
    };
    if let Some(old) = old {
        old.shutdown().await;
    }

    let Some(b) = BROKER.get() else {
        let error = "Connections aren't running yet. Try again in a moment.".to_string();
        lock(&DAV).last_error = Some(error.clone());
        return DavStatus {
            port,
            running: false,
            url: dav_url(port),
            error: Some(error),
        };
    };

    match quince_connect::dav_server::DavServer::bind(Arc::clone(b), port) {
        Ok(server) => {
            let replaced = {
                let mut state = lock(&DAV);
                state.configured_port = port;
                state.last_error = None;
                state.server.replace(server)
            };
            if let Some(replaced) = replaced {
                replaced.shutdown().await;
            }
            DavStatus {
                port,
                running: true,
                url: dav_url(port),
                error: None,
            }
        }
        Err(e) => {
            let error = dav_bind_error(port, &e);
            quiet!("connections: CalDAV server could not listen on port {port}: {e}");
            lock(&DAV).last_error = Some(error.clone());
            DavStatus {
                port,
                running: false,
                url: dav_url(port),
                error: Some(error),
            }
        }
    }
}

/// The broker's view of the app.
pub struct AppHost {
    app: AppHandle,
    /// Each waiting change's notification, to take back once it is answered.
    shown: Mutex<HashMap<i64, (u32, String)>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The services the windows are told of by name (`refresh::status_changed` takes them so).
fn shown_service(service: &str) -> Option<&'static str> {
    match service {
        "notes" => Some("notes"),
        "reminders" => Some("reminders"),
        "calendar" => Some("calendar"),
        "contacts" => Some("contacts"),
        _ => None,
    }
}

impl Host for AppHost {
    fn library(&self) -> &LibraryLock {
        &self.app.state::<Data>().inner().0
    }

    fn changed(&self, services: &[&str]) {
        crate::outbox::kick();
        if services.contains(&"reminders") {
            crate::alerts::changed();
        }
        let shown: Vec<&'static str> = services.iter().filter_map(|s| shown_service(s)).collect();
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            let report = crate::refresh::status_changed(&app.state::<Data>().0, &shown).await;
            app.emit(crate::state::SYNCED, &report).ok();
            app.emit(crate::outbox::CHANGED, ()).ok();
        });
    }

    fn new_event_id(&self, calendar: &str) -> String {
        if quince_core::dav::is_dav(calendar) {
            crate::dav::new_event_guid(calendar)
        } else {
            uuid::Uuid::new_v4().to_string().to_uppercase()
        }
    }

    fn file_here(&self, item: &quince_core::drive::DriveItem) -> Option<bool> {
        crate::mount::file_here(item)
    }

    fn file(&self, item: &quince_core::drive::DriveItem, most: u64) -> broker::FileBytes {
        Box::pin(crate::mount::file_bytes(
            self.app.clone(),
            item.clone(),
            most,
        ))
    }

    fn asked(&self, approval: &ApprovalView) {
        self.app.emit(APPROVAL, approval).ok();
        self.app.emit(CHANGED, ()).ok();
        let service = match approval.service.as_str() {
            "notes" => crate::words::NOTES.get(),
            "reminders" => crate::words::REMINDERS.get(),
            "calendar" => crate::words::CALENDAR.get(),
            "contacts" => crate::words::CONTACTS.get(),
            _ => "Skykeep",
        };
        let title = crate::words::ASKS_TO_CHANGE
            .get()
            .replace("{name}", &approval.client_name)
            .replace("{service}", service);
        let body = approval
            .items
            .iter()
            .take(5)
            .map(|i| i.title.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        // One add or change: Allow and Deny. A delete or a bulk change: only Review, so
        // nothing irreversible is one click from a notification.
        let actions: Vec<(&'static str, &'static str)> = approval
            .notification_actions
            .iter()
            .map(|a| match *a {
                "allow" => ("allow", crate::words::ALLOW.get()),
                "deny" => ("deny", crate::words::DENY.get()),
                _ => ("review", crate::words::REVIEW.get()),
            })
            .collect();
        let (app, id) = (self.app.clone(), approval.id);
        let shown =
            crate::alerts::ask(
                &self.app,
                &title,
                &body,
                &actions,
                move |action| match action {
                    "allow" | "deny" => {
                        let allow = action == "allow";
                        tauri::async_runtime::spawn(async move {
                            if let Some(b) = BROKER.get() {
                                let _ = b.decide(id, allow, false).await;
                            }
                        });
                    }
                    _ => {
                        crate::apps::open_skykeep(&app);
                        app.emit(REVIEW, serde_json::json!({ "id": id })).ok();
                    }
                },
            );
        if let Some(shown) = shown {
            lock(&self.shown).insert(approval.id, shown);
        }
    }

    fn settled(&self, approval: i64) {
        if let Some(shown) = lock(&self.shown).remove(&approval) {
            crate::alerts::take_back(&shown);
        }
        self.app
            .emit(SETTLED, serde_json::json!({ "id": approval }))
            .ok();
        self.app.emit(CHANGED, ()).ok();
    }

    fn using(&self, client: &Client, service: &str) {
        self.app
            .emit(
                USING,
                serde_json::json!({
                    "clientId": client.id,
                    "name": client.name,
                    "service": service,
                    "at": jiff::Timestamp::now().as_second(),
                }),
            )
            .ok();
    }

    fn activity(&self) {
        self.app.emit(CHANGED, ()).ok();
    }

    fn paused(&self, client: &Client) {
        let title = crate::words::CONNECTION_PAUSED
            .get()
            .replace("{name}", &client.name);
        let body = match client.paused_why {
            Some(Paused::Unused) => crate::words::PAUSED_FOR_UNUSED.get().to_string(),
            _ => crate::words::PAUSED_FOR_LIMIT
                .get()
                .replace("{n}", &client.change_limit.to_string()),
        };
        crate::alerts::tell(&self.app, crate::alerts::Sender::Skykeep, &title, &body);
        self.app.emit(CHANGED, ()).ok();
    }
}

/// Where the channel is, for the app and for `skykeep mcp` alike: the identifier Skykeep is
/// built with, and the library's folder where there is no runtime folder.
fn endpoint(library: Option<&std::path::Path>) -> Option<Endpoint> {
    Endpoint::for_app(&crate::cli::identifier()?, library)
}

/// Where the channel goes, kept until it is opened: it is opened only once a connection
/// exists, so nobody who never connects anything has Skykeep listening for one.
static CHANNEL: Mutex<Option<Endpoint>> = Mutex::new(None);

/// Start the broker, once per run, and the channel if a connection exists. Another Skykeep
/// already serving it (never two at once: single instance) leaves this one quiet.
pub fn serve(app: &AppHandle, library_dir: &std::path::Path) {
    let broker = Broker::new(AppHost {
        app: app.clone(),
        shown: Mutex::new(HashMap::new()),
    });
    if BROKER.set(Arc::clone(&broker)).is_err() {
        return;
    }
    match endpoint(Some(library_dir)) {
        Some(endpoint) => *lock(&CHANNEL) = Some(endpoint),
        None => quiet!("connections: no place for the channel here"),
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // What waited for an answer when the last run ended went with it.
        let any = {
            let mut l = broker.host().library().lock().await;
            let _ = l.approvals_expire_all(jiff::Timestamp::now().as_second());
            l.connections_any().unwrap_or(false)
        };
        if any {
            listen();
        }
        sync_dav_server(&app).await;
        drop(app);
        loop {
            broker.tidy().await;
            tokio::time::sleep(TIDY_EVERY).await;
        }
    });
}

/// Open the channel, if it isn't open yet: a connection now exists.
fn listen() {
    let Some(endpoint) = lock(&CHANNEL).take() else {
        return;
    };
    let Some(broker) = BROKER.get() else {
        return;
    };
    let broker = Arc::clone(broker);
    tauri::async_runtime::spawn(async move {
        match Listener::bind(&endpoint).await {
            Ok(listener) => broker.serve(listener).await,
            Err(e) => quiet!("connections: the channel could not be opened: {e}"),
        }
    });
}

/// Signing out: whatever waits for the person is denied, and every connection forgotten, so
/// no program keeps a way in — whether or not the account's copy stays on this computer.
pub async fn signed_out(app: &AppHandle) {
    stop_dav_server().await;
    if let Some(b) = BROKER.get() {
        b.deny_all_waiting().await;
    }
    let _ = library(app).lock().await.connections_forget_all();
    app.emit(CHANGED, ()).ok();
}

/// The library is about to be set aside for another account's: whatever waits is denied, and the
/// local CalDAV listener stops so the previous account's door does not stay open.
pub async fn account_changing() {
    stop_dav_server().await;
    if let Some(b) = BROKER.get() {
        b.deny_all_waiting().await;
    }
}

/// Another account's library is now in place: bring the local CalDAV listener in line with it.
pub async fn account_changed(app: &AppHandle) {
    if BROKER.get().is_none() {
        return;
    }
    let _ = sync_dav_server(app).await;
    app.emit(CHANGED, ()).ok();
}

/// `skykeep mcp`: the stdio MCP server, until the AI app closes it. Answers the exit code.
pub fn mcp() -> i32 {
    let launch = program().map(|program| quince_connect::mcp::Launch {
        program,
        args: vec!["--background".into(), WAKE.into()],
    });
    quince_connect::mcp::run(quince_connect::mcp::Config {
        endpoint: endpoint(crate::cli::library_dir().as_deref()),
        key: std::env::var(quince_connect::mcp::KEY_VARIABLE).ok(),
        launch,
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

/// Started by `skykeep mcp` (`--connections`): handed to a Skykeep already running, nothing to
/// do; as this launch, the session taken up so what the AI app adds reaches iCloud with no
/// window open.
pub fn woken(app: &AppHandle, args: &[String], this_launch: bool) -> bool {
    if !args.iter().any(|a| a == WAKE) {
        return false;
    }
    // Asked for by `skykeep mcp`: a connection exists, so the channel opens if it hasn't.
    listen();
    if this_launch {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let auth = app.state::<crate::state::Auth>();
            if let Err(e) = crate::commands::auth::auth_resume(app.clone(), auth).await {
                quiet!("the session could not be taken up for a connection: {e}");
            }
        });
    }
    true
}

fn broker() -> UiResult<&'static Arc<Broker<AppHost>>> {
    BROKER
        .get()
        .ok_or_else(|| "Connections aren't running yet. Try again in a moment.".to_string())
}

fn library(app: &AppHandle) -> &LibraryLock {
    &app.state::<Data>().inner().0
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

// --- What the Connections screen asks.

/// One connection as the screen shows it: what it is, each service's level, and what each
/// level lets it do verb by verb (the same function the broker decides with).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionView {
    #[serde(flatten)]
    client: Client,
    /// service → verb → allow | ask | deny.
    can: HashMap<&'static str, HashMap<&'static str, quince_connect::policy::Decision>>,
}

fn view(client: Client) -> ConnectionView {
    use quince_connect::policy::{decide_for_kind, Verb};
    let can = quince_core::connections::SERVICES
        .iter()
        .map(|s| {
            let level = client.level(s);
            let verbs = Verb::ALL
                .iter()
                .map(|v| {
                    (
                        v.as_str(),
                        decide_for_kind(client.kind, level, *v, client.ask_changes),
                    )
                })
                .collect();
            (*s, verbs)
        })
        .collect();
    ConnectionView { client, can }
}

/// Every connection, removed ones too (marked), oldest first.
#[tauri::command]
pub async fn connections_list(app: AppHandle) -> UiResult<Vec<ConnectionView>> {
    let clients = library(&app)
        .read(quince_core::Library::connections)
        .await
        .map_err(|e| e.to_string())?;
    Ok(clients.into_iter().map(view).collect())
}

/// A new connection's setup, shown once: the key is in it and is kept nowhere but its hash.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Added {
    connection: ConnectionView,
    setup: Option<Setup>,
    dav: Option<DavSetup>,
}

/// What a CalDAV app is given to connect on this computer, shown once: the password is in it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DavSetup {
    url: String,
    username: &'static str,
    password: String,
    port: u16,
    error: Option<String>,
}

/// Status of the loopback-only CalDAV server.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DavStatus {
    port: u16,
    running: bool,
    url: String,
    error: Option<String>,
}

/// What the person copies into the AI app. Skykeep never writes another app's files.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    command: String,
    args: Vec<String>,
    /// The environment variable and the key, once.
    env: HashMap<&'static str, String>,
    /// `claude_desktop_config.json`, `~/.cursor/mcp.json`, `~/.lmstudio/mcp.json`: one shape.
    json: String,
    /// For Claude Code: one command line.
    claude_code: String,
    /// For OpenAI's Codex (its CLI, and the ChatGPT desktop app that reads the same settings):
    /// one command line (codex-rs/cli/src/mcp_cmd.rs: `--env KEY=VALUE`, the command after `--`).
    codex: String,
    /// For Google's Gemini CLI: one command line (`gemini mcp add -e KEY=VALUE name command args`,
    /// its docs/tools/mcp-server.md), added to the user's settings.
    gemini: String,
    /// For VS Code: its own shape, `servers` rather than `mcpServers`, for the profile's
    /// `mcp.json` that "MCP: Open User Configuration" opens.
    vscode: String,
}

/// The command an AI app runs for `skykeep mcp`, as this copy of Skykeep was installed.
fn command() -> (String, Vec<String>) {
    let mcp = || vec!["mcp".to_string()];
    if let Ok(id) = std::env::var("FLATPAK_ID") {
        return ("flatpak".into(), vec!["run".into(), id, "mcp".into()]);
    }
    if let Ok(name) = std::env::var("SNAP_NAME") {
        return (format!("/snap/bin/{name}"), mcp());
    }
    if let Ok(image) = std::env::var("APPIMAGE") {
        return (image, mcp());
    }
    let exe = program()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "skykeep".into());
    (exe, mcp())
}

/// This copy of Skykeep as another program can start it. From the Microsoft Store, the
/// package's own folder can't be started from outside the package: its App Execution Alias
/// (`skykeep.exe` in the user's WindowsApps folder, packaging/windows/msix) can.
fn program() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    if crate::package::packaged() {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return Some(
                std::path::PathBuf::from(local)
                    .join("Microsoft")
                    .join("WindowsApps")
                    .join("skykeep.exe"),
            );
        }
    }
    std::env::current_exe().ok()
}

fn setup(key: &str) -> Setup {
    let (command, args) = command();
    let env = HashMap::from([(quince_connect::mcp::KEY_VARIABLE, key.to_string())]);
    let json = serde_json::to_string_pretty(&serde_json::json!({
        "mcpServers": { "skykeep": { "command": command, "args": args, "env": env } }
    }))
    .unwrap_or_default();
    let quote = |s: &str| {
        if s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=".contains(c))
        {
            s.to_string()
        } else {
            format!("'{}'", s.replace('\'', r"'\''"))
        }
    };
    // Claude Code's user scope: added once, the server is there in every folder the person
    // opens, not only the one the line was typed in. The name comes first: `--env` takes every
    // word after it up to the next option, and a name after it is refused as a variable
    // (Claude Code 2.1: "Invalid environment variable format: skykeep").
    let claude_code = format!(
        "claude mcp add skykeep --transport stdio --scope user --env {}={} -- {} {}",
        quince_connect::mcp::KEY_VARIABLE,
        quote(key),
        quote(&command),
        args.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
    );
    let tail = || {
        std::iter::once(quote(&command))
            .chain(args.iter().map(|a| quote(a)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let codex = format!(
        "codex mcp add skykeep --env {}={} -- {}",
        quince_connect::mcp::KEY_VARIABLE,
        quote(key),
        tail()
    );
    let gemini = format!(
        "gemini mcp add --scope user -e {}={} skykeep {}",
        quince_connect::mcp::KEY_VARIABLE,
        quote(key),
        tail()
    );
    let vscode = serde_json::to_string_pretty(&serde_json::json!({
        "servers": { "skykeep": { "type": "stdio", "command": command, "args": args, "env": env } }
    }))
    .unwrap_or_default();
    Setup {
        command,
        args,
        env,
        json,
        claude_code,
        codex,
        gemini,
        vscode,
    }
}

/// Add a connection named `name` (the person's own name for it, never one the program
/// claims). Starts with every service Off. Supports AI apps (`"mcp"`) and local CalDAV apps
/// (`"dav"`, Reminders only).
#[tauri::command]
pub async fn connections_add(app: AppHandle, name: String, kind: String) -> UiResult<Added> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("A connection needs a name of 1 to 60 characters.".into());
    }
    let kind = match kind.as_str() {
        "mcp" => Kind::Mcp,
        "dav" => Kind::Dav,
        _ => return Err("Only AI apps and CalDAV apps can be connected so far.".into()),
    };
    let (id, key) = broker::new_key();
    let client = {
        let mut l = library(&app).lock().await;
        l.connection_add(&id, name, kind, &broker::key_hash(&key), now())
            .map_err(|e| e.to_string())?;
        if kind == Kind::Dav {
            l.connection_set_options(
                &id,
                &Options {
                    ask_changes: Some(false),
                    ask_after_others: Some(false),
                    change_limit: None,
                    pause_unused: None,
                },
            )
            .map_err(|e| e.to_string())?;
        }
        l.connection(&id)
            .map_err(|e| e.to_string())?
            .ok_or("The connection could not be read back.")?
    };
    if kind == Kind::Dav {
        let status = sync_dav_server(&app).await;
        app.emit(CHANGED, ()).ok();
        return Ok(Added {
            connection: view(client),
            setup: None,
            dav: Some(DavSetup {
                url: status.url,
                username: DAV_USERNAME,
                password: key,
                port: status.port,
                error: status.error,
            }),
        });
    }
    listen();
    app.emit(CHANGED, ()).ok();
    Ok(Added {
        connection: view(client),
        setup: Some(setup(&key)),
        dav: None,
    })
}

/// Change a connection, as the screen's controls do.
async fn change(
    app: &AppHandle,
    id: &str,
    change: impl FnOnce(&mut quince_core::Library) -> quince_core::Result<()>,
) -> UiResult<ConnectionView> {
    let client = {
        let mut l = library(app).lock().await;
        let live = l
            .connection(id)
            .map_err(|e| e.to_string())?
            .is_some_and(|c| c.removed_at.is_none());
        if !live {
            return Err("That connection was removed.".into());
        }
        change(&mut l).map_err(|e| e.to_string())?;
        l.connection(id)
            .map_err(|e| e.to_string())?
            .ok_or("The connection could not be read back.")?
    };
    // Whatever it waited on was asked under what it was allowed before: denied, and adds
    // allowed for a while taken back. It asks again under what it is allowed now.
    if let Some(b) = BROKER.get() {
        b.forget_allowed(id);
        b.deny_waiting_for(id).await;
    }
    app.emit(CHANGED, ()).ok();
    Ok(view(client))
}

#[tauri::command]
pub async fn connections_rename(
    app: AppHandle,
    id: String,
    name: String,
) -> UiResult<ConnectionView> {
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("A connection needs a name of 1 to 60 characters.".into());
    }
    change(&app, &id, |l| l.connection_rename(&id, &name).map(|_| ())).await
}

/// A service's level: `off`, `read`, `add` or `full`.
#[tauri::command]
pub async fn connections_set_level(
    app: AppHandle,
    id: String,
    service: String,
    level: String,
) -> UiResult<ConnectionView> {
    let level = Level::parse(&level).ok_or("A level is off, read, add or full.")?;
    let target = id.clone();
    let is_dav = library(&app)
        .read(move |l| l.connection(&target))
        .await
        .map_err(|e| e.to_string())?
        .is_some_and(|c| c.kind == Kind::Dav);
    if is_dav {
        if service != "reminders" {
            return Err("CalDAV connections only access Reminders.".into());
        }
        if !matches!(level, Level::Off | Level::Read) {
            return Err("CalDAV connections are read-only for now.".into());
        }
    }
    change(&app, &id, |l| l.connection_set_level(&id, &service, level)).await
}

/// Ask First and Limits. `Kind::Dav` connections never block on approval cards.
#[tauri::command]
pub async fn connections_set_options(
    app: AppHandle,
    id: String,
    mut options: Options,
) -> UiResult<ConnectionView> {
    change(&app, &id, |l| {
        if l.connection(&id)?.is_some_and(|c| c.kind == Kind::Dav) {
            options.ask_changes = Some(false);
            options.ask_after_others = Some(false);
        }
        l.connection_set_options(&id, &options)
    })
    .await
}

#[tauri::command]
pub async fn connections_pause(app: AppHandle, id: String) -> UiResult<ConnectionView> {
    change(&app, &id, |l| {
        l.connection_pause(&id, Paused::You, now()).map(|_| ())
    })
    .await
}

#[tauri::command]
pub async fn connections_resume(app: AppHandle, id: String) -> UiResult<ConnectionView> {
    let resumed = change(&app, &id, |l| l.connection_resume(&id, now()).map(|_| ())).await?;
    if let Some(b) = BROKER.get() {
        b.resumed(&id);
    }
    Ok(resumed)
}

/// Removed: its key stops working at once; what it already did stays, and can still be undone
/// from Activity for 30 days.
#[tauri::command]
pub async fn connections_remove(app: AppHandle, id: String) -> UiResult<()> {
    // Its changes waiting for the person: denied first, so the AI app hears no at once rather
    // than when the wait runs out, and their cards come down.
    if let Some(b) = BROKER.get() {
        b.forget_allowed(&id);
        b.deny_waiting_for(&id).await;
    }
    library(&app)
        .lock()
        .await
        .connection_remove(&id, now())
        .map_err(|e| e.to_string())?;
    sync_dav_server(&app).await;
    app.emit(CHANGED, ()).ok();
    Ok(())
}

/// Current state of the loopback-only CalDAV server.
#[tauri::command]
pub async fn connections_dav_status(app: AppHandle) -> UiResult<DavStatus> {
    let port = library(&app)
        .read(|l| Ok(read_dav_port(l)))
        .await
        .map_err(|e| e.to_string())?;
    let mut state = lock(&DAV);
    state.configured_port = port;
    let active_port = state.server.as_ref().map_or(port, |s| s.port());
    let running = state.server.as_ref().is_some_and(|s| s.port() == port);
    Ok(DavStatus {
        port: active_port,
        running,
        url: dav_url(active_port),
        error: state.last_error.clone(),
    })
}

/// Change the loopback CalDAV server port, persist it per computer (`settings.dav_port`), and
/// rebind immediately when a live `Kind::Dav` connection exists.
#[tauri::command]
pub async fn connections_dav_set_port(app: AppHandle, port: u16) -> UiResult<DavStatus> {
    if port < 1024 {
        return Err("Choose a port between 1024 and 65535.".into());
    }
    let _lifecycle = DAV_LIFECYCLE.lock().await;
    let has_live_dav = library(&app)
        .read(|l| {
            Ok(l.connections()?
                .into_iter()
                .any(|c| c.kind == Kind::Dav && c.removed_at.is_none()))
        })
        .await
        .map_err(|e| e.to_string())?;
    let running = if has_live_dav {
        let already = lock(&DAV).server.as_ref().is_some_and(|s| s.port() == port);
        if !already {
            let b = broker()?;
            let new_server = match quince_connect::dav_server::DavServer::bind(Arc::clone(b), port)
            {
                Ok(server) => server,
                Err(e) => return Err(dav_bind_error(port, &e)),
            };
            let old = {
                let mut state = lock(&DAV);
                state.configured_port = port;
                state.last_error = None;
                state.server.replace(new_server)
            };
            if let Some(old) = old {
                old.shutdown().await;
            }
        }
        true
    } else {
        let mut state = lock(&DAV);
        state.configured_port = port;
        state.last_error = None;
        false
    };
    library(&app)
        .lock()
        .await
        .set_state(broker::DAV_PORT_STATE_KEY, &port.to_string())
        .map_err(|e| e.to_string())?;
    app.emit(CHANGED, ()).ok();
    Ok(DavStatus {
        port,
        running,
        url: dav_url(port),
        error: None,
    })
}

/// The changes waiting for the person, as cards.
#[tauri::command]
pub async fn connections_approvals() -> UiResult<Vec<ApprovalView>> {
    broker()?.approvals().await.map_err(|e| e.message)
}

/// The person's answer to a waiting change. `for_a_while`: allow adds into the same place for
/// the next 30 minutes (offered for adds only, unticked; ignored otherwise).
#[tauri::command]
pub async fn connections_decide(id: i64, allow: bool, for_a_while: Option<bool>) -> UiResult<()> {
    broker()?
        .decide(id, allow, for_a_while.unwrap_or(false))
        .await
        .map_err(|e| e.message)
}

/// One line of Activity, as the screen shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityView {
    #[serde(flatten)]
    line: Activity,
    client_name: String,
    client_removed: bool,
    /// Waiting to sync, synced, refused or undone; `null` for a read or a request turned down.
    state: Option<&'static str>,
    can_undo: bool,
    /// The line in parts (quince-connect words.rs), for the screen to say in its reader's
    /// language; `null` for a line kept before Activity had parts, which shows its sentence.
    words: Option<serde_json::Value>,
}

/// Activity, newest first: one connection's, or everyone's. `before` pages back.
#[tauri::command]
pub async fn connections_activity(
    app: AppHandle,
    client: Option<String>,
    before: Option<i64>,
    limit: Option<u32>,
) -> UiResult<Vec<ActivityView>> {
    let limit = limit.unwrap_or(50).clamp(1, 500) as usize;
    let (lines, clients) = library(&app)
        .read(|l| {
            Ok((
                l.activities(client.as_deref(), before, limit)?,
                l.connections()?,
            ))
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(lines
        .into_iter()
        .map(|line| {
            let who = clients.iter().find(|c| c.id == line.client_id);
            let state = line.state();
            ActivityView {
                client_name: who.map_or_else(String::new, |c| c.name.clone()),
                client_removed: who.is_none_or(|c| c.removed_at.is_some()),
                can_undo: matches!(state, Some("waiting" | "synced"))
                    && line.changes.iter().any(quince_connect::writes::undoable),
                state,
                words: line
                    .words
                    .as_deref()
                    .and_then(|w| serde_json::from_str(w).ok()),
                line,
            }
        })
        .collect())
}

/// Undo a line of Activity. Answers what was done, in words.
#[tauri::command]
pub async fn connections_undo(activity: i64) -> UiResult<String> {
    broker()?.undo(activity).await.map_err(|e| e.message)
}

/// Clear Activity: every line but writes still waiting to sync.
#[tauri::command]
pub async fn connections_clear_activity(app: AppHandle) -> UiResult<()> {
    library(&app)
        .lock()
        .await
        .activity_clear()
        .map_err(|e| e.to_string())?;
    app.emit(CHANGED, ()).ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The setup an AI app is given runs `skykeep mcp` with the key in its environment, in
    /// each app's own shape, and quotes what a shell would split. Claude Code's line adds the
    /// server for every folder, its name before `--env`, which would take it for a variable.
    #[test]
    fn the_setup_names_the_command_and_the_key() {
        let s = setup("skc1_abc_0123456789abcdef0123456789abcdef");
        let json: serde_json::Value = serde_json::from_str(&s.json).unwrap();
        let server = &json["mcpServers"]["skykeep"];
        assert_eq!(server["args"].as_array().unwrap().last().unwrap(), "mcp");
        assert_eq!(
            server["env"]["SKYKEEP_CONNECTION"],
            "skc1_abc_0123456789abcdef0123456789abcdef"
        );
        assert!(s.claude_code.starts_with(
            "claude mcp add skykeep --transport stdio --scope user --env SKYKEEP_CONNECTION=skc1_abc_"
        ));
        assert!(s
            .claude_code
            .contains("--env SKYKEEP_CONNECTION=skc1_abc_0123456789abcdef0123456789abcdef -- "));
        assert!(s.claude_code.ends_with(" mcp"));
    }
}
