//! Report a Problem: everything a bug report needs, gathered by Skykeep in one go, shown to the
//! person word for word, and only then saved — as one zip in the Skykeep folder in Downloads —
//! with GitHub's bug form opened beside it, filled in. Nothing is sent: the person drags the zip
//! into the issue, or doesn't.
//!
//! The zip holds what the person wrote, the diagnostic report (system, install, each service's
//! last sync), the end of `diagnostics.log` (at most 2 MB, when a recording or `SKYKEEP_LOG`
//! wrote one) and the three newest crash reports. Every file passes through [`scrub`] first:
//! the home folder becomes `~`, the user's name `<user>`, an address or an id `[…]`, and a file's
//! name a short hash with its extension kept, so a report says "a .heic failed", never which.
//!
//! What Review shows is what is saved: `prepare` makes the files and keeps them, `save` writes
//! those same bytes. A log line written between the two is not in the zip.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The most of `diagnostics.log` a report carries: its newest lines.
pub const LOG_TAIL: usize = 2 * 1024 * 1024;

/// The newest crash reports a report carries.
const CRASHES: usize = 3;

/// GitHub's address for a new issue from the bug form. Its URL is kept under this many
/// characters: GitHub refuses past about 8,000, and on Windows an address handed to the shell
/// past about 2,000 (INTERNET_MAX_URL_LENGTH, 2,083) may never reach the browser, the form not
/// opening at all — a summary of a hundred Chinese characters is past that, each one nine
/// characters escaped. The zip carries everything; the address only fills the form in.
const NEW_ISSUE: &str = "https://github.com/YashwanthKamireddi/Skykeep/issues/new";
const URL_MOST: usize = 2_000;

/// One file of the zip, as Review shows it.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub text: String,
}

/// What the person said, in step 1.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Words {
    /// The bug form's own name for the part of Skykeep ("Notes", "iCloud Drive", …).
    pub area: String,
    pub summary: String,
}

/// The bug form's "Which app" options (.github/ISSUE_TEMPLATE/bug_report.yml), by the key
/// Settings sends: the report and the issue name the part as the form does, in English, whatever
/// language Settings was read in.
const AREAS: [(&str, &str); 11] = [
    ("notes", "Notes"),
    ("reminders", "Reminders"),
    ("calendar", "Calendar"),
    ("contacts", "Contacts"),
    ("drive", "iCloud Drive"),
    ("photos", "Photos"),
    ("signIn", "Sign-in or account"),
    ("sync", "Sync in general"),
    ("folders", "Folders in the file manager or File Explorer"),
    ("install", "Settings, install or updates"),
    ("other", "Something else"),
];

/// The form's name for a part's key; a key it doesn't know is "Something else".
pub fn area_name(key: &str) -> &'static str {
    AREAS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or("Something else", |(_, name)| name)
}

/// The parts Review showed, kept for Save.
static PREPARED: Mutex<Option<(Words, Vec<Part>)>> = Mutex::new(None);

/// What a scrub takes out: the home folder and the user's name.
pub struct Scrub {
    home: Option<String>,
    user: Option<String>,
}

impl Scrub {
    pub fn new(home: Option<&Path>, user: Option<&str>) -> Self {
        let home = home
            .map(|h| {
                h.to_string_lossy()
                    .trim_end_matches(['/', '\\'])
                    .to_string()
            })
            .filter(|h| h.len() > 1);
        // A name of one or two Latin letters would turn every such word into <user>; two
        // characters of a script written without spaces (张伟, 李明: the usual length of a
        // Chinese name) are the name itself, and are taken out like any other.
        let user = user.map(str::to_string).filter(|u| {
            let n = u.chars().count();
            n >= 3 || (n == 2 && !u.is_ascii())
        });
        Self { home, user }
    }

    /// This computer's: the home folder Tauri resolves, and the user's name from the system.
    pub fn here(app: &tauri::AppHandle) -> Self {
        use tauri::Manager;
        let home = app.path().home_dir().ok();
        let user = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .ok();
        Self::new(home.as_deref(), user.as_deref())
    }

    /// `text` with nothing of the person's: line by line, so a log keeps its shape.
    pub fn text(&self, text: &str) -> String {
        text.lines()
            .map(|l| self.line(l))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn line(&self, line: &str) -> String {
        let mut line = line.to_string();
        if let Some(home) = &self.home {
            line = line.replace(home.as_str(), "~");
            // Windows paths are compared without case; so is a home folder quoted in another.
            if cfg!(windows) || home.contains('\\') {
                line = replace_caseless(&line, home, "~");
            }
        }
        if let Some(user) = &self.user {
            line = replace_caseless(&line, user, "<user>");
        }
        let line = names_with_spaces(&line);
        // Word by word, keeping the spaces between as they were.
        let mut out = String::with_capacity(line.len());
        let mut word = String::new();
        for c in line.chars() {
            if c.is_whitespace() {
                out.push_str(&scrub_word(&word));
                word.clear();
                out.push(c);
            } else {
                word.push(c);
            }
        }
        out.push_str(&scrub_word(&word));
        out
    }
}

/// A file's name with spaces in it, hashed whole before the line is taken word by word, which
/// would leave all but its last word: one in quotes ("Tax return 2026.pdf"), or a path whose
/// last part runs on to a word with an extension (`~/Pictures/Holiday in Goa.heic`).
fn names_with_spaces(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    // Quoted: the quotes stay, what is inside becomes one hashed name.
    while let Some(open) = rest.find(['"', '“']) {
        let close_char = if rest[open..].starts_with('“') {
            '”'
        } else {
            '"'
        };
        let start = open + rest[open..].chars().next().map_or(1, char::len_utf8);
        let Some(len) = rest[start..].find(close_char) else {
            break;
        };
        let inner = &rest[start..start + len];
        out.push_str(&rest[..start]);
        if inner.contains(' ') && (file_name(inner).is_some() || inner.contains('/')) {
            out.push_str(&path(&inner.replace(' ', "\u{a0}")).replace('\u{a0}', " "));
            // Hashed parts have no spaces left; a kept folder's are put back.
        } else {
            out.push_str(inner);
        }
        out.push(close_char);
        rest = &rest[start + len + close_char.len_utf8()..];
    }
    out.push_str(rest);
    // A path running on: its words joined to the one with an extension, at most four on.
    let words: Vec<&str> = out.split(' ').collect();
    let mut joined: Vec<String> = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let is_path = (w.contains('/') || w.contains('\\')) && !w.contains("://");
        if is_path && file_name(w.trim_end_matches(TRAILING)).is_none() {
            let end = (i + 1..words.len().min(i + 5))
                .find(|&j| file_name(words[j].trim_end_matches(TRAILING)).is_some());
            if let Some(end) = end {
                let whole = words[i..=end].join("\u{a0}");
                let tail_at = whole.trim_end_matches(TRAILING).len();
                let (name, tail) = whole.split_at(tail_at);
                joined.push(format!("{}{tail}", path(name)));
                i = end + 1;
                continue;
            }
        }
        joined.push(w.to_string());
        i += 1;
    }
    joined.join(" ")
}

/// What may follow a name in a sentence without being part of it.
const TRAILING: &[char] = &[':', ',', ';', '.', ')', ']', '"', '\'', '”', '’'];

fn replace_caseless(text: &str, find: &str, with: &str) -> String {
    let lower = text.to_lowercase();
    let needle = find.to_lowercase();
    // Lower-casing kept every byte offset only when it changed no length.
    if needle.is_empty() || lower.len() != text.len() {
        return text.replace(find, with);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&needle) {
        out.push_str(&text[at..at + i]);
        out.push_str(with);
        at += i + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

/// Rust's own names in a backtrace (`quince_app::outbox::send::h3f…`): kept, the hash cut, so a
/// crash still says where it was.
fn code_path(word: &str) -> Option<String> {
    const CRATES: [&str; 12] = [
        "quince_", "tauri", "std::", "core::", "alloc::", "tokio", "wry", "tao", "futures", "<",
        "reqwest", "hyper",
    ];
    if !word.contains("::") || !CRATES.iter().any(|c| word.starts_with(c)) {
        return None;
    }
    let cut = match word.rfind("::h") {
        Some(i) if word[i + 3..].chars().all(|c| c.is_ascii_hexdigit()) => &word[..i],
        _ => word,
    };
    Some(cut.to_string())
}

/// Folder names that say nothing of the person's, kept in a path.
const PLAIN_FOLDERS: [&str; 37] = [
    ".local",
    ".config",
    ".cache",
    ".var",
    "Downloads",
    "~",
    "",
    ".",
    "..",
    "usr",
    "lib",
    "lib64",
    "bin",
    "sbin",
    "share",
    "local",
    "opt",
    "etc",
    "var",
    "tmp",
    "proc",
    "dev",
    "run",
    "home",
    "snap",
    "app",
    "src",
    "crates",
    "rustc",
    "C:",
    "Windows",
    "System32",
    "Program Files",
    "AppData",
    "Local",
    "Roaming",
    "io.github.yashwanthkamireddi.Skykeep",
];

/// One word, scrubbed: an address or an id `[…]`, a path's own names and a file's name hashed.
fn scrub_word(word: &str) -> String {
    if word.is_empty() {
        return String::new();
    }
    if let Some(kept) = code_path(word) {
        return kept;
    }
    // An address, brackets and all (`<alex@example.com>`): nothing of it is kept.
    if word.contains('@') {
        let tail = &word[word.trim_end_matches([',', ';', '.', ':']).len()..];
        return format!("[…]{tail}");
    }
    // Quotes and brackets around a word stay; what is inside is judged.
    let start = word
        .find(|c: char| !matches!(c, '"' | '\'' | '(' | '[' | '<' | '`' | '“' | '‘'))
        .unwrap_or(word.len());
    let end = word
        .rfind(|c: char| {
            !matches!(
                c,
                '"' | '\'' | ')' | ']' | '>' | '`' | ',' | ';' | ':' | '”' | '’' | '.'
            )
        })
        .map_or(start, |i| {
            i + word[i..].chars().next().map_or(1, char::len_utf8)
        });
    if start >= end {
        return word.to_string();
    }
    let (before, inner, after) = (&word[..start], &word[start..end], &word[end..]);
    if inner == "<user>" || inner == "…" || inner == "[…]" {
        return word.to_string();
    }
    let kept = if inner.contains('@') {
        "[…]".to_string()
    } else if inner.contains('/') || inner.contains('\\') {
        path(inner)
    } else if host(inner) {
        inner.to_string()
    } else if id_like(inner) {
        "[…]".to_string()
    } else if let Some(name) = file_name(inner) {
        name
    } else {
        inner.to_string()
    };
    format!("{before}{kept}{after}")
}

/// `quince_auth::diag`'s rule for an id, and the diagnostic report's: long with digits, mostly
/// digits, or a record name (`A::B`).
fn id_like(word: &str) -> bool {
    let digits = word.chars().filter(char::is_ascii_digit).count();
    (word.len() > 24 && digits > 0)
        || (digits >= 6 && digits * 2 >= word.len() && !word.contains(':') && !word.contains('.'))
        || word.contains("::")
        || word.contains('%')
}

/// A path with each of the person's names hashed: folders a system or Skykeep names keep theirs,
/// and Rust's sources (`src/outbox.rs:12`) stay readable.
fn path(word: &str) -> String {
    let sep = if word.contains('/') { '/' } else { '\\' };
    // An address (`p01-drivews.icloud.com/retrieveItemDetails`, `https://…`): an endpoint's
    // path, as quince_auth::diag already wrote it, its ids put as `…`; only an id it missed
    // is taken out here.
    let first = word
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    if sep == '/' && first.split('/').next().is_some_and(host) {
        return word
            .split('/')
            .enumerate()
            .map(|(i, part)| if i > 0 && id_like(part) { "…" } else { part })
            .collect::<Vec<_>>()
            .join("/");
    }
    let ours = word.contains("/src/") || word.contains("\\src\\") || word.starts_with("src");
    word.split(sep)
        .map(|part| {
            let bare = part.split(':').next().unwrap_or(part);
            if ours
                || PLAIN_FOLDERS.contains(&part)
                || PLAIN_FOLDERS.contains(&bare)
                || part.starts_with("quince")
                || part.starts_with("skykeep")
                || part.starts_with("Skykeep")
                || part.starts_with("lib") && part.contains(".so")
                || part.ends_with(".dll")
                || part.ends_with(".exe")
            {
                part.to_string()
            } else {
                file_name(part).unwrap_or_else(|| hashed(part))
            }
        })
        .collect::<Vec<_>>()
        .join(&sep.to_string())
}

/// Apple's and GitHub's hosts, the ones Skykeep talks to for iCloud and updates: never the
/// person's. Any other (a CalDAV server, say) can name them, and is hashed like a folder.
fn host(part: &str) -> bool {
    const OURS: [&str; 5] = [
        "icloud.com",
        "apple.com",
        "icloud.com.cn",
        "apple.com.cn",
        "github.com",
    ];
    OURS.iter()
        .any(|h| part == *h || part.strip_suffix(h).is_some_and(|p| p.ends_with('.')))
}

/// A word that is a file's name (`Holiday.heic`), as its hash and extension (`3fa1c2d4.heic`).
/// Domains and Rust's sources are not file names here.
fn file_name(word: &str) -> Option<String> {
    let (stem, ext) = word.rsplit_once('.')?;
    let is_ext = (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric());
    const NOT_FILES: [&str; 12] = [
        "com", "net", "org", "cn", "io", "dev", "apple", "rs", "so", "dll", "exe", "json",
    ];
    if stem.is_empty()
        || !is_ext
        || ext.chars().all(|c| c.is_ascii_digit())
        || NOT_FILES.contains(&ext.to_ascii_lowercase().as_str())
    {
        return None;
    }
    Some(format!("{}.{ext}", &hashed(stem)[..8]))
}

fn hashed(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

/// The newest `most` bytes of a log, from the start of a line.
pub fn tail(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut from = text.len() - most;
    while !text.is_char_boundary(from) {
        from += 1;
    }
    match text[from..].find('\n') {
        Some(i) => &text[from + i + 1..],
        None => &text[from..],
    }
}

/// The files of a report, scrubbed, in the order the zip and Review show them.
pub fn parts(
    words: &Words,
    diagnostic: &str,
    log: Option<&str>,
    crashes: &[String],
    scrub: &Scrub,
) -> Vec<Part> {
    let mut out = vec![Part {
        name: "report.txt".into(),
        text: scrub.text(&format!(
            "Skykeep problem report\nPart of Skykeep: {}\nWhat happened: {}\n",
            words.area.trim(),
            words.summary.trim()
        )),
    }];
    out.push(Part {
        name: "system.txt".into(),
        text: scrub.text(diagnostic),
    });
    if let Some(log) = log.filter(|l| !l.trim().is_empty()) {
        out.push(Part {
            name: "diagnostics.log".into(),
            text: scrub.text(tail(log, LOG_TAIL)),
        });
    }
    for (i, c) in crashes.iter().take(CRASHES).enumerate() {
        out.push(Part {
            name: format!("crash-{}.txt", i + 1),
            text: scrub.text(c),
        });
    }
    out
}

/// Review: the report's files made and kept until Save.
pub fn prepare(words: Words, diagnostic: &str, scrub: &Scrub) -> Vec<Part> {
    let log = crate::diagnostics::path().and_then(|p| std::fs::read(p).ok());
    let log = log.map(|b| String::from_utf8_lossy(&b).into_owned());
    let mut made = parts(
        &words,
        diagnostic,
        log.as_deref(),
        &crate::crash::recent(CRASHES),
        scrub,
    );
    let days = quince_record::RECORD.days();
    if !days.is_empty() {
        made.push(Part {
            name: "downloads.txt".into(),
            text: scrub.text(&downloads(&days)),
        });
    }
    keep(words, made)
}

/// The reasons' names, in `quince_record::Why::code` order.
const WHYS: [&str; quince_record::WHYS] = [
    "other",
    "opened",
    "grid",
    "kept ahead",
    "posters",
    "kept on computer",
    "folders",
    "backup",
    "saved",
    "sync",
    "updates",
];

/// What Skykeep downloaded from Apple each day, and why: the first question when someone reports
/// their data allowance going (the record quince-record keeps on this computer).
pub fn downloads(days: &[quince_record::Day]) -> String {
    use std::fmt::Write;
    let mb = |b: u64| b.div_ceil(1024 * 1024);
    let mut out = String::from("Downloaded from iCloud, MB per day and reason (newest first)\n");
    for d in days {
        let total: u64 = d.bytes.iter().sum();
        let _ = write!(out, "{} total {}", d.date, mb(total));
        for (i, b) in d
            .bytes
            .iter()
            .enumerate()
            .filter(|(_, b)| **b >= 1024 * 1024)
        {
            let _ = write!(out, ", {} {}", WHYS.get(i).unwrap_or(&"?"), mb(*b));
        }
        for (program, b) in d.programs.iter().filter(|(_, b)| **b >= 1024 * 1024) {
            let _ = write!(out, ", read by {program} {}", mb(*b));
        }
        out.push('\n');
    }
    out
}

/// What Review showed, kept for Save; answered back for Review to show.
fn keep(words: Words, made: Vec<Part>) -> Vec<Part> {
    *PREPARED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((words, made.clone()));
    made
}

/// Where Save put the zip, and the issue it opened.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub path: String,
    pub file_name: String,
}

/// Save: the files Review showed, zipped into `folder` (made if missing), and their issue
/// address. Fails when Review was not shown first.
pub fn save(folder: &Path, version: &str, system: &str) -> Result<(Saved, String), String> {
    // Kept until the zip is written: a Save that fails (Downloads read-only, the disk full)
    // can be pressed again once that is put right, without going back to Review.
    let (words, made) = PREPARED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .ok_or("Review the report first.")?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let now = jiff::Zoned::now();
    let name = format!("Skykeep report {}.zip", now.strftime("%Y-%m-%d %H.%M.%S"));
    let path = folder.join(&name);
    let files: Vec<(&str, &[u8])> = made
        .iter()
        .map(|p| (p.name.as_str(), p.text.as_bytes()))
        .collect();
    let bytes = zip(&files, &now);
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&part, &path).map_err(|e| e.to_string())?;
    PREPARED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    let report = made.first().map(|p| p.text.as_str()).unwrap_or_default();
    let url = issue_url(&words, report, version, system, &name);
    Ok((
        Saved {
            path: path.to_string_lossy().into_owned(),
            file_name: name,
        },
        url,
    ))
}

/// The bug form, filled in: the title and the text fields GitHub fills from the address (it
/// fills no dropdown). The person's words are scrubbed as the zip's are; long ones are cut so
/// the address stays under `URL_MOST`.
pub fn issue_url(
    words: &Words,
    scrubbed_report: &str,
    version: &str,
    system: &str,
    zip: &str,
) -> String {
    // The person's words as report.txt has them, scrubbed.
    let said = scrubbed_report
        .lines()
        .find_map(|l| l.strip_prefix("What happened: "))
        .unwrap_or_default()
        .to_string();
    let area = words.area.trim();
    // A link can fill in text but never attach a file, so the box asks for the zip rather than
    // saying it is there: worded as "attached", reports came without it (#519, #593).
    let log = format!("Drag {zip} from the Skykeep folder in Downloads into this box.");
    let build = |said: &str| {
        let title: String = format!("{area}: {said}").chars().take(120).collect();
        format!(
            "{NEW_ISSUE}?template=bug_report.yml&title={}&what={}&version={}&system={}&log={}",
            encode(&title),
            encode(said),
            encode(version),
            encode(system),
            encode(&log),
        )
    };
    let mut cut: String = said.clone();
    let mut url = build(&cut);
    while url.len() > URL_MOST && !cut.is_empty() {
        let keep = cut.chars().count() * 3 / 4;
        cut = cut.chars().take(keep).collect::<String>();
        url = build(&format!("{cut}…"));
    }
    url
}

/// Percent-encoding for a query value: everything but the unreserved characters.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ---- The zip ----

/// A zip of `files`, each deflated, dated `at`: the format every system opens without help.
/// Written here rather than with a zip crate (the one the updater pulled in had a critical
/// advisory, Cargo.toml): this is the whole of what a report needs.
pub fn zip(files: &[(&str, &[u8])], at: &jiff::Zoned) -> Vec<u8> {
    use std::io::Write as _;
    let (time, date) = dos_time(at);
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let mut deflate =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        let _ = deflate.write_all(data);
        let packed = deflate.finish().unwrap_or_default();
        let crc = crc32fast::hash(data);
        let offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let (packed_len, len) = (
            u32::try_from(packed.len()).unwrap_or(u32::MAX),
            u32::try_from(data.len()).unwrap_or(u32::MAX),
        );
        let name_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
        // Local header: version 2.0, UTF-8 names (bit 11), deflate (8).
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        for v in [20u16, 1 << 11, 8, time, date] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, packed_len, len] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
        // Its entry in the central directory.
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        for v in [20u16, 20, 1 << 11, 8, time, date] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [crc, packed_len, len] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        for v in [name_len, 0, 0, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        // External attributes: a plain file, readable by its owner (rw-------) on Unix.
        central.extend_from_slice(&(0o100_600u32 << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let count = u16::try_from(files.len()).unwrap_or(u16::MAX);
    let at = u32::try_from(out.len()).unwrap_or(u32::MAX);
    let size = u32::try_from(central.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// MS-DOS time and date, as a zip stores them.
fn dos_time(at: &jiff::Zoned) -> (u16, u16) {
    let year = u16::try_from(at.year().clamp(1980, 2107) - 1980).unwrap_or(0);
    let time = (u16::try_from(at.hour()).unwrap_or(0) << 11)
        | (u16::try_from(at.minute()).unwrap_or(0) << 5)
        | (u16::try_from(at.second()).unwrap_or(0) / 2);
    let date = (year << 9)
        | (u16::try_from(at.month()).unwrap_or(1) << 5)
        | u16::try_from(at.day()).unwrap_or(1);
    (time, date)
}

/// The Skykeep folder in Downloads, where reports and a failed start's crash report go.
pub fn folder(downloads: &Path) -> PathBuf {
    downloads.join("Skykeep")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrub() -> Scrub {
        Scrub::new(Some(Path::new("/home/alex")), Some("alex"))
    }

    #[test]
    fn a_two_character_chinese_name_is_taken_out_and_two_latin_letters_are_not() {
        let s = Scrub::new(Some(Path::new("C:\\Users\\张伟")), Some("张伟"));
        let out = s.text("hello 张伟, opened C:\\Users\\张伟\\Desktop");
        assert!(!out.contains("张伟"), "{out}");
        let latin = Scrub::new(None, Some("ma"));
        assert_eq!(latin.text("src/main.rs"), "src/main.rs");
    }

    #[test]
    fn nothing_of_the_persons_is_left() {
        let s = scrub();
        let out = s.text(
            "failed to read /home/alex/Pictures/Holiday in Goa.heic: denied\n\
             signed in as alex.smith@example.com\n\
             record FOLDER::com.apple.CloudDocs::1F2E3D4C5B6A79880 gone\n\
             C:\\Users\\Alex\\Documents\\Budget.xlsx locked\n\
             uploading \"Tax return 2026.pdf\" (3 of 5)",
        );
        for gone in [
            "alex",
            "Alex",
            "Pictures",
            "Holiday",
            "Goa",
            "smith",
            "example.com",
            "1F2E3D4C",
            "Budget",
            "Documents",
            "Tax",
            "return",
        ] {
            assert!(!out.contains(gone), "{gone} left in:\n{out}");
        }
        let lines: Vec<&str> = out.lines().collect();
        assert!(lines[0].starts_with("failed to read ~/"), "{out}");
        assert!(lines[0].ends_with(".heic: denied"), "{out}");
        assert_eq!(lines[1], "signed in as […]");
        assert_eq!(lines[2], "record […] gone");
        assert!(lines[3].ends_with(".xlsx locked"), "{out}");
        assert!(
            lines[4].starts_with("uploading \"") && lines[4].ends_with(".pdf\" (3 of 5)"),
            "{out}"
        );
    }

    #[test]
    fn a_crash_still_says_where_it_was() {
        let s = scrub();
        let out = s.text(
            "Where: src-tauri/src/outbox.rs:412\n   3: quince_app::outbox::send::h9f8e7d6c5b4a3921\n\
             at /home/alex/.cargo/registry/src/index/tokio-1.47.0/src/runtime/task.rs:88\n\
             What: index out of range for slice of length 24",
        );
        assert!(out.contains("src-tauri/src/outbox.rs:412"), "{out}");
        assert!(out.contains("quince_app::outbox::send"), "{out}");
        assert!(!out.contains("h9f8e7d6"), "{out}");
        assert!(out.contains("tokio-1.47.0/src/runtime/task.rs:88"), "{out}");
        assert!(out.contains("length 24"), "{out}");
        assert!(!out.contains("alex"), "{out}");
    }

    #[test]
    fn the_same_name_hashes_the_same_way_and_hosts_are_not_files() {
        let s = scrub();
        let a = s.text("open Report.docx");
        let b = s.text("close Report.docx");
        assert_eq!(a.split(' ').nth(1), b.split(' ').nth(1));
        let host = "← 421 p123-ckdatabasews.icloud.com/database/1/com.apple.notes/…/changes";
        assert_eq!(s.text(host), host);
        let bare = "→ GET p123-ckdatabasews.icloud.com";
        assert_eq!(s.text(bare), bare);
        // Someone's own server is theirs: its name is hashed, its path too.
        let other = s.text("← 401 cal.alexsmith.example.org/dav/calendars");
        assert!(!other.contains("alexsmith"), "{other}");
    }

    #[test]
    fn each_part_is_named_as_the_bug_form_names_it() {
        let form = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../.github/ISSUE_TEMPLATE/bug_report.yml"
        ))
        .unwrap()
        // Checked out on Windows with CRLF line ends.
        .replace("\r\n", "\n");
        for (_, name) in AREAS {
            assert!(
                form.contains(&format!("        - {name}\n")),
                "{name} is not an option of the form"
            );
        }
        assert_eq!(area_name("drive"), "iCloud Drive");
        assert_eq!(area_name("<script>"), "Something else");
    }

    #[test]
    fn the_log_tail_starts_at_a_line_and_fits() {
        let log = "first line\nsecond line\nthird line\n";
        assert_eq!(tail(log, 1000), log);
        let t = tail(log, 15);
        assert_eq!(t, "third line\n");
        let big = "x".repeat(100) + "\n" + &"é".repeat(LOG_TAIL);
        assert!(tail(&big, LOG_TAIL).len() <= LOG_TAIL);
    }

    #[test]
    fn a_report_holds_the_words_the_system_the_log_and_three_crashes() {
        let words = Words {
            area: "Notes".into(),
            summary: "A note from alex@example.com won't open".into(),
        };
        let crashes: Vec<String> = (1..=5).map(|i| format!("crash {i}")).collect();
        let made = parts(
            &words,
            "System: Arch Linux\nHome /home/alex",
            Some("a\nb\n"),
            &crashes,
            &scrub(),
        );
        let names: Vec<&str> = made.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "report.txt",
                "system.txt",
                "diagnostics.log",
                "crash-1.txt",
                "crash-2.txt",
                "crash-3.txt"
            ]
        );
        assert!(made[0].text.contains("Part of Skykeep: Notes"));
        assert!(!made[0].text.contains("alex@"), "{}", made[0].text);
        assert!(made[1].text.contains("Home ~"), "{}", made[1].text);
        let none = parts(&words, "", None, &[], &scrub());
        assert_eq!(none.len(), 2);
    }

    /// A zip read back as any unzip would: the end record, the central directory, each
    /// entry's local header, its bytes inflated and checked against the CRC. Each name and
    /// its bytes, in order.
    fn unzip(z: &[u8]) -> Vec<(String, Vec<u8>)> {
        use std::io::Read as _;
        let u16_at = |i: usize| u16::from_le_bytes([z[i], z[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes([z[i], z[i + 1], z[i + 2], z[i + 3]]);
        let end = z.len() - 22;
        assert_eq!(u32_at(end), 0x0605_4b50);
        let count = u16_at(end + 10) as usize;
        let mut at_entry = u32_at(end + 16) as usize;
        let mut out = Vec::new();
        for _ in 0..count {
            assert_eq!(u32_at(at_entry), 0x0201_4b50);
            let crc = u32_at(at_entry + 16);
            let packed = u32_at(at_entry + 20) as usize;
            let len = u32_at(at_entry + 24) as usize;
            let name_len = u16_at(at_entry + 28) as usize;
            let name =
                String::from_utf8(z[at_entry + 46..at_entry + 46 + name_len].to_vec()).unwrap();
            let local = u32_at(at_entry + 42) as usize;
            assert_eq!(u32_at(local), 0x0403_4b50);
            assert_eq!(u16_at(local + 8), 8, "deflated");
            assert_eq!(u32_at(local + 14), crc, "the local header agrees");
            let start = local + 30 + u16_at(local + 26) as usize;
            let mut back = Vec::new();
            flate2::read::DeflateDecoder::new(&z[start..start + packed])
                .read_to_end(&mut back)
                .unwrap();
            assert_eq!(back.len(), len);
            assert_eq!(crc32fast::hash(&back), crc);
            out.push((name, back));
            at_entry += 46 + name_len;
        }
        out
    }

    #[test]
    fn the_zip_opens_and_holds_exactly_the_files() {
        let at = jiff::civil::date(2026, 12, 3)
            .at(21, 7, 30, 0)
            .in_tz("UTC")
            .unwrap();
        let files: [(&str, &[u8]); 3] = [
            ("report.txt", b"Skykeep problem report\n"),
            ("diagnostics.log", &[b'x'; 50_000]),
            ("empty.txt", b""),
        ];
        let back = unzip(&zip(&files, &at));
        assert_eq!(back.len(), 3);
        for ((name, data), (got_name, got)) in files.iter().zip(&back) {
            assert_eq!(name, got_name);
            assert_eq!(*data, got.as_slice());
        }
        // 21:07:30 on 3 December 2026.
        let (time, date) = dos_time(&at);
        assert_eq!(time, (21 << 11) | (7 << 5) | 15);
        assert_eq!(date, (46 << 9) | (12 << 5) | 3);
    }

    /// Review, then Save: the zip in the folder holds exactly what Review answered, byte for
    /// byte, scrubbed; a second Save without a Review is refused.
    #[test]
    fn save_writes_exactly_what_review_showed() {
        let downloads = tempfile::tempdir().unwrap();
        let words = Words {
            area: "Photos".into(),
            summary: "Holiday.heic from alex@example.com never uploads".into(),
        };
        let shown = keep(
            words.clone(),
            parts(
                &words,
                "System: Fedora Linux 43\nData: /home/alex/.local/share/io.github.yashwanthkamireddi.Skykeep",
                Some("2026-12-03T21:00:00Z diagnostics on (recording for a report)\n"),
                &["Skykeep crashed\nWhere: src-tauri/src/photos.rs:88".into()],
                &scrub(),
            ),
        );
        // A Save that fails (here a folder that cannot be made, under a file) can be pressed
        // again: what Review showed is still there.
        let blocked = downloads.path().join("a file");
        std::fs::write(&blocked, "x").unwrap();
        assert!(save(&blocked.join("Skykeep"), "0.1.58", "x").is_err());
        let (saved, url) = save(&folder(downloads.path()), "0.1.58", "Fedora Linux 43").unwrap();
        assert!(
            saved.file_name.starts_with("Skykeep report ") && saved.file_name.ends_with(".zip")
        );
        let path = std::path::Path::new(&saved.path);
        assert_eq!(path.parent().unwrap(), downloads.path().join("Skykeep"));
        let back = unzip(&std::fs::read(path).unwrap());
        let names: Vec<&str> = back.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            ["report.txt", "system.txt", "diagnostics.log", "crash-1.txt"]
        );
        for ((name, bytes), part) in back.iter().zip(&shown) {
            assert_eq!(name, &part.name);
            assert_eq!(bytes, part.text.as_bytes(), "{name} is what Review showed");
        }
        let all: String = shown.iter().map(|p| p.text.as_str()).collect();
        assert!(!all.contains("alex") && !all.contains("Holiday"), "{all}");
        assert!(
            all.contains("Data: ~/.local/share/io.github.yashwanthkamireddi.Skykeep"),
            "{all}"
        );
        assert!(url.contains("&what=") && !url.contains("alex"), "{url}");
        assert!(
            save(downloads.path(), "0.1.58", "x").is_err(),
            "Save needs a Review first"
        );
        // No partial file is left beside the zip.
        assert_eq!(
            std::fs::read_dir(downloads.path().join("Skykeep"))
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn the_issue_address_is_filled_in_and_never_too_long() {
        let words = Words {
            area: "iCloud Drive".into(),
            summary: "x".into(),
        };
        let report = format!(
            "Skykeep problem report\nWhat happened: {}\n",
            "a long story ".repeat(2000)
        );
        let url = issue_url(
            &words,
            &report,
            "0.1.58",
            "Fedora Linux 43",
            "Skykeep report 2026-12-03 21.07.30.zip",
        );
        assert!(url.len() <= URL_MOST, "{}", url.len());
        assert!(url.starts_with("https://github.com/YashwanthKamireddi/Skykeep/issues/new?template=bug_report.yml&title=iCloud%20Drive%3A%20a%20long"));
        assert!(url.contains("&version=0.1.58&"));
        assert!(url.contains("&system=Fedora%20Linux%2043&"));
        assert!(url.contains("&log=Drag%20Skykeep%20report%202026-12-03%2021.07.30.zip%20from%20the%20Skykeep%20folder%20in%20Downloads%20into%20this%20box."));
        let short = issue_url(
            &words,
            "What happened: It hangs & stops\n",
            "0.1.58",
            "Windows",
            "r.zip",
        );
        assert!(short.contains("&what=It%20hangs%20%26%20stops&"));
    }
}
