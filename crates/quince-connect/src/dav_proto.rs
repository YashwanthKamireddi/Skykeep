//! Pure CalDAV (`VTODO`) HTTP, XML, and iCalendar parsing/rendering with zero I/O.
//!
//! Kept separate from [`crate::dav_server`] so every request parser, security check (`Host` and
//! `Origin`), XML builder, and `VTODO` formatter can be tested directly without sockets or disk.

use std::collections::HashSet;

use base64::Engine;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::NsReader;
use quince_core::reminders::{Reminder, ReminderList};
use sha2::{Digest, Sha256};

use crate::times;

pub const NS_DAV: &str = "DAV:";
pub const NS_CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
pub const NS_CS: &str = "http://calendarserver.org/ns/";
pub const NS_APPLE: &str = "http://apple.com/ns/ical/";

pub const DAV_ROOT: &str = "/dav/";
pub const PRINCIPAL_HREF: &str = "/dav/principals/skykeep/";
pub const HOME_HREF: &str = "/dav/calendars/skykeep/";
pub const DAV_USERNAME: &str = "skykeep";

/// Limits enforced on incoming HTTP heads and bodies.
pub const MAX_HEADER_LINES: usize = 64;
pub const MAX_HEADER_LINE_BYTES: usize = 8192;
pub const MAX_BODY_BYTES: usize = 256 * 1024;
/// Maximum distinct properties requested in a single `PROPFIND` or `REPORT`.
pub const MAX_REQUESTED_PROPS: usize = 64;

/// A validated HTTP request head targeting the loopback CalDAV server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DavRequestHead {
    pub method: String,
    pub path: String,
    pub depth: Depth,
    pub content_length: usize,
    pub basic_auth: Option<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Zero,
    One,
}

/// Rejection emitted during head parsing before any handler runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpReject {
    pub status: u16,
    pub reason: &'static str,
    pub message: &'static str,
}

impl HttpReject {
    pub const BAD_REQUEST: Self = Self {
        status: 400,
        reason: "Bad Request",
        message: "Malformed HTTP request.",
    };
    pub const FORBIDDEN_HOST: Self = Self {
        status: 403,
        reason: "Forbidden",
        message: "Invalid Host header.",
    };
    pub const FORBIDDEN_ORIGIN: Self = Self {
        status: 403,
        reason: "Forbidden",
        message: "Cross-origin requests are not accepted.",
    };
    pub const NOT_IMPLEMENTED: Self = Self {
        status: 501,
        reason: "Not Implemented",
        message: "Transfer-Encoding is not supported; send Content-Length.",
    };
    pub const TOO_LARGE: Self = Self {
        status: 413,
        reason: "Payload Too Large",
        message: "Request body exceeds limit.",
    };
}

/// A parsed CalDAV route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    WellKnown,
    Root,
    Principal,
    Home,
    Collection(String),
    Item { list: String, item: String },
    NotFound,
}

/// What properties a `PROPFIND` or `REPORT` asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropRequest {
    AllProp,
    Props(Vec<(String, String)>),
}

/// Parsed `REPORT` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportKind {
    CalendarQuery,
    CalendarMultiget,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportRequest {
    pub kind: ReportKind,
    pub hrefs: Vec<String>,
    pub props: PropRequest,
}

/// One `<d:response>` entry in a `207 Multi-Status` answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DavResponse {
    pub href: String,
    pub ok_props: Vec<(String, String, String)>,
    pub not_found_props: Vec<(String, String)>,
    pub status_only: Option<&'static str>,
}

/// Constant-time byte comparison for `Host` and auth values.
#[must_use]
pub fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn header_values<'a>(lines: &'a [String], name: &str) -> Vec<&'a str> {
    lines
        .iter()
        .skip(1)
        .filter_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then_some(v.trim())
        })
        .collect()
}

/// Parse and validate an HTTP/1.x request head for `127.0.0.1:<port>` or `localhost:<port>`.
///
/// Rejects missing, duplicate, or unexpected `Host` headers (DNS rebinding defense). Permits an
/// absent `Origin` or an exact same-origin `http://<Host>` (which Gecko/Thunderbird's
/// `ContentPrincipal` attaches to `PROPFIND`/`REPORT`), while rejecting cross-origin, `null`,
/// other-port, `https://`, and duplicate `Origin` headers (web page CSRF defense).
pub fn parse_request_head(
    lines: &[String],
    expected_port: u16,
) -> Result<DavRequestHead, HttpReject> {
    let first = lines.first().ok_or(HttpReject::BAD_REQUEST)?;
    let mut parts = first.split_whitespace();
    let method = parts
        .next()
        .ok_or(HttpReject::BAD_REQUEST)?
        .to_ascii_uppercase();
    let target = parts.next().ok_or(HttpReject::BAD_REQUEST)?;
    let _version = parts.next().ok_or(HttpReject::BAD_REQUEST)?;

    // Require exactly one Host header matching `127.0.0.1:<port>` or `localhost:<port>`.
    let ipv4_host = format!("127.0.0.1:{expected_port}");
    let name_host = format!("localhost:{expected_port}");
    let normalized_host = match header_values(lines, "host").as_slice() {
        [host] => {
            let lower = host.to_ascii_lowercase();
            let valid = same_bytes(host.as_bytes(), ipv4_host.as_bytes())
                || same_bytes(lower.as_bytes(), name_host.as_bytes());
            if !valid {
                return Err(HttpReject::FORBIDDEN_HOST);
            }
            lower
        }
        _ => return Err(HttpReject::FORBIDDEN_HOST),
    };

    // Permit no Origin, or the exact same-origin `http://<Host>` that Gecko/Thunderbird attaches.
    // Refuse cross-origin web pages, `Origin: null`, other ports, `https://`, and duplicates.
    let expected_origin = format!("http://{normalized_host}");
    match header_values(lines, "origin").as_slice() {
        [] => {}
        [origin]
            if same_bytes(
                origin.to_ascii_lowercase().as_bytes(),
                expected_origin.as_bytes(),
            ) => {}
        _ => return Err(HttpReject::FORBIDDEN_ORIGIN),
    }

    let raw_path = target.split('?').next().unwrap_or(target);
    let path = percent_decode(raw_path).ok_or(HttpReject::BAD_REQUEST)?;
    if !path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(HttpReject::BAD_REQUEST);
    }
    if path.split('/').any(|seg| seg == "..") {
        return Err(HttpReject::BAD_REQUEST);
    }

    let depth = match header_values(lines, "depth").first().copied() {
        Some("0") => Depth::Zero,
        _ => Depth::One,
    };

    if !header_values(lines, "transfer-encoding").is_empty() {
        return Err(HttpReject::NOT_IMPLEMENTED);
    }

    let content_length = match header_values(lines, "content-length").as_slice() {
        [] => 0,
        [raw] => raw.parse::<usize>().map_err(|_| HttpReject::BAD_REQUEST)?,
        _ => return Err(HttpReject::BAD_REQUEST),
    };
    if content_length > MAX_BODY_BYTES {
        return Err(HttpReject::TOO_LARGE);
    }

    let basic_auth = header_values(lines, "authorization")
        .first()
        .and_then(|v| parse_basic_auth(v));

    Ok(DavRequestHead {
        method,
        path,
        depth,
        content_length,
        basic_auth,
    })
}

/// Decode `Authorization: Basic <base64(user:password)>`.
#[must_use]
pub fn parse_basic_auth(header: &str) -> Option<(String, String)> {
    let (scheme, rest) = header.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(rest.trim())
        .ok()?;
    let text = String::from_utf8(decoded).ok()?;
    let (user, pass) = text.split_once(':')?;
    if user.is_empty() {
        return None;
    }
    Some((user.to_string(), pass.to_string()))
}

/// Percent-decode a UTF-8 URL path segment.
#[must_use]
pub fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-encode a single path segment (RFC 3986 unreserved characters left bare).
#[must_use]
pub fn encode_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for b in seg.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

/// Normalize a `REPORT` `<d:href>` into a decoded path-absolute route.
///
/// Accepts either a path-absolute href (`/dav/...`) or an absolute loopback HTTP URL targeting
/// `expected_port` (`http://127.0.0.1:<port>/...` or `http://localhost:<port>/...`), stripping
/// any `?query`, percent-decoding, and rejecting traversal or non-loopback origins.
#[must_use]
pub fn normalize_href_path(raw_href: &str, expected_port: u16) -> Option<String> {
    let stripped = if raw_href.starts_with('/') {
        raw_href
    } else {
        let ipv4 = format!("http://127.0.0.1:{expected_port}");
        let name = format!("http://localhost:{expected_port}");
        let rest = [ipv4.as_str(), name.as_str()]
            .into_iter()
            .find_map(|prefix| {
                let head = raw_href.get(..prefix.len())?;
                head.eq_ignore_ascii_case(prefix)
                    .then(|| &raw_href[prefix.len()..])
            })?;
        if !rest.starts_with('/') {
            return None;
        }
        rest
    };
    let raw_path = stripped.split('?').next().unwrap_or(stripped);
    let path = percent_decode(raw_path)?;
    if !path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return None;
    }
    if path.split('/').any(|seg| seg == "..") {
        return None;
    }
    Some(path)
}

/// Map a decoded path to a CalDAV route.
#[must_use]
pub fn route(path: &str) -> Route {
    if matches!(path, "/.well-known/caldav" | "/.well-known/caldav/") {
        return Route::WellKnown;
    }
    if matches!(path, "/" | "/dav" | "/dav/") {
        return Route::Root;
    }
    if matches!(path, PRINCIPAL_HREF) || path == PRINCIPAL_HREF.trim_end_matches('/') {
        return Route::Principal;
    }
    if matches!(path, HOME_HREF) || path == HOME_HREF.trim_end_matches('/') {
        return Route::Home;
    }
    let Some(rest) = path.strip_prefix(HOME_HREF) else {
        return Route::NotFound;
    };
    let parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    match parts.as_slice() {
        [list] if is_safe_segment(list) => Route::Collection((*list).to_string()),
        [list, file] if is_safe_segment(list) && is_safe_segment(file) => {
            if let Some(item) = file.strip_suffix(".ics") {
                if !item.is_empty() {
                    return Route::Item {
                        list: (*list).to_string(),
                        item: item.to_string(),
                    };
                }
            }
            Route::NotFound
        }
        _ => Route::NotFound,
    }
}

fn is_safe_segment(seg: &str) -> bool {
    !seg.is_empty() && !seg.contains('/') && !seg.contains('\\') && seg != "." && seg != ".."
}

/// Strip `List/` or `Reminder/` prefix so collection/item URLs stay flat.
#[must_use]
pub fn list_slug(guid: &str) -> &str {
    guid.strip_prefix("List/").unwrap_or(guid)
}

#[must_use]
pub fn reminder_slug(guid: &str) -> &str {
    guid.strip_prefix("Reminder/").unwrap_or(guid)
}

#[must_use]
pub fn collection_href(list: &ReminderList) -> String {
    format!("{HOME_HREF}{}/", encode_segment(list_slug(&list.guid)))
}

#[must_use]
pub fn item_href(list: &ReminderList, rem: &Reminder) -> String {
    format!(
        "{}{}.ics",
        collection_href(list),
        encode_segment(reminder_slug(&rem.guid))
    )
}

fn resolved_ns(res: ResolveResult<'_>) -> String {
    match res {
        ResolveResult::Bound(ns) => ns.as_ref().to_string(),
        _ => String::new(),
    }
}

/// Record a requested `(namespace, local-name)` pair, deduplicating repeats and enforcing
/// [`MAX_REQUESTED_PROPS`].
fn push_prop(props: &mut Vec<(String, String)>, ns: String, local: String) -> bool {
    if props
        .iter()
        .any(|(ens, elocal)| ens == &ns && elocal == &local)
    {
        return true;
    }
    if props.len() >= MAX_REQUESTED_PROPS {
        return false;
    }
    props.push((ns, local));
    true
}

/// Parse a `PROPFIND` XML body (empty body means `allprop`, per RFC 4918 §9.1).
#[must_use]
pub fn parse_propfind(xml: &[u8]) -> Option<PropRequest> {
    if xml.iter().all(u8::is_ascii_whitespace) {
        return Some(PropRequest::AllProp);
    }
    let xml_str = std::str::from_utf8(xml).ok()?;
    let mut reader = NsReader::from_str(xml_str);
    reader.config_mut().trim_text(true);
    let mut in_prop = false;
    let mut props = Vec::new();
    let mut depth = 0usize;
    loop {
        match reader.read_resolved_event() {
            Ok((res, Event::Start(e))) => {
                let ns = resolved_ns(res);
                let local = e.local_name().as_ref().to_string();
                depth += 1;
                if in_prop && depth == 3 {
                    if !push_prop(&mut props, ns, local) {
                        return None;
                    }
                } else if depth == 2 && ns == NS_DAV && local == "prop" {
                    in_prop = true;
                } else if depth == 2 && ns == NS_DAV && local == "allprop" {
                    return Some(PropRequest::AllProp);
                }
            }
            Ok((res, Event::Empty(e))) => {
                let ns = resolved_ns(res);
                let local = e.local_name().as_ref().to_string();
                if in_prop && depth == 2 {
                    if !push_prop(&mut props, ns, local) {
                        return None;
                    }
                } else if depth == 1 && ns == NS_DAV && local == "allprop" {
                    return Some(PropRequest::AllProp);
                }
            }
            Ok((_, Event::End(_))) => {
                if in_prop && depth == 2 {
                    in_prop = false;
                }
                depth = depth.saturating_sub(1);
            }
            Ok((_, Event::Eof)) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    if props.is_empty() {
        Some(PropRequest::AllProp)
    } else {
        Some(PropRequest::Props(props))
    }
}

/// Parse a `REPORT` XML body (`calendar-multiget`, `calendar-query`).
#[must_use]
pub fn parse_report(xml: &[u8]) -> Option<ReportRequest> {
    if xml.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    let xml_str = std::str::from_utf8(xml).ok()?;
    let mut reader = NsReader::from_str(xml_str);
    reader.config_mut().trim_text(true);
    let mut kind: Option<ReportKind> = None;
    let mut hrefs = Vec::new();
    let mut seen_hrefs = HashSet::new();
    let mut props = Vec::new();
    let mut in_prop = false;
    let mut in_href = false;
    let mut href_buf = String::new();
    let mut depth = 0usize;
    loop {
        match reader.read_resolved_event() {
            Ok((res, Event::Start(e))) => {
                let ns = resolved_ns(res);
                let local = e.local_name().as_ref().to_string();
                depth += 1;
                if depth == 1 {
                    kind = Some(match (ns.as_str(), local.as_str()) {
                        (NS_CALDAV, "calendar-query") => ReportKind::CalendarQuery,
                        (NS_CALDAV, "calendar-multiget") => ReportKind::CalendarMultiget,
                        _ => ReportKind::Other,
                    });
                } else if in_prop && depth == 3 {
                    if !push_prop(&mut props, ns, local) {
                        return None;
                    }
                } else if depth == 2 && ns == NS_DAV && local == "prop" {
                    in_prop = true;
                } else if ns == NS_DAV && local == "href" {
                    in_href = true;
                    href_buf.clear();
                }
            }
            Ok((res, Event::Empty(e))) => {
                let ns = resolved_ns(res);
                let local = e.local_name().as_ref().to_string();
                if in_prop && depth == 2 && !push_prop(&mut props, ns, local) {
                    return None;
                }
            }
            Ok((_, Event::Text(t))) if in_href => {
                href_buf.push_str(&t.xml10_content());
            }
            Ok((_, Event::GeneralRef(r))) if in_href => {
                if let Ok(Some(ch)) = r.resolve_char_ref() {
                    href_buf.push(ch);
                } else {
                    match r.as_ref() {
                        "amp" => href_buf.push('&'),
                        "lt" => href_buf.push('<'),
                        "gt" => href_buf.push('>'),
                        "quot" => href_buf.push('"'),
                        "apos" => href_buf.push('\''),
                        _ => {}
                    }
                }
            }
            Ok((res, Event::End(e))) => {
                let ns = resolved_ns(res);
                let local = e.local_name().as_ref().to_string();
                if in_href && ns == NS_DAV && local == "href" {
                    let trimmed = href_buf.trim();
                    if !trimmed.is_empty() && seen_hrefs.insert(trimmed.to_string()) {
                        hrefs.push(trimmed.to_string());
                    }
                    in_href = false;
                } else if in_prop && depth == 2 {
                    in_prop = false;
                }
                depth = depth.saturating_sub(1);
            }
            Ok((_, Event::Eof)) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    let kind = kind?;
    let prop_req = if props.is_empty() {
        PropRequest::AllProp
    } else {
        PropRequest::Props(props)
    };
    Some(ReportRequest {
        kind,
        hrefs,
        props: prop_req,
    })
}

/// Characters disallowed in XML 1.0 text and RFC 5545 `TEXT` values (keeps tab, LF, CR).
fn is_disallowed_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x00..=0x08 | 0x0B | 0x0C | 0x0E..=0x1F | 0x7F | 0xFFFE | 0xFFFF
    )
}

/// Escape XML text and attribute content, stripping XML-disallowed characters.
#[must_use]
pub fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if is_disallowed_char(ch) {
            continue;
        }
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn unknown_prop_tag(ns: &str, name: &str) -> String {
    match ns {
        NS_DAV => format!("<d:{name}/>"),
        NS_CALDAV => format!("<c:{name}/>"),
        NS_CS => format!("<cs:{name}/>"),
        NS_APPLE => format!("<i:{name}/>"),
        "" => format!("<{name}/>"),
        other => format!("<{name} xmlns=\"{}\"/>", xml_escape(other)),
    }
}

/// Build a `<d:response>` splitting found vs missing requested properties.
#[must_use]
pub fn build_response(
    href: &str,
    available: Vec<(String, String, String)>,
    requested: &PropRequest,
) -> DavResponse {
    match requested {
        PropRequest::AllProp => DavResponse {
            href: href.to_string(),
            ok_props: available,
            not_found_props: Vec::new(),
            status_only: None,
        },
        PropRequest::Props(list) => {
            let mut ok_props = Vec::new();
            let mut not_found_props = Vec::new();
            for (ns, name) in list {
                if let Some(found) = available
                    .iter()
                    .find(|(ans, an, _)| ans == ns && an == name)
                {
                    ok_props.push(found.clone());
                } else {
                    not_found_props.push((ns.clone(), name.clone()));
                }
            }
            DavResponse {
                href: href.to_string(),
                ok_props,
                not_found_props,
                status_only: None,
            }
        }
    }
}

/// Render a `207 Multi-Status` XML body.
#[must_use]
pub fn multistatus_xml(responses: &[DavResponse]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\" \
         xmlns:cs=\"http://calendarserver.org/ns/\" xmlns:i=\"http://apple.com/ns/ical/\">",
    );
    for resp in responses {
        out.push_str("<d:response><d:href>");
        out.push_str(&xml_escape(&resp.href));
        out.push_str("</d:href>");
        if let Some(status) = resp.status_only {
            out.push_str("<d:status>");
            out.push_str(status);
            out.push_str("</d:status>");
        } else {
            if !resp.ok_props.is_empty() {
                out.push_str("<d:propstat><d:prop>");
                for (_, _, xml) in &resp.ok_props {
                    out.push_str(xml);
                }
                out.push_str("</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>");
            }
            if !resp.not_found_props.is_empty() {
                out.push_str("<d:propstat><d:prop>");
                for (ns, name) in &resp.not_found_props {
                    out.push_str(&unknown_prop_tag(ns, name));
                }
                out.push_str("</d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>");
            }
        }
        out.push_str("</d:response>");
    }
    out.push_str("</d:multistatus>");
    out
}

/// Property XML for PR 1 read-only privilege set.
pub const READ_ONLY_PRIVILEGES_XML: &str =
    "<d:current-user-privilege-set><d:privilege><d:read/></d:privilege></d:current-user-privilege-set>";

/// Properties exposed for the discovery root `/dav/`.
#[must_use]
pub fn root_props() -> Vec<(String, String, String)> {
    vec![
        (
            NS_DAV.into(),
            "resourcetype".into(),
            "<d:resourcetype><d:collection/></d:resourcetype>".into(),
        ),
        (
            NS_DAV.into(),
            "current-user-principal".into(),
            format!(
                "<d:current-user-principal><d:href>{}</d:href></d:current-user-principal>",
                xml_escape(PRINCIPAL_HREF)
            ),
        ),
    ]
}

/// Properties exposed for `/dav/principals/skykeep/`.
#[must_use]
pub fn principal_props() -> Vec<(String, String, String)> {
    vec![
        (
            NS_DAV.into(),
            "resourcetype".into(),
            "<d:resourcetype><d:principal/></d:resourcetype>".into(),
        ),
        (
            NS_DAV.into(),
            "displayname".into(),
            format!(
                "<d:displayname>{}</d:displayname>",
                xml_escape(DAV_USERNAME)
            ),
        ),
        (
            NS_DAV.into(),
            "current-user-principal".into(),
            format!(
                "<d:current-user-principal><d:href>{}</d:href></d:current-user-principal>",
                xml_escape(PRINCIPAL_HREF)
            ),
        ),
        (
            NS_DAV.into(),
            "principal-URL".into(),
            format!(
                "<d:principal-URL><d:href>{}</d:href></d:principal-URL>",
                xml_escape(PRINCIPAL_HREF)
            ),
        ),
        (
            NS_CALDAV.into(),
            "calendar-home-set".into(),
            format!(
                "<c:calendar-home-set><d:href>{}</d:href></c:calendar-home-set>",
                xml_escape(HOME_HREF)
            ),
        ),
    ]
}

/// Properties exposed for `/dav/calendars/skykeep/`.
#[must_use]
pub fn home_props() -> Vec<(String, String, String)> {
    vec![
        (
            NS_DAV.into(),
            "resourcetype".into(),
            "<d:resourcetype><d:collection/></d:resourcetype>".into(),
        ),
        (
            NS_DAV.into(),
            "displayname".into(),
            "<d:displayname>Skykeep Reminders</d:displayname>".into(),
        ),
        (
            NS_DAV.into(),
            "current-user-principal".into(),
            format!(
                "<d:current-user-principal><d:href>{}</d:href></d:current-user-principal>",
                xml_escape(PRINCIPAL_HREF)
            ),
        ),
        (
            NS_DAV.into(),
            "current-user-privilege-set".into(),
            READ_ONLY_PRIVILEGES_XML.into(),
        ),
    ]
}

/// Properties exposed for a reminder list collection.
#[must_use]
pub fn collection_props(list: &ReminderList, ctag: &str) -> Vec<(String, String, String)> {
    let mut props = vec![
        (
            NS_DAV.into(),
            "resourcetype".into(),
            "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype>".into(),
        ),
        (
            NS_DAV.into(),
            "displayname".into(),
            format!("<d:displayname>{}</d:displayname>", xml_escape(&list.title)),
        ),
        (
            NS_DAV.into(),
            "current-user-principal".into(),
            format!(
                "<d:current-user-principal><d:href>{}</d:href></d:current-user-principal>",
                xml_escape(PRINCIPAL_HREF)
            ),
        ),
        (
            NS_DAV.into(),
            "current-user-privilege-set".into(),
            READ_ONLY_PRIVILEGES_XML.into(),
        ),
        (
            NS_CALDAV.into(),
            "supported-calendar-component-set".into(),
            "<c:supported-calendar-component-set><c:comp name=\"VTODO\"/></c:supported-calendar-component-set>".into(),
        ),
        (
            NS_CALDAV.into(),
            "calendar-description".into(),
            format!(
                "<c:calendar-description>Skykeep list: {}</c:calendar-description>",
                xml_escape(&list.title)
            ),
        ),
        (
            NS_CALDAV.into(),
            "schedule-calendar-transp".into(),
            "<c:schedule-calendar-transp><c:opaque/></c:schedule-calendar-transp>".into(),
        ),
        (
            NS_CS.into(),
            "getctag".into(),
            format!("<cs:getctag>{}</cs:getctag>", xml_escape(ctag)),
        ),
        (
            NS_DAV.into(),
            "getctag".into(),
            format!("<d:getctag>{}</d:getctag>", xml_escape(ctag)),
        ),
    ];
    if let Some(colour) = list.colour.as_deref().filter(|c| !c.is_empty()) {
        props.push((
            NS_APPLE.into(),
            "calendar-color".into(),
            format!(
                "<i:calendar-color>{}</i:calendar-color>",
                xml_escape(colour)
            ),
        ));
    }
    props
}

/// Properties exposed for a single `VTODO` item.
#[must_use]
pub fn item_props(rem: &Reminder, ics: &str, include_data: bool) -> Vec<(String, String, String)> {
    let etag = reminder_etag(rem);
    let mut props =
        vec![
        (NS_DAV.into(), "resourcetype".into(), "<d:resourcetype/>".into()),
        (
            NS_DAV.into(),
            "getetag".into(),
            format!("<d:getetag>{}</d:getetag>", xml_escape(&etag)),
        ),
        (
            NS_DAV.into(),
            "getcontenttype".into(),
            "<d:getcontenttype>text/calendar; charset=utf-8; component=vtodo</d:getcontenttype>"
                .into(),
        ),
        (
            NS_DAV.into(),
            "getcontentlength".into(),
            format!("<d:getcontentlength>{}</d:getcontentlength>", ics.len()),
        ),
    ];
    if include_data {
        props.push((
            NS_CALDAV.into(),
            "calendar-data".into(),
            format!("<c:calendar-data>{}</c:calendar-data>", xml_escape(ics)),
        ));
    }
    props
}

/// Deterministic quoted ETag for one reminder.
#[must_use]
pub fn reminder_etag(rem: &Reminder) -> String {
    let json = serde_json::json!([
        rem.guid,
        rem.list_guid,
        rem.title,
        rem.notes,
        rem.due_at,
        rem.completed_at,
        rem.priority,
        rem.flagged,
        rem.parent_guid,
        rem.all_day,
        rem.timezone,
        rem.etag,
    ]);
    let digest = Sha256::digest(json.to_string().as_bytes());
    let mut hex = String::with_capacity(22);
    hex.push('"');
    for b in &digest[..10] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex.push('"');
    hex
}

/// Deterministic collection `ctag` derived from sorted reminder `(guid, etag)` pairs.
#[must_use]
pub fn collection_ctag(reminders: &[Reminder]) -> String {
    let mut pairs: Vec<(&str, String)> = reminders
        .iter()
        .map(|r| (r.guid.as_str(), reminder_etag(r)))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    let mut hasher = Sha256::new();
    for (guid, etag) in pairs {
        hasher.update(guid.as_bytes());
        hasher.update(b"\0");
        hasher.update(etag.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(20);
    for b in &digest[..10] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Escape an iCalendar TEXT value (RFC 5545 §3.3.11), stripping disallowed control characters.
#[must_use]
pub fn ical_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if is_disallowed_char(ch) {
            continue;
        }
        match ch {
            '\\' => out.push_str("\\\\"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n");
            }
            '\n' => out.push_str("\\n"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            _ => out.push(ch),
        }
    }
    out
}

/// Fold an iCalendar line at 75 UTF-8 octets without splitting multi-byte characters.
#[must_use]
pub fn fold_ical_line(line: &str) -> String {
    const LIMIT: usize = 75;
    if line.len() <= LIMIT {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut cur_bytes = 0usize;
    let mut max_bytes = LIMIT;
    for ch in line.chars() {
        let ch_bytes = ch.len_utf8();
        if cur_bytes > 0 && cur_bytes + ch_bytes > max_bytes {
            out.push_str("\r\n ");
            cur_bytes = 0;
            max_bytes = LIMIT - 1;
        }
        out.push(ch);
        cur_bytes += ch_bytes;
    }
    out
}

fn utc_ical(ts: i64) -> String {
    let stamp = Timestamp::from_second(ts).unwrap_or(Timestamp::UNIX_EPOCH);
    stamp
        .to_zoned(TimeZone::UTC)
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// Render one Skykeep `Reminder` as an RFC 5545 `VCALENDAR` containing a single `VTODO`.
#[must_use]
pub fn render_reminder_vtodo(rem: &Reminder) -> String {
    let stamp_at = rem.completed_at.or(rem.due_at).unwrap_or(1).max(1);
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Skykeep//CalDAV//EN".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        "BEGIN:VTODO".to_string(),
        format!("UID:{}", ical_escape(reminder_slug(&rem.guid))),
        format!("DTSTAMP:{}", utc_ical(stamp_at)),
        format!("SUMMARY:{}", ical_escape(&rem.title)),
    ];
    if let Some(notes) = rem.notes.as_deref().filter(|n| !n.is_empty()) {
        lines.push(format!("DESCRIPTION:{}", ical_escape(notes)));
    }
    if let Some(due_at) = rem.due_at {
        if rem.all_day {
            // Skykeep stores all-day reminder due dates at midnight UTC (reads.rs).
            let day = times::day_in(due_at, &TimeZone::UTC).replace('-', "");
            lines.push(format!("DUE;VALUE=DATE:{day}"));
        } else {
            lines.push(format!("DUE:{}", utc_ical(due_at)));
        }
    }
    if let Some(done_at) = rem.completed_at {
        lines.push("STATUS:COMPLETED".to_string());
        lines.push("PERCENT-COMPLETE:100".to_string());
        lines.push(format!("COMPLETED:{}", utc_ical(done_at)));
    } else {
        lines.push("STATUS:NEEDS-ACTION".to_string());
    }
    if (1..=9).contains(&rem.priority) {
        lines.push(format!("PRIORITY:{}", rem.priority));
    }
    if rem.flagged {
        lines.push("CATEGORIES:Flagged".to_string());
        lines.push("X-APPLE-FLAGGED:TRUE".to_string());
    }
    if let Some(parent) = rem.parent_guid.as_deref().filter(|p| !p.is_empty()) {
        lines.push(format!(
            "RELATED-TO;RELTYPE=PARENT:{}",
            ical_escape(reminder_slug(parent))
        ));
    }
    // Serve only the current due occurrence: the library stores coarse frequency/interval
    // separately from full recurrence rules (weekdays, end dates), so emitting RRULE here
    // would misrepresent bounded or weekday-specific repeats as repeating forever.
    lines.push("END:VTODO".to_string());
    lines.push("END:VCALENDAR".to_string());
    let mut out = String::new();
    for line in lines {
        out.push_str(&fold_ical_line(&line));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(lines: &[&str]) -> Result<DavRequestHead, HttpReject> {
        let v: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
        parse_request_head(&v, 5232)
    }

    #[test]
    fn host_and_origin_checks_stop_browser_rebinding() {
        assert!(req(&[
            "PROPFIND /dav/ HTTP/1.1",
            "Host: 127.0.0.1:5232",
            "Depth: 0",
        ])
        .is_ok());
        assert!(req(&["GET /dav/ HTTP/1.1", "Host: LOCALHOST:5232"]).is_ok());
        // Missing, wrong host, wrong port, duplicate Host.
        assert_eq!(
            req(&["GET /dav/ HTTP/1.1"]),
            Err(HttpReject::FORBIDDEN_HOST)
        );
        assert_eq!(
            req(&["GET /dav/ HTTP/1.1", "Host: evil.example:5232"]),
            Err(HttpReject::FORBIDDEN_HOST)
        );
        assert_eq!(
            req(&["GET /dav/ HTTP/1.1", "Host: 127.0.0.1:9999"]),
            Err(HttpReject::FORBIDDEN_HOST)
        );
        assert_eq!(
            req(&[
                "GET /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Host: evil.example",
            ]),
            Err(HttpReject::FORBIDDEN_HOST)
        );
        // Exact same-origin http://<Host> is allowed (Thunderbird's Gecko ContentPrincipal sends it).
        assert!(req(&[
            "PROPFIND /dav/ HTTP/1.1",
            "Host: 127.0.0.1:5232",
            "Origin: http://127.0.0.1:5232",
        ])
        .is_ok());
        assert!(req(&[
            "PROPFIND /dav/ HTTP/1.1",
            "Host: localhost:5232",
            "Origin: http://localhost:5232",
        ])
        .is_ok());
        // Cross-origin, mismatched loopback host, wrong port, wrong scheme, null, and duplicate Origins are refused.
        for bad in [
            vec![
                "PROPFIND /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Origin: https://evil.example",
            ],
            vec![
                "PROPFIND /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Origin: http://localhost:5232",
            ],
            vec![
                "PROPFIND /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Origin: http://127.0.0.1:8080",
            ],
            vec![
                "PROPFIND /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Origin: https://127.0.0.1:5232",
            ],
            vec![
                "PROPFIND /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Origin: null",
            ],
            vec![
                "PROPFIND /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Origin: http://127.0.0.1:5232",
                "Origin: http://127.0.0.1:5232",
            ],
        ] {
            assert_eq!(req(&bad), Err(HttpReject::FORBIDDEN_ORIGIN), "{bad:?}");
        }
    }

    #[test]
    fn basic_auth_and_routes_parse_cleanly() {
        let encoded = base64::engine::general_purpose::STANDARD.encode("skykeep:skc1_id_secret");
        let parsed = req(&[
            "PROPFIND /dav/calendars/skykeep/LIST-1/REM-1.ics HTTP/1.1",
            "Host: 127.0.0.1:5232",
            &format!("Authorization: Basic {encoded}"),
        ])
        .unwrap();
        assert_eq!(
            parsed.basic_auth,
            Some(("skykeep".into(), "skc1_id_secret".into()))
        );
        assert_eq!(
            route(&parsed.path),
            Route::Item {
                list: "LIST-1".into(),
                item: "REM-1".into()
            }
        );
        assert_eq!(parse_basic_auth("Bearer token"), None);
        assert_eq!(parse_basic_auth("Basic !!!"), None);
        assert_eq!(
            req(&["GET /dav/../secret HTTP/1.1", "Host: 127.0.0.1:5232"]),
            Err(HttpReject::BAD_REQUEST)
        );
    }

    #[test]
    fn parses_thunderbird_propfind_and_report_fixtures() {
        let propfind = br#"<?xml version="1.0" encoding="UTF-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/">
  <d:prop>
    <d:resourcetype/>
    <d:displayname/>
    <c:supported-calendar-component-set/>
    <cs:getctag/>
  </d:prop>
</d:propfind>"#;
        let parsed = parse_propfind(propfind).unwrap();
        assert_eq!(
            parsed,
            PropRequest::Props(vec![
                (NS_DAV.into(), "resourcetype".into()),
                (NS_DAV.into(), "displayname".into()),
                (NS_CALDAV.into(), "supported-calendar-component-set".into()),
                (NS_CS.into(), "getctag".into()),
            ])
        );
        assert_eq!(parse_propfind(b"").unwrap(), PropRequest::AllProp);

        let multiget = br#"<?xml version="1.0" encoding="UTF-8"?>
<C:calendar-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop><D:getetag/><C:calendar-data/></D:prop>
  <D:href>/dav/calendars/skykeep/LIST-1/REM-1.ics</D:href>
  <D:href>/dav/calendars/skykeep/LIST-1/REM-2.ics</D:href>
</C:calendar-multiget>"#;
        let rep = parse_report(multiget).unwrap();
        assert_eq!(rep.kind, ReportKind::CalendarMultiget);
        assert_eq!(
            rep.hrefs,
            vec![
                "/dav/calendars/skykeep/LIST-1/REM-1.ics",
                "/dav/calendars/skykeep/LIST-1/REM-2.ics"
            ]
        );
        assert_eq!(
            rep.props,
            PropRequest::Props(vec![
                (NS_DAV.into(), "getetag".into()),
                (NS_CALDAV.into(), "calendar-data".into()),
            ])
        );
    }

    #[test]
    fn renders_vtodo_with_escaping_folding_and_fields() {
        let rem = Reminder {
            guid: "Reminder/REM-1".into(),
            list_guid: "List/LIST-1".into(),
            title: "提交周报;记得附链接,谢谢 — 非常长的一段中文标题用来验证UTF8折行绝对不会切断多字节字符".into(),
            notes: Some("第一行\n第二行".into()),
            due_at: Some(1_798_156_800), // 2026-12-25T00:00:00Z (all-day stored at midnight UTC)
            completed_at: Some(1_797_922_959),
            priority: 1,
            flagged: true,
            parent_guid: Some("Reminder/PARENT-1".into()),
            recur_frequency: Some(1),
            recur_interval: Some(2),
            all_day: true,
            ..Default::default()
        };
        let ics = render_reminder_vtodo(&rem);
        assert!(ics.contains("BEGIN:VTODO\r\n"));
        assert!(ics.contains("UID:REM-1\r\n"));
        assert!(ics.contains("DUE;VALUE=DATE:20261225\r\n"));
        assert!(ics.contains("STATUS:COMPLETED\r\n"));
        assert!(ics.contains("PERCENT-COMPLETE:100\r\n"));
        assert!(ics.contains("PRIORITY:1\r\n"));
        assert!(ics.contains("X-APPLE-FLAGGED:TRUE\r\n"));
        assert!(ics.contains("RELATED-TO;RELTYPE=PARENT:PARENT-1\r\n"));
        assert!(
            !ics.contains("RRULE:"),
            "must not emit approximate RRULE: {ics}"
        );
        assert!(
            !ics.contains("LAST-MODIFIED:"),
            "must not emit synthetic LAST-MODIFIED: {ics}"
        );
        assert!(ics.contains("DESCRIPTION:第一行\\n第二行\r\n"));
        for line in ics.split("\r\n") {
            assert!(line.len() <= 75, "folded line exceeds 75 bytes: {line:?}");
        }
    }

    #[test]
    fn strips_disallowed_control_characters_while_keeping_tabs_and_newlines() {
        let raw =
            "a\0b\u{0007}c\u{0008}d\te\nf\u{000B}g\u{000C}h\u{001F}i\u{007F}j\u{FFFE}k\u{FFFF}l";
        assert_eq!(xml_escape(raw), "abcd\te\nfghijkl");
        assert_eq!(ical_escape(raw), "abcd\te\\nfghijkl");

        let rem = Reminder {
            guid: "Reminder/CTRL-1".into(),
            list_guid: "List/LIST-1".into(),
            title: "Call\u{000B}desk\tnow\u{FFFE}".into(),
            notes: Some("Line 1\u{0000}\nLine\u{000C}2\u{001F}\u{FFFF}".into()),
            ..Default::default()
        };
        let ics = render_reminder_vtodo(&rem);
        assert!(ics.contains("SUMMARY:Calldesk\tnow\r\n"), "{ics}");
        assert!(ics.contains("DESCRIPTION:Line 1\\nLine2\r\n"), "{ics}");
        let resp = build_response(
            "/dav/calendars/skykeep/LIST-1/CTRL-1.ics",
            item_props(&rem, &ics, true),
            &PropRequest::AllProp,
        );
        let xml = multistatus_xml(&[resp]);
        assert!(!xml.chars().any(is_disallowed_char));
        let mut reader = NsReader::from_str(&xml);
        loop {
            match reader.read_resolved_event() {
                Ok((_, Event::Eof)) => break,
                Ok(_) => {}
                Err(e) => panic!("multistatus XML must parse cleanly: {e}: {xml}"),
            }
        }
    }

    #[test]
    fn caps_requested_properties_and_deduplicates_props_and_hrefs() {
        let dup_props: String = (0..100).map(|_| "<d:displayname/>").collect();
        let pf_dup =
            format!(r#"<d:propfind xmlns:d="DAV:"><d:prop>{dup_props}</d:prop></d:propfind>"#);
        assert_eq!(
            parse_propfind(pf_dup.as_bytes()),
            Some(PropRequest::Props(vec![(
                NS_DAV.into(),
                "displayname".into()
            )]))
        );

        let exact_props: String = (0..MAX_REQUESTED_PROPS)
            .map(|i| format!("<d:p{i}/>"))
            .collect();
        let pf_exact =
            format!(r#"<d:propfind xmlns:d="DAV:"><d:prop>{exact_props}</d:prop></d:propfind>"#);
        match parse_propfind(pf_exact.as_bytes()) {
            Some(PropRequest::Props(ps)) => assert_eq!(ps.len(), MAX_REQUESTED_PROPS),
            other => panic!("expected {MAX_REQUESTED_PROPS} props, got {other:?}"),
        }

        let over_props: String = (0..=MAX_REQUESTED_PROPS)
            .map(|i| format!("<d:p{i}/>"))
            .collect();
        let pf_over =
            format!(r#"<d:propfind xmlns:d="DAV:"><d:prop>{over_props}</d:prop></d:propfind>"#);
        assert_eq!(parse_propfind(pf_over.as_bytes()), None);

        let rep_exact = format!(
            r#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop>{exact_props}</d:prop><d:href>/dav/calendars/skykeep/L/A.ics</d:href></c:calendar-multiget>"#
        );
        match parse_report(rep_exact.as_bytes()) {
            Some(r) => match r.props {
                PropRequest::Props(ps) => assert_eq!(ps.len(), MAX_REQUESTED_PROPS),
                other => panic!("expected Props, got {other:?}"),
            },
            None => panic!("report with {MAX_REQUESTED_PROPS} props should parse"),
        }

        let rep_over = format!(
            r#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop>{over_props}</d:prop><d:href>/dav/calendars/skykeep/L/A.ics</d:href></c:calendar-multiget>"#
        );
        assert_eq!(parse_report(rep_over.as_bytes()), None);

        let rep_dup_hrefs =
            br#"<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><d:getetag/></d:prop>
  <d:href>/dav/calendars/skykeep/L/A.ics</d:href>
  <d:href>/dav/calendars/skykeep/L/B.ics</d:href>
  <d:href>/dav/calendars/skykeep/L/A.ics</d:href>
  <d:href>/dav/calendars/skykeep/L/B.ics</d:href>
</c:calendar-multiget>"#;
        let rep = parse_report(rep_dup_hrefs).unwrap();
        assert_eq!(
            rep.hrefs,
            vec![
                "/dav/calendars/skykeep/L/A.ics",
                "/dav/calendars/skykeep/L/B.ics"
            ]
        );
        assert_eq!(
            rep.props,
            PropRequest::Props(vec![(NS_DAV.into(), "getetag".into())])
        );
    }

    #[test]
    fn rejects_transfer_encoding_and_normalizes_multiget_hrefs() {
        assert_eq!(
            req(&[
                "PROPFIND /dav/ HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Transfer-Encoding: chunked",
            ]),
            Err(HttpReject::NOT_IMPLEMENTED)
        );
        assert_eq!(
            req(&[
                "PUT /dav/calendars/skykeep/LIST-1/REM-1.ics HTTP/1.1",
                "Host: 127.0.0.1:5232",
                "Content-Length: 10",
                "Transfer-Encoding: chunked",
            ]),
            Err(HttpReject::NOT_IMPLEMENTED)
        );

        assert_eq!(
            normalize_href_path("/dav/calendars/skykeep/LIST-1/REM-1.ics", 5232),
            Some("/dav/calendars/skykeep/LIST-1/REM-1.ics".into())
        );
        assert_eq!(
            normalize_href_path(
                "http://127.0.0.1:5232/dav/calendars/skykeep/LIST-1/REM%201.ics?x=1",
                5232
            ),
            Some("/dav/calendars/skykeep/LIST-1/REM 1.ics".into())
        );
        assert_eq!(
            normalize_href_path(
                "http://LOCALHOST:5232/dav/calendars/skykeep/LIST-1/R1.ics",
                5232
            ),
            Some("/dav/calendars/skykeep/LIST-1/R1.ics".into())
        );
        for bad in [
            "http://evil.example:5232/dav/calendars/skykeep/LIST-1/R1.ics",
            "http://127.0.0.1:9999/dav/calendars/skykeep/LIST-1/R1.ics",
            "https://127.0.0.1:5232/dav/calendars/skykeep/LIST-1/R1.ics",
            "http://127.0.0.1:52320/dav/calendars/skykeep/LIST-1/R1.ics",
            "/dav/../secret",
            "éééééééééééééééééééééé",
        ] {
            assert_eq!(normalize_href_path(bad, 5232), None, "{bad}");
        }
    }
}
