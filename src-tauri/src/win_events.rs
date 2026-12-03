//! What Windows wrote down when Skykeep ended without a panic report: a crash inside WebView2, a
//! graphics driver or any native code ends the process beyond Rust's panic hook (crash.rs), and
//! the only record is Windows' own: an "Application Error" event (ID 1000) in the Application
//! log, and Windows Error Reporting's (ID 1001) after it.
//!
//! On the start after one that never ended cleanly (crash.rs `unclean`), the last two days of
//! those events for `skykeep.exe` and `msedgewebview2.exe` are read through the Event Log API
//! (wevtapi, the same reader Event Viewer uses; no PowerShell, no other program) and each one
//! is kept as a crash note in the crashes folder: the faulting module, the exception code, the
//! offset and the time. Settings › Save Diagnostic Report and Report a Problem carry the newest,
//! as they carry panic reports.
//!
//! The Application log is readable by every user on Windows 10 and 11. Where a policy has taken
//! that away, the query fails and nothing is noted: a crash note is a help, never a need.

/// The programs whose crashes are Skykeep's: its own, and WebView2's, which draws its windows.
const PROGRAMS: [&str; 2] = ["skykeep.exe", "msedgewebview2.exe"];

/// How far back to look: a crash the start before this one could have been days ago, a crash
/// older than this is not the one being reported.
#[cfg(windows)]
const LOOK_BACK_MS: u64 = 2 * 24 * 60 * 60 * 1000;

/// One crash as Windows recorded it.
#[derive(Debug, PartialEq, Eq)]
pub struct Event {
    /// The event log's own number for it: a note is kept once, by it.
    pub record: u64,
    /// When, as Windows wrote it (UTC, ISO 8601).
    pub time: String,
    pub id: u32,
    pub program: String,
    pub module: String,
    pub exception: String,
    pub offset: String,
}

impl Event {
    /// The crash note's text.
    pub fn note(&self) -> String {
        let what = if self.id == 1000 {
            "Application Error"
        } else {
            "Windows Error Reporting"
        };
        format!(
            "Skykeep ended without a panic report; Windows recorded it\nSource: {what} (event {id})\n\
             When: {time}\nProgram: {program}\nFaulting module: {module}\nException code: {exception}\n\
             Fault offset: {offset}\n",
            id = self.id,
            time = self.time,
            program = self.program,
            module = or_unknown(&self.module),
            exception = or_unknown(&self.exception),
            offset = or_unknown(&self.offset),
        ) + if self.program.eq_ignore_ascii_case("msedgewebview2.exe") {
            "\nWebView2 draws other apps' windows too: this crash, during Skykeep's run, may be \
             another app's.\n"
        } else {
            ""
        }
    }

    /// Whether it happened during the run that started at `since` (seconds; `0`, any time in
    /// the two days looked at).
    pub fn during(&self, since: i64) -> bool {
        self.time
            .parse::<jiff::Timestamp>()
            .is_ok_and(|t| t.as_second() >= since)
    }

    /// The note's file name in the crashes folder: named so it sorts with panic reports by
    /// time, and the same event always gets the same name.
    pub fn file_name(&self) -> Option<String> {
        let at: jiff::Timestamp = self.time.parse().ok()?;
        Some(format!(
            "crash-{}-{:09}.txt",
            at.as_second(),
            self.record % 1_000_000_000
        ))
    }
}

fn or_unknown(s: &str) -> &str {
    if s.is_empty() {
        "unknown"
    } else {
        s
    }
}

/// An event's XML, as `EvtRender` gives it, read for the parts a note needs. Application Error
/// names its data (AppName, ModuleName, ExceptionCode, FaultingOffset) on Windows 10 and 11, and
/// older builds list them unnamed in the same order; Windows Error Reporting lists the event's
/// parameters unnamed (P1 the program, P4 the module, P7 the code, P8 the offset, after five
/// fields of its own). `None` for an event of another program.
pub fn parse(xml: &str) -> Option<Event> {
    let id: u32 = between(xml, "<EventID", "</EventID>")
        .and_then(|s| s.rsplit('>').next())
        .and_then(|s| s.trim().parse().ok())?;
    let record = between(xml, "<EventRecordID>", "</EventRecordID>")?
        .trim()
        .parse()
        .ok()?;
    let time = attribute(xml, "TimeCreated", "SystemTime")?;
    let data = data(xml);
    let named = |name: &str| {
        data.iter()
            .find(|(n, _)| n.as_deref() == Some(name))
            .map(|(_, v)| v.clone())
    };
    let at = |i: usize| data.get(i).map(|(_, v)| v.clone()).unwrap_or_default();
    let (program, module, exception, offset) = match id {
        1000 => (
            named("AppName").unwrap_or_else(|| at(0)),
            named("ModuleName").unwrap_or_else(|| at(3)),
            named("ExceptionCode").unwrap_or_else(|| at(6)),
            named("FaultingOffset").unwrap_or_else(|| at(7)),
        ),
        1001 => (at(5), at(8), at(11), at(12)),
        _ => return None,
    };
    PROGRAMS
        .iter()
        .any(|p| program.eq_ignore_ascii_case(p))
        .then(|| Event {
            record,
            time,
            id,
            program,
            module: file_only(&module),
            exception,
            offset,
        })
}

/// A module named by its file alone: a path to it can carry the user's name.
fn file_only(module: &str) -> String {
    module
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(module)
        .to_string()
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(&text[start..end])
}

fn attribute(xml: &str, element: &str, name: &str) -> Option<String> {
    let start = xml.find(&format!("<{element} "))?;
    let tag = &xml[start..start + xml[start..].find('>')?];
    let key = format!("{name}='");
    let (quote, at) = match tag.find(&key) {
        Some(i) => ('\'', i + key.len()),
        None => ('"', tag.find(&format!("{name}=\""))? + name.len() + 2),
    };
    Some(tag[at..at + tag[at..].find(quote)?].to_string())
}

/// Every `<Data>` of the event's EventData, with its Name when it has one, unescaped.
fn data(xml: &str) -> Vec<(Option<String>, String)> {
    let Some(body) = between(xml, "<EventData>", "</EventData>") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(i) = rest.find("<Data") {
        rest = &rest[i..];
        let Some(close) = rest.find('>') else { break };
        let tag = &rest[..close];
        let name = attribute(&format!("{tag}>"), "Data", "Name");
        if tag.ends_with('/') {
            out.push((name, String::new()));
            rest = &rest[close + 1..];
            continue;
        }
        let Some(end) = rest.find("</Data>") else {
            break;
        };
        out.push((name, unescape(&rest[close + 1..end])));
        rest = &rest[end + "</Data>".len()..];
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Windows' records of Skykeep's crashes in the last two days, newest first. Empty when the log
/// can't be read.
#[cfg(windows)]
pub fn recent() -> Vec<Event> {
    use windows::core::HSTRING;
    use windows::Win32::System::EventLog::{
        EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender,
        EvtRenderEventXml, EVT_HANDLE,
    };
    let query = HSTRING::from(format!(
        "*[System[Provider[@Name='Application Error' or @Name='Windows Error Reporting'] \
         and (EventID=1000 or EventID=1001) and TimeCreated[timediff(@SystemTime) <= {LOOK_BACK_MS}]]]"
    ));
    // SAFETY: two strings alive for the call; the handle is closed below.
    let Ok(results) = (unsafe {
        EvtQuery(
            None,
            &HSTRING::from("Application"),
            &query,
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    }) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    // At most 200 events: two days of a machine's application errors, generously.
    'read: for _ in 0..20 {
        let mut handles = [0isize; 10];
        let mut returned = 0u32;
        // SAFETY: a buffer of ten handles; Windows says how many it filled.
        if unsafe { EvtNext(results, &mut handles, 1000, 0, &mut returned) }.is_err() {
            break;
        }
        for &h in handles.iter().take(returned as usize) {
            let event = EVT_HANDLE(h);
            if let Some(xml) = render(event) {
                if let Some(e) = parse(&xml) {
                    found.push(e);
                }
            }
            // SAFETY: each handle EvtNext gave, closed once.
            let _ = unsafe { EvtClose(event) };
        }
        if returned == 0 {
            break 'read;
        }
    }
    // SAFETY: the query's handle, closed once.
    let _ = unsafe { EvtClose(results) };
    return found;

    fn render(event: EVT_HANDLE) -> Option<String> {
        let mut used = 0u32;
        let mut count = 0u32;
        // SAFETY: a size query with no buffer; Windows writes only `used`.
        let _ = unsafe {
            EvtRender(
                None,
                event,
                EvtRenderEventXml.0,
                0,
                None,
                &mut used,
                &mut count,
            )
        };
        if used == 0 {
            return None;
        }
        let mut buf = vec![0u16; (used as usize).div_ceil(2)];
        let size = u32::try_from(buf.len() * 2).ok()?;
        // SAFETY: a buffer of `size` bytes, alive for the call.
        unsafe {
            EvtRender(
                None,
                event,
                EvtRenderEventXml.0,
                size,
                Some(buf.as_mut_ptr().cast()),
                &mut used,
                &mut count,
            )
        }
        .ok()?;
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

/// Whether the Application log answers a query at all: any one event.
#[cfg(all(windows, test))]
fn any_event() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::EventLog::{
        EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EVT_HANDLE,
    };
    // SAFETY: two strings alive for the call; the handle is closed below.
    let Ok(results) = (unsafe {
        EvtQuery(
            None,
            &HSTRING::from("Application"),
            &HSTRING::from("*"),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    }) else {
        return false;
    };
    let mut handles = [0isize; 1];
    let mut returned = 0u32;
    // SAFETY: a buffer of one handle; Windows says how many it filled.
    let got =
        unsafe { EvtNext(results, &mut handles, 1000, 0, &mut returned) }.is_ok() && returned == 1;
    if got {
        // SAFETY: the one handle EvtNext gave, closed once.
        let _ = unsafe { EvtClose(EVT_HANDLE(handles[0])) };
    }
    // SAFETY: the query's handle, closed once.
    let _ = unsafe { EvtClose(results) };
    got
}

/// After a run that ended without quitting, started at `since` (seconds; `0` when not known):
/// Windows' records from then on kept as crash notes in `dir`, each once. Runs on a thread of
/// its own; the event log can take a moment.
#[cfg(windows)]
pub fn note_after_unclean(dir: std::path::PathBuf, since: i64) {
    let _ = std::thread::Builder::new()
        .name("crash-events".into())
        .spawn(move || {
            for e in recent().into_iter().filter(|e| e.during(since)) {
                let Some(name) = e.file_name() else { continue };
                let path = dir.join(name);
                if !path.exists() {
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(&path, e.note());
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP_ERROR: &str = "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
        <Provider Name='Application Error' Guid='{a0e9b465-b939-57d7-b27d-95d8e925ff57}'/><EventID>1000</EventID>\
        <Version>0</Version><Level>2</Level><Task>100</Task><TimeCreated SystemTime='2026-12-02T18:04:11.5713381Z'/>\
        <EventRecordID>48213</EventRecordID><Channel>Application</Channel><Computer>DESKTOP-1</Computer></System>\
        <EventData><Data Name='AppName'>skykeep.exe</Data><Data Name='AppVersion'>0.1.58.0</Data>\
        <Data Name='AppTimeStamp'>00000000</Data><Data Name='ModuleName'>EmbeddedBrowserWebView.dll</Data>\
        <Data Name='ModuleVersion'>131.0.2903.70</Data><Data Name='ModuleTimeStamp'>67450f2c</Data>\
        <Data Name='ExceptionCode'>c0000005</Data><Data Name='FaultingOffset'>00000000003b2c1e</Data>\
        <Data Name='ProcessId'>0x2f4c</Data><Data Name='ProcessCreationTime'>0x1db44c2</Data>\
        <Data Name='AppPath'>C:\\Users\\alex\\AppData\\Local\\Skykeep\\skykeep.exe</Data>\
        <Data Name='ModulePath'>C:\\Program Files (x86)\\Microsoft\\EdgeWebView\\EmbeddedBrowserWebView.dll</Data>\
        <Data Name='IntegratorReportId'>5d2f</Data><Data Name='PackageFullName'></Data><Data Name='PackageRelativeAppId'/></EventData></Event>";

    #[test]
    fn an_application_error_is_read_by_name() {
        let e = parse(APP_ERROR).unwrap();
        assert_eq!(e.record, 48213);
        assert_eq!(e.id, 1000);
        assert_eq!(e.time, "2026-12-02T18:04:11.5713381Z");
        assert_eq!(e.program, "skykeep.exe");
        assert_eq!(e.module, "EmbeddedBrowserWebView.dll");
        assert_eq!(e.exception, "c0000005");
        assert_eq!(e.offset, "00000000003b2c1e");
        let note = e.note();
        assert!(note.contains("Faulting module: EmbeddedBrowserWebView.dll"));
        assert!(note.contains("Exception code: c0000005"));
        assert!(!note.contains("alex"), "{note}");
        assert_eq!(e.file_name().unwrap(), "crash-1796234651-000048213.txt");
        assert!(e.during(0) && e.during(1_796_234_651) && !e.during(1_796_234_652));
        assert!(!note.contains("another app"));
    }

    #[test]
    fn an_older_unnamed_application_error_and_another_programs_are_told_apart() {
        let unnamed = APP_ERROR
            .replace(" Name='AppName'", "")
            .replace(" Name='ModuleName'", "")
            .replace(" Name='ExceptionCode'", "")
            .replace(" Name='FaultingOffset'", "");
        assert_eq!(
            parse(&unnamed).unwrap().module,
            "EmbeddedBrowserWebView.dll"
        );
        let other = APP_ERROR.replace(">skykeep.exe<", ">explorer.exe<");
        assert_eq!(parse(&other), None);
        let webview = parse(&APP_ERROR.replace(">skykeep.exe<", ">msedgewebview2.exe<")).unwrap();
        assert_eq!(webview.program, "msedgewebview2.exe");
        assert!(webview.note().contains("may be another app's"));
    }

    #[test]
    fn windows_error_reporting_is_read_by_position() {
        let wer = "<Event><System><Provider Name='Windows Error Reporting'/><EventID Qualifiers='0'>1001</EventID>\
            <TimeCreated SystemTime=\"2026-12-02T18:04:13.0000000Z\"/><EventRecordID>48214</EventRecordID></System>\
            <EventData><Data>2207145738431373451</Data><Data>4</Data><Data>APPCRASH</Data><Data>Not available</Data>\
            <Data>0</Data><Data>skykeep.exe</Data><Data>0.1.58.0</Data><Data>00000000</Data>\
            <Data>C:\\Windows\\System32\\ucrtbase.dll</Data><Data>10.0.26100.1</Data><Data>abcd</Data>\
            <Data>c0000409</Data><Data>000000000009f0be</Data></EventData></Event>";
        let e = parse(wer).unwrap();
        assert_eq!((e.id, e.record), (1001, 48214));
        assert_eq!(e.program, "skykeep.exe");
        assert_eq!(e.module, "ucrtbase.dll");
        assert_eq!(e.exception, "c0000409");
        assert_eq!(e.offset, "000000000009f0be");
    }

    /// The real Application log of the machine running the tests, through the real API: a
    /// query Windows refuses, or one that answers nothing, fails here.
    #[cfg(windows)]
    #[test]
    fn the_application_log_is_read_through_the_event_log_api() {
        let found = recent();
        println!(
            "Skykeep's crash events in the last two days: {}",
            found.len()
        );
        assert!(found
            .iter()
            .all(|e| PROGRAMS.iter().any(|p| e.program.eq_ignore_ascii_case(p))));
        assert!(any_event(), "the Application log answered nothing");
    }
}
