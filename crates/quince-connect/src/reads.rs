//! The read tools, answered from the library on this computer and nothing else, so an answer
//! takes milliseconds and a connection adds no traffic to the account. The one read that may
//! reach Apple is a Drive file's text (`drive_read`, files.rs), when it isn't on this computer.
//! Every text handed over has its hidden steering characters taken out, every item says where it
//! came from, locked notes and hidden photos never appear, and every list is bounded.

use crate::args::Args;
use crate::files::{self, Here};
use crate::guard::visible;
use crate::photos;
use crate::protocol::ToolError;
use crate::times;
use crate::words::{Noun, Others, Priority, Source};
use jiff::tz::TimeZone;
use quince_core::calendar::{Calendar, Event};
use quince_core::contacts::Contact;
use quince_core::reminders::{Reminder, SmartList};
use quince_core::sharing::{Place, Sharing};
use quince_core::Library;
use serde_json::{json, Value};

/// A note's text is handed over in pages of at most this many characters.
pub const PAGE: usize = 8_000;

/// An event's notes are handed over up to this many characters: a list of meetings would
/// otherwise be mostly the same dial-in text over and over.
const EVENT_NOTES: usize = 1_000;

/// The most text one answer's reminders carry, in bytes of JSON: well under what the channel
/// takes at once. The rest is said to be there (`truncated`); no reminder's notes are cut, as an
/// app writing them back would lose what was cut.
const REMINDERS_BYTES: usize = 512 * 1024;

/// The most days one list of events may span: a year, and a day for a leap one.
const MOST_DAYS: i64 = 366;

/// What a read answered, and what is recorded of it.
#[derive(Debug, Default)]
pub struct Read {
    pub value: Value,
    /// How many items it handed over, and which (id and title), for Activity.
    pub items: Vec<(String, String)>,
    /// The first item someone else wrote, or may have (a list, a note or a calendar shared or
    /// not known to be the person's alone, an event that may be an invitation), in parts for
    /// the person: once read, later changes ask first, and say why.
    pub others: Option<Others>,
    /// What it read, in a few words, after "read": "3 notes", "“Trip plan”".
    pub what: String,
    /// What kind of thing it counted, for Activity's "read 12 notes"; `None` for a read of
    /// one thing by name.
    pub noun: Option<Noun>,
    /// For a read across services: what it handed over of each, recorded a line each, so
    /// Activity shows a search under every service it read. Empty for a read of one service.
    pub across: Vec<Part>,
}

/// What a read across services handed over of one of them.
#[derive(Debug)]
pub struct Part {
    pub service: &'static str,
    pub noun: Option<Noun>,
    pub items: Vec<(String, String)>,
}

/// Answer the read tool `tool` from `library` at `now`, in `zone`. `services`: those this
/// connection may read, which is all a read across services looks in.
pub fn answer(
    library: &Library,
    tool: &str,
    args: &Args,
    services: &[&'static str],
    now: i64,
    zone: &TimeZone,
    here: Here<'_>,
) -> Result<Read, ToolError> {
    match tool {
        "search" => search(library, args, services, zone, here),
        "notes_search" => notes_search(library, args),
        "notes_get" => notes_get(library, args),
        "reminders_list" => reminders_list(library, args, now, zone),
        "calendar_events" => calendar_events(library, args, now, zone),
        "contacts_search" => contacts_search(library, args),
        "drive_search" => files::drive_search(library, args, zone, here),
        "photos_search" => photos::photos_search(library, args, zone),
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

pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Where a note came from: shared with this account by someone (its owner named, as Apple
/// gave it), or this account's own — the person's alone where the library knows it is (its
/// `reach`); anything else is said as "can't tell", never as "not shared".
fn note_provenance(shared_by: Option<&str>, reach: Option<Sharing>) -> (Value, Value, Value) {
    match (shared_by, reach) {
        (Some(owner), _) => (
            json!(true),
            Some(owner)
                .filter(|o| !o.trim().is_empty())
                .map_or(Value::Null, |o| json!(visible(o))),
            json!(true),
        ),
        (None, Some(Sharing::Private)) => (json!(false), Value::Null, json!(false)),
        (None, _) => (Value::Null, Value::Null, Value::Null),
    }
}

/// What a note read says for the person, when someone else may have written in it: one
/// shared with this account, or one of the account's own that is shared out or not known to
/// be the person's alone. Once read, changes in that chat ask first. `None` for a note the
/// library knows only the person sees.
fn others_note(title: &str, shared_by: Option<&str>, reach: Option<Sharing>) -> Option<Others> {
    let title = visible(title);
    match (shared_by, reach) {
        (Some(owner), _) => Some(Others {
            from: Source::NoteShared,
            title,
            owner: Some(owner).filter(|o| !o.trim().is_empty()).map(visible),
        }),
        (None, Some(Sharing::Private)) => None,
        (None, _) => Some(Others {
            from: Source::Note,
            title,
            owner: None,
        }),
    }
}

/// Whom a note reaches besides the person, as the library knows it.
fn note_reach(library: &Library, guid: &str) -> Result<Option<Sharing>, ToolError> {
    library
        .sharing(Place::Note, guid)
        .map_err(|e| library_error(&e))
}

fn notes_search(library: &Library, args: &Args) -> Result<Read, ToolError> {
    let query = args.opt_text("query")?;
    let limit = args.int_in("limit", 1, 25)?.unwrap_or(10) as usize;
    let folder = args.opt_text("folder")?;
    if let Some(id) = &folder {
        let folders = library.note_folders().map_err(|e| library_error(&e))?;
        if id == quince_core::notes::TRASH_FOLDER
            || (id != quince_icloud::notes::DEFAULT_FOLDER
                && !folders.iter().any(|f| f.guid == *id))
        {
            return Err(ToolError::new(
                "not_found",
                format!("No Notes folder has the id {id}."),
                "Call skykeep_status to see the folders and their ids, or leave folder out.",
            ));
        }
    }
    // A note filed in no folder is in Notes' default one.
    let folders = folder.as_deref().map(|id| {
        if id == quince_icloud::notes::DEFAULT_FOLDER {
            vec![id, ""]
        } else {
            vec![id]
        }
    });
    // A locked note is never handed over, not even its title; nor one in Recently Deleted.
    // Bounded in the library itself: only the notes answered are read.
    let (found, truncated) = library
        .search_notes_open(query.as_deref(), folders.as_deref(), limit)
        .map_err(|e| library_error(&e))?;
    let mut read = Read::default();
    let mut notes: Vec<Value> = Vec::new();
    for n in found.into_iter().take(limit) {
        let reach = note_reach(library, &n.guid)?;
        let (shared, owner, from_others) = note_provenance(n.shared_by.as_deref(), reach);
        if read.others.is_none() {
            read.others = others_note(&n.title, n.shared_by.as_deref(), reach);
        }
        read.items.push((n.guid.clone(), visible(&n.title)));
        notes.push(json!({
            "id": n.guid,
            "folder": n.folder_guid,
            "title": visible(&n.title),
            "snippet": n.snippet.as_deref().map(visible),
            "modified": n.modified_at.map(times::instant),
            "pinned": n.pinned,
            "shared": shared,
            "owner": owner,
            "fromOthers": from_others,
        }));
    }
    read.what = plural(notes.len(), "note", "notes");
    read.noun = Some(Noun::Note);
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
    let reach = note_reach(library, &note.guid)?;
    let (shared, owner, from_others) = note_provenance(note.shared_by.as_deref(), reach);
    Ok(Read {
        across: Vec::new(),
        items: vec![(note.guid.clone(), visible(&note.title))],
        others: others_note(&note.title, note.shared_by.as_deref(), reach),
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

/// Reminders' lists in use, as `reminders_list` gives them, each with whom it reaches
/// besides the person (`None`: not known).
fn lists_in_use(library: &Library) -> Result<Vec<(String, String, Option<Sharing>)>, ToolError> {
    library
        .reminder_lists()
        .map_err(|e| library_error(&e))?
        .into_iter()
        .filter(|l| l.enabled)
        .map(|l| {
            let reach = library
                .sharing(Place::ReminderList, &l.guid)
                .map_err(|e| library_error(&e))?;
            Ok((l.guid, visible(&l.title), reach))
        })
        .collect()
}

/// The views of `reminders_list`, as Reminders names its own lists.
pub const VIEWS: &[&str] = &["today", "scheduled", "flagged", "all", "completed"];

/// Whether a reminder repeats, by its own rule or its account's file for it.
pub(crate) fn repeats(library: &Library, r: &Reminder) -> Result<bool, ToolError> {
    Ok(r.repeats()
        || library
            .dav_task(&r.guid)
            .map_err(|e| library_error(&e))?
            .is_some_and(|t| quince_icloud::vtodo::repeats(&t.ics)))
}

/// The reminders of a view, of a list, or both.
fn reminders_of(
    library: &Library,
    view: &str,
    list: Option<&str>,
    now: i64,
    zone: &TimeZone,
) -> quince_core::Result<Vec<Reminder>> {
    // A whole list asked for by its own reader: the views hold only so many over every list.
    match (view, list) {
        ("list" | "all", Some(list)) => return library.reminders_in(list, false),
        ("completed", Some(list)) => {
            let mut done = library.completed_in(list, None)?;
            done.sort_by_key(|r| std::cmp::Reverse(r.completed_at));
            return Ok(done);
        }
        _ => {}
    }
    let kind = match view {
        "scheduled" => SmartList::Scheduled,
        "flagged" => SmartList::Flagged,
        "all" => SmartList::All,
        "completed" => SmartList::Completed,
        _ => SmartList::Today,
    };
    let until = jiff::Timestamp::from_second(now)
        .ok()
        .and_then(|t| t.to_zoned(zone.clone()).date().tomorrow().ok())
        .and_then(|d| times::midnight(d, zone).ok())
        .unwrap_or(now + 86_400);
    let mut found = library.reminders_smart(kind, until)?;
    found.retain(|r| list.is_none_or(|l| r.list_guid == l));
    Ok(found)
}

fn reminders_list(
    library: &Library,
    args: &Args,
    now: i64,
    zone: &TimeZone,
) -> Result<Read, ToolError> {
    let limit = args.int_in("limit", 1, 200)?.unwrap_or(100) as usize;
    let lists = lists_in_use(library)?;
    let list = args.opt_text("list")?;
    let query = args.opt_text("query")?;
    if let Some(list) = &list {
        if !lists.iter().any(|(id, ..)| id == list) {
            return Err(ToolError::new(
                "not_found",
                format!("No list in use has the id {list}."),
                "Call reminders_list without list to see the lists and their ids.",
            ));
        }
    }
    // Asked for no view: a list's own reminders; words are looked for in every open one; and
    // with neither, Today.
    let view = match args.one_of("view", VIEWS)? {
        Some(view) => view,
        None if list.is_some() => "list",
        None if query.is_some() => "all",
        None => "today",
    };
    let mut reminders = match (&query, view, &list) {
        (Some(q), "all", None) => library.search_reminders(q),
        _ => reminders_of(library, view, list.as_deref(), now, zone),
    }
    .map_err(|e| library_error(&e))?;
    if let Some(q) = &query {
        let words = quince_core::fold::words(q);
        reminders.retain(|r| {
            let text = format!("{}\n{}", r.title, r.notes.as_deref().unwrap_or(""));
            !words.is_empty()
                && quince_core::fold::holds_all(&quince_core::fold::fold(&text), &words)
        });
    }
    let mut truncated = reminders.len() > limit;
    let mut read = Read::default();
    let mut items: Vec<Value> = Vec::new();
    let mut bytes = 0;
    for r in reminders.into_iter().take(limit) {
        bytes += r.title.len() + r.notes.as_ref().map_or(0, String::len) + 512;
        if bytes > REMINDERS_BYTES && !items.is_empty() {
            truncated = true;
            break;
        }
        let (alone, others) = reminder_reach(&lists, &r.list_guid, &r.title);
        if read.others.is_none() {
            read.others = others;
        }
        read.items.push((r.guid.clone(), visible(&r.title)));
        let all_day = r.due_at.is_some() && r.all_day;
        items.push(json!({
            "id": r.guid,
            "list": r.list_guid,
            "title": visible(&r.title),
            "notes": r.notes.as_deref().filter(|n| !n.trim().is_empty()).map(visible),
            "due": r.due_at.map(|d| due_said(d, all_day, zone)),
            "allDay": all_day,
            "repeats": repeats(library, &r)?,
            "flagged": r.flagged,
            "priority": Priority::of_apple(r.priority).word(),
            "completed": r.completed_at.map(|at| times::instant_in(at, zone)),
            "parent": r.parent_guid,
            // Lists others share with this account aren't read; one the person shares
            // out may hold what others wrote, and one not known may be shared.
            "shared": alone,
            "owner": null,
            "fromOthers": alone,
        }));
    }
    read.what = plural(items.len(), "reminder", "reminders");
    read.noun = Some(Noun::Reminder);
    read.value = json!({
        "lists": lists.iter().map(|(id, title, _)| json!({ "id": id, "title": title })).collect::<Vec<_>>(),
        "view": view,
        "reminders": items,
        "truncated": truncated,
    });
    Ok(read)
}

/// A reminder's due date: a day's is kept at that day's midnight UTC, as Apple keeps it.
fn due_said(at: i64, all_day: bool, zone: &TimeZone) -> String {
    if all_day {
        times::day_in(at, &TimeZone::UTC)
    } else {
        times::instant_in(at, zone)
    }
}

/// Where a reminder came from: `false` in a list only the person sees, where no one else wrote
/// it, else null, and what to say of it once read.
fn reminder_reach(
    lists: &[(String, String, Option<Sharing>)],
    list: &str,
    title: &str,
) -> (Value, Option<Others>) {
    let alone = lists
        .iter()
        .any(|(id, _, reach)| id == list && *reach == Some(Sharing::Private));
    if alone {
        return (json!(false), None);
    }
    let others = Others {
        from: Source::Reminder,
        title: visible(title),
        owner: None,
    };
    (Value::Null, Some(others))
}

/// Where an event came from: a subscribed feed, or a calendar someone shares read-only, is
/// theirs. An invitation sits in the person's own calendar and isn't told apart from their own
/// event for certain, so an event there is "can't tell", never "only you".
fn event_reach(calendars: &[Calendar], calendar: &str, title: &str) -> (Value, Others) {
    let theirs = calendars
        .iter()
        .find(|c| c.guid == calendar)
        .is_some_and(|c| !c.writable);
    let others = Others {
        from: if theirs {
            Source::EventTheirs
        } else {
            Source::EventInvite
        },
        title: visible(title),
        owner: None,
    };
    (if theirs { json!(true) } else { Value::Null }, others)
}

/// The events a call asks for, soonest first, and whether there were more than `limit`.
fn events_asked(
    library: &Library,
    args: &Args,
    limit: usize,
    now: i64,
    zone: &TimeZone,
) -> Result<(Vec<Event>, bool), ToolError> {
    let bad = |message: &str, next: &str| ToolError::new("bad_argument", message, next);
    let day = |name: &str| -> Result<Option<jiff::civil::Date>, ToolError> {
        args.opt_text(name)?
            .map(|s| {
                times::parse_day(&s).ok_or_else(|| {
                    bad(
                        &format!("{name} is a date like 2026-12-15, not \"{s}\"."),
                        &format!("Call again with {name} as a plain date."),
                    )
                })
            })
            .transpose()
    };
    let days = args.int_in("days", 1, 31)?;
    let (first, last) = (day("from")?, day("to")?);
    let query = args.opt_text("query")?;
    if days.is_some() && last.is_some() {
        return Err(bad(
            "days and to both say where to stop.",
            "Call again with from and to, or with days.",
        ));
    }
    let words = query.as_deref().map(quince_core::fold::words);
    if words.as_ref().is_some_and(Vec::is_empty) {
        return Ok((Vec::new(), false));
    }
    // Words with no dates are looked for in every event held, the nearest to now kept.
    if let (Some(q), None, None, None) = (&query, days, first, last) {
        let mut found = library
            .search_events_near(q, now)
            .map_err(|e| library_error(&e))?;
        let more = found.len() > limit;
        if more {
            found.sort_by_key(|e| (e.starts_at - now).abs());
            found.truncate(limit);
            found.sort_by_key(|e| e.starts_at);
        }
        return Ok((found, more));
    }
    let midnight = |d| times::midnight(d, zone).map_err(|e| bad(&e, "Use a nearer date."));
    let from = first.map_or(Ok(now), midnight)?;
    let to = match last {
        // The last day is in it, to its end.
        Some(last) => {
            let after = last
                .tomorrow()
                .map_err(|e| bad(&e.to_string(), "Use a nearer date."))?;
            midnight(after)?
        }
        None => from + days.unwrap_or(7) * 86_400,
    };
    if to <= from {
        return Err(bad(
            "to is before from (without from, before today).",
            "Give from as the first day and to as the last, like from 2026-11-01, to 2026-11-30.",
        ));
    }
    // An hour over for the day the clocks go back.
    if to - from > MOST_DAYS * 86_400 + 3_600 {
        return Err(bad(
            &format!("That is more than {MOST_DAYS} days."),
            "Ask for a year or less at a time.",
        ));
    }
    let mut found = library
        .events_between(from, to)
        .map_err(|e| library_error(&e))?;
    if let Some(words) = words {
        found.retain(|e| {
            let text = [
                Some(e.title.as_str()),
                e.location.as_deref(),
                e.notes.as_deref(),
            ];
            let text: Vec<&str> = text.into_iter().flatten().collect();
            quince_core::fold::holds_all(&quince_core::fold::fold(&text.join(" ")), &words)
        });
    }
    let more = found.len() > limit;
    found.truncate(limit);
    Ok((found, more))
}

fn calendar_events(
    library: &Library,
    args: &Args,
    now: i64,
    zone: &TimeZone,
) -> Result<Read, ToolError> {
    let limit = args.int_in("limit", 1, 200)?.unwrap_or(100) as usize;
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    let (events, truncated) = events_asked(library, args, limit, now, zone)?;
    let mut read = Read::default();
    let mut items: Vec<Value> = Vec::new();
    for e in events {
        let (from_others, others) = event_reach(&calendars, &e.calendar_guid, &e.title);
        read.others.get_or_insert(others);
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
        let notes = e.notes.as_deref().filter(|n| !n.trim().is_empty());
        items.push(json!({
            "id": e.guid,
            "calendar": e.calendar_guid,
            "title": visible(&e.title),
            "location": e.location.as_deref().filter(|l| !l.trim().is_empty()).map(visible),
            "start": start,
            "end": end,
            "allDay": e.all_day,
            "timezone": e.timezone,
            "repeats": quince_icloud::calendar::is_occurrence(&e.guid),
            "notes": notes.map(|n| visible(&n.chars().take(EVENT_NOTES).collect::<String>())),
            "notesCut": notes.is_some_and(|n| n.chars().count() > EVENT_NOTES),
            "hasGuests": has_guests(library, &e)?,
            "shared": null,
            "owner": null,
            "fromOthers": from_others,
        }));
    }
    read.what = plural(items.len(), "event", "events");
    read.noun = Some(Noun::Event);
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

/// Whether anyone is invited to an event, or someone else organises it: as its account last
/// said, by its file where the account is a server of its own, or by an invitation waiting in
/// Calendar's inbox. `None`: not known.
pub(crate) fn has_guests(library: &Library, e: &Event) -> Result<Option<bool>, ToolError> {
    let failed = |e: quince_core::Error| library_error(&e);
    let series = quince_icloud::calendar::series_of(&e.guid);
    if quince_core::dav::is_dav(&e.calendar_guid) {
        if let Some(file) = library.dav_resource(series).map_err(failed)? {
            return Ok(Some(quince_icloud::ical_edit::names_people(&file.ics)));
        }
    }
    let invited = quince_sync::calendar::inbox(library)
        .map_err(failed)?
        .iter()
        .any(|i| quince_icloud::calendar::series_of(&i.event_guid) == series);
    // One day of a series can have guests the rest don't: then none of it is touched.
    if invited || library.series_has_guests(series).map_err(failed)? {
        return Ok(Some(true));
    }
    library.event_guests(&e.guid).map_err(failed)
}

fn contacts_search(library: &Library, args: &Args) -> Result<Read, ToolError> {
    let query = args.text("query")?;
    let limit = args.int_in("limit", 1, 25)?.unwrap_or(10) as usize;
    // Found in the search index, at most `limit`: never the whole address book read.
    let (found, truncated) = library
        .search_contacts_bounded(&query, limit)
        .map_err(|e| library_error(&e))?;
    let mut read = Read::default();
    let mut items: Vec<Value> = Vec::new();
    for c in found {
        let name = visible(&c.display_name());
        read.items.push((c.guid.clone(), name.clone()));
        let addresses = library
            .contact_addresses(&c.guid)
            .map_err(|e| library_error(&e))?;
        items.push(json!({
            "id": c.guid,
            "name": name,
            "company": c.company.as_deref().filter(|n| !n.trim().is_empty()).map(visible),
            "phones": methods(&c, "phone"),
            "emails": methods(&c, "email"),
            "birthday": c.birthday.as_deref().filter(|b| !b.trim().is_empty())
                .map(|b| visible(&quince_icloud::occasions::birthday_for_phone(b))),
            "addresses": addresses.iter()
                .filter(|a| !a.is_empty())
                .map(|a| json!({
                    "label": a.label.as_deref().map(visible),
                    "value": visible(&a.formatted()),
                }))
                .collect::<Vec<_>>(),
            // A card in your own address book: only you edit it.
            "shared": false,
            "owner": null,
            "fromOthers": false,
        }));
    }
    read.what = plural(items.len(), "contact", "contacts");
    read.noun = Some(Noun::Contact);
    read.value = json!({ "contacts": items, "truncated": truncated });
    Ok(read)
}

/// A card's numbers or addresses of one kind, each with its label.
fn methods(c: &Contact, kind: &str) -> Vec<Value> {
    c.methods
        .iter()
        .filter(|m| m.kind == kind)
        .map(|m| json!({ "label": m.label.as_deref().map(visible), "value": visible(&m.value) }))
        .collect()
}

/// One thing a search across services found, before it is written as JSON.
struct Found {
    id: String,
    title: String,
    detail: Option<String>,
    when: Option<String>,
    all_day: bool,
    /// The folder, list or calendar it is in.
    within: Option<String>,
    done: Option<bool>,
    shared: Value,
    owner: Value,
    from_others: Value,
}

/// What a search across services found in one of them.
#[derive(Default)]
struct Hits {
    found: Vec<Found>,
    more: bool,
    others: Option<Others>,
}

/// One search over every service this connection may read, and no other: one it may not is
/// not asked about, and not named. Each is found by the library's own index (quince-core
/// search.rs), or by its own tool's search for Drive and Photos, and marked as that tool marks
/// it.
fn search(
    library: &Library,
    args: &Args,
    services: &[&'static str],
    zone: &TimeZone,
    here: Here<'_>,
) -> Result<Read, ToolError> {
    let query = args.text("query")?;
    let limit = args.int_in("limit", 1, 20)?.unwrap_or(5) as usize;
    let mut read = Read::default();
    let mut hits: Vec<Value> = Vec::new();
    let mut truncated = false;
    let mut searched: Vec<&str> = Vec::new();
    for service in services {
        let (noun, of) = match *service {
            "notes" => (Noun::Note, search_notes(library, &query, limit)?),
            "reminders" => (
                Noun::Reminder,
                search_reminders(library, &query, limit, zone)?,
            ),
            "calendar" => (Noun::Event, search_events(library, &query, limit, zone)?),
            "contacts" => (Noun::Contact, search_contacts(library, &query, limit)?),
            "drive" => (Noun::File, search_drive(library, &query, limit, here)?),
            "photos" => (Noun::Photo, search_photos(library, &query, limit, zone)?),
            // A service this search doesn't know how to mark is not read by it.
            _ => continue,
        };
        searched.push(service);
        truncated |= of.more;
        if read.others.is_none() {
            read.others = of.others;
        }
        let mut items = Vec::new();
        for f in of.found {
            items.push((f.id.clone(), f.title.clone()));
            hits.push(json!({
                "service": service, "id": f.id, "title": f.title, "detail": f.detail,
                "when": f.when, "allDay": f.all_day, "in": f.within, "done": f.done,
                "shared": f.shared, "owner": f.owner, "fromOthers": f.from_others,
            }));
        }
        if !items.is_empty() {
            read.items.extend(items.iter().cloned());
            read.across.push(Part {
                service,
                noun: Some(noun),
                items,
            });
        }
    }
    read.what = plural(hits.len(), "item", "items");
    read.value = json!({ "hits": hits, "searched": searched, "truncated": truncated });
    Ok(read)
}

fn search_notes(library: &Library, query: &str, limit: usize) -> Result<Hits, ToolError> {
    let (notes, more) = library
        .search_notes_open(Some(query), None, limit)
        .map_err(|e| library_error(&e))?;
    let mut hits = Hits {
        more,
        ..Hits::default()
    };
    for n in notes {
        let reach = note_reach(library, &n.guid)?;
        let (shared, owner, from_others) = note_provenance(n.shared_by.as_deref(), reach);
        if hits.others.is_none() {
            hits.others = others_note(&n.title, n.shared_by.as_deref(), reach);
        }
        hits.found.push(Found {
            title: visible(&n.title),
            detail: n.snippet.as_deref().map(visible),
            when: n.modified_at.map(times::instant),
            all_day: false,
            within: n.folder_guid,
            done: None,
            id: n.guid,
            shared,
            owner,
            from_others,
        });
    }
    Ok(hits)
}

/// What the library's index finds in one app, at most `limit`, and whether there was more.
fn indexed(
    library: &Library,
    query: &str,
    limit: usize,
    app: &str,
) -> Result<(Vec<quince_core::search::Hit>, bool), ToolError> {
    let group = library
        .search(query, limit, Some(app), 0)
        .map_err(|e| library_error(&e))?
        .pop();
    Ok(group.map_or((Vec::new(), false), |g| (g.hits, g.count > limit)))
}

fn search_reminders(
    library: &Library,
    query: &str,
    limit: usize,
    zone: &TimeZone,
) -> Result<Hits, ToolError> {
    let lists = lists_in_use(library)?;
    let (found, more) = indexed(library, query, limit, "reminders")?;
    let mut hits = Hits {
        more,
        ..Hits::default()
    };
    for h in found {
        let list = h.within.unwrap_or_default();
        let (alone, others) = reminder_reach(&lists, &list, &h.title);
        if hits.others.is_none() {
            hits.others = others;
        }
        let done = library
            .reminder(&h.id)
            .map_err(|e| library_error(&e))?
            .is_some_and(|r| r.is_done());
        let all_day = h.when.is_some() && h.all_day;
        hits.found.push(Found {
            id: h.id,
            title: visible(&h.title),
            detail: h.detail.as_deref().map(visible),
            when: h.when.map(|at| due_said(at, all_day, zone)),
            all_day,
            within: Some(list),
            done: Some(done),
            shared: alone.clone(),
            owner: Value::Null,
            from_others: alone,
        });
    }
    Ok(hits)
}

fn search_events(
    library: &Library,
    query: &str,
    limit: usize,
    zone: &TimeZone,
) -> Result<Hits, ToolError> {
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    let (found, more) = indexed(library, query, limit, "calendar")?;
    let mut hits = Hits {
        more,
        ..Hits::default()
    };
    for h in found {
        let calendar = h.within.unwrap_or_default();
        let (from_others, others) = event_reach(&calendars, &calendar, &h.title);
        hits.others.get_or_insert(others);
        hits.found.push(Found {
            id: h.id,
            title: visible(&h.title),
            detail: h.detail.as_deref().map(visible),
            when: h.when.map(|at| {
                if h.all_day {
                    times::day_in(at, zone)
                } else {
                    times::instant_in(at, zone)
                }
            }),
            all_day: h.all_day,
            within: Some(calendar),
            done: None,
            shared: Value::Null,
            owner: Value::Null,
            from_others,
        });
    }
    Ok(hits)
}

/// What a service's own tool found, as hits: `one` takes each from what the tool says of it.
fn hits_of(read: Read, list: &str, one: impl Fn(&Value) -> Found) -> Hits {
    Hits {
        found: read.value[list]
            .as_array()
            .map(|items| items.iter().map(one).collect())
            .unwrap_or_default(),
        more: read.value["truncated"] == true,
        others: read.others,
    }
}

/// A text of an item, unless it is empty.
fn said(item: &Value, name: &str) -> Option<String> {
    item[name]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn search_drive(
    library: &Library,
    query: &str,
    limit: usize,
    here: Here<'_>,
) -> Result<Hits, ToolError> {
    let wanted = files::Wanted {
        query: Some(query.to_string()),
        ..files::Wanted::default()
    };
    let read = files::search(library, &wanted, limit, here)?;
    Ok(hits_of(read, "files", |f| Found {
        id: said(f, "id").unwrap_or_default(),
        title: said(f, "name").unwrap_or_default(),
        detail: said(f, "path"),
        when: said(f, "modified"),
        all_day: false,
        within: said(f, "folder"),
        done: None,
        shared: f["shared"].clone(),
        owner: f["owner"].clone(),
        from_others: f["fromOthers"].clone(),
    }))
}

fn search_photos(
    library: &Library,
    query: &str,
    limit: usize,
    zone: &TimeZone,
) -> Result<Hits, ToolError> {
    let wanted = quince_core::photos::PhotoSearch {
        query: Some(query.to_string()),
        ..Default::default()
    };
    let read = photos::search(library, &wanted, limit, zone)?;
    Ok(hits_of(read, "photos", |p| Found {
        id: said(p, "id").unwrap_or_default(),
        title: said(p, "name").unwrap_or_default(),
        detail: said(p, "caption"),
        when: said(p, "taken"),
        all_day: false,
        within: None,
        done: None,
        shared: p["shared"].clone(),
        owner: p["owner"].clone(),
        from_others: p["fromOthers"].clone(),
    }))
}

fn search_contacts(library: &Library, query: &str, limit: usize) -> Result<Hits, ToolError> {
    let (found, more) = indexed(library, query, limit, "contacts")?;
    let found = found
        .into_iter()
        .map(|h| Found {
            id: h.id,
            title: visible(&h.title),
            detail: h.detail.as_deref().map(visible),
            when: None,
            all_day: false,
            within: None,
            done: None,
            // A card in your own address book: only you edit it.
            shared: json!(false),
            owner: Value::Null,
            from_others: json!(false),
        })
        .collect();
    Ok(Hits {
        found,
        more,
        others: None,
    })
}
