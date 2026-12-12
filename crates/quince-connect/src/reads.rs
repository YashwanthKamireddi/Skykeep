//! The read tools, answered from the library on this computer and nothing else: no read ever
//! reaches Apple, so a connection adds no traffic to the account, and an answer takes
//! milliseconds. Every text handed over has its hidden steering characters taken out, every
//! item says where it came from, locked notes never appear, and every list is bounded.

use crate::args::Args;
use crate::guard::visible;
use crate::protocol::ToolError;
use crate::times;
use jiff::tz::TimeZone;
use quince_core::Library;
use serde_json::{json, Value};

/// A note's text is handed over in pages of at most this many characters.
pub const PAGE: usize = 8_000;

/// What a read answered, and what is recorded of it.
#[derive(Debug, Default)]
pub struct Read {
    pub value: Value,
    /// How many items it handed over, and which (id and title), for Activity.
    pub items: Vec<(String, String)>,
    /// The first item someone else wrote, or may have (a list, a note or a calendar that may
    /// be shared, an event that may be an invitation), said for the person: once read, later
    /// changes ask first, and say why.
    pub others: Option<String>,
    /// What it read, in a few words, after "read": "3 notes", "“Trip plan”".
    pub what: String,
    /// What one item and several are called, for Activity's "read 12 notes"; `None` for a
    /// read of one thing by name.
    pub noun: Option<(&'static str, &'static str)>,
}

/// Answer the read tool `tool` from `library` at `now`, in `zone`.
pub fn answer(
    library: &Library,
    tool: &str,
    args: &Args,
    now: i64,
    zone: &TimeZone,
) -> Result<Read, ToolError> {
    match tool {
        "notes_search" => notes_search(library, args),
        "notes_get" => notes_get(library, args),
        "reminders_list" => reminders_list(library, args, now, zone),
        "calendar_events" => calendar_events(library, args, now, zone),
        "contacts_search" => contacts_search(library, args),
        other => Err(ToolError::new(
            "unknown_tool",
            format!("There is no read tool called {other}."),
            "List the tools again and use one of those.",
        )),
    }
}

pub(crate) fn library_error(e: &quince_core::Error) -> ToolError {
    ToolError::new(
        "library",
        format!("Skykeep couldn't read its library: {e}"),
        "Try again in a moment. If it keeps failing, open Skykeep and check it is signed in.",
    )
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Where a note came from: shared with this account by someone (its owner named, as Apple
/// gave it), or this account's own — which may itself be shared out, something the library
/// doesn't hold, so that is said as not known rather than as "not shared".
fn note_provenance(shared_by: Option<&str>) -> (Value, Value, Value) {
    match shared_by {
        Some(owner) => (
            json!(true),
            Some(owner)
                .filter(|o| !o.trim().is_empty())
                .map_or(Value::Null, |o| json!(visible(o))),
            json!(true),
        ),
        None => (Value::Null, Value::Null, Value::Null),
    }
}

/// What a note read says for the person, when someone else may have written in it: one
/// shared with this account, or one of the account's own, which may be shared out (the
/// library doesn't hold that). Once read, changes in that chat ask first.
fn others_note(title: &str, shared_by: Option<&str>) -> Option<String> {
    let Some(owner) = shared_by else {
        return Some(format!(
            "“{}”, a note that may be shared with others",
            visible(title)
        ));
    };
    Some(if owner.trim().is_empty() {
        format!("“{}”, a note someone shared with you", visible(title))
    } else {
        format!(
            "“{}”, a note {} shared with you",
            visible(title),
            visible(owner)
        )
    })
}

fn notes_search(library: &Library, args: &Args) -> Result<Read, ToolError> {
    let query = args.text("query")?;
    let limit = args.int_in("limit", 1, 25)?.unwrap_or(10) as usize;
    // A locked note is never handed over, not even its title; nor one in Recently Deleted.
    // Bounded in the library itself: only the notes answered are read.
    let (found, truncated) = library
        .search_notes_open(&query, limit)
        .map_err(|e| library_error(&e))?;
    let mut read = Read::default();
    let notes: Vec<Value> = found
        .into_iter()
        .take(limit)
        .map(|n| {
            let (shared, owner, from_others) = note_provenance(n.shared_by.as_deref());
            if read.others.is_none() {
                read.others = others_note(&n.title, n.shared_by.as_deref());
            }
            read.items.push((n.guid.clone(), visible(&n.title)));
            json!({
                "id": n.guid,
                "folder": n.folder_guid,
                "title": visible(&n.title),
                "snippet": n.snippet.as_deref().map(visible),
                "modified": n.modified_at.map(times::instant),
                "pinned": n.pinned,
                "shared": shared,
                "owner": owner,
                "fromOthers": from_others,
            })
        })
        .collect();
    read.what = plural(notes.len(), "note", "notes");
    read.noun = Some(("note", "notes"));
    read.value = json!({ "notes": notes, "truncated": truncated });
    Ok(read)
}

fn notes_get(library: &Library, args: &Args) -> Result<Read, ToolError> {
    let id = args.text("id")?;
    let offset = args.int_in("offset", 0, i64::MAX)?.unwrap_or(0) as usize;
    let not_found = || {
        ToolError::new(
            "not_found",
            format!("No note has the id {id}."),
            "Find the note with notes_search and use the id it gives.",
        )
    };
    let note = library
        .note(&id)
        .map_err(|e| library_error(&e))?
        .filter(|n| n.folder_guid.as_deref() != Some(quince_core::notes::TRASH_FOLDER))
        .ok_or_else(not_found)?;
    if note.locked {
        return Err(ToolError::new(
            "locked",
            "This note is locked. Skykeep never gives a locked note's text to other apps.",
            "Ask the person to read it to you, or to unlock it in Notes and copy what you need.",
        ));
    }
    let body = library
        .note_body(&id)
        .map_err(|e| library_error(&e))?
        .unwrap_or_default();
    // Offsets count the note's own characters; only the page asked for is copied out.
    let length = body.chars().count();
    if offset > length {
        return Err(ToolError::new(
            "bad_offset",
            format!("The note is {length} characters long; offset {offset} is past its end."),
            "Start from offset 0, or from the nextOffset the last page gave.",
        ));
    }
    let end = (offset + PAGE).min(length);
    let byte = |n: usize| body.char_indices().nth(n).map_or(body.len(), |(b, _)| b);
    let from = byte(offset);
    let to = from
        + body[from..]
            .char_indices()
            .nth(end - offset)
            .map_or(body.len() - from, |(b, _)| b);
    let page = visible(&body[from..to]);
    let (shared, owner, from_others) = note_provenance(note.shared_by.as_deref());
    Ok(Read {
        items: vec![(note.guid.clone(), visible(&note.title))],
        others: others_note(&note.title, note.shared_by.as_deref()),
        what: format!("“{}”", visible(&note.title)),
        noun: None,
        value: json!({
            "id": note.guid,
            "folder": note.folder_guid,
            "title": visible(&note.title),
            "modified": note.modified_at.map(times::instant),
            "pinned": note.pinned,
            "shared": shared,
            "owner": owner,
            "fromOthers": from_others,
            "text": page,
            "offset": offset,
            "nextOffset": (end < length).then_some(end),
            "length": length,
        }),
    })
}

/// Reminders' lists in use, as `reminders_list` gives them.
fn lists_in_use(library: &Library) -> Result<Vec<(String, String)>, ToolError> {
    Ok(library
        .reminder_lists()
        .map_err(|e| library_error(&e))?
        .into_iter()
        .filter(|l| l.enabled)
        .map(|l| (l.guid, visible(&l.title)))
        .collect())
}

fn reminders_list(
    library: &Library,
    args: &Args,
    now: i64,
    zone: &TimeZone,
) -> Result<Read, ToolError> {
    let limit = args.int_in("limit", 1, 200)?.unwrap_or(100) as usize;
    let lists = lists_in_use(library)?;
    let (view, reminders) = match args.opt_text("list")? {
        Some(list) => {
            if !lists.iter().any(|(id, _)| *id == list) {
                return Err(ToolError::new(
                    "not_found",
                    format!("No list in use has the id {list}."),
                    "Call reminders_list without list to see the lists and their ids.",
                ));
            }
            (
                "list",
                library
                    .reminders_in(&list, false)
                    .map_err(|e| library_error(&e))?,
            )
        }
        None => {
            let until = jiff::Timestamp::from_second(now)
                .ok()
                .and_then(|t| t.to_zoned(zone.clone()).date().tomorrow().ok())
                .and_then(|d| times::midnight(d, zone).ok())
                .unwrap_or(now + 86_400);
            (
                "today",
                library
                    .reminders_smart(quince_core::reminders::SmartList::Today, until)
                    .map_err(|e| library_error(&e))?,
            )
        }
    };
    let truncated = reminders.len() > limit;
    let mut read = Read::default();
    let items: Vec<Value> = reminders
        .into_iter()
        .take(limit)
        .map(|r| {
            if read.others.is_none() {
                read.others = Some(format!(
                    "“{}”, a reminder in a list that may be shared with others",
                    visible(&r.title)
                ));
            }
            read.items.push((r.guid.clone(), visible(&r.title)));
            let all_day = r.due_at.is_some() && r.all_day;
            json!({
                "id": r.guid,
                "list": r.list_guid,
                "title": visible(&r.title),
                "notes": r.notes.as_deref().filter(|n| !n.trim().is_empty()).map(visible),
                // A day's reminder is kept at that day's midnight UTC, as Apple keeps it.
                "due": r.due_at.map(|d| if all_day {
                    times::day_in(d, &TimeZone::UTC)
                } else {
                    times::instant_in(d, zone)
                }),
                "allDay": all_day,
                "flagged": r.flagged,
                "priority": r.priority,
                "parent": r.parent_guid,
                // Whether a list is shared with others is not something the library holds.
                "shared": null,
                "owner": null,
                "fromOthers": null,
            })
        })
        .collect();
    read.what = plural(items.len(), "reminder", "reminders");
    read.noun = Some(("reminder", "reminders"));
    read.value = json!({
        "lists": lists.iter().map(|(id, title)| json!({ "id": id, "title": title })).collect::<Vec<_>>(),
        "view": view,
        "reminders": items,
        "truncated": truncated,
    });
    Ok(read)
}

fn calendar_events(
    library: &Library,
    args: &Args,
    now: i64,
    zone: &TimeZone,
) -> Result<Read, ToolError> {
    let days = args.int_in("days", 1, 31)?.unwrap_or(7);
    let limit = args.int_in("limit", 1, 200)?.unwrap_or(100) as usize;
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    let events = library
        .events_between(now, now + days * 86_400)
        .map_err(|e| library_error(&e))?;
    let truncated = events.len() > limit;
    let mut read = Read::default();
    let items: Vec<Value> = events
        .into_iter()
        .take(limit)
        .map(|e| {
            // A subscribed feed, or a calendar someone shares read-only: theirs, not yours.
            let theirs = calendars
                .iter()
                .find(|c| c.guid == e.calendar_guid)
                .is_some_and(|c| !c.writable);
            if read.others.is_none() {
                read.others = Some(if theirs {
                    format!(
                        "“{}”, an event in a calendar someone else keeps",
                        visible(&e.title)
                    )
                } else {
                    format!(
                        "“{}”, an event that may be an invitation from someone else",
                        visible(&e.title)
                    )
                });
            }
            read.items.push((e.guid.clone(), visible(&e.title)));
            // All day: local midnight to the midnight after the last day, so the last day is
            // the one a second before the end.
            let (start, end) = if e.all_day {
                (
                    times::day_in(e.starts_at, zone),
                    times::day_in((e.ends_at - 1).max(e.starts_at), zone),
                )
            } else {
                (
                    times::instant_in(e.starts_at, zone),
                    times::instant_in(e.ends_at, zone),
                )
            };
            json!({
                "id": e.guid,
                "calendar": e.calendar_guid,
                "title": visible(&e.title),
                "location": e.location.as_deref().filter(|l| !l.trim().is_empty()).map(visible),
                "start": start,
                "end": end,
                "allDay": e.all_day,
                "timezone": e.timezone,
                "shared": null,
                "owner": null,
                // An invitation sits in your own calendar, and the library can't tell one, so
                // an event there is "can't tell", not "only you".
                "fromOthers": if theirs { json!(true) } else { Value::Null },
            })
        })
        .collect();
    read.what = plural(items.len(), "event", "events");
    read.noun = Some(("event", "events"));
    read.value = json!({
        "calendars": calendars.iter().map(|c| json!({
            "id": c.guid,
            "title": visible(&c.title),
            "writable": c.writable,
            "default": c.is_default,
        })).collect::<Vec<_>>(),
        "events": items,
        "truncated": truncated,
    });
    Ok(read)
}

fn contacts_search(library: &Library, args: &Args) -> Result<Read, ToolError> {
    let query = args.text("query")?;
    let limit = args.int_in("limit", 1, 25)?.unwrap_or(10) as usize;
    // Found in the search index, at most `limit`: never the whole address book read.
    let (found, truncated) = library
        .search_contacts_bounded(&query, limit)
        .map_err(|e| library_error(&e))?;
    let mut read = Read::default();
    let items: Vec<Value> = found
        .into_iter()
        .take(limit)
        .map(|c| {
            let of = |kind: &str| {
                c.methods
                    .iter()
                    .filter(|m| m.kind == kind)
                    .map(|m| json!({ "label": m.label.as_deref().map(visible), "value": visible(&m.value) }))
                    .collect::<Vec<_>>()
            };
            let name = visible(&c.display_name());
            read.items.push((c.guid.clone(), name.clone()));
            json!({
                "id": c.guid,
                "name": name,
                "company": c.company.as_deref().filter(|n| !n.trim().is_empty()).map(visible),
                "phones": of("phone"),
                "emails": of("email"),
                // A card in your own address book: only you edit it.
                "shared": false,
                "owner": null,
                "fromOthers": false,
            })
        })
        .collect();
    read.what = plural(items.len(), "contact", "contacts");
    read.noun = Some(("contact", "contacts"));
    read.value = json!({ "contacts": items, "truncated": truncated });
    Ok(read)
}
