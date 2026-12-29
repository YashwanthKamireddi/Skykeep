//! The broker: in the running app, the one place a connected program's request is decided,
//! done and recorded.
//!
//! Every request names its connection by the key it was set up with. The broker checks the
//! connection is live (not removed, not paused), what its level for the service allows, and
//! the guards — reads and changes per minute, requests turned down, what it read lately that
//! others may have written — and then either answers, refuses with the next step named, or
//! asks the person in Skykeep and waits up to three minutes for them. Reads come from the
//! library on this computer; writes are made as Skykeep's own windows make them and go to
//! Apple through the one outbox. Everything is written to Activity, kept 30 days on this
//! computer only.
//!
//! A change the person allowed is checked again, under the library's lock, right before it is
//! made: the connection still live and still allowed, and every place it writes into still as
//! it was. Nothing decided minutes earlier is trusted blindly.
//!
//! The app gives the broker its library and is told what to show ([`Host`]); nothing here
//! knows about a window. SQLite work runs on blocking threads, never on the async workers.

use crate::args::Args;
use crate::channel::{Listener, Stream};
use crate::policy::{decide, decide_for_kind, level_for, level_name, Decision, Verb};
use crate::protocol::{self, Answer, Call, Request, Response, ToolError};
use crate::words::{service_name, About, AllowFor, Consequence, Line, Noun, Others, Shared};
use crate::writes::{self, Item, Plan};
use crate::{files, guard, reads, times, tools};
use jiff::tz::TimeZone;
use quince_core::connections::{Client, Kind, Level, NewActivity, NewApproval, NewChange, Paused};
use quince_core::drive::{DriveFound, DriveItem};
use quince_core::reminders::{Reminder, ReminderList};
use quince_core::Library;
use quince_sync::library_lock::LibraryLock;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{AbortHandle, JoinSet};

/// How long a change waits for the person before it counts as denied.
pub const APPROVAL_WAIT: Duration = Duration::from_secs(180);
/// A connection unused this long pauses itself, with one notice: 90 days.
pub const UNUSED_FOR: i64 = 90 * 86_400;
/// Reads allowed a connection in a minute: far past what a chat asks, short of a dump.
pub const READS_PER_MINUTE: usize = 120;
/// Requests turned down (not allowed, refused, asked wrongly) in ten minutes before the
/// connection pauses itself: a program probing for what it may do is stopped.
pub const TURNED_DOWN_LIMIT: usize = 10;
/// How long having read something others may have written counts: half an hour.
pub const TAINT_FOR: i64 = 30 * 60;
/// How long "allow adding here for a while" lasts: half an hour.
pub const ALLOW_FOR: i64 = 30 * 60;
/// The key must arrive this soon after a program connects.
pub const HELLO_WITHIN: Duration = Duration::from_secs(5);
/// A frame, once begun, must arrive whole within this.
pub const FRAME_WITHIN: Duration = Duration::from_secs(10);
/// Programs connected at once, all connections together, and one connection's.
pub const SOCKETS: usize = 32;
pub const SOCKETS_PER_CLIENT: usize = 4;
/// Changes waiting for the person at once, all connections together, and one connection's.
pub const WAITING: usize = 20;
pub const WAITING_PER_CLIENT: usize = 3;
/// Requests one connection may have in flight at once, on one channel.
const IN_FLIGHT: usize = 8;
/// How long a Drive file's contents may take to come before the read gives up.
const FILE_WITHIN: Duration = Duration::from_secs(60);
/// Texts fetched from iCloud and kept in memory for the pages after the first, and how long
/// (seconds): a file not kept on this computer is fetched once, not once a page.
const TEXTS_KEPT: usize = 4;
const TEXT_FOR: i64 = 5 * 60;
/// "Last used" is written at most this often (seconds): a read must not write each time.
const USED_EVERY: i64 = 60;
/// Default loopback port for the local CalDAV server (`Kind::Dav`).
pub const DEFAULT_DAV_PORT: u16 = 5232;
/// `app_state` key storing the configured loopback CalDAV port (matches `settings.%` in core).
pub const DAV_PORT_STATE_KEY: &str = "settings.dav_port";
/// `Retry-After` seconds sent with `503 Service Unavailable` when a DAV client is paused.
pub const DAV_RETRY_AFTER_SECS: u64 = 600;
/// Reads allowed a CalDAV connection in a minute: clients sync every list in parallel on startup.
pub const DAV_READS_PER_MINUTE: usize = 600;

/// Why a CalDAV request could not proceed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DavAuthError {
    Unauthorized,
    Removed,
    Paused { retry_after: u64, message: String },
    Forbidden(String),
    Library,
}

/// A file's bytes on their way, or why they can't be had, in words.
pub type FileBytes =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<u8>, String>> + Send>>;

/// A file's text kept for its next page: which file, which version, and when it was fetched.
struct TextKept {
    id: String,
    etag: String,
    at: i64,
    text: Arc<str>,
}

/// What the broker needs of the app, and tells it.
pub trait Host: Send + Sync + 'static {
    /// The library, shared with the app's windows and its sync.
    fn library(&self) -> &LibraryLock;
    /// Changes were queued (or taken back) in these services: send them, and show them in any
    /// window open on them.
    fn changed(&self, services: &[&str]);
    /// A name for a new event in `calendar`, as Calendar's own form names one.
    fn new_event_id(&self, calendar: &str) -> String {
        let _ = calendar;
        uuid::Uuid::new_v4().to_string().to_uppercase()
    }
    /// Whether a Drive file's contents are all on this computer; `None`: can't tell.
    fn file_here(&self, item: &DriveItem) -> Option<bool> {
        let _ = item;
        None
    }
    /// The first `most` bytes of a Drive file: from this computer when they are here, else
    /// fetched as the app fetches any file.
    fn file(&self, item: &DriveItem, most: u64) -> FileBytes {
        let _ = (item, most);
        Box::pin(async { Err("Files can't be read here.".to_string()) })
    }
    /// A change is waiting for the person: show the card, and a notification.
    fn asked(&self, approval: &ApprovalView);
    /// A change is no longer waiting (answered, timed out, or its request ended).
    fn settled(&self, approval: i64);
    /// `client` is using `service` now, for the "Claude is using Notes" line.
    fn using(&self, client: &Client, service: &str);
    /// Activity has a new line, or a line changed.
    fn activity(&self);
    /// `client` paused itself (a limit, or unused): one notice.
    fn paused(&self, client: &Client);
}

/// A change waiting for the person, as the card and the notification show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalView {
    pub id: i64,
    pub client_id: String,
    pub client_name: String,
    pub service: String,
    pub verb: String,
    /// "Claude wants to add 3 reminders to Groceries", in English (the notification and the AI
    /// app's side); the window says [`Self::action`] in its reader's language.
    pub title: String,
    /// What it wants, in parts (words.rs). `None` only for a change recorded before parts were.
    pub action: Option<crate::words::Action>,
    pub items: Vec<Item>,
    /// Why it asks, when it is more than "this connection asks first": it read something
    /// others may have written, lately.
    pub why: Option<String>,
    /// The same reason in parts: what it read, and whose it may be.
    pub others: Option<Others>,
    /// Where it writes is shared with others, or may be, said plainly: whom it reaches where
    /// the library knows.
    pub shared: Option<String>,
    /// The same in parts: that place's name and whom it reaches, for the window to say it in
    /// its reader's language.
    pub shared_in: Option<Shared>,
    /// Whether it can be taken back, said on the card (a delete, a change to a whole series).
    pub consequence: Option<String>,
    /// The same, as a key the window has words for.
    pub consequence_key: Option<Consequence>,
    pub destructive: bool,
    /// The button Enter presses: Deny for anything destructive.
    pub default_button: &'static str,
    /// "Allow adding to Groceries for the next 30 minutes", unticked, where that can be
    /// offered: adds only, never a change or a delete, and never after reading what others
    /// may have written.
    pub allow_for_a_while: Option<String>,
    /// The same offer in parts: the place, and for how many minutes.
    pub allow_for: Option<AllowFor>,
    /// The notification's buttons: Allow and Deny for one add or change; only Review (open
    /// Skykeep) for a delete, a bulk change, or one whose card says more than a notification
    /// can (a shared place, why it asks, the whole text), so nothing irreversible or unseen is
    /// one click from a notification.
    pub notification_actions: Vec<&'static str>,
    pub created_at: i64,
    pub expires_at: i64,
}

/// One channel a connected program opened: a process of the AI app. Not a chat — Skykeep
/// can't see chats — so nothing is scoped to it but its own requests.
#[derive(Debug)]
pub struct Session {
    pub id: String,
    pub client_id: String,
}

/// The person's answer to a change.
#[derive(Debug, Clone, Copy)]
struct Decided {
    allow: bool,
    for_a_while: bool,
}

/// What the broker keeps in memory of one connection.
#[derive(Default)]
struct ClientState {
    changes: guard::Window,
    reads: guard::Window,
    turned_down: guard::Window,
    /// What it read lately that others may have written (in parts), and when.
    others: Option<(Others, i64)>,
    /// Places it may add to without asking, until when, and how widely each was shared when
    /// the person allowed it: (service, place) → (until, reach). Wider since, it asks again.
    allowed: HashMap<(String, String), (i64, u64)>,
    sockets: usize,
    used_written: i64,
}

/// A change waiting for the person: whose, and who to tell.
struct Waiter {
    client: String,
    tx: oneshot::Sender<Decided>,
}

/// The broker. Shared (`Arc`) between the channel's connections and the app's commands.
pub struct Broker<H: Host> {
    host: H,
    approval_wait: Duration,
    waiting: Mutex<HashMap<i64, Waiter>>,
    state: Mutex<HashMap<String, ClientState>>,
    /// Requests under way by their request ids, so the same one asked twice at once is done
    /// once.
    in_flight: Mutex<HashSet<(String, String)>>,
    sockets: AtomicUsize,
    /// What is recorded of reads (last used, Activity lines), kept until the library is free.
    deferred: Mutex<Vec<Deferred>>,
    flushing: std::sync::atomic::AtomicBool,
    texts: Mutex<Vec<TextKept>>,
}

/// Something to write down once the library is free.
type Deferred = Box<dyn FnOnce(&mut Library) + Send>;

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What a connection's key is: `skc1_<connection id>_<secret>`. The id names the row; the
/// whole key's hash must match the one kept.
#[must_use]
pub fn key_id(key: &str) -> Option<&str> {
    let rest = key.trim().strip_prefix("skc1_")?;
    let (id, secret) = rest.split_once('_')?;
    (!id.is_empty() && secret.len() >= 32).then_some(id)
}

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The hash kept of a key.
#[must_use]
pub fn key_hash(key: &str) -> String {
    sha256(key.trim().as_bytes())
}

/// A new connection's id and key. The key is shown once, in the setup the person copies.
#[must_use]
pub fn new_key() -> (String, String) {
    let id = uuid::Uuid::new_v4().simple().to_string()[..12].to_string();
    let secret = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let key = format!("skc1_{id}_{secret}");
    (id, key)
}

/// What a request id is kept as: the program's id with what it asked, so the same id reused
/// for a different request is that new request, not the old one's answer again.
fn request_key(request_id: &str, tool: &str, arguments: &Value) -> String {
    let mut asked = arguments.clone();
    if let Some(map) = asked.as_object_mut() {
        map.remove("requestId");
    }
    // serde_json's maps are ordered by key, so the same arguments always hash the same.
    let hash = sha256(format!("{tool}\0{asked}").as_bytes());
    format!("{request_id}#{}", &hash[..16])
}

fn removed_error() -> ToolError {
    ToolError::new(
        "removed",
        "This connection was removed in Skykeep.",
        "To use Skykeep again, add it in Skykeep › Settings › Connections and use the new setup it gives.",
    )
}

fn paused_error(client: &Client) -> ToolError {
    let message = match client.paused_why {
        Some(Paused::Limit) => format!(
            "This connection paused itself: more than {} changes, or too many requests turned down, in 10 minutes.",
            client.change_limit
        ),
        Some(Paused::Unused) => "This connection paused itself after 3 months unused.".to_string(),
        _ => "This connection is paused in Skykeep.".to_string(),
    };
    ToolError::new(
        "paused",
        message,
        "Ask the person to check Activity and press Resume in Skykeep › Settings › Connections.",
    )
}

fn denied_error() -> ToolError {
    ToolError::new(
        "denied",
        "The person didn't allow this change in Skykeep (or didn't answer within 3 minutes). Nothing was changed.",
        "Don't try the same change again unless the person asks for it.",
    )
}

fn worker_error() -> ToolError {
    ToolError::new(
        "library",
        "Skykeep couldn't finish this request.",
        "Try again in a moment.",
    )
}

/// Takes a request id back off the in-flight list when its request ends, however it ends.
struct Reserved<'a, H: Host> {
    broker: &'a Broker<H>,
    key: (String, String),
}

impl<H: Host> Drop for Reserved<'_, H> {
    fn drop(&mut self) {
        lock(&self.broker.in_flight).remove(&self.key);
    }
}

/// Changes counted toward a connection's limit before they are made, so requests made at once
/// can't each find room under it: given back unless the change was made.
struct Counted<H: Host> {
    broker: Arc<Broker<H>>,
    client: String,
    at: i64,
    n: usize,
    made: bool,
}

impl<H: Host> Drop for Counted<H> {
    fn drop(&mut self) {
        if !self.made {
            if let Some(s) = lock(&self.broker.state).get_mut(&self.client) {
                s.changes.take(self.at, self.n);
            }
        }
    }
}

/// One program's channel counted, until it closes.
struct Socket<H: Host> {
    broker: Arc<Broker<H>>,
    client: Option<String>,
}

impl<H: Host> Drop for Socket<H> {
    fn drop(&mut self) {
        self.broker.sockets.fetch_sub(1, Ordering::SeqCst);
        if let Some(client) = &self.client {
            if let Some(s) = lock(&self.broker.state).get_mut(client) {
                s.sockets = s.sockets.saturating_sub(1);
            }
        }
    }
}

impl<H: Host> Broker<H> {
    #[must_use]
    pub fn new(host: H) -> Arc<Self> {
        Self::with_wait(host, APPROVAL_WAIT)
    }

    /// A broker whose approvals wait `wait`: tests.
    #[must_use]
    pub fn with_wait(host: H, wait: Duration) -> Arc<Self> {
        Arc::new(Self {
            host,
            approval_wait: wait,
            waiting: Mutex::new(HashMap::new()),
            state: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashSet::new()),
            sockets: AtomicUsize::new(0),
            deferred: Mutex::new(Vec::new()),
            flushing: std::sync::atomic::AtomicBool::new(false),
            texts: Mutex::new(Vec::new()),
        })
    }

    pub fn host(&self) -> &H {
        &self.host
    }

    fn library(&self) -> &LibraryLock {
        self.host.library()
    }

    /// Read the library on a blocking thread (beside a sync pass, where one is under way).
    async fn reading<T: Send + 'static>(
        self: &Arc<Self>,
        read: impl Fn(&Library) -> quince_core::Result<T> + Send + 'static,
    ) -> Result<T, ToolError> {
        let me = Arc::clone(self);
        tokio::task::spawn_blocking(move || me.library().blocking_read(read))
            .await
            .map_err(|_| worker_error())?
            .map_err(|e| reads::library_error(&e))
    }

    /// Change the library on a blocking thread, holding it for the whole of `change`.
    async fn changing<T: Send + 'static>(
        self: &Arc<Self>,
        change: impl FnOnce(&mut Library) -> T + Send + 'static,
    ) -> Result<T, ToolError> {
        let me = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let mut held = me.library().blocking_lock();
            change(&mut held)
        })
        .await
        .map_err(|_| worker_error())
    }

    /// Write `f` to the library now if nothing holds it, else once it is free, without the
    /// request waiting — and without queueing on the lock either: a write waiting there would
    /// make every read after it wait too (reads keep their turn behind changes), and a sync
    /// pass holds the library for seconds. What waits is tried again four times a second.
    fn record(self: &Arc<Self>, f: impl FnOnce(&mut Library) + Send + 'static) {
        lock(&self.deferred).push(Box::new(f));
        self.flush();
    }

    fn flush(self: &Arc<Self>) {
        if self.drain() || self.flushing.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if me.drain() {
                    break;
                }
            }
            me.flushing.store(false, Ordering::SeqCst);
            // Something recorded while this was finishing: written now, or tried again.
            if !lock(&me.deferred).is_empty() {
                me.flush();
            }
        });
    }

    /// Write down what waits, if the library is free now. Whether it was.
    fn drain(&self) -> bool {
        let Ok(mut held) = self.library().try_lock() else {
            return false;
        };
        let waiting = std::mem::take(&mut *lock(&self.deferred));
        for f in waiting {
            f(&mut held);
        }
        true
    }

    // --- Serving the channel.

    /// Take connections on `listener` for as long as the app runs.
    pub async fn serve(self: Arc<Self>, mut listener: Listener) {
        loop {
            match listener.accept().await {
                Ok(stream) => {
                    tokio::spawn(Arc::clone(&self).converse(stream));
                }
                // A failed accept (out of file handles) is waited out, never a busy loop.
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    }

    /// One program's channel: its key first (within [`HELLO_WITHIN`]), then its requests,
    /// each answered by id, any number at once (one may wait minutes for the person while
    /// others go on). When the channel closes — the AI app quit, or its process ended — every
    /// request still under way on it ends with it, and a change it was waiting on stops
    /// waiting: nothing the person allows afterwards is made.
    pub async fn converse(self: Arc<Self>, stream: Stream) {
        let mut socket = Socket {
            broker: Arc::clone(&self),
            client: None,
        };
        let crowded = self.sockets.fetch_add(1, Ordering::SeqCst) >= SOCKETS;
        let (mut rd, mut wr) = tokio::io::split(stream);
        let (tx, mut rx) = mpsc::channel::<Response>(32);
        let writer = tokio::spawn(async move {
            while let Some(r) = rx.recv().await {
                let sent = match protocol::write_frame(&mut wr, &r).await {
                    // Too large for the channel, and nothing of it written: said, so the app
                    // is never left waiting and the channel goes on.
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                        let error = ToolError::new(
                            "too_large",
                            "The answer is too large to send at once.",
                            "Ask for less, with a lower limit or a narrower search.",
                        );
                        let short = Response {
                            answer: Answer::Failed { error },
                            ..r
                        };
                        protocol::write_frame(&mut wr, &short).await
                    }
                    sent => sent,
                };
                if sent.is_err() {
                    break;
                }
            }
        });
        let reply = |id: u64, answer: Answer| Response {
            v: protocol::VERSION,
            id,
            answer,
        };
        let first = tokio::time::timeout(
            HELLO_WITHIN,
            protocol::read_frame_within::<_, Request>(&mut rd, FRAME_WITHIN),
        )
        .await;
        let refuse = |id: u64, error: ToolError| reply(id, Answer::Failed { error });
        let session = match first {
            Ok(Ok(Some(Request {
                v: protocol::VERSION,
                id,
                call: Call::Hello { key },
            }))) => {
                let welcome = if crowded {
                    Err(ToolError::new(
                        "busy",
                        "Too many programs are connected to Skykeep at once.",
                        "Close AI apps you aren't using, then try again.",
                    ))
                } else {
                    self.hello(&key).await
                };
                match welcome.and_then(|(session, name)| {
                    self.claim_socket(&session.client_id)?;
                    Ok((session, name))
                }) {
                    Ok((session, name)) => {
                        socket.client = Some(session.client_id.clone());
                        let _ = tx.send(reply(id, Answer::Welcome { name })).await;
                        session
                    }
                    Err(error) => {
                        let _ = tx.send(refuse(id, error)).await;
                        drop(tx);
                        let _ = writer.await;
                        return;
                    }
                }
            }
            Ok(Ok(Some(Request { v, id, .. }))) => {
                let error = if v == protocol::VERSION {
                    ToolError::new(
                        "protocol",
                        "The first request must say hello.",
                        "Restart the AI app.",
                    )
                } else {
                    ToolError::new(
                        "version",
                        "This copy of `skykeep mcp` and the running Skykeep are different versions.",
                        "Quit and reopen the AI app, so it starts the Skykeep that is installed now.",
                    )
                };
                let _ = tx.send(refuse(id, error)).await;
                drop(tx);
                let _ = writer.await;
                return;
            }
            // Closed, garbled, or silent past the limit: nothing to answer.
            _ => return,
        };
        let session = Arc::new(session);
        let slots = Arc::new(tokio::sync::Semaphore::new(IN_FLIGHT));
        let mut requests: JoinSet<()> = JoinSet::new();
        let mut handles: HashMap<u64, AbortHandle> = HashMap::new();
        while let Ok(Some(request)) =
            protocol::read_frame_within::<_, Request>(&mut rd, FRAME_WITHIN).await
        {
            while requests.try_join_next().is_some() {}
            handles.retain(|_, h| !h.is_finished());
            let Request { id, call, .. } = request;
            let (name, arguments) = match call {
                Call::Cancel { id: gone } => {
                    if let Some(h) = handles.remove(&gone) {
                        h.abort();
                        let error = ToolError::new(
                            "cancelled",
                            "The request was stopped before it finished.",
                            "Call skykeep_status to see whether a change was made.",
                        );
                        let _ = tx.send(refuse(gone, error)).await;
                    }
                    continue;
                }
                Call::Hello { .. } => {
                    let error = ToolError::new(
                        "protocol",
                        "Hello was already said.",
                        "Restart the AI app.",
                    );
                    let _ = tx.send(refuse(id, error)).await;
                    continue;
                }
                Call::Tool { name, arguments } => (name, arguments),
            };
            let Ok(slot) = Arc::clone(&slots).acquire_owned().await else {
                break;
            };
            let (me, session, tx) = (Arc::clone(&self), Arc::clone(&session), tx.clone());
            let handle = requests.spawn(async move {
                let _slot = slot;
                let progress = {
                    let tx = tx.clone();
                    move |message: String| {
                        let _ = tx.try_send(reply(id, Answer::Waiting { message }));
                    }
                };
                let answer = match me.call(&session, &name, &arguments, &progress).await {
                    Ok(value) => Answer::Done { value },
                    Err(error) => Answer::Failed { error },
                };
                let _ = tx.send(reply(id, answer)).await;
            });
            handles.insert(id, handle);
        }
        // The channel closed: every request on it ends now, and with it every change it was
        // waiting on (`Settle`).
        requests.abort_all();
        while requests.join_next().await.is_some() {}
        drop(tx);
        let _ = writer.await;
        drop(socket);
    }

    /// One more channel for `client`, within [`SOCKETS_PER_CLIENT`].
    fn claim_socket(&self, client: &str) -> Result<(), ToolError> {
        let mut state = lock(&self.state);
        let s = state.entry(client.to_string()).or_default();
        if s.sockets >= SOCKETS_PER_CLIENT {
            return Err(ToolError::new(
                "busy",
                "This connection is already open in too many places at once.",
                "Close other windows of this AI app, then try again.",
            ));
        }
        s.sockets += 1;
        Ok(())
    }

    /// Check a key; a new session for it.
    pub async fn hello(self: &Arc<Self>, key: &str) -> Result<(Session, String), ToolError> {
        let Some(id) = key_id(key).map(str::to_string) else {
            return Err(ToolError::new(
                "no_key",
                "This AI app has no Skykeep connection key, or not a whole one.",
                "Add the app in Skykeep › Settings › Connections and paste the setup it gives into this app's settings.",
            ));
        };
        let at = now();
        let hash = key_hash(key);
        let client = self
            .reading(move |l| l.connection(&id))
            .await?
            .filter(|c| crate::dav_proto::same_bytes(c.key_hash.as_bytes(), hash.as_bytes()))
            .filter(|c| c.kind == Kind::Mcp);
        let Some(client) = client else {
            return Err(ToolError::new(
                "unknown_key",
                "Skykeep doesn't know this connection: it was removed, or Skykeep was signed out since.",
                "Add the app again in Skykeep › Settings › Connections and use the new setup it gives.",
            ));
        };
        if client.removed_at.is_some() {
            let id = client.id.clone();
            self.record(move |l| {
                let _ = l.connection_old_key(&id, at);
            });
            self.host.activity();
            return Err(removed_error());
        }
        Ok((
            Session {
                id: uuid::Uuid::new_v4().to_string(),
                client_id: client.id.clone(),
            },
            client.name,
        ))
    }

    // --- One request.

    /// Do one tool call for `session`. `progress` hears, in words, that it waits for the person.
    pub async fn call(
        self: &Arc<Self>,
        session: &Session,
        tool: &str,
        arguments: &Value,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> Result<Value, ToolError> {
        let spec = tools::find(tool).ok_or_else(|| {
            ToolError::new(
                "unknown_tool",
                format!("Skykeep has no tool called {tool}."),
                "List the tools again and use one of those.",
            )
        })?;
        let at = now();
        let id = session.client_id.clone();
        let client = self
            .reading(move |l| l.connection(&id))
            .await?
            .filter(|c| c.kind == Kind::Mcp)
            .ok_or_else(removed_error)?;
        if client.removed_at.is_some() {
            let id = client.id.clone();
            self.record(move |l| {
                let _ = l.connection_old_key(&id, at);
            });
            return Err(removed_error());
        }
        if client.paused_at.is_some() {
            return Err(paused_error(&client));
        }
        self.used(&client.id, at);
        self.host.using(&client, spec.service);
        if spec.name == "skykeep_status" {
            return self.status(&client).await;
        }
        if spec.verb == Verb::Read {
            self.read(&client, spec, arguments, at).await
        } else {
            self.write(session, &client, spec, arguments, at, progress)
                .await
        }
    }

    /// "Last used", written at most once a minute.
    fn used(self: &Arc<Self>, client: &str, at: i64) {
        let due = {
            let mut state = lock(&self.state);
            let s = state.entry(client.to_string()).or_default();
            let due = at - s.used_written >= USED_EVERY;
            if due {
                s.used_written = at;
            }
            due
        };
        if due {
            let id = client.to_string();
            self.record(move |l| {
                let _ = l.connection_used(&id, at);
            });
        }
    }

    fn not_allowed(client: &Client, service: &str, verb: Verb) -> ToolError {
        let level = client.level(service);
        let name = service_name(service);
        match level_for(verb) {
            Some(needed) => ToolError::new(
                "not_allowed",
                format!(
                    "{} can't {} {name}: its access is {} in Skykeep.",
                    client.name,
                    match verb {
                        Verb::Read => "see",
                        Verb::Create => "add to",
                        _ => "change",
                    },
                    level_name(level),
                ),
                format!(
                    "Ask the person to set {name} to {} or higher in Skykeep › Settings › Connections › {}.",
                    level_name(needed),
                    client.name
                ),
            ),
            None => ToolError::new(
                "not_allowed",
                "Sharing, inviting and sending are never allowed through a connection.",
                "Ask the person to do it in Skykeep themselves.",
            ),
        }
    }

    async fn read(
        self: &Arc<Self>,
        client: &Client,
        spec: &'static tools::Spec,
        arguments: &Value,
        at: i64,
    ) -> Result<Value, ToolError> {
        // A read across services looks only in those this connection may read, and is turned
        // down only where there are none.
        let may = |service: &str| {
            decide(client.level(service), Verb::Read, client.ask_changes) == Decision::Allow
        };
        let services: Vec<&'static str> = quince_core::connections::SERVICES
            .into_iter()
            .filter(|s| may(s))
            .collect();
        let across = spec.name == "search";
        if across && services.is_empty() {
            let error = ToolError::new(
                "not_allowed",
                format!("{} can't read anything yet: every service is Off for it in Skykeep.", client.name),
                format!(
                    "Ask the person to choose what it can read in Skykeep › Settings › Connections › {}.",
                    client.name
                ),
            );
            let line = Line::TriedRead {
                service: spec.service.to_string(),
            };
            self.turned_down(client, spec, "denied", &line, &error.message, None, at)
                .await;
            return Err(error);
        }
        if !across && !may(spec.service) {
            let error = Self::not_allowed(client, spec.service, Verb::Read);
            let line = Line::TriedRead {
                service: spec.service.to_string(),
            };
            self.turned_down(client, spec, "denied", &line, &error.message, None, at)
                .await;
            return Err(error);
        }
        {
            let mut state = lock(&self.state);
            let reads = &mut state.entry(client.id.clone()).or_default().reads;
            if reads.count(at, 60) >= READS_PER_MINUTE {
                return Err(ToolError::new(
                    "too_many_reads",
                    format!("More than {READS_PER_MINUTE} reads in a minute."),
                    "Wait a minute, and ask for what is needed in fewer requests.",
                ));
            }
            reads.add(at, 1);
        }
        let zone = TimeZone::system();
        let tool = spec.name;
        let args = arguments.clone();
        let read = if tool == "drive_read" {
            self.drive_read(client, &Args(arguments), at).await?
        } else {
            let me = Arc::clone(self);
            self.reading(move |l| {
                let here = |item: &DriveItem| me.host.file_here(item);
                Ok(reads::answer(
                    l,
                    tool,
                    &Args(&args),
                    &services,
                    at,
                    &zone,
                    &here,
                ))
            })
            .await??
        };
        if let Some(others) = &read.others {
            let mut state = lock(&self.state);
            let s = state.entry(client.id.clone()).or_default();
            if s.others
                .as_ref()
                .is_none_or(|(_, when)| at - when > TAINT_FOR)
            {
                s.others = Some((others.clone(), at));
            } else if let Some((_, when)) = s.others.as_mut() {
                *when = at;
            }
        }
        // One line for the service read, or one for each a search found something in.
        let lines = if across {
            read.across
        } else {
            vec![reads::Part {
                service: spec.service,
                noun: read.noun,
                items: read.items,
            }]
        };
        let client_id = client.id.clone();
        self.record(move |l| {
            for reads::Part {
                service,
                noun,
                items,
            } in lines
            {
                let _ = l.activity_read(&client_id, at, service, tool, &items, |n| {
                    // Counted by kind, or one thing read by name.
                    let line = Line::Read {
                        noun,
                        count: n,
                        title: noun
                            .is_none()
                            .then(|| items.first().map(|(_, t)| t.clone()))
                            .flatten(),
                    };
                    (line.english(), line.json())
                });
            }
        });
        self.host.activity();
        Ok(read.value)
    }

    /// One page of a Drive file's text (files.rs): the file checked in the library first, so
    /// nothing is fetched for one that is refused; and the connection checked again after, as
    /// the person may have taken the access back while it came.
    async fn drive_read(
        self: &Arc<Self>,
        client: &Client,
        args: &Args<'_>,
        at: i64,
    ) -> Result<reads::Read, ToolError> {
        let id = args.text("id")?;
        let offset = args.int_in("offset", 0, i64::MAX)?.unwrap_or(0);
        let found = self.reading(move |l| Ok(files::to_read(l, &id))).await??;
        let text = self.text_of(&found, at).await?;
        let id = client.id.clone();
        let now = self
            .reading(move |l| l.connection(&id))
            .await?
            .filter(|c| c.removed_at.is_none())
            .ok_or_else(removed_error)?;
        if now.paused_at.is_some() {
            return Err(paused_error(&now));
        }
        if now.level("drive") < Level::Read {
            return Err(Self::not_allowed(&now, "drive", Verb::Read));
        }
        files::page(&found, &text, usize::try_from(offset).unwrap_or(usize::MAX))
    }

    /// A file's whole text: the one kept from its last page, else its bytes from the app.
    async fn text_of(&self, found: &DriveFound, at: i64) -> Result<Arc<str>, ToolError> {
        let item = &found.item;
        // Here already, it is read again each time: quick, and always as it is now.
        let etag = item
            .etag
            .clone()
            .filter(|_| self.host.file_here(item) != Some(true));
        if let Some(etag) = &etag {
            let mut texts = lock(&self.texts);
            texts.retain(|t| at - t.at < TEXT_FOR);
            if let Some(t) = texts
                .iter()
                .find(|t| t.id == item.drivewsid && t.etag == *etag)
            {
                return Ok(Arc::clone(&t.text));
            }
        }
        // One byte past the most: enough to know a file is larger than its listing said.
        let bytes = tokio::time::timeout(FILE_WITHIN, self.host.file(item, files::MOST + 1))
            .await
            .unwrap_or_else(|_| Err("it took too long to come".to_string()))
            .map_err(|why| {
                ToolError::new(
                    "not_fetched",
                    format!("Skykeep couldn't get that file from iCloud: {why}"),
                    "Try again in a moment. If it keeps failing, ask the person to check Skykeep is online and signed in.",
                )
            })?;
        let text: Arc<str> = files::text_of(&bytes)?.into();
        if let Some(etag) = etag {
            let mut texts = lock(&self.texts);
            if texts.len() >= TEXTS_KEPT {
                texts.remove(0);
            }
            texts.push(TextKept {
                id: item.drivewsid.clone(),
                etag,
                at,
                text: Arc::clone(&text),
            });
        }
        Ok(text)
    }

    /// A request turned down, recorded (with its request id, so a retry gets the same answer)
    /// and counted: too many in ten minutes, and the connection pauses itself.
    #[allow(clippy::too_many_arguments)]
    async fn turned_down(
        self: &Arc<Self>,
        client: &Client,
        spec: &tools::Spec,
        what: &str,
        said: &Line,
        reason: &str,
        request_key: Option<&str>,
        at: i64,
    ) {
        let (client_id, service, tool, what, sentence, words, reason, request_key) = (
            client.id.clone(),
            spec.service,
            spec.name,
            what.to_string(),
            said.english(),
            said.json(),
            reason.to_string(),
            request_key.map(str::to_string),
        );
        let _ = self
            .changing(move |l| {
                let line = l.activity_add(&NewActivity {
                    client_id: &client_id,
                    at,
                    service,
                    tool,
                    what: &what,
                    sentence: &sentence,
                    words: Some(&words),
                    items: "[]",
                    count: 0,
                    reason: Some(&reason),
                    request_id: request_key.as_deref(),
                });
                if let Ok(line) = line {
                    let error = json!({ "error": { "reason": reason } });
                    let _ = l.activity_set_answer(line, &error.to_string());
                }
            })
            .await;
        let over = {
            let mut state = lock(&self.state);
            let window = &mut state.entry(client.id.clone()).or_default().turned_down;
            window.add(at, 1);
            window.count(at, 600) >= TURNED_DOWN_LIMIT
        };
        if over {
            self.pause_for_limit(&client.id, at).await;
        }
        self.host.activity();
    }

    /// Paused by a limit: said once, and whatever it was waiting on denied.
    async fn pause_for_limit(self: &Arc<Self>, client: &str, at: i64) -> Option<Client> {
        let id = client.to_string();
        let paused = self
            .changing(move |l| {
                let first = l.connection_pause(&id, Paused::Limit, at).unwrap_or(false);
                (first, l.connection(&id).ok().flatten())
            })
            .await
            .ok()?;
        self.deny_waiting_for(client).await;
        if let (true, Some(c)) = (&paused.0, &paused.1) {
            self.host.paused(c);
        }
        paused.1
    }

    async fn write(
        self: &Arc<Self>,
        session: &Session,
        client: &Client,
        spec: &'static tools::Spec,
        arguments: &Value,
        at: i64,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> Result<Value, ToolError> {
        let request_id = Args(arguments).request_id()?;
        let key = request_id
            .as_deref()
            .map(|rid| request_key(rid, spec.name, arguments));
        // The same request asked again while it is still under way (a retry after the AI app
        // gave up waiting): told so, never made twice.
        let _reserved = match &key {
            Some(k) => {
                let pair = (client.id.clone(), k.clone());
                if !lock(&self.in_flight).insert(pair.clone()) {
                    return Err(ToolError::new(
                        "in_progress",
                        "A request with this requestId is still under way (it may be waiting for the person).",
                        "Wait, then call again with the same requestId to get its answer.",
                    ));
                }
                Some(Reserved {
                    broker: self,
                    key: pair,
                })
            }
            None => None,
        };
        // Asked before, under the same id and the same arguments: the first answer again, with
        // where its changes stand now. Nothing is made twice.
        if let Some(k) = key.clone() {
            let id = client.id.clone();
            if let Some(earlier) = self
                .reading(move |l| l.activity_by_request(&id, &k))
                .await?
            {
                return replay(&earlier);
            }
        }
        let decision = decide(client.level(spec.service), spec.verb, client.ask_changes);
        if decision == Decision::Deny {
            let error = Self::not_allowed(client, spec.service, spec.verb);
            let line = Line::TriedChange {
                service: spec.service.to_string(),
            };
            self.turned_down(
                client,
                spec,
                "denied",
                &line,
                &error.message,
                key.as_deref(),
                at,
            )
            .await;
            return Err(error);
        }
        let plan = match self.plan(spec, arguments).await? {
            Ok(plan) => plan,
            Err(error) => {
                let line = Line::CouldntChange {
                    service: spec.service.to_string(),
                };
                self.turned_down(
                    client,
                    spec,
                    "failed",
                    &line,
                    &error.message,
                    key.as_deref(),
                    at,
                )
                .await;
                return Err(error);
            }
        };
        // Faster than a person would: the connection pauses itself, and says so once. Counted
        // as it is checked, under one lock: checked now and counted once made, requests sent
        // together each found the window empty and all went through.
        let changes = plan.items.len();
        let over = {
            let mut state = lock(&self.state);
            let window = &mut state.entry(client.id.clone()).or_default().changes;
            let limit = usize::try_from(client.change_limit).unwrap_or(0);
            let over = limit > 0 && window.count(at, 600) + changes > limit;
            if !over {
                window.add(at, changes);
            }
            over
        };
        if over {
            if let Some(paused) = self.pause_for_limit(&client.id, at).await {
                return Err(paused_error(&paused));
            }
            lock(&self.state)
                .entry(client.id.clone())
                .or_default()
                .changes
                .add(at, changes);
        }
        let counted = Counted {
            broker: Arc::clone(self),
            client: client.id.clone(),
            at,
            n: changes,
            made: false,
        };
        // Whether to ask the person: the connection asks before changes; the place is shared
        // with others, or not known to be the person's alone; or it read lately what others may
        // have written. Only an add into a place
        // the person allowed for a while, with nothing read from others since, goes ahead.
        let (others, allowed_until) = {
            let mut state = lock(&self.state);
            let s = state.entry(client.id.clone()).or_default();
            if s.others
                .as_ref()
                .is_some_and(|(_, when)| at - when > TAINT_FOR)
            {
                s.others = None;
            }
            s.allowed.retain(|_, (until, _)| *until > at);
            let place = plan
                .into
                .as_ref()
                .map(|(id, _)| (spec.service.to_string(), id.clone()));
            (
                s.others.as_ref().map(|(what, _)| what.clone()),
                place.and_then(|p| s.allowed.get(&p).copied()),
            )
        };
        let tainted = client.ask_after_others && others.is_some();
        // Why it asks, in parts: what it read that others may have written.
        let why = others.filter(|_| tainted);
        // Allowed for a while only as widely as the place was shared then: published, or shared
        // with more people since, it asks again.
        let allowed_for_a_while = spec.verb == Verb::Create
            && !tainted
            && allowed_until.is_some_and(|(u, reach)| u > at && plan.reach_rank() <= reach);
        // Everything already as asked: nothing will be written, so there is nothing to ask.
        let must_ask =
            !plan.nothing() && (decision == Decision::Ask || plan.shared.is_some() || tainted);
        if must_ask && !allowed_for_a_while {
            let decided = self
                .ask(session, client, spec, &plan, why, progress)
                .await?;
            if !decided.allow {
                let error = denied_error();
                let line = Line::Wanted {
                    action: plan.action.clone(),
                };
                self.turned_down(
                    client,
                    spec,
                    "denied",
                    &line,
                    &error.message,
                    key.as_deref(),
                    at,
                )
                .await;
                return Err(error);
            }
            if decided.for_a_while && spec.verb == Verb::Create {
                if let Some((into, _)) = &plan.into {
                    lock(&self.state)
                        .entry(client.id.clone())
                        .or_default()
                        .allowed
                        .insert(
                            (spec.service.to_string(), into.clone()),
                            (now() + ALLOW_FOR, plan.reach_rank()),
                        );
                }
            }
        }
        // On its own task: the app cancelling or closing its channel from here on ends the
        // request, not the change, which is made, counted and sent as any other.
        let (me, id, arguments) = (Arc::clone(self), client.id.clone(), arguments.clone());
        tokio::spawn(async move {
            // The whole of it here: a move of its flag alone would leave the count behind.
            let mut counted: Counted<H> = counted;
            let value = me.make(id, spec, arguments, plan, key, at).await?;
            counted.made = true;
            me.host.changed(&[spec.service]);
            me.host.activity();
            Ok(value)
        })
        .await
        .map_err(|_| worker_error())?
    }

    /// Plan a write on a blocking thread.
    async fn plan(
        self: &Arc<Self>,
        spec: &'static tools::Spec,
        arguments: &Value,
    ) -> Result<Result<Plan, ToolError>, ToolError> {
        let args = arguments.clone();
        let me = Arc::clone(self);
        self.reading(move |l| {
            let zone = TimeZone::system();
            let new_event_id = |calendar: &str| me.host.new_event_id(calendar);
            Ok(writes::plan(
                l,
                spec.name,
                &Args(&args),
                &zone,
                &new_event_id,
            ))
        })
        .await
    }

    /// Make the change and record it, in one transaction under one hold of the library: the
    /// outbox can't send an entry before its activity line knows of it, and a change whose
    /// line can't be written is not made at all. First, under that same hold, everything it
    /// was allowed on is checked again: the connection still live and still allowed, and the
    /// change, planned afresh, still the one the person saw.
    async fn make(
        self: &Arc<Self>,
        client: String,
        spec: &'static tools::Spec,
        arguments: Value,
        approved: Plan,
        request_key: Option<String>,
        at: i64,
    ) -> Result<Value, ToolError> {
        let me = Arc::clone(self);
        self.changing(move |l| {
            let current = l
                .connection(&client)
                .map_err(|e| reads::library_error(&e))?
                .filter(|c| c.removed_at.is_none())
                .ok_or_else(removed_error)?;
            if current.paused_at.is_some() {
                return Err(paused_error(&current));
            }
            if decide(current.level(spec.service), spec.verb, current.ask_changes) == Decision::Deny
            {
                return Err(Self::not_allowed(&current, spec.service, spec.verb));
            }
            let zone = TimeZone::system();
            let new_event_id = |calendar: &str| me.host.new_event_id(calendar);
            let plan = writes::plan(l, spec.name, &Args(&arguments), &zone, &new_event_id)?;
            if !plan.same_as(&approved) {
                return Err(ToolError::new(
                    "changed",
                    "What this change writes into changed while it waited, so nothing was written.",
                    "Read again, and ask again if the change is still wanted.",
                ));
            }
            l.atomically(|l| {
                let made = writes::apply(l, &plan, at)?;
                let message = message(&plan, &made);
                let items: Vec<Value> = made
                    .iter()
                    .map(|m| json!({ "id": m.id, "title": m.title }))
                    .collect();
                let did = Line::Did {
                    action: plan.action.clone(),
                };
                let line = l.activity_add(&NewActivity {
                    client_id: &client,
                    at,
                    service: spec.service,
                    tool: spec.name,
                    what: "write",
                    sentence: &did.english(),
                    words: Some(&did.json()),
                    items: &Value::Array(items).to_string(),
                    count: i64::try_from(made.len()).unwrap_or(i64::MAX),
                    reason: None,
                    request_id: request_key.as_deref(),
                })?;
                for m in &made {
                    let Some(e) = &m.entry else { continue };
                    l.activity_change_add(
                        line,
                        &NewChange {
                            outbox_id: e.outbox_id,
                            service: &e.service,
                            record: &m.id,
                            kind: &e.kind,
                            payload: &e.payload,
                            own_entry: e.own,
                            undo: &serde_json::to_string(&e.undo).unwrap_or_default(),
                        },
                    )?;
                }
                let activity = l.activity(line)?.ok_or_else(|| {
                    quince_core::Error::Io(std::io::Error::other("activity line gone"))
                })?;
                let answer = writes::answer(&activity, &message);
                l.activity_set_answer(
                    line,
                    &json!({ "ok": answer, "message": message }).to_string(),
                )?;
                Ok::<_, writes::Failure>(answer)
            })
            .map_err(writes::Failure::into_error)
        })
        .await?
    }

    /// Ask the person, and wait for them: up to the approval wait, then a no. The request
    /// ending first (its channel closed, or the AI app cancelled it) settles the change as
    /// expired, so nothing allowed later is made.
    async fn ask(
        self: &Arc<Self>,
        session: &Session,
        client: &Client,
        spec: &tools::Spec,
        plan: &Plan,
        others: Option<Others>,
        progress: &(dyn Fn(String) + Send + Sync),
    ) -> Result<Decided, ToolError> {
        let why = others.as_ref().map(|o| o.why(&client.name));
        {
            let waiting = lock(&self.waiting);
            let theirs = waiting.values().filter(|w| w.client == client.id).count();
            if waiting.len() >= WAITING || theirs >= WAITING_PER_CLIENT {
                return Err(ToolError::new(
                    "too_many_waiting",
                    "Too many changes are already waiting for the person in Skykeep.",
                    "Wait for the person to answer those first.",
                ));
            }
        }
        let at = now();
        let expires = at
            + i64::try_from(self.approval_wait.as_secs())
                .unwrap_or(180)
                .max(1);
        let title = format!("{} wants to {}", client.name, plan.wants());
        let shared = plan.shared.as_ref().map(Shared::english);
        // The card's parts are kept with it, so it is said in the reader's language however
        // often it is read back.
        let stored = json!({
            "items": plan.items, "into": plan.into, "shared": shared, "sharedIn": plan.shared,
            "action": plan.action, "others": others, "consequence": plan.consequence,
        });
        let reason = if why.is_some() {
            "others"
        } else if shared.is_some() {
            "shared"
        } else {
            "asks"
        };
        let (tx, rx) = oneshot::channel();
        // Recorded and listened for under one hold of the library: an answer given the moment
        // the card appears can't arrive before anyone is listening for it.
        let id = {
            let mut held = self.library().lock().await;
            let id = held
                .approval_add(&NewApproval {
                    client_id: &client.id,
                    session: &session.id,
                    service: plan.service,
                    verb: plan.verb.as_str(),
                    tool: spec.name,
                    summary: &title,
                    items: &stored.to_string(),
                    why: reason,
                    why_detail: why.as_deref(),
                    created_at: at,
                    expires_at: expires,
                })
                .map_err(|e| reads::library_error(&e))?;
            lock(&self.waiting).insert(
                id,
                Waiter {
                    client: client.id.clone(),
                    tx,
                },
            );
            id
        };
        let mut settle = Settle {
            broker: Arc::clone(self),
            id,
            armed: true,
        };
        let view = view_of(
            id,
            client,
            plan.service,
            plan.verb,
            Said {
                title: &title,
                action: Some(plan.action.clone()),
                why,
                others,
                shared,
                shared_in: plan.shared.clone(),
                items: plan.items.clone(),
                consequence: plan.consequence,
                into: plan.into.as_ref().map(|(_, name)| name.as_str()),
            },
            at,
            expires,
        );
        self.host.asked(&view);
        progress(format!(
            "Waiting for the person to allow this in Skykeep (up to {} minutes).",
            self.approval_wait.as_secs().div_ceil(60)
        ));
        let decided = tokio::time::timeout(self.approval_wait, rx).await;
        settle.armed = false;
        if let Ok(Ok(d)) = decided {
            return Ok(d);
        }
        // No answer in time: a no, recorded as expired before the program is told.
        lock(&self.waiting).remove(&id);
        let _ = self
            .changing(move |l| {
                let _ = l.approval_expire(id, now());
            })
            .await;
        self.host.settled(id);
        self.host.activity();
        Ok(Decided {
            allow: false,
            for_a_while: false,
        })
    }

    /// The person's answer to approval `id`, from Skykeep's window or its notification.
    /// `for_a_while`: allow adds into the same place for the next 30 minutes (adds only).
    pub async fn decide(
        self: &Arc<Self>,
        id: i64,
        allow: bool,
        for_a_while: bool,
    ) -> Result<(), ToolError> {
        let taken = self
            .changing(move |l| l.approval_decide(id, allow, now()))
            .await?
            .map_err(|e| reads::library_error(&e))?;
        if !taken {
            return Err(ToolError::new(
                "not_waiting",
                "This request is no longer waiting: it was answered, it timed out, or the AI app stopped it.",
                "Nothing to do.",
            ));
        }
        if let Some(w) = lock(&self.waiting).remove(&id) {
            let _ = w.tx.send(Decided { allow, for_a_while });
        }
        self.host.settled(id);
        self.host.activity();
        Ok(())
    }

    /// Every change of `client` waiting for the person, denied now: it was paused, its access
    /// changed, or it was removed. Its requests hear no at once.
    pub async fn deny_waiting_for(self: &Arc<Self>, client: &str) {
        let ids: Vec<i64> = lock(&self.waiting)
            .iter()
            .filter(|(_, w)| w.client == client)
            .map(|(id, _)| *id)
            .collect();
        self.deny(ids).await;
    }

    /// Every change waiting for the person, denied now: the account was signed out, or its
    /// library set aside for another's.
    pub async fn deny_all_waiting(self: &Arc<Self>) {
        // The account's files aren't kept past it either.
        lock(&self.texts).clear();
        let ids: Vec<i64> = lock(&self.waiting).keys().copied().collect();
        self.deny(ids).await;
    }

    async fn deny(self: &Arc<Self>, ids: Vec<i64>) {
        for id in ids {
            let _ = self
                .changing(move |l| {
                    let _ = l.approval_decide(id, false, now());
                })
                .await;
            if let Some(w) = lock(&self.waiting).remove(&id) {
                let _ = w.tx.send(Decided {
                    allow: false,
                    for_a_while: false,
                });
            }
            self.host.settled(id);
        }
        self.host.activity();
    }

    /// What a connection's in-memory state forgets when its access changes: adds allowed for
    /// a while are taken back.
    /// Resumed by the person: what it did before counts toward no limit now. Kept, the change
    /// that paused it was still in the window, and the next one paused it again at once.
    pub fn resumed(&self, client: &str) {
        if let Some(s) = lock(&self.state).get_mut(client) {
            s.changes = guard::Window::default();
            s.turned_down = guard::Window::default();
        }
    }

    pub fn forget_allowed(&self, client: &str) {
        if let Some(s) = lock(&self.state).get_mut(client) {
            s.allowed.clear();
        }
    }

    /// Every change waiting for the person now, as the cards show them.
    pub async fn approvals(self: &Arc<Self>) -> Result<Vec<ApprovalView>, ToolError> {
        let at = now();
        let (waiting, clients) = self
            .reading(move |l| Ok((l.approvals_waiting(at)?, l.connections()?)))
            .await?;
        Ok(waiting
            .into_iter()
            .filter_map(|a| {
                let client = clients.iter().find(|c| c.id == a.client_id)?;
                let stored: Value = serde_json::from_str(&a.items).unwrap_or(Value::Null);
                let items: Vec<Item> = stored["items"]
                    .as_array()
                    .map(|xs| {
                        xs.iter()
                            .map(|x| Item {
                                title: x["title"].as_str().unwrap_or_default().to_string(),
                                detail: x["detail"].as_str().map(str::to_string),
                                about: serde_json::from_value(x["about"].clone()).ok(),
                                full: x["full"].as_str().map(str::to_string),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let verb = Verb::ALL.into_iter().find(|v| v.as_str() == a.verb)?;
                Some(view_of(
                    a.id,
                    client,
                    &a.service,
                    verb,
                    Said {
                        title: &a.summary,
                        action: serde_json::from_value(stored["action"].clone()).ok(),
                        why: a.why_detail,
                        others: serde_json::from_value(stored["others"].clone()).ok(),
                        shared: stored["shared"].as_str().map(str::to_string),
                        shared_in: serde_json::from_value(stored["sharedIn"].clone()).ok(),
                        items,
                        consequence: serde_json::from_value(stored["consequence"].clone()).ok(),
                        into: stored["into"][1].as_str(),
                    },
                    a.created_at,
                    a.expires_at,
                ))
            })
            .collect())
    }

    // --- Undo, status, housekeeping.

    /// Undo every change of an activity line: before it is sent, dropped exactly; after, the
    /// opposite change queued; changed by anyone since, refused. Answers how it went, in words.
    pub async fn undo(self: &Arc<Self>, activity: i64) -> Result<String, ToolError> {
        let at = now();
        let (outcome, services) = self
            .changing(move |l| {
                let line = l
                    .activity(activity)
                    .map_err(|e| reads::library_error(&e))?
                    .filter(|a| a.what == "write")
                    .ok_or_else(|| {
                        ToolError::new(
                            "not_found",
                            "There is no change to undo there.",
                            "Nothing to do.",
                        )
                    })?;
                let (mut dropped, mut reversed, mut last_error) = (0, 0, None);
                let mut services = Vec::new();
                for change in line.changes.iter().filter(|c| c.state != "undone") {
                    match writes::undo(l, change, at) {
                        Ok(writes::Undone::Dropped) => dropped += 1,
                        Ok(writes::Undone::Reversed) => reversed += 1,
                        Ok(writes::Undone::InPart) => {
                            reversed += 1;
                            last_error = Some(ToolError::new(
                                "changed_since",
                                writes::CHANGED_AGAIN,
                                "Nothing to do.",
                            ));
                        }
                        Err(e) => last_error = Some(e),
                    }
                    services
                        .push(quince_sync::calendar::service_shown(&change.service).to_string());
                }
                let said = match (dropped + reversed, last_error) {
                    (0, Some(e)) => Err(e),
                    (0, None) => Err(ToolError::new(
                        "nothing_to_undo",
                        "This change is already undone.",
                        "Nothing to do.",
                    )),
                    (_, None) if reversed == 0 => {
                        Ok("Undone before it was sent: iCloud never had it.".to_string())
                    }
                    (_, None) => {
                        Ok("Undone: the opposite change is on its way to iCloud.".to_string())
                    }
                    (_, Some(e)) => Ok(format!("Partly undone. {}", e.message)),
                };
                Ok::<_, ToolError>((said, services))
            })
            .await??;
        let mut services = services;
        services.sort();
        services.dedup();
        let shown: Vec<&str> = services.iter().map(String::as_str).collect();
        self.host.changed(&shown);
        self.host.activity();
        outcome
    }

    async fn status(self: &Arc<Self>, client: &Client) -> Result<Value, ToolError> {
        let id = client.id.clone();
        let notes = client.level("notes") >= Level::Read;
        let (synced, folders, lines, refused) = self
            .reading(move |l| {
                let synced: Vec<(String, Option<i64>)> = quince_core::connections::SERVICES
                    .iter()
                    .map(|s| Ok(((*s).to_string(), l.last_synced(s)?)))
                    .collect::<quince_core::Result<_>>()?;
                let folders = if notes { l.note_folders()? } else { Vec::new() };
                let lines = l.activities(Some(&id), None, 200)?;
                let refused = l.outbox_refused()?;
                Ok((synced, folders, lines, refused))
            })
            .await?;
        let access: serde_json::Map<String, Value> = quince_core::connections::SERVICES
            .iter()
            .map(|s| ((*s).to_string(), json!(client.level(s).as_str())))
            .collect();
        let recent: Vec<Value> = lines
            .iter()
            .filter(|a| a.what == "write")
            .take(10)
            .map(|a| {
                let reason = a
                    .changes
                    .iter()
                    .filter(|c| c.state == "refused")
                    .find_map(|c| {
                        refused
                            .iter()
                            .find(|r| c.outbox_id == Some(r.change.id))
                            .map(|r| r.reason.clone())
                    });
                json!({
                    "activity": a.id,
                    "at": times::instant(a.at),
                    "tool": a.tool,
                    "what": a.sentence,
                    "status": a.state().map_or("unchanged", writes::status_word),
                    "reason": reason,
                })
            })
            .collect();
        Ok(json!({
            "connection": {
                "name": client.name,
                "access": access,
                "asksBeforeChanges": client.ask_changes,
            },
            "lastSynced": synced.into_iter().map(|(s, at)| (s, json!(at.map(times::instant)))).collect::<serde_json::Map<_, _>>(),
            "noteFolders": folders.iter()
                .filter(|f| !f.is_trash())
                .map(|f| json!({
                    "id": f.guid,
                    "title": guard::visible(&f.title),
                    "parent": f.parent_guid,
                    "shared": if f.shared_by.is_some() { json!(true) } else { Value::Null },
                }))
                .collect::<Vec<_>>(),
            "recentChanges": recent,
        }))
    }

    /// What is kept tidy now and then (the app calls it at start and every few hours): activity
    /// past 30 days let go of, approvals past their time settled, and connections unused for
    /// three months paused, each with one notice.
    pub async fn tidy(self: &Arc<Self>) {
        let at = now();
        let paused = self
            .changing(move |l| {
                let _ = l.activity_prune(at - quince_core::connections::ACTIVITY_KEPT);
                let _ = l.approvals_expire(at);
                l.connections_pause_unused(at - UNUSED_FOR, at)
                    .unwrap_or_default()
            })
            .await
            .unwrap_or_default();
        for client in &paused {
            self.host.paused(client);
        }
        if !paused.is_empty() {
            self.host.activity();
        }
    }

    // --- CalDAV (`Kind::Dav`) access, enforcing `Level` and `change_limit` directly.

    /// Check a Basic Auth key for a `Kind::Dav` client. Rejects MCP/CLI keys and paused/removed clients.
    pub async fn dav_authenticate(self: &Arc<Self>, key: &str) -> Result<Client, DavAuthError> {
        let Some(id) = key_id(key).map(str::to_string) else {
            return Err(DavAuthError::Unauthorized);
        };
        let at = now();
        let hash = key_hash(key);
        let client = self
            .reading(move |l| l.connection(&id))
            .await
            .map_err(|_| DavAuthError::Library)?
            .filter(|c| crate::dav_proto::same_bytes(c.key_hash.as_bytes(), hash.as_bytes()))
            .filter(|c| c.kind == Kind::Dav);
        let Some(client) = client else {
            return Err(DavAuthError::Unauthorized);
        };
        if client.removed_at.is_some() {
            let id = client.id.clone();
            self.record(move |l| {
                let _ = l.connection_old_key(&id, at);
            });
            self.host.activity();
            return Err(DavAuthError::Removed);
        }
        if client.paused_at.is_some() {
            return Err(DavAuthError::Paused {
                retry_after: DAV_RETRY_AFTER_SECS,
                message: paused_error(&client).message,
            });
        }
        Ok(client)
    }

    /// Check that a `Kind::Dav` client may read Reminders and is within its read limit.
    pub async fn dav_authorize_read(self: &Arc<Self>, client: &Client) -> Result<(), DavAuthError> {
        let at = now();
        if decide_for_kind(Kind::Dav, client.level("reminders"), Verb::Read, false)
            != Decision::Allow
        {
            // CalDAV apps keep polling in the background while Reminders access is Off:
            // refuse with 403 without counting toward `TURNED_DOWN_LIMIT` or spamming Activity.
            let reason = Self::not_allowed(client, "reminders", Verb::Read).message;
            return Err(DavAuthError::Forbidden(reason));
        }
        {
            let mut state = lock(&self.state);
            let reads = &mut state.entry(client.id.clone()).or_default().reads;
            if reads.count(at, 60) >= DAV_READS_PER_MINUTE {
                return Err(DavAuthError::Paused {
                    retry_after: 60,
                    message: format!("More than {DAV_READS_PER_MINUTE} reads in a minute."),
                });
            }
            reads.add(at, 1);
        }
        self.used(&client.id, at);
        self.host.using(client, "reminders");
        Ok(())
    }

    /// Record a refused CalDAV request and pause the client if it crosses `TURNED_DOWN_LIMIT`.
    pub async fn dav_deny_write(
        self: &Arc<Self>,
        client: &Client,
        verb: Verb,
        reason: Option<String>,
    ) -> DavAuthError {
        let at = now();
        let why = reason.unwrap_or_else(|| Self::not_allowed(client, "reminders", verb).message);
        let line = Line::TriedChange {
            service: "reminders".to_string(),
        };
        self.dav_turned_down(client, &line, &why, at).await
    }

    async fn dav_turned_down(
        self: &Arc<Self>,
        client: &Client,
        said: &Line,
        reason: &str,
        at: i64,
    ) -> DavAuthError {
        let (client_id, sentence, words, reason_owned) = (
            client.id.clone(),
            said.english(),
            said.json(),
            reason.to_string(),
        );
        let _ = self
            .changing(move |l| {
                let line = l.activity_add(&NewActivity {
                    client_id: &client_id,
                    at,
                    service: "reminders",
                    tool: "caldav",
                    what: "denied",
                    sentence: &sentence,
                    words: Some(&words),
                    items: "[]",
                    count: 0,
                    reason: Some(&reason_owned),
                    request_id: None,
                });
                if let Ok(line) = line {
                    let error = json!({ "error": { "reason": reason_owned } });
                    let _ = l.activity_set_answer(line, &error.to_string());
                }
            })
            .await;
        let over = {
            let mut state = lock(&self.state);
            let window = &mut state.entry(client.id.clone()).or_default().turned_down;
            window.add(at, 1);
            window.count(at, 600) >= TURNED_DOWN_LIMIT
        };
        if over {
            if let Some(paused) = self.pause_for_limit(&client.id, at).await {
                self.host.activity();
                return DavAuthError::Paused {
                    retry_after: DAV_RETRY_AFTER_SECS,
                    message: paused_error(&paused).message,
                };
            }
        }
        self.host.activity();
        DavAuthError::Forbidden(reason.to_string())
    }

    /// Enabled iCloud reminder lists only; external `quince:dav:` collections are excluded so
    /// accounts added to Skykeep are never served back out in a loop.
    pub async fn dav_read_lists(self: &Arc<Self>) -> Result<Vec<ReminderList>, DavAuthError> {
        let lists = self
            .reading(Library::reminder_lists)
            .await
            .map_err(|_| DavAuthError::Library)?;
        Ok(lists
            .into_iter()
            .filter(|l| l.enabled && !quince_core::dav::is_dav(&l.guid))
            .collect())
    }

    /// All reminders (including completed) in one iCloud list, excluding `quince:dav:` entries.
    pub async fn dav_read_reminders(
        self: &Arc<Self>,
        list_guid: String,
    ) -> Result<Vec<Reminder>, DavAuthError> {
        if quince_core::dav::is_dav(&list_guid) {
            return Ok(Vec::new());
        }
        let rems = self
            .reading(move |l| l.reminders_in_all(&list_guid, true))
            .await
            .map_err(|_| DavAuthError::Library)?;
        Ok(rems
            .into_iter()
            .filter(|r| !quince_core::dav::is_dav(&r.guid))
            .collect())
    }

    /// One reminder in `list_guid`, excluding `quince:dav:` entries.
    pub async fn dav_read_reminder(
        self: &Arc<Self>,
        list_guid: String,
        guid: String,
    ) -> Result<Option<Reminder>, DavAuthError> {
        if quince_core::dav::is_dav(&list_guid) || quince_core::dav::is_dav(&guid) {
            return Ok(None);
        }
        let rem = self
            .reading(move |l| l.reminder(&guid))
            .await
            .map_err(|_| DavAuthError::Library)?;
        Ok(rem.filter(|r| r.list_guid == list_guid && !quince_core::dav::is_dav(&r.guid)))
    }

    /// Record reminders handed over over CalDAV in Activity.
    pub fn dav_record_read(self: &Arc<Self>, client: &Client, items: Vec<(String, String)>) {
        if items.is_empty() {
            return;
        }
        let at = now();
        let client_id = client.id.clone();
        self.record(move |l| {
            let _ = l.activity_read(&client_id, at, "reminders", "caldav", &items, |n| {
                let line = Line::Read {
                    noun: Some(Noun::Reminder),
                    count: n,
                    title: None,
                };
                (line.english(), line.json())
            });
        });
        self.host.activity();
    }
}

/// Stands for a change waiting on the person while its request is waited on: dropped without
/// an answer — the request was aborted because its channel closed, or the AI app cancelled it
/// — the change is settled as expired, so no card stays up for a request nobody waits on and
/// nothing allowed afterwards is made. (An answer, or the wait running out, is settled where
/// it happens.)
struct Settle<H: Host> {
    broker: Arc<Broker<H>>,
    id: i64,
    /// Still waiting: the request was not seen through to its end.
    armed: bool,
}

impl<H: Host> Drop for Settle<H> {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let pending = lock(&self.broker.waiting).remove(&self.id).is_some();
        if !pending {
            return;
        }
        let broker = Arc::clone(&self.broker);
        let id = self.id;
        tokio::task::spawn_blocking(move || {
            {
                let mut held = broker.library().blocking_lock();
                let _ = held.approval_expire(id, now());
            }
            broker.host.settled(id);
            broker.host.activity();
        });
    }
}

/// What a card says, in English and in parts, as it was asked or as it was kept.
struct Said<'a> {
    title: &'a str,
    action: Option<crate::words::Action>,
    why: Option<String>,
    others: Option<Others>,
    shared: Option<String>,
    shared_in: Option<Shared>,
    items: Vec<Item>,
    consequence: Option<Consequence>,
    /// The place it adds to, by name: what "for a while" is offered for.
    into: Option<&'a str>,
}

fn view_of(
    id: i64,
    client: &Client,
    service: &str,
    verb: Verb,
    said: Said<'_>,
    created_at: i64,
    expires_at: i64,
) -> ApprovalView {
    let destructive = verb == Verb::Delete;
    let bulk = said.items.len() > 1;
    // What only the card can say: that the place is shared, why it asks, what each field becomes,
    // that it can't be taken back, or the whole text past the title a notification shows. Allowed from the notification, it went ahead unseen.
    let card_only = said.shared.is_some()
        || said.shared_in.is_some()
        || said.why.is_some()
        || said.consequence.is_some()
        || said
            .items
            .iter()
            .any(|i| i.full.is_some() || matches!(i.about, Some(About::Changes { .. })));
    let allow_for = (verb == Verb::Create && said.why.is_none())
        .then(|| {
            said.into.map(|name| AllowFor {
                place: name.to_string(),
                minutes: ALLOW_FOR / 60,
            })
        })
        .flatten();
    ApprovalView {
        id,
        client_id: client.id.clone(),
        client_name: client.name.clone(),
        service: service.to_string(),
        verb: verb.as_str().to_string(),
        title: said.title.to_string(),
        action: said.action,
        items: said.items,
        allow_for_a_while: allow_for.as_ref().map(AllowFor::english),
        allow_for,
        why: said.why,
        others: said.others,
        shared: said.shared,
        shared_in: said.shared_in,
        consequence: said.consequence.map(|c| c.english().to_string()),
        consequence_key: said.consequence,
        destructive,
        default_button: if destructive { "deny" } else { "allow" },
        notification_actions: if destructive || bulk || card_only {
            vec!["review"]
        } else {
            vec!["allow", "deny"]
        },
        created_at,
        expires_at,
    }
}

/// The answer a request gave before, for a retry under the same request id and arguments.
fn replay(earlier: &quince_core::connections::Activity) -> Result<Value, ToolError> {
    let stored: Value = earlier
        .answer
        .as_deref()
        .and_then(|a| serde_json::from_str(a).ok())
        .unwrap_or(Value::Null);
    if earlier.what == "write" {
        let message = stored["message"].as_str().unwrap_or("Done earlier.");
        return Ok(writes::answer(earlier, message));
    }
    Err(ToolError::new(
        "denied",
        format!(
            "This request was already answered: {}",
            stored["error"]["reason"]
                .as_str()
                .or(earlier.reason.as_deref())
                .unwrap_or("it was not done.")
        ),
        "Use a new requestId for a new request.",
    ))
}

/// What a write says it did, for the program.
fn message(plan: &Plan, made: &[writes::Made]) -> String {
    let queued = made.iter().filter(|m| m.entry.is_some()).count();
    if queued == 0 {
        return "Nothing needed changing: everything was already as asked.".to_string();
    }
    let mut did = plan.did();
    if let Some(first) = did.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    let after = plan
        .consequence
        .map(|c| format!(" {}", c.english()))
        .unwrap_or_default();
    format!(
        "{did}. It shows in Skykeep now and is queued to reach iCloud; call skykeep_status to see when it is sent.{after}"
    )
}
