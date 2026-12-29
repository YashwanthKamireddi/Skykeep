//! Notes on the phone, as on the desktop: read from the phone's own library (instant, and there
//! offline), every change recorded and shown at once and sent behind through the same queue,
//! each pass from Apple laid under what is still on its way. All of it is
//! `quince_sync::notes`, the desktop's own code; this file says it in the phone's terms.
//!
//! The phone edits a note's text; its formatting (headings, lists, checklists, links, colours,
//! attachments) is carried from the text it was to the text it is by the engine
//! (`ckdocument::carry_runs`), so editing never loses what the phone doesn't draw.

use crate::{failed, runtime, Account, EngineError};
use quince_icloud::ckdocument::{carry_runs, Run};
use quince_icloud::note_style::{restyle, Format, Mark};
use quince_sync::notes as shared;
use tokio::sync::Mutex;

/// One pass at a time over Notes, sending or reading (see reminders.rs).
static PASS: Mutex<()> = Mutex::const_new(());

/// A folder, with how many notes are in it.
#[derive(uniffi::Record)]
pub struct NFolder {
    pub guid: String,
    pub title: String,
    pub parent_guid: Option<String>,
    pub count: u32,
    /// Recently Deleted: notes waiting to be purged, shown on their own.
    pub trash: bool,
}

/// A note in a list.
#[derive(uniffi::Record)]
pub struct NItem {
    pub guid: String,
    pub folder_guid: Option<String>,
    pub title: String,
    pub snippet: Option<String>,
    /// Unix seconds.
    pub modified_at: Option<i64>,
    pub pinned: bool,
    pub locked: bool,
}

/// How a stretch of a note's text is set. `start` and `length` are in UTF-16 units, as Kotlin
/// counts a string. `style`: 0 title, 1 heading, 2 subheading, 4 monospaced, 100 bulleted,
/// 101 dashed, 102 numbered, 103 checklist; none is body.
#[derive(uniffi::Record)]
pub struct NSpan {
    pub start: u32,
    pub length: u32,
    pub style: Option<u32>,
    pub indent: u32,
    /// A checklist item: ticked or not.
    pub checked: Option<bool>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub link: Option<String>,
    /// A table, picture or other attachment this one character stands for, by id.
    pub attachment: Option<String>,
    pub quote: bool,
    /// Notes' text colour: 1 purple, 2 pink, 3 orange, 4 mint, 5 blue.
    pub emphasis: Option<u32>,
}

/// A note opened: its text and how it is set.
#[derive(uniffi::Record)]
pub struct NDoc {
    pub guid: String,
    pub folder_guid: Option<String>,
    pub title: String,
    pub text: String,
    pub spans: Vec<NSpan>,
    pub pinned: bool,
    pub locked: bool,
    /// False for a note this app can show but not yet change safely; shown read only.
    pub editable: bool,
    /// When it last changed (Unix seconds), shown above it.
    pub modified_at: Option<i64>,
}

/// What a sync of Notes came to.
#[derive(uniffi::Record)]
pub struct NSync {
    pub folders: u32,
    pub notes: u32,
    pub waiting: u32,
    pub refused: Vec<String>,
    /// Advanced Data Protection holds Notes until the person approves on one of their
    /// devices: nothing was asked of Apple, and nothing is retried before then.
    pub paused: bool,
}

fn count(n: impl TryInto<u32>) -> u32 {
    n.try_into().unwrap_or(u32::MAX)
}

fn spans(runs: &[Run]) -> Vec<NSpan> {
    let mut at = 0u64;
    runs.iter()
        .map(|r| {
            let span = NSpan {
                start: count(at),
                length: count(r.length),
                style: r.style.map(count),
                indent: count(r.indent),
                checked: r.checked,
                bold: r.bold,
                italic: r.italic,
                underline: r.underline,
                strike: r.strike,
                link: r.link.clone(),
                attachment: r.attachment.clone(),
                quote: r.quote,
                emphasis: r.emphasis.map(count),
            };
            at += r.length;
            span
        })
        .collect()
}

fn item(n: quince_core::notes::Note) -> NItem {
    NItem {
        guid: n.guid,
        folder_guid: n.folder_guid,
        title: n.title,
        snippet: n.snippet,
        modified_at: n.modified_at,
        pinned: n.pinned,
        locked: n.locked,
    }
}

fn stored_runs(l: &quince_core::Library, guid: &str) -> quince_core::Result<Option<Vec<Run>>> {
    Ok(l.note_runs(guid)?
        .and_then(|r| serde_json::from_str(&r).ok()))
}

/// `runs` with the checklist item on the line holding UTF-16 position `at` ticked or not. The
/// whole line: an item can be several runs (a bold word in it), and every one carries the tick.
fn tick(text: &str, runs: &[Run], at: u32, checked: bool) -> Vec<Run> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let at = usize::try_from(at).unwrap_or(usize::MAX).min(units.len());
    let newline = u16::from(b'\n');
    let line_start = units[..at]
        .iter()
        .rposition(|&u| u == newline)
        .map_or(0, |i| i + 1);
    let line_end = units[at..]
        .iter()
        .position(|&u| u == newline)
        .map_or(units.len(), |i| at + i);
    let mut runs = runs.to_vec();
    let mut start = 0usize;
    for r in &mut runs {
        let end = start + usize::try_from(r.length).unwrap_or(0);
        if start <= line_end && end > line_start && r.checked.is_some() {
            r.checked = Some(checked);
        }
        start = end;
    }
    runs
}

/// Character formatting the phone sets, as Notes' B, I, U and S.
#[derive(uniffi::Enum, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum NMark {
    Bold,
    Italic,
    Underline,
    Strike,
}

/// A change of formatting, as Notes' Aa panel and checklist button make it.
#[derive(uniffi::Enum, Clone, PartialEq, Eq, Debug)]
pub enum NFormat {
    /// The lines touched set in one of [`NSpan`]'s styles; none is body.
    Style { style: Option<u32> },
    /// A mark on or off over the letters.
    Mark { mark: NMark, on: bool },
    /// The lines touched indented (`by` > 0) or outdented.
    Indent { by: i32 },
}

/// Formatting set over UTF-16 units `start..end` of a note's text.
#[derive(uniffi::Record)]
pub struct NSet {
    pub start: u32,
    pub end: u32,
    pub formats: Vec<NFormat>,
}

impl From<&NFormat> for Format {
    fn from(f: &NFormat) -> Self {
        match *f {
            NFormat::Style { style } => Format::Style(style.map(u64::from)),
            NFormat::Mark { mark, on } => Format::Mark(
                match mark {
                    NMark::Bold => Mark::Bold,
                    NMark::Italic => Mark::Italic,
                    NMark::Underline => Mark::Underline,
                    NMark::Strike => Mark::Strike,
                },
                on,
            ),
            NFormat::Indent { by } => Format::Indent(i64::from(by)),
        }
    }
}

/// `text`, typed over `base`, saved: see [`Account::note_save`].
fn save_note(
    l: &mut quince_core::Library,
    guid: &str,
    base: Option<&str>,
    text: &str,
) -> quince_core::Result<()> {
    let before = l.note_body(guid)?.ok_or_else(gone)?;
    let base_runs = stored_runs(l, guid)?;
    let (whole, runs) = match &base_runs {
        // Carried from the merged text's own past, so the other device's formatting stays.
        Some(r) => {
            let (whole, _) = with_theirs(base, text, &before, Vec::new());
            let runs = carry_runs(&before, r, &whole);
            (whole, Some(runs))
        }
        None => (with_theirs(base, text, &before, Vec::new()).0, None),
    };
    shared::record_note_save(l, guid, &whole, Some(before), runs, base_runs)
}

/// `text`, as typed over the note the library holds, saved with each of `parts` set, in order:
/// one change, recorded and sent behind as a save is, in the same runs
/// the desktop writes. Its formatting before is carried to `text` first, as a save carries it,
/// so nothing set before (links, colours, attachments) is lost. Answers the runs as saved.
fn format_note(
    l: &mut quince_core::Library,
    guid: &str,
    base: Option<&str>,
    text: &str,
    parts: &[NSet],
) -> quince_core::Result<Vec<Run>> {
    let n = l.note(guid)?.ok_or_else(gone)?;
    if n.locked || !n.editable {
        return Err(quince_core::Error::Io(std::io::Error::other(
            "This note holds formatting Skykeep can't rewrite safely, so it stays read-only.",
        )));
    }
    let before = l.note_body(guid)?.ok_or_else(gone)?;
    let base_runs = stored_runs(l, guid)?;
    let mut runs = carry_runs(&before, base_runs.as_deref().unwrap_or_default(), text);
    let at = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
    for part in parts {
        let formats: Vec<Format> = part.formats.iter().map(Format::from).collect();
        runs = restyle(text, &runs, at(part.start), at(part.end), &formats).ok_or_else(|| {
            quince_core::Error::Io(std::io::Error::other(
                "This note's formatting couldn't be changed here.",
            ))
        })?;
    }
    let (whole, laid) = with_theirs(base, text, &before, runs.clone());
    shared::record_note_save(l, guid, &whole, Some(before), Some(laid), base_runs)?;
    Ok(runs)
}

/// `text`, typed over `base`, with what another device changed meanwhile kept: `before` is what
/// the library holds now, and where it is not what the typing began from, both edits stay, as
/// Notes merges them. `runs`, over `text`, are laid over the outcome. Saved as typed, a note left
/// open on the phone took back what had been written on the Mac since, on every device.
fn with_theirs(base: Option<&str>, text: &str, before: &str, runs: Vec<Run>) -> (String, Vec<Run>) {
    let merged = base
        .filter(|b| *b != before)
        .and_then(|b| quince_icloud::notes::merge_edits(b, text, before));
    match merged {
        Some(whole) if whole != text => {
            let laid = carry_runs(text, &runs, &whole);
            (whole, laid)
        }
        _ => (text.to_string(), runs),
    }
}

impl Account {
    fn with_notes<T>(
        &self,
        f: impl FnOnce(&mut quince_core::Library) -> quince_core::Result<T>,
    ) -> Result<T, EngineError> {
        let (lock, _) = self.library()?;
        runtime().block_on(async {
            let mut l = lock.lock().await;
            f(&mut l).map_err(failed)
        })
    }
}

fn gone() -> quince_core::Error {
    quince_core::Error::Io(std::io::Error::other(
        "This note isn't here any more: it was deleted, here or on another device.",
    ))
}

/// An attachment in a note, as the phone shows it: a picture drawn in the note, anything else
/// (a PDF, a scan, a file) a card that opens in the app the phone uses for it.
#[derive(uniffi::Record)]
pub struct NAttachment {
    pub id: String,
    /// `image`, `drawing`, `table`, `document`, `audio`, `video`, `inline`, `link` or `file`.
    pub kind: String,
    /// Its own name, made a plain file name (never a path); one from its id when it has none.
    pub name: String,
    /// Apple's type identifier (`com.adobe.pdf`), for the app that opens it.
    pub uti: String,
    pub size: Option<i64>,
    /// Whether Apple keeps a picture of it to draw in its place.
    pub has_preview: bool,
    /// A tag or a mention: the words it stands for, drawn as text. A link: its page's title.
    pub title: Option<String>,
    /// A link's web address (`http` or `https`), opened in the phone's browser.
    pub url: Option<String>,
}

/// Which of an attachment's files is wanted.
#[derive(uniffi::Enum, Clone, Copy, PartialEq, Eq)]
pub enum NPart {
    /// The file itself, to open.
    File,
    /// Apple's picture of it, to draw in the note (a drawing: its rendering).
    Picture,
}

#[uniffi::export]
impl Account {
    /// What the attachment `id` in a note is. Kept in the library once known: an attachment
    /// never changes under its id, so a note opens on its pictures and cards at once, offline
    /// too, as the desktop's do.
    pub fn note_attachment(&self, id: String) -> Result<NAttachment, EngineError> {
        let key = format!("notes.attachment.{id}");
        let kept = self.with_notes(|l| l.state(&key))?;
        // As the desktop keeps it: Apple's answer as JSON (note_media::AttachmentInfo).
        // One this version reads differently (a link kept as a file) is asked again.
        let info: serde_json::Value = match kept.and_then(|k| quince_icloud::note_media::kept(&k)) {
            Some(info) => info,
            None => {
                let (http, root, params) = self.notes_context()?;
                let info = runtime()
                    .block_on(quince_icloud::note_media::info(&http, &root, params, &id))
                    .map_err(failed)?;
                let info = serde_json::to_value(&info).map_err(failed)?;
                let _ = self.with_notes(|l| l.set_state(&key, &info.to_string()));
                info
            }
        };
        let text = |k: &str| info.get(k).and_then(serde_json::Value::as_str);
        Ok(NAttachment {
            name: attachment_name(text("filename"), &id),
            kind: text("kind").unwrap_or("file").to_string(),
            uti: text("uti").unwrap_or_default().to_string(),
            size: info.get("size").and_then(serde_json::Value::as_i64),
            has_preview: info
                .get("hasPreview")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            title: text("title").map(str::to_string),
            url: text("url").map(str::to_string),
            id,
        })
    }

    /// An attachment's file or picture fetched to `path` (the app's cache), once: a path that
    /// has it already is left as it is.
    pub fn note_attachment_file(
        &self,
        id: String,
        part: NPart,
        path: String,
    ) -> Result<(), EngineError> {
        let target = std::path::PathBuf::from(&path);
        if target.exists() {
            return Ok(());
        }
        let kind = self.note_attachment(id.clone())?.kind;
        let part = match part {
            NPart::File => quince_icloud::note_media::Part::File,
            NPart::Picture if kind == "drawing" => quince_icloud::note_media::Part::Drawing,
            NPart::Picture => quince_icloud::note_media::Part::Preview,
        };
        let (http, root, params) = self.notes_context()?;
        let bytes = runtime()
            .block_on(quince_icloud::note_media::bytes(
                &http, &root, params, &id, part,
            ))
            .map_err(failed)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(failed)?;
        }
        // Written beside it and moved into place whole, so a half-written file is never read.
        let partial = target.with_extension("part");
        std::fs::write(&partial, &bytes).map_err(failed)?;
        std::fs::rename(&partial, &target).map_err(failed)
    }

    /// The folders, in Apple's order, each with how many notes it holds.
    pub fn note_folders(&self) -> Result<Vec<NFolder>, EngineError> {
        self.with_notes(|l| {
            let (_, counts) = l.note_counts()?;
            Ok(l.note_folders()?
                .into_iter()
                .map(|f| NFolder {
                    count: count(
                        counts
                            .iter()
                            .find(|(g, _)| *g == f.guid)
                            .map_or(0, |(_, n)| *n),
                    ),
                    trash: f.is_trash(),
                    guid: f.guid,
                    title: f.title,
                    parent_guid: f.parent_guid,
                })
                .collect())
        })
    }

    /// The notes in a folder, or in all but Recently Deleted (`None`): pinned first, then the
    /// most recently changed, as Notes lists them.
    pub fn notes(&self, folder_guid: Option<String>) -> Result<Vec<NItem>, EngineError> {
        self.with_notes(|l| {
            Ok(l.notes_in(folder_guid.as_deref())?
                .into_iter()
                .map(item)
                .collect())
        })
    }

    /// Notes whose title or text has every word of `query`.
    pub fn search_notes(&self, query: String) -> Result<Vec<NItem>, EngineError> {
        self.with_notes(|l| Ok(l.search_notes(&query)?.into_iter().map(item).collect()))
    }

    /// A note opened, with its text and formatting.
    pub fn note(&self, guid: String) -> Result<NDoc, EngineError> {
        self.with_notes(|l| {
            let n = l.note(&guid)?.ok_or_else(gone)?;
            let text = l.note_body(&guid)?.unwrap_or_default();
            let runs = stored_runs(l, &guid)?.unwrap_or_default();
            Ok(NDoc {
                spans: spans(&runs),
                guid: n.guid,
                folder_guid: n.folder_guid,
                title: n.title,
                text,
                pinned: n.pinned,
                locked: n.locked,
                editable: n.editable && !n.locked,
                modified_at: n.modified_at,
            })
        })
    }

    /// The note's text as edited here: shown at once, sent behind. Its formatting is carried
    /// over from what the text was, so every heading, checklist and link stays where it was.
    /// `base` is the text the typing began from: what another device changed since stays too.
    pub fn note_save(
        &self,
        guid: String,
        base: Option<String>,
        text: String,
    ) -> Result<(), EngineError> {
        self.with_notes(|l| save_note(l, &guid, base.as_deref(), &text))
    }

    /// The note's text as typed, saved with formatting set over parts of it (Notes' Aa panel, the
    /// checklist button, what was pasted), as one change: shown at once, sent behind. Answers how the
    /// text is now set. `base` as for [`Account::note_save`].
    pub fn note_format(
        &self,
        guid: String,
        base: Option<String>,
        text: String,
        parts: Vec<NSet>,
    ) -> Result<Vec<NSpan>, EngineError> {
        self.with_notes(|l| {
            format_note(l, &guid, base.as_deref(), &text, &parts).map(|r| spans(&r))
        })
    }

    /// A checklist item ticked or unticked: the paragraph holding UTF-16 position `at`.
    pub fn note_check(&self, guid: String, at: u32, checked: bool) -> Result<(), EngineError> {
        self.with_notes(|l| {
            let text = l.note_body(&guid)?.ok_or_else(gone)?;
            let Some(base_runs) = stored_runs(l, &guid)? else {
                return Ok(());
            };
            let runs = tick(&text, &base_runs, at, checked);
            if runs == base_runs {
                return Ok(());
            }
            shared::record_note_save(
                l,
                &guid,
                &text,
                Some(text.clone()),
                Some(runs),
                Some(base_runs),
            )
        })
    }

    /// A new note in `folder_guid` (Apple's own Notes folder when none): shown at once.
    pub fn note_create(
        &self,
        folder_guid: Option<String>,
        text: String,
    ) -> Result<String, EngineError> {
        self.with_notes(|l| shared::record_note_create(l, folder_guid, &text))
    }

    /// Moved into another folder.
    pub fn note_move(&self, guid: String, folder_guid: Option<String>) -> Result<(), EngineError> {
        self.with_notes(|l| shared::record_note_move(l, &guid, folder_guid))
    }

    /// Pinned or unpinned.
    pub fn note_pin(&self, guid: String, pinned: bool) -> Result<(), EngineError> {
        self.with_notes(|l| shared::record_note_pin(l, &guid, pinned))
    }

    /// Deleted: to Recently Deleted, or from there for good, as Notes does it. `shown_in` is the
    /// folder the note was listed or opened in when Delete was pressed (none for Notes' own):
    /// deleted for good only when that was Recently Deleted, so a second tap never is.
    pub fn note_delete(&self, guid: String, shown_in: Option<String>) -> Result<(), EngineError> {
        self.with_notes(|l| {
            let n = l.note(&guid)?.ok_or_else(gone)?;
            shared::record_note_delete_shown(l, &n, shown_in.as_deref())
        })
    }

    /// Undo a delete made here: the note back in `folder_guid`, where it was. Not sent yet,
    /// the delete is taken off the queue and Apple never hears of it; sent, a move back
    /// follows it.
    pub fn note_undelete(
        &self,
        guid: String,
        folder_guid: Option<String>,
    ) -> Result<(), EngineError> {
        self.with_notes(|l| shared::record_note_restore(l, &guid, folder_guid))
    }

    /// A new folder at the top of Notes, made at Apple and read back, as the desktop makes one.
    pub fn note_folder_create(&self, title: String) -> Result<(), EngineError> {
        let (http, root, params) = self.notes_context()?;
        runtime()
            .block_on(quince_icloud::notes::create_folder_cloudkit(
                &http, &root, params, &title, None,
            ))
            .map_err(failed)?;
        self.notes_reread()
    }

    /// A folder renamed at Apple and read back.
    pub fn note_folder_rename(&self, guid: String, title: String) -> Result<(), EngineError> {
        let (http, root, params) = self.notes_context()?;
        runtime()
            .block_on(quince_icloud::notes::rename_folder_cloudkit(
                &http, &root, params, &guid, &title,
            ))
            .map_err(failed)?;
        self.notes_reread()
    }

    /// A folder deleted at Apple: its notes, and those of every folder inside it, to Recently
    /// Deleted (as Notes does it), then read back.
    pub fn note_folder_delete(&self, guid: String) -> Result<(), EngineError> {
        let (http, root, params) = self.notes_context()?;
        let (folders, notes) = self.with_notes(|l| Ok((l.note_folders()?, l.notes_in(None)?)))?;
        runtime()
            .block_on(quince_icloud::notes::delete_folder_cloudkit(
                &http, &root, params, &folders, &notes, &guid,
            ))
            .map_err(failed)?;
        self.notes_reread()
    }

    /// The changes made here sent to Apple, oldest first, then Apple's Notes read and laid
    /// under whatever is still on its way, as the desktop does it.
    pub fn notes_sync(&self) -> Result<NSync, EngineError> {
        // The session and whose library it is, read in one look (see reminders_sync).
        let apple = self.apple("notes")?;
        let lock = self.library_of(&apple)?;
        runtime().block_on(async {
            let waits = apple.waiting.contains(&shared::NOTES);
            // Held by Advanced Data Protection: nothing is sent until the approval (see
            // reminders_sync).
            let report = match apple.cloudkit.as_deref() {
                Some(root) if !waits => {
                    quince_sync::queue::drain_as(&lock, shared::NOTES, &PASS, &apple.account, |p| {
                        shared::send(&lock, &apple.http, root, apple.params.clone(), p)
                    })
                    .await
                }
                _ => quince_sync::queue::Report {
                    outcome: quince_sync::queue::Outcome::Later,
                    sent: false,
                    refused: Vec::new(),
                },
            };
            let pass = self
                .pass(quince_sync::pass::NOTES, &apple, &lock, &PASS)
                .await;
            let paused =
                crate::pass::settled(&pass, "Apple hasn't offered Notes for this account.")?;
            let l = lock.lock().await;
            let (all, _) = l.note_counts().map_err(failed)?;
            let folders = l
                .note_folders()
                .map_err(failed)?
                .into_iter()
                .filter(|f| !f.is_trash())
                .count();
            let waiting = l.outbox_pending(shared::NOTES).map_err(failed)?.len();
            Ok(NSync {
                folders: count(folders),
                notes: count(all),
                waiting: count(waiting),
                refused: report.refused.into_iter().map(|(_, why)| why).collect(),
                paused,
            })
        })
    }
}

/// A Notes password held in memory, wiped when let go of. Not by a `fill(0)` of our own on drop,
/// as it once was: the compiler may leave out a write nothing reads back.
type Secret = zeroize::Zeroizing<String>;

/// The Notes passwords that opened a locked note this session, newest first: in this process's
/// memory only (never the library, the Keystore or disk), as the desktop holds them. Notes uses
/// one password for every locked note (older notes may keep an older one), so one typed opens
/// every note it locks until the app locks them again, as on iPhone.
static PASSWORDS: std::sync::Mutex<Vec<Secret>> = std::sync::Mutex::new(Vec::new());

fn passwords() -> std::sync::MutexGuard<'static, Vec<Secret>> {
    PASSWORDS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn kept_passwords() -> Vec<Secret> {
    passwords().clone()
}

fn remember(password: &str) {
    let mut kept = passwords();
    kept.retain(|s| s.as_str() != password);
    kept.insert(0, Secret::new(password.to_string()));
}

/// Every password this session held let go of: Lock Now, the app leaving the screen, signing out.
pub(crate) fn forget_passwords() {
    passwords().clear();
}

/// A locked note's document opened with the password typed, or with none typed, with one that
/// opened a note earlier this session. A password typed is the person's answer: when it is
/// wrong they are told so, never shown the note through an older one. `None`: nothing tried
/// opens it. `open` refuses ([`quince_icloud::Error::Refused`]) only a wrong password; any
/// other failure (a record this can't read) is not hidden behind "wrong password".
fn open_with(
    typed: Option<&str>,
    kept: &[Secret],
    open: impl Fn(&str) -> quince_icloud::Result<Vec<u8>>,
) -> quince_icloud::Result<Option<Vec<u8>>> {
    let tries: Vec<&str> = match typed {
        Some(p) => vec![p],
        None => kept.iter().map(|p| p.as_str()).collect(),
    };
    for password in tries {
        match open(password) {
            Ok(plain) => return Ok(Some(plain)),
            Err(quince_icloud::Error::Refused(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(None)
}

/// What opening a locked note came to.
#[derive(uniffi::Enum)]
pub enum NUnlock {
    /// Opened, read only: its text and formatting, for the screen only (never stored).
    Opened { doc: NDoc },
    /// Its password is wanted: none was typed and none this session opens it, or the one typed
    /// was wrong. After a wrong one, the hint left with the password, if any, as Notes shows it.
    Password { hint: Option<String> },
}

#[uniffi::export]
impl Account {
    /// A password-locked note opened with `password`, or with none, with a password that opened
    /// a note earlier this session (asking Apple nothing when there is none). Its text is
    /// fetched from Apple each time and never written to the library: a locked note's words
    /// never reach the phone's storage. The password is kept in memory until
    /// [`Account::notes_lock_now`] or signing out.
    pub fn note_unlock(
        &self,
        guid: String,
        password: Option<String>,
    ) -> Result<NUnlock, EngineError> {
        use quince_icloud::notes::locked;
        let typed = password.map(Secret::new).filter(|p| !p.is_empty());
        let kept = kept_passwords();
        if typed.is_none() && kept.is_empty() {
            return Ok(NUnlock::Password { hint: None });
        }
        let (http, root, params) = self.notes_context()?;
        let record = runtime()
            .block_on(locked::record_cloudkit(&http, &root, params, &guid))
            .map_err(failed)?;
        let sealed = locked::sealed(&record).map_err(failed)?;
        let Some(plain) = open_with(typed.as_deref().map(String::as_str), &kept, |p| {
            locked::decrypt(&sealed, p)
        })
        .map_err(failed)?
        else {
            return Ok(NUnlock::Password {
                hint: typed.and_then(|_| locked::hint(&record)),
            });
        };
        if let Some(p) = &typed {
            remember(p);
        }
        let opened = locked::read(&plain).map_err(failed)?;
        let n = self.with_notes(|l| l.note(&guid)?.ok_or_else(gone))?;
        Ok(NUnlock::Opened {
            doc: NDoc {
                spans: spans(&opened.runs),
                guid: n.guid,
                folder_guid: n.folder_guid,
                title: n.title,
                text: opened.body,
                pinned: n.pinned,
                locked: true,
                editable: false,
                modified_at: n.modified_at,
            },
        })
    }

    /// Every locked note locked again: the passwords this session held are wiped.
    pub fn notes_lock_now(&self) {
        forget_passwords();
    }
}

/// What a call to Apple's Notes needs: the client, CloudKit's address, the session's parameters.
type Apple = (reqwest::Client, String, Vec<(String, String)>);

impl Account {
    fn notes_context(&self) -> Result<Apple, EngineError> {
        let c = self.client();
        let root = c
            .session()
            .service_url("ckdatabasews")
            .ok_or_else(|| failed("Apple hasn't offered Notes for this account."))?;
        Ok((c.http().clone(), root, c.service_params()))
    }

    /// Apple's Notes read again after a folder change that reached Apple. Failing, it is not the
    /// change failing (it is made): the next sync brings the screen up to date.
    fn notes_reread(&self) -> Result<(), EngineError> {
        let apple = self.apple("notes")?;
        let lock = self.library_of(&apple)?;
        let _ = runtime().block_on(self.pass(quince_sync::pass::NOTES, &apple, &lock, &PASS));
        Ok(())
    }
}

/// A plain file name for an attachment: its own name with anything a path could be made of
/// taken out, or one made from its id. Whoever shared the note chose the name.
fn attachment_name(name: Option<&str>, id: &str) -> String {
    let clean: String = name
        .unwrap_or_default()
        .chars()
        // Nor the marks that turn text round: `invoice<RLO>fdp.apk` read as a PDF's name.
        .filter(|c| {
            !matches!(c, '/' | '\\' | '\0' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                && !c.is_control()
        })
        .collect();
    let clean = clean.trim().trim_start_matches('.').to_string();
    if clean.is_empty() {
        format!(
            "attachment-{}",
            id.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
        )
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused() -> quince_icloud::Error {
        quince_icloud::Error::Refused("That password didn’t open this note.".into())
    }

    /// The opener a note locked with `right` would be.
    fn lock(right: &'static str) -> impl Fn(&str) -> quince_icloud::Result<Vec<u8>> {
        move |p| {
            if p == right {
                Ok(b"opened".to_vec())
            } else {
                Err(refused())
            }
        }
    }

    /// A wrong password typed is answered wrong: the note never opens through a password kept
    /// from earlier, which would show it to whoever typed anything at all.
    #[test]
    fn a_wrong_password_typed_never_opens_through_a_kept_one() {
        let kept = vec![Secret::new("right".to_string())];
        assert_eq!(
            open_with(Some("guess"), &kept, lock("right")).unwrap(),
            None
        );
        assert_eq!(
            open_with(Some("right"), &[], lock("right")).unwrap(),
            Some(b"opened".to_vec())
        );
    }

    /// With nothing typed, each password kept this session is tried (older notes may keep an
    /// older one), and a note none opens asks for its own.
    #[test]
    fn kept_passwords_open_every_note_they_lock() {
        let kept = ["new", "old"].map(|p| Secret::new(p.to_string()));
        assert_eq!(
            open_with(None, &kept, lock("old")).unwrap(),
            Some(b"opened".to_vec())
        );
        assert_eq!(open_with(None, &kept, lock("other")).unwrap(), None);
        assert_eq!(open_with(None, &[], lock("old")).unwrap(), None);
    }

    /// A record this can't read is said so, never turned into "wrong password".
    #[test]
    fn a_broken_record_is_not_a_wrong_password() {
        let broken = |_: &str| -> quince_icloud::Result<Vec<u8>> {
            Err(quince_icloud::Error::Protocol("IV was 12 bytes".into()))
        };
        assert!(matches!(
            open_with(Some("pw"), &[], broken),
            Err(quince_icloud::Error::Protocol(_))
        ));
    }

    /// Compiles only for a type that wipes itself when dropped.
    fn wiped_on_drop(_: &impl zeroize::ZeroizeOnDrop) {}

    /// Lock Now leaves no password behind, and one used again moves to the front once. Both the
    /// one kept and the copy handed out to open a note wipe themselves when let go of.
    #[test]
    fn passwords_are_kept_once_and_wiped_on_lock() {
        remember("a");
        remember("b");
        remember("a");
        let handed_out = kept_passwords();
        assert_eq!(handed_out, ["a", "b"].map(|p| Secret::new(p.to_string())));
        wiped_on_drop(&handed_out[0]);
        wiped_on_drop(&passwords()[0]);
        forget_passwords();
        assert!(kept_passwords().is_empty());
    }

    /// A checklist item made of three runs (a bold word in the middle) is ticked whole, and
    /// the item on the next line is left as it was.
    #[test]
    fn a_tick_covers_the_whole_line_and_only_it() {
        let item = |length, bold| Run {
            length,
            style: Some(103),
            checked: Some(false),
            bold,
            ..Run::default()
        };
        // "Buy milk now\nCall Ada\n": runs "Buy ", "milk", " now\n", "Call Ada\n".
        let runs = vec![
            item(4, false),
            item(4, true),
            item(5, false),
            item(9, false),
        ];
        let text = "Buy milk now\nCall Ada\n";
        let ticked = tick(text, &runs, 5, true);
        assert_eq!(
            ticked.iter().map(|r| r.checked).collect::<Vec<_>>(),
            vec![Some(true), Some(true), Some(true), Some(false)]
        );
    }

    /// An attachment's name is made one plain file name: never a path, never hidden, and named
    /// from its id when nothing is left.
    #[test]
    fn an_attachment_name_is_one_plain_file_name() {
        assert_eq!(attachment_name(Some("Trip.pdf"), "A1"), "Trip.pdf");
        assert_eq!(
            attachment_name(Some("../../cookies.json"), "A1"),
            "cookies.json"
        );
        assert_eq!(attachment_name(Some("a/b\\c"), "A1"), "abc");
        assert_eq!(attachment_name(None, "AB-12"), "attachment-AB12");
        assert_eq!(attachment_name(Some(".."), "X"), "attachment-X");
    }

    /// A note in a fresh library: "Trip\n", a picture, then "Passport\nTickets", the
    /// picture's run naming it as Apple's does.
    fn library_with_picture() -> (quince_core::Library, String, Vec<Run>) {
        use quince_core::notes::{Note, NoteFolder};
        let mut l = quince_core::Library::in_memory().unwrap();
        l.put_note_folders(&[NoteFolder {
            guid: "DefaultFolder-CloudKit".into(),
            title: "Notes".into(),
            sort_order: 0,
            parent_guid: None,
            shared_by: None,
        }])
        .unwrap();
        let text = "Trip\n\u{FFFC}\nPassport\nTickets".to_string();
        let runs = vec![
            Run {
                length: 5,
                style: Some(0),
                ..Run::default()
            },
            Run {
                length: 1,
                attachment: Some("Media/pic".into()),
                ..Run::default()
            },
            Run {
                length: 17,
                ..Run::default()
            },
        ];
        l.put_notes(&[Note {
            guid: "Note/A".into(),
            folder_guid: Some("DefaultFolder-CloudKit".into()),
            title: "Trip".into(),
            snippet: None,
            body: Some(text.clone()),
            locked: false,
            pinned: false,
            created_at: None,
            modified_at: None,
            editable: true,
            etag: Some("t1".into()),
            runs: Some(serde_json::to_string(&runs).unwrap()),
            shared_by: None,
        }])
        .unwrap();
        (l, text, runs)
    }

    /// A note left open on the phone while it changes on the Mac, then typed in: both stay, as
    /// does its picture. The phone's text was saved over the Mac's, gone from every device.
    #[test]
    fn typing_in_a_note_changed_elsewhere_keeps_both() {
        let (mut l, now, _) = library_with_picture();
        let opened = now.replace("Passport\n", "");
        assert_ne!(opened, now, "the Mac added a line since");
        let typed = opened.replace("Trip\n", "Trip to Rome\n");
        save_note(&mut l, "Note/A", Some(&opened), &typed).unwrap();
        let both = now.replace("Trip\n", "Trip to Rome\n");
        assert_eq!(l.note_body("Note/A").unwrap(), Some(both.clone()));
        let runs = stored_runs(&l, "Note/A").unwrap().unwrap();
        assert!(runs.iter().any(|r| r.attachment.is_some()));
        // Typed over what is there now: saved as typed, a deletion too.
        let less = both.replace("Passport\n", "");
        save_note(&mut l, "Note/A", Some(&both), &less).unwrap();
        assert_eq!(l.note_body("Note/A").unwrap(), Some(less));
    }

    fn part(start: u32, end: u32, format: NFormat) -> NSet {
        NSet {
            start,
            end,
            formats: vec![format],
        }
    }

    /// Formatting set on the phone is saved into the library and queued for Apple as one save
    /// of the same text, and read back as set; the picture keeps its character and its run.
    #[test]
    fn formatting_is_saved_read_back_and_keeps_text_and_attachments() {
        let (mut l, text, _) = library_with_picture();
        // "Passport" and "Tickets" made a checklist, then "Passport" bold.
        let passport = 7;
        let end = u32::try_from(text.encode_utf16().count()).unwrap();
        let check = NFormat::Style { style: Some(103) };
        format_note(&mut l, "Note/A", None, &text, &[part(passport, end, check)]).unwrap();
        let bold = NFormat::Mark {
            mark: NMark::Bold,
            on: true,
        };
        let saved = format_note(
            &mut l,
            "Note/A",
            None,
            &text,
            &[part(passport, passport + 8, bold)],
        )
        .unwrap();

        assert_eq!(
            l.note_body("Note/A").unwrap().as_deref(),
            Some(text.as_str())
        );
        let read = stored_runs(&l, "Note/A").unwrap().unwrap();
        assert_eq!(read, saved, "the library holds the runs answered");
        let shown = spans(&read);
        let at = |pos: u32| {
            shown
                .iter()
                .find(|s| pos >= s.start && pos < s.start + s.length)
                .unwrap()
        };
        assert_eq!(at(0).style, Some(0), "the title stays");
        assert_eq!(at(5).attachment.as_deref(), Some("Media/pic"));
        assert_eq!(at(5).length, 1);
        assert_eq!(
            (at(7).style, at(7).checked, at(7).bold),
            (Some(103), Some(false), true)
        );
        assert_eq!((at(16).style, at(16).bold), (Some(103), false));
        assert_eq!(at(end - 1).style, Some(103));

        // One save waits for Apple, with the text and the formatting, over what Apple holds.
        let waiting = l.outbox_waiting("notes", "Note/A", "save").unwrap();
        assert_eq!(waiting.len(), 1);
        let payload: serde_json::Value = serde_json::from_str(&waiting[0].payload).unwrap();
        assert_eq!(payload["body"], text);
        assert_eq!(payload["base"], text);
        let sent: Vec<Run> = serde_json::from_value(payload["runs"].clone()).unwrap();
        assert_eq!(sent, saved);
    }

    /// Formatting set as text is typed takes the text with it, carried as a save carries it:
    /// a word typed after the picture, then made italic, leaves the picture where it moved.
    #[test]
    fn formatting_saves_the_text_typed_with_it() {
        let (mut l, text, _) = library_with_picture();
        let typed = text.replace("Trip\n", "Trip to Rome\n");
        let saved = format_note(
            &mut l,
            "Note/A",
            None,
            &typed,
            &[part(
                5,
                12,
                NFormat::Mark {
                    mark: NMark::Italic,
                    on: true,
                },
            )],
        )
        .unwrap();
        assert_eq!(
            l.note_body("Note/A").unwrap().as_deref(),
            Some(typed.as_str())
        );
        let shown = spans(&saved);
        let picture = shown.iter().find(|s| s.attachment.is_some()).unwrap();
        assert_eq!((picture.start, picture.length), (13, 1));
        assert!(shown
            .iter()
            .filter(|s| s.italic)
            .all(|s| s.start >= 5 && s.start + s.length <= 12));
        assert_eq!(
            shown.iter().map(|s| s.length).sum::<u32>(),
            u32::try_from(typed.encode_utf16().count()).unwrap()
        );
    }

    /// A note the phone may not rewrite (locked, or holding what can't be written back) is
    /// never formatted: nothing is saved or queued.
    #[test]
    fn a_read_only_note_is_not_formatted() {
        let (mut l, text, runs) = library_with_picture();
        let mut n = l.note("Note/A").unwrap().unwrap();
        n.editable = false;
        n.runs = Some(serde_json::to_string(&runs).unwrap());
        n.body = Some(text.clone());
        l.put_notes(&[n]).unwrap();
        let f = NFormat::Style { style: Some(1) };
        assert!(format_note(&mut l, "Note/A", None, &text, &[part(0, 0, f)]).is_err());
        assert!(l
            .outbox_waiting("notes", "Note/A", "save")
            .unwrap()
            .is_empty());
    }
}
