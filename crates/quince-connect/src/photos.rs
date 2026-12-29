//! Photos as a connection reads them: which photos, and the facts of each ([`search`]). Never a
//! picture, never where one was taken (Skykeep shows no place names, and coordinates are the
//! person's home), and never Hidden or Recently Deleted, whatever is asked: the library's own
//! query leaves both out before anything is counted (`Library::find_photos`).

use crate::args::Args;
use crate::guard::visible;
use crate::protocol::ToolError;
use crate::reads::{library_error, plural, Read};
use crate::times;
use crate::words::{Noun, Others, Source};
use jiff::tz::TimeZone;
use quince_core::photos::{Kind, Media, Photo, PhotoSearch};
use quince_core::Library;
use serde_json::{json, Value};

/// What a search can keep to, as its `kind` takes it.
pub const FILTERS: &[&str] = &["photo", "video", "screenshot", "live"];

/// The most albums an error names.
const NAMED: usize = 30;

fn kind_of(photo: &Photo) -> &'static str {
    match photo.kind {
        Kind::Video => "video",
        // As Photos' Screenshots has them (quince-core photos.rs, `View::Screenshots`).
        _ if photo.subtype == 3 => "screenshot",
        Kind::Live => "live",
        Kind::Image => "photo",
    }
}

/// Its title, or its file's name, as Photos names it.
fn name_of(photo: &Photo) -> String {
    let given = |t: &Option<String>| {
        t.as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(visible)
    };
    given(&photo.title)
        .or_else(|| given(&photo.filename))
        .unwrap_or_else(|| "Photo".into())
}

/// The ids of the albums called `album`, or the one with that id.
fn albums_called(library: &Library, album: &str) -> Result<Vec<String>, ToolError> {
    let albums: Vec<_> = library
        .albums()
        .map_err(|e| library_error(&e))?
        .into_iter()
        .filter(|a| !a.folder)
        .collect();
    let asked = quince_core::fold::fold(album.trim());
    let ids: Vec<String> = albums
        .iter()
        .filter(|a| a.id == album || quince_core::fold::fold(a.name.trim()) == asked)
        .map(|a| a.id.clone())
        .collect();
    if !ids.is_empty() {
        return Ok(ids);
    }
    let names: Vec<String> = albums
        .iter()
        .take(NAMED)
        .map(|a| format!("“{}”", visible(&a.name)))
        .collect();
    Err(ToolError::new(
        "not_found",
        format!("No album is called {album}."),
        if names.is_empty() {
            "There are no albums: search without album.".to_string()
        } else {
            format!(
                "Use an album's name as Photos has it{}: {}.",
                if albums.len() > NAMED {
                    " (the first of them)"
                } else {
                    ""
                },
                names.join(", ")
            )
        },
    ))
}

/// Photos, newest first, at most `limit`.
pub fn search(
    library: &Library,
    wanted: &PhotoSearch,
    limit: usize,
    zone: &TimeZone,
) -> Result<Read, ToolError> {
    let (found, truncated) = library
        .find_photos(wanted, limit)
        .map_err(|e| library_error(&e))?;
    let mut read = Read::default();
    let mut photos = Vec::new();
    for f in found {
        let p = &f.photo;
        let name = name_of(p);
        // In the Shared Library anyone in it may have added or named it: who, isn't known.
        if f.shared_library && read.others.is_none() {
            read.others = Some(Others {
                from: Source::Photo,
                title: name.clone(),
                owner: None,
            });
        }
        let known = |mine: bool| {
            if f.shared_library {
                Value::Null
            } else {
                json!(mine)
            }
        };
        photos.push(json!({
            "id": p.id,
            "name": name,
            "caption": p.caption.as_deref().filter(|c| !c.trim().is_empty()).map(visible),
            "keywords": p.keywords.iter().map(|k| visible(k)).collect::<Vec<_>>(),
            "taken": times::instant_in(p.taken_at, zone),
            "kind": kind_of(p),
            "width": p.width,
            "height": p.height,
            "size": p.size,
            "seconds": p.duration.filter(|_| p.kind == Kind::Video).map(|d| d.round() as i64),
            "favorite": p.favorite,
            "albums": f.albums.iter().map(|a| visible(a)).collect::<Vec<_>>(),
            "shared": known(false),
            "owner": null,
            "fromOthers": known(false),
        }));
        read.items.push((p.id.clone(), name));
    }
    read.what = plural(photos.len(), "photo", "photos");
    read.noun = Some(Noun::Photo);
    read.value = json!({ "photos": photos, "truncated": truncated });
    Ok(read)
}

/// The tool `photos_search`.
pub(crate) fn photos_search(
    library: &Library,
    args: &Args,
    zone: &TimeZone,
) -> Result<Read, ToolError> {
    let (from, until) = (
        args.moment("from", zone, false)?,
        args.moment("to", zone, true)?,
    );
    if let (Some(from), Some(until)) = (from, until) {
        if from >= until {
            return Err(ToolError::new(
                "bad_argument",
                "from is after to.",
                "Call the tool again with the earlier date in from.",
            ));
        }
    }
    let wanted = PhotoSearch {
        query: args.opt_text("query")?,
        from,
        until,
        favorites: args.flag("favorites")?.unwrap_or(false),
        media: args.one_of("kind", FILTERS)?.map(|k| match k {
            "video" => Media::Video,
            "screenshot" => Media::Screenshot,
            "live" => Media::Live,
            _ => Media::Still,
        }),
        albums: match args.opt_text("album")? {
            Some(album) => Some(albums_called(library, &album)?),
            None => None,
        },
    };
    let limit = args.int_in("limit", 1, 50)?.unwrap_or(20) as usize;
    search(library, &wanted, limit, zone)
}
