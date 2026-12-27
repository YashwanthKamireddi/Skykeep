//! The lists of tasks of a calendar account other than iCloud (Nextcloud, any CalDAV server),
//! shown in Reminders beside iCloud's lists, as Apple's Reminders shows another account's.
//!
//! A list is a calendar collection that holds tasks (`VTODO`); one that holds events too is in
//! Calendar as well, read once. Each task's text is kept as the server holds it
//! (`quince_core::dav`, `dav_tasks`) and laid out into ordinary reminders, so every view, count,
//! search and the outbox treat them as they do iCloud's. A change made here is queued
//! (`quince_sync::reminders`, in the account's own queue) and sent from here: made to the text
//! a line at a time (`quince_icloud::vtodo`) and written with `If-Match`, so another device's
//! change to another field, and everything Skykeep has no field for, stays.

use crate::library_lock::LibraryLock;
use crate::outbox;
use quince_core::dav::{DavAccount, DavList, DavResource};
use quince_core::outbox::Pending;
use quince_core::reminders::{Reminder, ReminderList};
use quince_core::Library;
use quince_icloud::caldav::{self, Remote, RemoteCalendar, Resource};
use quince_icloud::vtodo::{self, Due, Task, TaskChange};
use quince_icloud::Error;
use quince_sync::reminders::{Advance, Create, Delete, Done, Edit};
use std::collections::HashMap;

pub use quince_sync::reminders::task_queue;

/// A list of the account's, as the library keeps it. Its guid is the calendar's, from where it
/// lives: a collection holding events and tasks is one calendar and one list.
fn as_list(account: &str, c: &RemoteCalendar, rank: i64) -> DavList {
    let guid = caldav::calendar_guid(account, &c.url);
    DavList {
        list: ReminderList {
            title: c.title.clone(),
            colour: Some(
                c.colour
                    .clone()
                    .unwrap_or_else(|| crate::dav::colour_for(&guid)),
            ),
            ctag: c.ctag.clone(),
            sort_order: 500 + rank,
            enabled: true,
            guid,
            ..Default::default()
        },
        url: c.url.clone(),
    }
}

/// Whether a collection is one of the account's lists: it holds tasks and takes changes. A
/// list shared for reading only is left out — nothing in it could be ticked.
fn is_list(c: &RemoteCalendar) -> bool {
    c.tasks && c.writable
}

/// What a pass found for one list.
pub(crate) struct Found {
    list: DavList,
    fetched: Vec<Resource>,
    gone: Vec<String>,
    looked: bool,
}

/// Read what changed in each of the account's lists: only those whose tag moved, and only the
/// tasks whose tags moved in those.
pub(crate) async fn look(
    library: &LibraryLock,
    remote: &Remote,
    account: &str,
    listed: &[RemoteCalendar],
) -> Result<Vec<Found>, Error> {
    let held: HashMap<String, DavList> = library
        .read({
            let account = account.to_string();
            move |l| l.dav_lists(&account)
        })
        .await?
        .into_iter()
        .map(|d| (d.list.guid.clone(), d))
        .collect();
    let mut found = Vec::new();
    for (rank, c) in listed.iter().filter(|c| is_list(c)).enumerate() {
        let list = as_list(account, c, i64::try_from(rank).unwrap_or(0));
        let guid = list.list.guid.clone();
        let same = c.ctag.is_some() && held.get(&guid).is_some_and(|h| h.list.ctag == c.ctag);
        if same {
            found.push(Found {
                list,
                fetched: Vec::new(),
                gone: Vec::new(),
                looked: false,
            });
            continue;
        }
        let theirs = remote.task_etags(&c.url).await?;
        let ours = library
            .read({
                let guid = guid.clone();
                move |l| l.dav_task_etags(&guid)
            })
            .await?;
        let (wanted, gone) = caldav::differences(&theirs, &ours);
        let fetched = if wanted.is_empty() {
            Vec::new()
        } else {
            remote.fetch(&c.url, &wanted).await?
        };
        found.push(Found {
            list,
            fetched,
            gone,
            looked: true,
        });
    }
    Ok(found)
}

/// What a pass found, stored, with what still waits to be sent laid back over it. Answers
/// whether anything in Reminders moved.
pub(crate) fn store(
    l: &mut Library,
    account: &str,
    found: Vec<Found>,
) -> quince_core::Result<bool> {
    let shown = |d: &DavList| {
        (
            d.list.guid.clone(),
            d.list.title.clone(),
            d.list.colour.clone(),
        )
    };
    let before: Vec<_> = l.dav_lists(account)?.iter().map(shown).collect();
    let lists: Vec<DavList> = found.iter().map(|f| f.list.clone()).collect();
    l.put_dav_lists(account, &lists)?;
    let after: Vec<_> = l.dav_lists(account)?.iter().map(shown).collect();
    let mut moved = before != after;
    for f in found {
        if !f.looked || (f.fetched.is_empty() && f.gone.is_empty()) {
            continue;
        }
        moved = true;
        let list = f.list.list.guid;
        for href in f.gone {
            l.forget_dav_task(&caldav::event_guid(&list, &href))?;
        }
        for r in f.fetched {
            l.put_dav_task(&DavResource {
                guid: caldav::event_guid(&list, &r.href),
                calendar: list.clone(),
                href: r.href,
                etag: r.etag,
                ics: r.ics,
            })?;
        }
        lay_list(l, &list)?;
    }
    if moved {
        outbox::replay(l, &task_queue(account))?;
    }
    Ok(moved)
}

/// A task as the reminder Reminders shows. `parents` finds a parent's guid by its `UID`.
fn reminder_of(r: &DavResource, t: Task, parents: &HashMap<String, String>) -> Reminder {
    let parent_guid = t
        .parent_uid
        .as_ref()
        .filter(|p| **p != t.uid)
        .and_then(|p| parents.get(p))
        .filter(|g| **g != r.guid)
        .cloned();
    Reminder {
        guid: r.guid.clone(),
        list_guid: r.calendar.clone(),
        title: t.title,
        notes: t.notes,
        due_at: t.due_at,
        completed_at: t.completed_at,
        priority: t.priority,
        flagged: t.flagged,
        parent_guid,
        recur_frequency: t.repeat.map(|(f, _)| f),
        recur_interval: t.repeat.map(|(_, i)| i),
        etag: r.etag.clone(),
        raw: None,
        timezone: t.timezone,
        section_guid: None,
        all_day: t.all_day,
    }
}

/// A list's reminders laid out again from the text held for its tasks.
pub(crate) fn lay_list(l: &mut Library, list: &str) -> quince_core::Result<()> {
    let here = jiff::tz::TimeZone::system();
    let read: Vec<(DavResource, Task)> = l
        .dav_tasks(list)?
        .into_iter()
        .filter_map(|r| {
            let t = vtodo::read(&r.ics, &here)?;
            Some((r, t))
        })
        .collect();
    let parents: HashMap<String, String> = read
        .iter()
        .map(|(r, t)| (t.uid.clone(), r.guid.clone()))
        .collect();
    let reminders: Vec<Reminder> = read
        .into_iter()
        .map(|(r, t)| reminder_of(&r, t, &parents))
        .collect();
    l.replace_dav_list_reminders(list, &reminders)
}

/// An account's lists laid out again from what the server last sent, with only what still
/// waits to be sent laid over them.
pub fn lay_account(l: &mut Library, account: &str) -> quince_core::Result<()> {
    for d in l.dav_lists(account)? {
        lay_list(l, &d.list.guid)?;
    }
    outbox::replay(l, &task_queue(account))
}

// --- Sending: the account's queue of task changes.

fn unreadable(e: &serde_json::Error) -> Error {
    Error::Refused(format!("That change can’t be read: {e}"))
}

fn gone() -> Error {
    Error::Refused(
        "This reminder was deleted on another device, so the change wasn’t saved.".into(),
    )
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// A task's file name, from where it lives: what it keeps when it moves to another list.
fn file_of(href: &str) -> &str {
    href.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(href)
}

/// The name a reminder made here gives its file and its `UID`: the end of its guid.
fn stem_of(guid: &str) -> &str {
    guid.rsplit(':').next().unwrap_or(guid)
}

/// Send one change to the account's server.
pub(crate) async fn send_change(
    library: &LibraryLock,
    remote: &Remote,
    account: &DavAccount,
    p: &Pending,
) -> Result<(), Error> {
    match p.kind.as_str() {
        "create" => {
            let c: Create = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            send_create(library, remote, p, &c).await
        }
        "edit" => {
            let e: Edit = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            send_edit(library, remote, account, p, &e).await
        }
        "done" => {
            let d: Done = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let change = TaskChange {
                completed: Some(d.done.then_some(d.at)),
                ..Default::default()
            };
            // Gone from the server (deleted here or elsewhere): nothing left to tick.
            match write(library, remote, account, &p.record, p, |ics| {
                Ok(Some(vtodo::change(ics, &change, now(), &here())?))
            })
            .await
            {
                Err(Error::NotFound) => Ok(()),
                other => other,
            }
        }
        "advance" => {
            let a: Advance = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            match write(library, remote, account, &p.record, p, |ics| {
                advanced(ics, &a)
            })
            .await
            {
                Err(Error::NotFound) => Ok(()),
                other => other,
            }
        }
        "delete" => {
            let d: Delete = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            send_delete(library, remote, account, p, &d).await
        }
        "restore" => {
            let d: Delete = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            send_restore(library, remote, p, &d).await
        }
        // Kept here only (quince_sync::reminders::record_list_sort): nothing to send.
        "sort" => Ok(()),
        other => Err(Error::Refused(format!(
            "Skykeep does not know how to send “{other}”."
        ))),
    }
}

fn here() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::system()
}

/// A repeating task ticked: moved on to its next date once, from the date it had when it was
/// ticked — never twice, however many times this is sent. Past the end of its repeat, done.
fn advanced(ics: &str, a: &Advance) -> Result<Option<String>, Error> {
    let Some(t) = vtodo::read(ics, &here()) else {
        return Err(Error::Protocol(
            "the server's copy of this task can't be read".into(),
        ));
    };
    if t.due_at != a.from_due {
        return Ok(None);
    }
    let as_reminder = Reminder {
        due_at: t.due_at,
        all_day: t.all_day,
        recur_frequency: t.repeat.map(|(f, _)| f),
        recur_interval: t.repeat.map(|(_, i)| i),
        timezone: t.timezone.clone(),
        ..Default::default()
    };
    let change = match as_reminder.next_occurrence_on(&[], a.at) {
        Some(next) => TaskChange {
            due: Some(Some(Due {
                at: next,
                all_day: t.all_day,
            })),
            completed: Some(None),
            ..Default::default()
        },
        None => TaskChange {
            completed: Some(Some(a.at)),
            ..Default::default()
        },
    };
    Ok(Some(vtodo::change(ics, &change, now(), &here())?))
}

/// A task's file changed by `make` and written over the version it was made from. Changed on
/// another device since, it is made again on the newer version, so what changed there stays.
/// `make` answering nothing leaves the file as it is. `NotFound`: the task is gone.
async fn write(
    library: &LibraryLock,
    remote: &Remote,
    account: &DavAccount,
    guid: &str,
    p: &Pending,
    make: impl Fn(&str) -> Result<Option<String>, Error>,
) -> Result<(), Error> {
    let Some(r) = library.lock().await.dav_task(guid)? else {
        return Err(Error::NotFound);
    };
    let address = caldav::join(&account.home, &r.href)?;
    let (mut ics, mut etag) = (r.ics, r.etag);
    for attempt in 0..3 {
        let Some(text) = make(&ics)? else {
            return Ok(());
        };
        match remote.update(&address, &text, etag.as_deref()).await {
            Ok(()) => return settle(library, remote, &r.calendar, &[&address], p).await,
            Err(Error::Conflict) if attempt < 2 => {
                let fresh = remote.get(&address).await?;
                ics = fresh.ics;
                etag = fresh.etag;
            }
            Err(e) => return Err(e),
        }
    }
    Err(Error::Conflict)
}

/// What the server now holds at these addresses, read back into `list`, and the list laid out
/// again with what still waits laid back over it.
async fn settle(
    library: &LibraryLock,
    remote: &Remote,
    list: &str,
    addresses: &[&str],
    p: &Pending,
) -> Result<(), Error> {
    settle_renamed(library, remote, list, addresses, &[], p).await
}

/// [`settle`], for tasks that were `renamed` from these guids (one for each address, in order):
/// what is still queued for each follows it to its new name.
async fn settle_renamed(
    library: &LibraryLock,
    remote: &Remote,
    list: &str,
    addresses: &[&str],
    renamed: &[String],
    p: &Pending,
) -> Result<(), Error> {
    let mut fresh = Vec::new();
    for address in addresses {
        let r = remote.get(address).await?;
        fresh.push(DavResource {
            guid: caldav::event_guid(list, &r.href),
            calendar: list.to_string(),
            href: r.href,
            etag: r.etag,
            ics: r.ics,
        });
    }
    let mut l = library.lock().await;
    l.atomically(|l| {
        for r in &fresh {
            l.put_dav_task(r)?;
        }
        for (from, r) in renamed.iter().zip(&fresh) {
            if *from != r.guid {
                l.outbox_rename(&p.service, from, &r.guid)?;
            }
        }
        lay_list(l, list)?;
        outbox::replay_except(l, &p.service, p.id)?;
        Ok::<(), Error>(())
    })
}

async fn send_create(
    library: &LibraryLock,
    remote: &Remote,
    p: &Pending,
    c: &Create,
) -> Result<(), Error> {
    let url = library
        .lock()
        .await
        .dav_list_url(&c.list_guid)?
        .ok_or_else(|| Error::Refused("That list is no longer on the server.".into()))?;
    let uid = stem_of(&p.record);
    let address = format!("{url}{uid}.ics");
    let change = TaskChange {
        title: Some(c.title.clone()),
        due: c.due_at.map(|at| {
            Some(Due {
                at,
                all_day: c.all_day.unwrap_or(false),
            })
        }),
        flagged: c.flagged.filter(|f| *f),
        ..Default::default()
    };
    let ics = vtodo::new_task(uid, &change, now(), &here())?;
    match remote.create(&address, &ics).await {
        // Already there: the answer to the last try was lost on the way.
        Ok(()) | Err(Error::Conflict) => {}
        Err(e) => return Err(e),
    }
    settle(library, remote, &c.list_guid, &[&address], p).await
}

async fn send_edit(
    library: &LibraryLock,
    remote: &Remote,
    account: &DavAccount,
    p: &Pending,
    e: &Edit,
) -> Result<(), Error> {
    let parent_uid = match &e.parent_guid {
        None => None,
        Some(None) => Some(None),
        Some(Some(parent)) => {
            let text = library.lock().await.dav_task(parent)?;
            let uid = text
                .as_ref()
                .and_then(|t| vtodo::uid_of(&t.ics))
                .ok_or_else(|| {
                    Error::Refused(
                        "The reminder it was put under is no longer on the server.".into(),
                    )
                })?;
            Some(Some(uid))
        }
    };
    let change = TaskChange {
        title: e.title.clone(),
        notes: e.notes.clone(),
        due: e.due_at.map(|due| {
            due.map(|at| Due {
                at,
                all_day: e.all_day.unwrap_or(false),
            })
        }),
        completed: e.completed.map(|c| c.then(now)),
        priority: e.priority,
        flagged: e.flagged,
        parent_uid,
    };
    let to = e.list_guid.as_deref().filter(|to| *to != e.from_list);
    let Some(to) = to else {
        return match write(library, remote, account, &p.record, p, |ics| {
            Ok(Some(vtodo::change(ics, &change, now(), &here())?))
        })
        .await
        {
            Err(Error::NotFound) => Err(gone()),
            other => other,
        };
    };
    if quince_core::dav::account_of(to) != Some(account.id.as_str()) {
        return Err(Error::Refused(
            "A reminder can only move to another list of the same account.".into(),
        ));
    }
    // Moved: every subtask, then the task, each made in the new list and then deleted from the
    // old under the same file name, and each recorded here as it goes. Stopped part way, the
    // next try finds what is left still under its task, and what was queued for one already
    // moved follows it. Recorded only at the end, a pass in between forgot the task's old name:
    // its subtasks stayed behind and a tick made meanwhile was dropped without a word.
    let (to_url, children) = {
        let l = library.lock().await;
        (
            l.dav_list_url(to)?,
            subtasks_there(&l, &p.record, &e.from_list)?,
        )
    };
    let to_url =
        to_url.ok_or_else(|| Error::Refused("That list is no longer on the server.".into()))?;
    let whole = TaskChange::default();
    for (guid, change) in children
        .iter()
        .map(|guid| (guid.as_str(), &whole))
        .chain(std::iter::once((p.record.as_str(), &change)))
    {
        let held = library.lock().await.dav_task(guid)?;
        let (from, address) = match held {
            Some(r) if r.calendar == to => continue,
            Some(r) => {
                let address = format!("{to_url}{}", file_of(&r.href));
                move_one(remote, account, &r, &address, change).await?;
                (r.calendar, address)
            }
            // Not in the old list any more: moved by a try that was cut short before it could
            // be recorded, or deleted.
            None => {
                let address = format!("{to_url}{}.ics", stem_of(guid));
                match remote.get(&address).await {
                    Ok(_) => (e.from_list.clone(), address),
                    Err(Error::NotFound) if guid == p.record => return Err(gone()),
                    Err(Error::NotFound) => continue,
                    Err(e) => return Err(e),
                }
            }
        };
        {
            let mut l = library.lock().await;
            l.atomically(|l| {
                l.forget_dav_task(guid)?;
                lay_list(l, &from)?;
                Ok::<(), Error>(())
            })?;
        }
        settle_renamed(library, remote, to, &[&address], &[guid.to_string()], p).await?;
    }
    Ok(())
}

/// The subtasks of `guid` still in `list`, as the server's own files say. The reminders shown are
/// not asked: they already show the move, and a pass part way through it drops the link.
fn subtasks_there(l: &Library, guid: &str, list: &str) -> quince_core::Result<Vec<String>> {
    let uid = l
        .dav_task(guid)?
        .and_then(|t| vtodo::uid_of(&t.ics))
        .unwrap_or_else(|| stem_of(guid).to_string());
    let here = here();
    Ok(l.dav_tasks(list)?
        .into_iter()
        .filter(|r| {
            r.guid != guid
                && vtodo::read(&r.ics, &here)
                    .is_some_and(|t| t.parent_uid.as_deref() == Some(uid.as_str()))
        })
        .map(|r| r.guid)
        .collect())
}

/// One task made at `address` as `change` leaves it, and its old file deleted. Changed on
/// another device meanwhile, the new copy is made again from that version before the old goes.
async fn move_one(
    remote: &Remote,
    account: &DavAccount,
    r: &DavResource,
    address: &str,
    change: &TaskChange,
) -> Result<(), Error> {
    let old = caldav::join(&account.home, &r.href)?;
    let (mut ics, mut etag) = (r.ics.clone(), r.etag.clone());
    for attempt in 0..3 {
        let text = vtodo::change(&ics, change, now(), &here())?;
        if attempt == 0 {
            match remote.create(address, &text).await {
                // Made by an earlier try whose answer was lost: written over with this one.
                Err(Error::Conflict) => remote.update(address, &text, None).await?,
                other => other?,
            }
        } else {
            remote.update(address, &text, None).await?;
        }
        match remote.delete(&old, etag.as_deref()).await {
            Ok(()) => return Ok(()),
            Err(Error::Conflict) if attempt < 2 => match remote.get(&old).await {
                Ok(fresh) => {
                    ics = fresh.ics;
                    etag = fresh.etag;
                }
                Err(Error::NotFound) => return Ok(()),
                Err(e) => return Err(e),
            },
            Err(e) => return Err(e),
        }
    }
    Err(Error::Conflict)
}

async fn send_delete(
    library: &LibraryLock,
    remote: &Remote,
    account: &DavAccount,
    p: &Pending,
    d: &Delete,
) -> Result<(), Error> {
    let mut lists = Vec::new();
    for guid in std::iter::once(&d.reminder.guid).chain(d.children.iter().map(|c| &c.guid)) {
        let Some(r) = library.lock().await.dav_task(guid)? else {
            // Never on the server, or deleted there already.
            continue;
        };
        let address = caldav::join(&account.home, &r.href)?;
        let mut etag = r.etag.clone();
        for attempt in 0..3 {
            match remote.delete(&address, etag.as_deref()).await {
                Ok(()) => break,
                // Changed on another device since it was read: deleted all the same, as asked.
                Err(Error::Conflict) if attempt < 2 => match remote.get(&address).await {
                    Ok(fresh) => etag = fresh.etag,
                    Err(Error::NotFound) => break,
                    Err(e) => return Err(e),
                },
                Err(e) => return Err(e),
            }
        }
        library.lock().await.forget_dav_task(guid)?;
        if !lists.contains(&r.calendar) {
            lists.push(r.calendar);
        }
    }
    let mut l = library.lock().await;
    l.atomically(|l| {
        for list in &lists {
            lay_list(l, list)?;
        }
        outbox::replay_except(l, &p.service, p.id)?;
        Ok::<(), Error>(())
    })
}

/// A deleted reminder brought back with Undo after its delete was sent: made again in its list,
/// as it was shown, under the same name, its subtasks under it. Its own file is written back
/// where the delete kept it, so its repeat, alarms and all else the server held come back too.
async fn send_restore(
    library: &LibraryLock,
    remote: &Remote,
    p: &Pending,
    d: &Delete,
) -> Result<(), Error> {
    let list = d.reminder.list_guid.clone();
    let url = library
        .lock()
        .await
        .dav_list_url(&list)?
        .ok_or_else(|| Error::Refused("That list is no longer on the server.".into()))?;
    let mut made = Vec::new();
    for r in std::iter::once(&d.reminder).chain(d.children.iter()) {
        let uid = stem_of(&r.guid);
        let mut change = TaskChange {
            title: Some(r.title.clone()),
            notes: Some(r.notes.clone()),
            due: Some(r.due_at.map(|at| Due {
                at,
                all_day: r.all_day,
            })),
            completed: Some(r.completed_at),
            priority: Some(r.priority),
            flagged: Some(r.flagged),
            parent_uid: Some(r.parent_guid.as_deref().map(|g| stem_of(g).to_string())),
        };
        let address = format!("{url}{uid}.ics");
        let ics = match d.files.get(&r.guid) {
            Some(file) => {
                // Set only where it was changed here since: a date in its own time zone, and
                // the subtask link by the parent's own name, are left as the server had them.
                change.parent_uid = None;
                if vtodo::read(file, &here())
                    .is_some_and(|t| t.due_at == r.due_at && t.all_day == r.all_day)
                {
                    change.due = None;
                }
                vtodo::change(file, &change, now(), &here())?
            }
            None => vtodo::new_task(uid, &change, now(), &here())?,
        };
        match remote.create(&address, &ics).await {
            Ok(()) | Err(Error::Conflict) => {}
            Err(e) => return Err(e),
        }
        made.push(address);
    }
    let addresses: Vec<&str> = made.iter().map(String::as_str).collect();
    settle(library, remote, &list, &addresses, p).await
}

/// A list renamed or recoloured on its server.
pub(crate) async fn update_list(
    remote: &Remote,
    library: &LibraryLock,
    guid: &str,
    title: Option<&str>,
    colour: Option<&str>,
) -> Result<(), Error> {
    let url = library
        .read({
            let guid = guid.to_string();
            move |l| l.dav_list_url(&guid)
        })
        .await?
        .ok_or_else(|| Error::Refused("That list is no longer on the server.".into()))?;
    remote.set_calendar(&url, title, colour).await
}
