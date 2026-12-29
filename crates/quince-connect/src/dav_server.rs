//! Loopback-only CalDAV (`VTODO`) HTTP server for `Kind::Dav` connections.
//!
//! Binds `127.0.0.1:<port>` exclusively (never `0.0.0.0`), checks `peer.ip().is_loopback()`,
//! delegates `Host`/`Origin`/XML/`VTODO` handling to the pure [`crate::dav_proto`] module, and
//! routes authentication, `Level` checks, `change_limit` pauses, and Activity logging through
//! [`crate::broker::Broker`]. PR 1 is read-only; PR 2 wires writes through the reminders outbox.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::broker::{Broker, DavAuthError, Host};
use crate::dav_proto::{
    self, DavResponse, Depth, HttpReject, PropRequest, ReportKind, Route, DAV_ROOT,
    MAX_HEADER_LINES, MAX_HEADER_LINE_BYTES,
};
use crate::policy::{decide_for_kind, Decision, Verb};
use quince_core::connections::{Client, Kind};
use quince_core::reminders::{Reminder, ReminderList};

const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
const BODY_TIMEOUT: Duration = Duration::from_secs(10);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CONNECTIONS: usize = 32;
const ACCEPT_PAUSE: Duration = Duration::from_millis(50);
const ACCEPT_PAUSE_MOST: Duration = Duration::from_secs(1);

/// Handle to a running loopback CalDAV listener.
pub struct DavServer {
    port: u16,
    stop: CancellationToken,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl DavServer {
    /// Bind `127.0.0.1:<port>` immediately (so `AddrInUse` surfaces to the caller) and spawn
    /// the accept loop on the current Tokio runtime.
    pub fn bind<H: Host>(broker: Arc<Broker<H>>, port: u16) -> std::io::Result<Self> {
        let std_listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
        std_listener.set_nonblocking(true)?;
        let listener = TcpListener::from_std(std_listener)?;
        let bound_port = listener.local_addr()?.port();
        let stop = CancellationToken::new();
        let loop_stop = stop.clone();
        let task = tokio::spawn(async move {
            accept_loop(listener, bound_port, broker, loop_stop).await;
        });
        Ok(Self {
            port: bound_port,
            stop,
            task: Some(task),
        })
    }

    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn stop(&self) {
        self.stop.cancel();
    }

    /// Stop accepting connections, abort in-flight handlers, and wait until the listener is gone.
    pub async fn shutdown(mut self) {
        self.stop.cancel();
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for DavServer {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

async fn accept_loop<H: Host>(
    listener: TcpListener,
    port: u16,
    broker: Arc<Broker<H>>,
    stop: CancellationToken,
) {
    let mut wait = ACCEPT_PAUSE;
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    let mut tasks = JoinSet::new();
    loop {
        while tasks.try_join_next().is_some() {}
        tokio::select! {
            biased;
            () = stop.cancelled() => break,
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {}
            res = listener.accept() => match res {
                Ok((stream, peer)) => {
                    wait = ACCEPT_PAUSE;
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    let Ok(permit) = Arc::clone(&slots).try_acquire_owned() else {
                        drop(stream);
                        continue;
                    };
                    let broker = Arc::clone(&broker);
                    let task_stop = stop.clone();
                    tasks.spawn(async move {
                        let _permit = permit;
                        tokio::select! {
                            biased;
                            () = task_stop.cancelled() => {}
                            _ = handle_connection(stream, peer, port, broker) => {}
                        }
                    });
                }
                Err(_) => {
                    tokio::select! {
                        () = stop.cancelled() => break,
                        () = tokio::time::sleep(wait) => {
                            wait = (wait * 2).min(ACCEPT_PAUSE_MOST);
                        }
                    }
                }
            }
        }
    }
    drop(listener);
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
}

async fn read_head<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> std::io::Result<Option<Vec<String>>> {
    let read = async {
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            let got = (&mut *reader)
                .take(MAX_HEADER_LINE_BYTES as u64)
                .read_line(&mut line)
                .await?;
            if got == 0 || lines.len() > MAX_HEADER_LINES || !line.ends_with('\n') {
                return Ok(None);
            }
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                return Ok(Some(lines));
            }
            lines.push(trimmed.to_string());
        }
    };
    tokio::time::timeout(HEAD_TIMEOUT, read)
        .await
        .unwrap_or(Ok(None))
}

async fn read_body<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    len: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    if len == 0 {
        return Ok(Some(Vec::new()));
    }
    let mut buf = vec![0u8; len];
    match tokio::time::timeout(BODY_TIMEOUT, reader.read_exact(&mut buf)).await {
        Ok(Ok(_)) => Ok(Some(buf)),
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(None),
        Ok(Err(e)) => Err(e),
        Err(_) => Ok(None),
    }
}

struct HttpReply {
    status: u16,
    reason: &'static str,
    content_type: Option<&'static str>,
    extra_headers: Vec<(String, String)>,
    body: Vec<u8>,
    head_only: bool,
}

impl HttpReply {
    fn text(status: u16, reason: &'static str, msg: impl Into<String>) -> Self {
        Self {
            status,
            reason,
            content_type: Some("text/plain; charset=utf-8"),
            extra_headers: Vec::new(),
            body: format!("{}\n", msg.into()).into_bytes(),
            head_only: false,
        }
    }

    fn reject(r: HttpReject) -> Self {
        Self::text(r.status, r.reason, r.message)
    }

    fn auth_error(err: DavAuthError) -> Self {
        match err {
            DavAuthError::Unauthorized | DavAuthError::Removed => Self {
                status: 401,
                reason: "Unauthorized",
                content_type: Some("text/plain; charset=utf-8"),
                extra_headers: vec![(
                    "WWW-Authenticate".into(),
                    "Basic realm=\"Skykeep CalDAV\"".into(),
                )],
                body: b"Authentication required.\n".to_vec(),
                head_only: false,
            },
            DavAuthError::Paused {
                retry_after,
                message,
            } => Self {
                status: 503,
                reason: "Service Unavailable",
                content_type: Some("text/plain; charset=utf-8"),
                extra_headers: vec![("Retry-After".into(), retry_after.to_string())],
                body: format!("{message}\n").into_bytes(),
                head_only: false,
            },
            DavAuthError::Forbidden(msg) => Self::text(403, "Forbidden", msg),
            DavAuthError::Library => Self::text(500, "Internal Server Error", "Library error."),
        }
    }
}

async fn write_reply(stream: &mut TcpStream, reply: HttpReply) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n",
        reply.status,
        reply.reason,
        reply.body.len()
    );
    if let Some(ct) = reply.content_type {
        head.push_str(&format!("Content-Type: {ct}\r\n"));
    }
    for (k, v) in reply.extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let write = async {
        stream.write_all(head.as_bytes()).await?;
        if !reply.head_only && !reply.body.is_empty() {
            stream.write_all(&reply.body).await?;
        }
        stream.shutdown().await
    };
    match tokio::time::timeout(WRITE_TIMEOUT, write).await {
        Ok(res) => res,
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "timed out writing CalDAV response",
        )),
    }
}

async fn handle_connection<H: Host>(
    stream: TcpStream,
    _peer: SocketAddr,
    port: u16,
    broker: Arc<Broker<H>>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let Some(lines) = read_head(&mut reader).await? else {
        return Ok(());
    };
    let head = match dav_proto::parse_request_head(&lines, port) {
        Ok(h) => h,
        Err(rej) => {
            let mut stream = reader.into_inner();
            return write_reply(&mut stream, HttpReply::reject(rej)).await;
        }
    };

    if head.method == "OPTIONS" {
        let mut stream = reader.into_inner();
        return write_reply(
            &mut stream,
            HttpReply {
                status: 200,
                reason: "OK",
                content_type: None,
                extra_headers: vec![
                    (
                        "Allow".into(),
                        "OPTIONS, GET, HEAD, PROPFIND, REPORT".into(),
                    ),
                    ("DAV".into(), "1, calendar-access".into()),
                ],
                body: Vec::new(),
                head_only: false,
            },
        )
        .await;
    }

    // Authenticate before reading any request body so unauthenticated callers cannot tie up
    // buffers or hold sockets open across `BODY_TIMEOUT`.
    let Some((_, password)) = &head.basic_auth else {
        let mut stream = reader.into_inner();
        return write_reply(
            &mut stream,
            HttpReply::auth_error(DavAuthError::Unauthorized),
        )
        .await;
    };
    let client = match broker.dav_authenticate(password).await {
        Ok(c) => c,
        Err(e) => {
            let mut stream = reader.into_inner();
            return write_reply(&mut stream, HttpReply::auth_error(e)).await;
        }
    };

    // Drain body for authenticated methods that carry payloads (XML or iCalendar) so 403/405 closes with FIN.
    let body = if matches!(head.method.as_str(), "PROPFIND" | "REPORT" | "PUT") {
        match read_body(&mut reader, head.content_length).await? {
            Some(b) => b,
            None => {
                let mut stream = reader.into_inner();
                return write_reply(&mut stream, HttpReply::reject(HttpReject::BAD_REQUEST)).await;
            }
        }
    } else {
        Vec::new()
    };

    let mut stream = reader.into_inner();
    // Re-check the client after reading the body so Remove, Pause, and Off take effect immediately.
    let client = if matches!(head.method.as_str(), "PROPFIND" | "REPORT" | "PUT")
        && head.content_length > 0
    {
        match broker.dav_authenticate(password).await {
            Ok(c) => c,
            Err(e) => return write_reply(&mut stream, HttpReply::auth_error(e)).await,
        }
    } else {
        client
    };

    let route = dav_proto::route(&head.path);
    if route == Route::WellKnown && matches!(head.method.as_str(), "GET" | "HEAD" | "PROPFIND") {
        return write_reply(
            &mut stream,
            HttpReply {
                status: 301,
                reason: "Moved Permanently",
                content_type: None,
                extra_headers: vec![("Location".into(), DAV_ROOT.into())],
                body: Vec::new(),
                head_only: head.method == "HEAD",
            },
        )
        .await;
    }

    let reply = match head.method.as_str() {
        "PROPFIND" => handle_propfind(&broker, &client, route, head.depth, &body).await,
        "REPORT" => handle_report(&broker, &client, route, port, &body).await,
        "GET" | "HEAD" => {
            let mut r = handle_get(&broker, &client, route).await;
            if head.method == "HEAD" {
                r.head_only = true;
            }
            r
        }
        "PUT" => match route {
            Route::Item { .. } => handle_write_refusal(&broker, &client, Verb::Create).await,
            _ => HttpReply::text(405, "Method Not Allowed", "Method not allowed."),
        },
        "DELETE" => match route {
            Route::Item { .. } => handle_write_refusal(&broker, &client, Verb::Delete).await,
            _ => HttpReply::text(405, "Method Not Allowed", "Method not allowed."),
        },
        _ => HttpReply::text(405, "Method Not Allowed", "Method not allowed."),
    };
    write_reply(&mut stream, reply).await
}

async fn handle_write_refusal<H: Host>(
    broker: &Arc<Broker<H>>,
    client: &Client,
    verb: Verb,
) -> HttpReply {
    if decide_for_kind(Kind::Dav, client.level("reminders"), verb, false) != Decision::Allow {
        let err = broker.dav_deny_write(client, verb, None).await;
        return HttpReply::auth_error(err);
    }
    HttpReply::text(
        403,
        "Forbidden",
        "Writing reminders over CalDAV is not available yet (read-only).",
    )
}

async fn find_list<H: Host>(
    broker: &Arc<Broker<H>>,
    list_slug: &str,
) -> Result<Option<ReminderList>, DavAuthError> {
    let lists = broker.dav_read_lists().await?;
    Ok(lists
        .into_iter()
        .find(|l| dav_proto::list_slug(&l.guid) == list_slug))
}

async fn find_reminder<H: Host>(
    broker: &Arc<Broker<H>>,
    list: &ReminderList,
    item_slug: &str,
) -> Result<Option<Reminder>, DavAuthError> {
    let guid = format!("Reminder/{item_slug}");
    if let Some(rem) = broker.dav_read_reminder(list.guid.clone(), guid).await? {
        return Ok(Some(rem));
    }
    broker
        .dav_read_reminder(list.guid.clone(), item_slug.to_string())
        .await
}

fn multistatus_reply(xml: String) -> HttpReply {
    HttpReply {
        status: 207,
        reason: "Multi-Status",
        content_type: Some("application/xml; charset=utf-8"),
        extra_headers: Vec::new(),
        body: xml.into_bytes(),
        head_only: false,
    }
}

async fn handle_propfind<H: Host>(
    broker: &Arc<Broker<H>>,
    client: &Client,
    route: Route,
    depth: Depth,
    body: &[u8],
) -> HttpReply {
    if let Err(e) = broker.dav_authorize_read(client).await {
        return HttpReply::auth_error(e);
    }
    let Some(requested) = dav_proto::parse_propfind(body) else {
        return HttpReply::text(400, "Bad Request", "Invalid PROPFIND XML.");
    };
    let mut responses: Vec<DavResponse> = Vec::new();
    match route {
        Route::Root => {
            responses.push(dav_proto::build_response(
                DAV_ROOT,
                dav_proto::root_props(),
                &requested,
            ));
        }
        Route::Principal => {
            responses.push(dav_proto::build_response(
                dav_proto::PRINCIPAL_HREF,
                dav_proto::principal_props(),
                &requested,
            ));
        }
        Route::Home => {
            responses.push(dav_proto::build_response(
                dav_proto::HOME_HREF,
                dav_proto::home_props(),
                &requested,
            ));
            if depth == Depth::One {
                let lists = match broker.dav_read_lists().await {
                    Ok(l) => l,
                    Err(e) => return HttpReply::auth_error(e),
                };
                for list in lists {
                    let rems = match broker.dav_read_reminders(list.guid.clone()).await {
                        Ok(r) => r,
                        Err(e) => return HttpReply::auth_error(e),
                    };
                    let ctag = dav_proto::collection_ctag(&rems);
                    responses.push(dav_proto::build_response(
                        &dav_proto::collection_href(&list),
                        dav_proto::collection_props(&list, &ctag),
                        &requested,
                    ));
                }
            }
        }
        Route::Collection(list_slug) => {
            let list = match find_list(broker, &list_slug).await {
                Ok(Some(l)) => l,
                Ok(None) => return HttpReply::text(404, "Not Found", "List not found."),
                Err(e) => return HttpReply::auth_error(e),
            };
            let rems = match broker.dav_read_reminders(list.guid.clone()).await {
                Ok(r) => r,
                Err(e) => return HttpReply::auth_error(e),
            };
            let ctag = dav_proto::collection_ctag(&rems);
            responses.push(dav_proto::build_response(
                &dav_proto::collection_href(&list),
                dav_proto::collection_props(&list, &ctag),
                &requested,
            ));
            if depth == Depth::One {
                for rem in &rems {
                    let ics = dav_proto::render_reminder_vtodo(rem);
                    responses.push(dav_proto::build_response(
                        &dav_proto::item_href(&list, rem),
                        dav_proto::item_props(rem, &ics, false),
                        &requested,
                    ));
                }
            }
        }
        Route::Item {
            list: list_slug,
            item: item_slug,
        } => {
            let list = match find_list(broker, &list_slug).await {
                Ok(Some(l)) => l,
                Ok(None) => return HttpReply::text(404, "Not Found", "List not found."),
                Err(e) => return HttpReply::auth_error(e),
            };
            let rem = match find_reminder(broker, &list, &item_slug).await {
                Ok(Some(r)) => r,
                Ok(None) => return HttpReply::text(404, "Not Found", "Reminder not found."),
                Err(e) => return HttpReply::auth_error(e),
            };
            let ics = dav_proto::render_reminder_vtodo(&rem);
            responses.push(dav_proto::build_response(
                &dav_proto::item_href(&list, &rem),
                dav_proto::item_props(&rem, &ics, false),
                &requested,
            ));
        }
        Route::WellKnown | Route::NotFound => {
            return HttpReply::text(404, "Not Found", "Not found.");
        }
    }
    multistatus_reply(dav_proto::multistatus_xml(&responses))
}

async fn handle_report<H: Host>(
    broker: &Arc<Broker<H>>,
    client: &Client,
    route: Route,
    port: u16,
    body: &[u8],
) -> HttpReply {
    if let Err(e) = broker.dav_authorize_read(client).await {
        return HttpReply::auth_error(e);
    }
    let Route::Collection(list_slug) = route else {
        return HttpReply::text(404, "Not Found", "Collection not found.");
    };
    let list = match find_list(broker, &list_slug).await {
        Ok(Some(l)) => l,
        Ok(None) => return HttpReply::text(404, "Not Found", "List not found."),
        Err(e) => return HttpReply::auth_error(e),
    };
    let Some(report) = dav_proto::parse_report(body) else {
        return HttpReply::text(400, "Bad Request", "Invalid REPORT XML.");
    };
    let include_data = match &report.props {
        PropRequest::AllProp => true,
        PropRequest::Props(ps) => ps
            .iter()
            .any(|(ns, name)| ns == dav_proto::NS_CALDAV && name == "calendar-data"),
    };
    let mut responses = Vec::new();
    let mut read_items = Vec::new();

    match report.kind {
        ReportKind::CalendarMultiget => {
            let mut seen_paths = std::collections::HashSet::new();
            for raw_href in &report.hrefs {
                let Some(decoded) = dav_proto::normalize_href_path(raw_href, port) else {
                    responses.push(DavResponse {
                        href: raw_href.clone(),
                        ok_props: Vec::new(),
                        not_found_props: Vec::new(),
                        status_only: Some("HTTP/1.1 404 Not Found"),
                    });
                    continue;
                };
                if !seen_paths.insert(decoded.clone()) {
                    continue;
                }
                match dav_proto::route(&decoded) {
                    Route::Item {
                        list: h_list,
                        item: h_item,
                    } if h_list == dav_proto::list_slug(&list.guid) => {
                        match find_reminder(broker, &list, &h_item).await {
                            Ok(Some(rem)) => {
                                let ics = dav_proto::render_reminder_vtodo(&rem);
                                if include_data {
                                    read_items.push((rem.guid.clone(), rem.title.clone()));
                                }
                                responses.push(dav_proto::build_response(
                                    &dav_proto::item_href(&list, &rem),
                                    dav_proto::item_props(&rem, &ics, include_data),
                                    &report.props,
                                ));
                            }
                            Ok(None) => responses.push(DavResponse {
                                href: raw_href.clone(),
                                ok_props: Vec::new(),
                                not_found_props: Vec::new(),
                                status_only: Some("HTTP/1.1 404 Not Found"),
                            }),
                            Err(e) => return HttpReply::auth_error(e),
                        }
                    }
                    _ => responses.push(DavResponse {
                        href: raw_href.clone(),
                        ok_props: Vec::new(),
                        not_found_props: Vec::new(),
                        status_only: Some("HTTP/1.1 404 Not Found"),
                    }),
                }
            }
        }
        ReportKind::CalendarQuery => {
            let rems = match broker.dav_read_reminders(list.guid.clone()).await {
                Ok(r) => r,
                Err(e) => return HttpReply::auth_error(e),
            };
            for rem in &rems {
                let ics = dav_proto::render_reminder_vtodo(rem);
                if include_data {
                    read_items.push((rem.guid.clone(), rem.title.clone()));
                }
                responses.push(dav_proto::build_response(
                    &dav_proto::item_href(&list, rem),
                    dav_proto::item_props(rem, &ics, include_data),
                    &report.props,
                ));
            }
        }
        ReportKind::Other => {
            return HttpReply::text(501, "Not Implemented", "Unsupported REPORT type.");
        }
    }

    broker.dav_record_read(client, read_items);
    multistatus_reply(dav_proto::multistatus_xml(&responses))
}

async fn handle_get<H: Host>(broker: &Arc<Broker<H>>, client: &Client, route: Route) -> HttpReply {
    if let Err(e) = broker.dav_authorize_read(client).await {
        return HttpReply::auth_error(e);
    }
    let Route::Item {
        list: list_slug,
        item: item_slug,
    } = route
    else {
        return HttpReply::text(404, "Not Found", "Not found.");
    };
    let list = match find_list(broker, &list_slug).await {
        Ok(Some(l)) => l,
        Ok(None) => return HttpReply::text(404, "Not Found", "List not found."),
        Err(e) => return HttpReply::auth_error(e),
    };
    let rem = match find_reminder(broker, &list, &item_slug).await {
        Ok(Some(r)) => r,
        Ok(None) => return HttpReply::text(404, "Not Found", "Reminder not found."),
        Err(e) => return HttpReply::auth_error(e),
    };
    let ics = dav_proto::render_reminder_vtodo(&rem);
    let etag = dav_proto::reminder_etag(&rem);
    broker.dav_record_read(client, vec![(rem.guid.clone(), rem.title.clone())]);
    HttpReply {
        status: 200,
        reason: "OK",
        content_type: Some("text/calendar; charset=utf-8"),
        extra_headers: vec![("ETag".into(), etag)],
        body: ics.into_bytes(),
        head_only: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::broker::{key_hash, new_key, ApprovalView, TURNED_DOWN_LIMIT};
    use base64::Engine;
    use quince_core::connections::{Level, Paused};
    use quince_core::Library;
    use quince_sync::library_lock::LibraryLock;
    use std::sync::Mutex;

    struct TestHost {
        library: LibraryLock,
        paused: Mutex<Vec<String>>,
    }

    impl Host for TestHost {
        fn library(&self) -> &LibraryLock {
            &self.library
        }
        fn changed(&self, _services: &[&str]) {}
        fn asked(&self, _approval: &ApprovalView) {}
        fn settled(&self, _approval: i64) {}
        fn using(&self, _client: &Client, _service: &str) {}
        fn activity(&self) {}
        fn paused(&self, client: &Client) {
            self.paused.lock().unwrap().push(client.id.clone());
        }
    }

    fn setup_library() -> (Library, String, String) {
        let mut l = Library::in_memory().unwrap();
        l.put_reminder_lists(&[
            ReminderList {
                guid: "List/ICLOUD-1".into(),
                title: "Work".into(),
                colour: Some("#FF383C".into()),
                enabled: true,
                ..Default::default()
            },
            ReminderList {
                guid: "quince:dav:nextcloud:L1".into(),
                title: "Nextcloud Tasks".into(),
                enabled: true,
                ..Default::default()
            },
        ])
        .unwrap();
        l.put_reminders(&[
            Reminder {
                guid: "Reminder/R1".into(),
                list_guid: "List/ICLOUD-1".into(),
                title: "Ship PR 1".into(),
                notes: Some("Read-only first".into()),
                priority: 1,
                flagged: true,
                ..Default::default()
            },
            Reminder {
                guid: "quince:dav:nextcloud:R9".into(),
                list_guid: "quince:dav:nextcloud:L1".into(),
                title: "Must not leak".into(),
                ..Default::default()
            },
        ])
        .unwrap();
        let (dav_id, dav_key) = new_key();
        l.connection_add(&dav_id, "Thunderbird", Kind::Dav, &key_hash(&dav_key), 100)
            .unwrap();
        l.connection_set_level(&dav_id, "reminders", Level::Read)
            .unwrap();
        let (mcp_id, mcp_key) = new_key();
        l.connection_add(&mcp_id, "Claude", Kind::Mcp, &key_hash(&mcp_key), 100)
            .unwrap();
        l.connection_set_level(&mcp_id, "reminders", Level::Read)
            .unwrap();
        (l, dav_key, mcp_key)
    }

    fn basic_header(pass: &str) -> String {
        let tok = base64::engine::general_purpose::STANDARD.encode(format!("skykeep:{pass}"));
        format!("Authorization: Basic {tok}\r\n")
    }

    async fn send_raw(port: u16, raw: &str) -> (String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(raw.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (
            String::from_utf8_lossy(&buf[..split]).into_owned(),
            String::from_utf8_lossy(&buf[split + 4..]).into_owned(),
        )
    }

    async fn send_dav(
        port: u16,
        method: &str,
        path: &str,
        auth: Option<&str>,
        extra: &str,
        body: &str,
    ) -> (String, String) {
        let auth_hdr = auth.map(basic_header).unwrap_or_default();
        let raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth_hdr}{extra}Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        send_raw(port, &raw).await
    }

    #[tokio::test]
    async fn thunderbird_discovery_sync_and_dav_exclusion() {
        let (lib, dav_key, _mcp_key) = setup_library();
        let broker = Broker::new(TestHost {
            library: LibraryLock::new(lib, None),
            paused: Mutex::new(Vec::new()),
        });
        let srv = DavServer::bind(broker, 0).unwrap();
        let port = srv.port();

        // OPTIONS
        let (h, _) = send_dav(port, "OPTIONS", "/dav/", None, "", "").await;
        assert!(h.starts_with("HTTP/1.1 200 OK"), "{h}");
        assert!(
            h.contains("DAV: 1, calendar-access\r\n") || h.ends_with("DAV: 1, calendar-access"),
            "{h}"
        );
        assert!(
            h.contains("Allow: OPTIONS, GET, HEAD, PROPFIND, REPORT"),
            "{h}"
        );
        assert!(!h.contains("PUT") && !h.contains("DELETE"), "{h}");

        // .well-known redirect
        let (h, _) = send_dav(
            port,
            "PROPFIND",
            "/.well-known/caldav",
            Some(&dav_key),
            "",
            "",
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 301"), "{h}");

        // Root -> principal -> home-set -> lists (with Thunderbird's same-origin Origin header)
        let origin = format!("Origin: http://127.0.0.1:{port}\r\n");
        let pf_principal = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;
        let (h, b) = send_dav(
            port,
            "PROPFIND",
            "/dav/",
            Some(&dav_key),
            &format!("Depth: 0\r\n{origin}"),
            pf_principal,
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 207"), "{h}");
        assert!(h.contains("X-Content-Type-Options: nosniff"), "{h}");
        assert!(b.contains("/dav/principals/skykeep/"), "{b}");

        let pf_home = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>"#;
        let (h, b) = send_dav(
            port,
            "PROPFIND",
            "/dav/principals/skykeep/",
            Some(&dav_key),
            &format!("Depth: 0\r\n{origin}"),
            pf_home,
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 207"), "{h}");
        assert!(b.contains("/dav/calendars/skykeep/"), "{b}");

        let pf_lists = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:i="http://apple.com/ns/ical/"><d:prop><d:displayname/><c:supported-calendar-component-set/><cs:getctag/><i:calendar-color/></d:prop></d:propfind>"#;
        let (h, b) = send_dav(
            port,
            "PROPFIND",
            "/dav/calendars/skykeep/",
            Some(&dav_key),
            &format!("Depth: 1\r\n{origin}"),
            pf_lists,
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 207"), "{h}");
        assert!(
            b.contains("ICLOUD-1") && b.contains("Work") && b.contains("VTODO"),
            "{b}"
        );
        assert!(
            !b.contains("Nextcloud") && !b.contains("quince:dav:"),
            "external DAV list must be excluded: {b}"
        );
        assert!(
            !b.contains("sync-token"),
            "sync-token must not be advertised until incremental sync lands: {b}"
        );

        // sync-collection is refused with 501 rather than dumping the list without deletions.
        let sc = r#"<d:sync-collection xmlns:d="DAV:"><d:sync-token/><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"#;
        let (h, _) = send_dav(
            port,
            "REPORT",
            "/dav/calendars/skykeep/ICLOUD-1/",
            Some(&dav_key),
            &origin,
            sc,
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 501"), "{h}");

        // Thunderbird's parallel discovery PUT /dav/ probe returns 405 rather than recording a denied write.
        let (h, _) = send_dav(port, "PUT", "/dav/", Some(&dav_key), &origin, "").await;
        assert!(h.starts_with("HTTP/1.1 405"), "{h}");

        // REPORT calendar-query and multiget
        let q = r#"<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop></c:calendar-query>"#;
        let (h, b) = send_dav(
            port,
            "REPORT",
            "/dav/calendars/skykeep/ICLOUD-1/",
            Some(&dav_key),
            &origin,
            q,
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 207"), "{h}");
        assert!(b.contains("SUMMARY:Ship PR 1"), "{b}");

        let mg = format!(
            r#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><d:href>http://127.0.0.1:{port}/dav/calendars/skykeep/ICLOUD-1/R1.ics</d:href><d:href>/dav/calendars/skykeep/ICLOUD-1/R1.ics</d:href><d:href>/dav/calendars/skykeep/ICLOUD-1/R1.ics</d:href><d:href>/dav/calendars/skykeep/ICLOUD-1/MISSING.ics</d:href></c:calendar-multiget>"#
        );
        let (h, b) = send_dav(
            port,
            "REPORT",
            "/dav/calendars/skykeep/ICLOUD-1/",
            Some(&dav_key),
            &origin,
            &mg,
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 207"), "{h}");
        assert!(
            b.contains("Ship PR 1") && b.contains("404 Not Found"),
            "{b}"
        );
        assert_eq!(
            b.matches("R1.ics").count(),
            1,
            "duplicate hrefs must collapse to one response: {b}"
        );

        // GET / HEAD
        let (h, b) = send_dav(
            port,
            "GET",
            "/dav/calendars/skykeep/ICLOUD-1/R1.ics",
            Some(&dav_key),
            "",
            "",
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 200") && h.contains("ETag:"), "{h}");
        assert!(b.contains("BEGIN:VTODO"), "{b}");
        let (h, b) = send_dav(
            port,
            "HEAD",
            "/dav/calendars/skykeep/ICLOUD-1/R1.ics",
            Some(&dav_key),
            "",
            "",
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 200") && b.is_empty(), "{h}");

        srv.shutdown().await;
    }

    #[tokio::test]
    async fn rejects_bad_host_origin_auth_paused_and_limit() {
        let (lib, dav_key, mcp_key) = setup_library();
        let broker = Broker::new(TestHost {
            library: LibraryLock::new(lib, None),
            paused: Mutex::new(Vec::new()),
        });
        let srv = DavServer::bind(Arc::clone(&broker), 0).unwrap();
        let port = srv.port();

        // Host & Origin defenses (DNS rebinding / browser CSRF)
        for bad in [
            format!("GET /dav/ HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n"),
            format!("GET /dav/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nHost: evil.example\r\n\r\n"),
            "GET /dav/ HTTP/1.0\r\n\r\n".to_string(),
            format!("PROPFIND /dav/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\n\r\n"),
            format!("PROPFIND /dav/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: null\r\n\r\n"),
            format!("PROPFIND /dav/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:9999\r\n\r\n"),
        ] {
            let (h, _) = send_raw(port, &bad).await;
            assert!(h.starts_with("HTTP/1.1 403"), "{bad}: {h}");
            assert!(!h.contains("Access-Control"), "{h}");
        }

        // Transfer-Encoding is refused instead of treated as an empty body.
        let chunked = format!(
            "PROPFIND /dav/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
        );
        let (h, _) = send_raw(port, &chunked).await;
        assert!(h.starts_with("HTTP/1.1 501"), "{h}");

        // Missing password, wrong password, and MCP key are all 401 with Connection: close.
        for auth in [None, Some("wrong"), Some(mcp_key.as_str())] {
            let (h, _) = send_dav(
                port,
                "PROPFIND",
                "/dav/",
                auth,
                "Depth: 0\r\n",
                "<d:propfind/>",
            )
            .await;
            assert!(h.starts_with("HTTP/1.1 401"), "{auth:?}: {h}");
            assert!(h.contains("Connection: close"), "{h}");
        }

        // Paused client gets 503 + Retry-After.
        let id = crate::broker::key_id(&dav_key).unwrap().to_string();
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_pause(&id, Paused::You, 200)
            .unwrap();
        let (h, _) = send_dav(
            port,
            "PROPFIND",
            "/dav/",
            Some(&dav_key),
            "Depth: 0\r\n",
            "",
        )
        .await;
        assert!(
            h.starts_with("HTTP/1.1 503") && h.contains("Retry-After:"),
            "{h}"
        );

        // Resume and hit TURNED_DOWN_LIMIT via disallowed PUTs -> pauses with 503 + Retry-After.
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_resume(&id, 201)
            .unwrap();
        for i in 0..TURNED_DOWN_LIMIT {
            let (h, _) = send_dav(
                port,
                "PUT",
                "/dav/calendars/skykeep/ICLOUD-1/new.ics",
                Some(&dav_key),
                "",
                "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n",
            )
            .await;
            if i + 1 < TURNED_DOWN_LIMIT {
                assert!(h.starts_with("HTTP/1.1 403"), "attempt {i}: {h}");
            } else {
                assert!(
                    h.starts_with("HTTP/1.1 503") && h.contains("Retry-After:"),
                    "attempt {i} should pause: {h}"
                );
            }
        }

        // Port conflict returns AddrInUse cleanly.
        let conflict = DavServer::bind(Arc::clone(&broker), port);
        assert_eq!(
            conflict.err().map(|e| e.kind()),
            Some(std::io::ErrorKind::AddrInUse)
        );

        // Removed client returns 401 and records old_key_at.
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_remove(&id, 300)
            .unwrap();
        let (h, _) = send_dav(
            port,
            "PROPFIND",
            "/dav/",
            Some(&dav_key),
            "Depth: 0\r\n",
            "",
        )
        .await;
        assert!(h.starts_with("HTTP/1.1 401"), "{h}");
        let mut stored = None;
        for _ in 0..20 {
            let id_q = id.clone();
            stored = broker
                .host()
                .library()
                .read(move |l| l.connection(&id_q))
                .await
                .unwrap();
            if stored.as_ref().is_some_and(|c| c.old_key_at.is_some()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(stored.unwrap().old_key_at.is_some());

        srv.shutdown().await;
        // Shutdown waits for the accept loop to drop TcpListener, so the same port binds immediately.
        let rebound = DavServer::bind(Arc::clone(&broker), port).unwrap();
        assert_eq!(rebound.port(), port);
        rebound.shutdown().await;
    }

    #[tokio::test]
    async fn auth_precedes_body_read_off_polls_do_not_pause_and_shutdown_aborts_inflight() {
        let (lib, dav_key, _mcp_key) = setup_library();
        let broker = Broker::new(TestHost {
            library: LibraryLock::new(lib, None),
            paused: Mutex::new(Vec::new()),
        });
        let srv = DavServer::bind(Arc::clone(&broker), 0).unwrap();
        let port = srv.port();

        // Unauthenticated request claiming a 200 KiB body with zero body bytes sent must get 401
        // immediately rather than blocking on BODY_TIMEOUT.
        let unauth_slow = format!(
            "PROPFIND /dav/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 200000\r\n\r\n"
        );
        let (h, _) = tokio::time::timeout(Duration::from_secs(2), send_raw(port, &unauth_slow))
            .await
            .expect("unauthenticated request must not wait for body");
        assert!(h.starts_with("HTTP/1.1 401"), "{h}");

        // With Reminders set to Off, repeated background polls return 403 without pausing the
        // connection or spamming Activity.
        let id = crate::broker::key_id(&dav_key).unwrap().to_string();
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_set_level(&id, "reminders", Level::Off)
            .unwrap();
        for i in 0..(TURNED_DOWN_LIMIT + 5) {
            let (h, _) = send_dav(
                port,
                "PROPFIND",
                "/dav/calendars/skykeep/",
                Some(&dav_key),
                "Depth: 1\r\n",
                "",
            )
            .await;
            assert!(h.starts_with("HTTP/1.1 403"), "poll {i}: {h}");
        }
        let stored = broker
            .host()
            .library()
            .lock()
            .await
            .connection(&id)
            .unwrap()
            .unwrap();
        assert!(
            stored.paused_at.is_none(),
            "Off polls must not pause client"
        );
        let lines = broker
            .host()
            .library()
            .lock()
            .await
            .activities(Some(&id), None, 20)
            .unwrap();
        assert!(
            lines.is_empty(),
            "Off polls must not write Activity lines: {lines:?}"
        );

        // Fill all connection slots with idle peers; an extra socket is dropped immediately, and
        // shutdown() stops all in-flight handlers without waiting for HEAD_TIMEOUT.
        let mut held = Vec::with_capacity(MAX_CONNECTIONS);
        for _ in 0..MAX_CONNECTIONS {
            held.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
        }
        // Let the accept loop acquire all permits.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut overflow = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut buf = Vec::new();
        let read_res = tokio::time::timeout(Duration::from_secs(2), overflow.read_to_end(&mut buf))
            .await
            .expect("excess connection must be closed promptly");
        assert!(read_res.is_ok() && buf.is_empty());

        tokio::time::timeout(Duration::from_secs(2), srv.shutdown())
            .await
            .expect("shutdown must abort in-flight handlers promptly");
        drop(held);
    }

    #[tokio::test]
    async fn rechecks_client_after_reading_body_for_off_pause_and_remove() {
        let (lib, dav_key, _mcp_key) = setup_library();
        let broker = Broker::new(TestHost {
            library: LibraryLock::new(lib, None),
            paused: Mutex::new(Vec::new()),
        });
        let srv = DavServer::bind(Arc::clone(&broker), 0).unwrap();
        let port = srv.port();
        let id = crate::broker::key_id(&dav_key).unwrap().to_string();
        let body = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:displayname/></d:prop></d:propfind>"#;
        let split = body.len() / 2;

        async fn start_split(port: u16, dav_key: &str, body: &str, split: usize) -> TcpStream {
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let auth = basic_header(dav_key);
            let head = format!(
                "PROPFIND /dav/calendars/skykeep/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Depth: 0\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                &body[..split]
            );
            s.write_all(head.as_bytes()).await.unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
            s
        }

        async fn finish_split(mut s: TcpStream, rest: &str) -> String {
            s.write_all(rest.as_bytes()).await.unwrap();
            let mut buf = Vec::new();
            s.read_to_end(&mut buf).await.unwrap();
            String::from_utf8_lossy(&buf).into_owned()
        }

        // 1. Turned Off mid-body -> 403 immediately.
        let s = start_split(port, &dav_key, body, split).await;
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_set_level(&id, "reminders", Level::Off)
            .unwrap();
        let resp = finish_split(s, &body[split..]).await;
        assert!(resp.starts_with("HTTP/1.1 403"), "{resp}");

        // 2. Paused mid-body -> 503 with Retry-After immediately.
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_set_level(&id, "reminders", Level::Read)
            .unwrap();
        let s = start_split(port, &dav_key, body, split).await;
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_pause(&id, Paused::You, 200)
            .unwrap();
        let resp = finish_split(s, &body[split..]).await;
        assert!(
            resp.starts_with("HTTP/1.1 503") && resp.contains("Retry-After:"),
            "{resp}"
        );

        // 3. Removed mid-body -> 401 immediately.
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_resume(&id, 201)
            .unwrap();
        let s = start_split(port, &dav_key, body, split).await;
        broker
            .host()
            .library()
            .lock()
            .await
            .connection_remove(&id, 300)
            .unwrap();
        let resp = finish_split(s, &body[split..]).await;
        assert!(resp.starts_with("HTTP/1.1 401"), "{resp}");

        srv.shutdown().await;
    }
}
