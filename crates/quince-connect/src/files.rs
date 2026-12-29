//! iCloud Drive as a connection reads it: files found by name, folder, kind and date
//! ([`search`]), and one text file's words by its id ([`to_read`], [`text_of`], [`page`]).
//!
//! Finding is the library's alone. A file's contents come from the app ([`crate::broker::Host`]):
//! the copy on this computer when it is whole, else fetched as the app fetches any file. Only
//! what is plainly text is handed over, up to [`MOST`]: anything else is refused with what it
//! is. A file is named by the id a search gave, never by a path.

use crate::args::Args;
use crate::guard::visible;
use crate::protocol::ToolError;
use crate::reads::{library_error, plural, Read, PAGE};
use crate::times;
use crate::words::{Noun, Others, Source};
use jiff::tz::TimeZone;
use quince_core::drive::{DriveFound, DriveItem, DriveSearch, ROOT};
use quince_core::Library;
use serde_json::{json, Value};

/// The largest file read, in bytes: a long book, or some ten thousand lines of a spreadsheet.
pub const MOST: u64 = 1_000_000;

/// Whether a file's contents are all on this computer, as the app knows it; `None`: can't tell.
pub type Here<'a> = &'a dyn Fn(&DriveItem) -> Option<bool>;

/// A kind of file, by the extensions that make it one.
struct KindOf {
    kind: &'static str,
    /// What one is called, in an error.
    called: &'static str,
    extensions: &'static [&'static str],
}

/// The names a text file goes by with no extension.
const BARE: &[&str] = &[
    "readme",
    "license",
    "licence",
    "changelog",
    "copying",
    "authors",
    "todo",
    "notes",
    "makefile",
    "dockerfile",
    "justfile",
    "gemfile",
    "procfile",
    ".gitignore",
];

/// Every kind told apart. `text` is exactly what `drive_read` reads; a file that is none of
/// these is `other`. Keys and `.env` files are text, and left out on purpose.
const KINDS: &[KindOf] = &[
    KindOf {
        kind: "text",
        called: "a text file",
        extensions: &[
            "txt",
            "text",
            "md",
            "markdown",
            "mdx",
            "rst",
            "org",
            "adoc",
            "tex",
            "bib",
            "log",
            "csv",
            "tsv",
            "json",
            "jsonl",
            "ndjson",
            "geojson",
            "ipynb",
            "yaml",
            "yml",
            "toml",
            "ini",
            "cfg",
            "conf",
            "xml",
            "html",
            "htm",
            "css",
            "scss",
            "less",
            "js",
            "mjs",
            "cjs",
            "jsx",
            "ts",
            "tsx",
            "vue",
            "svelte",
            "py",
            "rs",
            "go",
            "java",
            "kt",
            "kts",
            "swift",
            "c",
            "h",
            "cc",
            "cpp",
            "cxx",
            "hpp",
            "m",
            "mm",
            "cs",
            "fs",
            "rb",
            "php",
            "pl",
            "lua",
            "r",
            "jl",
            "dart",
            "scala",
            "clj",
            "ex",
            "exs",
            "erl",
            "hs",
            "ml",
            "sql",
            "sh",
            "bash",
            "zsh",
            "fish",
            "ps1",
            "bat",
            "cmake",
            "gradle",
            "graphql",
            "proto",
            "diff",
            "patch",
            "srt",
            "vtt",
            "gitignore",
        ],
    },
    KindOf {
        kind: "pdf",
        called: "a PDF",
        extensions: &["pdf"],
    },
    KindOf {
        kind: "document",
        called: "a word processor's document",
        extensions: &["doc", "docx", "docm", "odt", "rtf", "rtfd", "pages", "epub"],
    },
    KindOf {
        kind: "spreadsheet",
        called: "a spreadsheet",
        extensions: &["xls", "xlsx", "xlsm", "ods", "numbers"],
    },
    KindOf {
        kind: "presentation",
        called: "a presentation",
        extensions: &["ppt", "pptx", "odp", "key"],
    },
    KindOf {
        kind: "image",
        called: "a picture",
        extensions: &[
            "jpg", "jpeg", "png", "gif", "heic", "heif", "webp", "tif", "tiff", "bmp", "svg",
            "avif", "dng", "psd",
        ],
    },
    KindOf {
        kind: "video",
        called: "a video",
        extensions: &["mov", "mp4", "m4v", "avi", "mkv", "webm"],
    },
    KindOf {
        kind: "audio",
        called: "a sound file",
        extensions: &["mp3", "m4a", "wav", "aac", "flac", "aif", "aiff", "ogg"],
    },
    KindOf {
        kind: "archive",
        called: "an archive",
        extensions: &["zip", "gz", "tgz", "tar", "7z", "rar", "dmg", "iso"],
    },
];

/// What a search can keep to, as its `kind` takes it.
pub const FILTERS: &[&str] = &[
    "folder",
    "text",
    "pdf",
    "document",
    "spreadsheet",
    "presentation",
    "image",
    "video",
    "audio",
    "archive",
];

fn kind_of(item: &DriveItem) -> (&'static str, &'static str) {
    if item.is_container() {
        return ("folder", "a folder");
    }
    let extension = item.extension.as_deref().unwrap_or("").to_lowercase();
    if extension.is_empty() && BARE.contains(&item.name.to_lowercase().as_str()) {
        return ("text", "a text file");
    }
    KINDS
        .iter()
        .find(|k| k.extensions.contains(&extension.as_str()))
        .map_or(("other", "not a kind of file Skykeep reads"), |k| {
            (k.kind, k.called)
        })
}

/// What is looked for in Drive; each left out asks for nothing.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    pub query: Option<String>,
    /// A folder's id: what is in it, at any depth.
    pub folder: Option<String>,
    /// One of [`FILTERS`].
    pub kind: Option<&'static str>,
    /// Changed since, unix seconds.
    pub since: Option<i64>,
}

/// Where it came from, on every item: someone else's, shared with this account; this account's
/// own in a share, so others may have changed it (`null`); or the person's alone.
fn provenance(found: &DriveFound) -> (Value, Value, Value) {
    if found.theirs {
        let owner = found
            .owner
            .as_deref()
            .filter(|o| !o.trim().is_empty())
            .map_or(Value::Null, |o| json!(visible(o)));
        return (json!(true), owner, json!(true));
    }
    let from_others = if found.shared_out {
        Value::Null
    } else {
        json!(false)
    };
    (json!(false), Value::Null, from_others)
}

fn others(found: &DriveFound) -> Others {
    Others {
        from: if found.theirs {
            Source::FileShared
        } else {
            Source::File
        },
        title: visible(&found.item.display_name()),
        owner: found
            .owner
            .as_deref()
            .filter(|o| !o.trim().is_empty())
            .map(visible),
    }
}

/// What is said of an item, found or read.
fn facts(found: &DriveFound) -> Value {
    let (shared, owner, from_others) = provenance(found);
    let item = &found.item;
    json!({
        "id": item.drivewsid,
        "name": visible(&item.display_name()),
        "folder": item.parent_id,
        "path": visible(&found.path.join("/")),
        "kind": kind_of(item).0,
        "size": item.size.filter(|_| !item.is_container()),
        "modified": item.modified_at.map(times::instant),
        "shared": shared,
        "owner": owner,
        "fromOthers": from_others,
    })
}

/// Files and folders in Drive, the latest changed first, at most `limit`. With neither words
/// nor a folder nor a kind, files alone: the ones changed last.
pub fn search(
    library: &Library,
    wanted: &Wanted,
    limit: usize,
    here: Here<'_>,
) -> Result<Read, ToolError> {
    if let Some(folder) = wanted.folder.as_deref().filter(|f| *f != ROOT) {
        let is_folder = library
            .drive_found(folder)
            .map_err(|e| library_error(&e))?
            .is_some_and(|f| f.item.is_container());
        if !is_folder {
            return Err(ToolError::new(
                "not_found",
                format!("No folder in Drive has the id {folder}."),
                "Find the folder with drive_search and kind set to folder, and use the id it gives.",
            ));
        }
    }
    let kind = KINDS.iter().find(|k| Some(k.kind) == wanted.kind);
    let folders = match wanted.kind {
        Some("folder") => Some(true),
        Some(_) => Some(false),
        None if wanted.query.is_none() && wanted.folder.is_none() => Some(false),
        None => None,
    };
    let what = DriveSearch {
        query: wanted.query.clone(),
        folder: wanted.folder.clone(),
        folders,
        extensions: kind.map_or(Vec::new(), |k| k.extensions.to_vec()),
        bare: if wanted.kind == Some("text") {
            BARE.to_vec()
        } else {
            Vec::new()
        },
        since: wanted.since,
    };
    let (found, truncated) = library
        .find_drive(&what, limit)
        .map_err(|e| library_error(&e))?;
    let mut read = Read::default();
    let mut items = Vec::new();
    for f in &found {
        if read.others.is_none() && (f.theirs || f.shared_out) {
            read.others = Some(others(f));
        }
        read.items
            .push((f.item.drivewsid.clone(), visible(&f.item.display_name())));
        let mut item = facts(f);
        item["onThisComputer"] = if f.item.is_container() {
            Value::Null
        } else {
            json!(here(&f.item))
        };
        items.push(item);
    }
    read.what = plural(items.len(), "file", "files");
    read.noun = Some(Noun::File);
    read.value = json!({ "files": items, "truncated": truncated });
    Ok(read)
}

/// The tool `drive_search`.
pub(crate) fn drive_search(
    library: &Library,
    args: &Args,
    zone: &TimeZone,
    here: Here<'_>,
) -> Result<Read, ToolError> {
    let wanted = Wanted {
        query: args.opt_text("query")?,
        folder: args.opt_text("folder")?,
        kind: args.one_of("kind", FILTERS)?,
        since: args.moment("modifiedSince", zone, false)?,
    };
    let limit = args.int_in("limit", 1, 50)?.unwrap_or(20) as usize;
    search(library, &wanted, limit, here)
}

fn too_large(size: Option<u64>) -> ToolError {
    let size = size.map_or(String::new(), |n| format!(" ({n} bytes)"));
    ToolError::new(
        "too_large",
        format!("That file is too large to read here{size}: at most {MOST} bytes."),
        "Ask the person to open it, or to save the part you need as a smaller file.",
    )
}

fn not_text() -> ToolError {
    ToolError::new(
        "not_text",
        "That file is named as text, but what is in it isn't (or isn't UTF-8 or UTF-16).",
        "Ask the person to open it, or to save it again as UTF-8 text.",
    )
}

/// The file with this id, once it is one `drive_read` reads; refused otherwise, with what it is
/// and what to do instead. Nothing is fetched to say so.
pub fn to_read(library: &Library, id: &str) -> Result<DriveFound, ToolError> {
    let found = library
        .drive_found(id)
        .map_err(|e| library_error(&e))?
        .ok_or_else(|| {
            ToolError::new(
                "not_found",
                "No file in Drive has that id. It takes an id, never a name or a path.",
                "Find the file with drive_search and use the id it gives.",
            )
        })?;
    let (kind, called) = kind_of(&found.item);
    if kind == "folder" {
        return Err(ToolError::new(
            "not_text",
            "That is a folder, not a file.",
            "Call drive_search with folder set to this id to see what is in it.",
        ));
    }
    if found.theirs {
        return Err(ToolError::new(
            "shared_file",
            "Someone else shared that file, and Skykeep can't open files shared with the person yet.",
            "Ask the person to open it on icloud.com, or to save a copy in their own Drive.",
        ));
    }
    if kind != "text" {
        return Err(ToolError::new(
            "not_text",
            format!("That file is {called}. Only text files can be read: plain text, Markdown, CSV, JSON and source code."),
            "Tell the person where it is (its path from drive_search) so they can open it, or ask them for a text copy.",
        ));
    }
    let size = found.item.size.and_then(|s| u64::try_from(s).ok());
    if size.is_some_and(|s| s > MOST) {
        return Err(too_large(size));
    }
    Ok(found)
}

/// A file's bytes as text: UTF-8, or UTF-16 that says so. Refused past [`MOST`], whatever its
/// listing said, and for bytes that aren't text, whatever its name says.
pub fn text_of(bytes: &[u8]) -> Result<String, ToolError> {
    if bytes.len() as u64 > MOST {
        return Err(too_large(None));
    }
    let wide = |from: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| from(*c))
            .collect();
        String::from_utf16(&units).map_err(|_| not_text())
    };
    let text = match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes)?,
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes)?,
        _ => std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
            .map_err(|_| not_text())?
            .to_string(),
    };
    if text.contains('\0') {
        return Err(not_text());
    }
    Ok(text)
}

/// The page of `text`, the contents of `found`, from `offset` (in characters), as `notes_get`
/// pages a note. Who wrote what is in a file nothing says, even in the person's own Drive: it
/// is never said to be only theirs, and once read, changes ask first.
pub fn page(found: &DriveFound, text: &str, offset: usize) -> Result<Read, ToolError> {
    let length = text.chars().count();
    if offset > length {
        return Err(ToolError::new(
            "bad_offset",
            format!("The file is {length} characters long; offset {offset} is past its end."),
            "Start from offset 0, or from the nextOffset the last page gave.",
        ));
    }
    let end = (offset + PAGE).min(length);
    let shown: String = text.chars().skip(offset).take(PAGE).collect();
    let mut value = facts(found);
    value["fromOthers"] = Value::Null;
    value["text"] = json!(visible(&shown));
    value["offset"] = json!(offset);
    value["nextOffset"] = json!((end < length).then_some(end));
    value["length"] = json!(length);
    let name = visible(&found.item.display_name());
    Ok(Read {
        value,
        items: vec![(found.item.drivewsid.clone(), name.clone())],
        others: Some(others(found)),
        what: format!("“{name}”"),
        noun: None,
        across: Vec::new(),
    })
}
