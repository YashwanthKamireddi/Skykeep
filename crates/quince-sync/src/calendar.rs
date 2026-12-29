//! Calendar's changes made here: recorded, laid over the library and sent, by the code the
//! desktop's outbox worker and the phone's engine both run.
//!
//! The desktop records a change and lays it over its library in one transaction
//! ([`record_event_save`], [`record_event_delete`]); each pass lays what still waits back over
//! what it read ([`replay`]). The phone's change is already shown in Android's own Calendar, so
//! it is only queued ([`queue_phone_save`], [`queue_phone_delete`]), as the state its row is in
//! now, on every pass until Apple has it.
//!
//! Sending ([`send`]) needs nothing but the change itself: an edit goes against the version it
//! was made from and, refused as changed since, is merged with Apple's copy as it is now
//! (`save_event_merging`, which finds the event by its id wherever it is, however far from
//! today); a delete goes against the version it was made from and, refused, against Apple's
//! newest. Nothing depends on which days were last read.

use crate::library_lock::LibraryLock;
use crate::queue::{json, last_word, unreadable};
use quince_core::calendar::Event;
use quince_core::outbox::Pending;
use quince_core::Library;
use quince_icloud::calendar::{Answer, EventRepeat, InboxItem, Scope};
use quince_icloud::Error;
use serde::{Deserialize, Serialize};

pub const CALENDAR: &str = "calendar";

/// Where a calendar account's queue is named: one each, so a server that is down holds up only
/// its own changes, never iCloud's or another account's.
pub const ACCOUNT_QUEUE: &str = "caldav:";

/// The queue of the calendar account `id`.
pub fn account_queue(id: &str) -> String {
    format!("{ACCOUNT_QUEUE}{id}")
}

/// The queue a change to this calendar waits in.
pub fn queue_of(calendar_guid: &str) -> String {
    quince_core::dav::account_of(calendar_guid).map_or_else(|| CALENDAR.to_string(), account_queue)
}

/// What a queue is to the person, who knows a change as the Calendar's whichever account it
/// goes to.
pub fn service_shown(service: &str) -> &str {
    if service.starts_with(ACCOUNT_QUEUE) {
        CALENDAR
    } else if service.starts_with(crate::reminders::TASK_QUEUE) {
        crate::reminders::REMINDERS
    } else if service.starts_with(crate::contacts::CARD_QUEUE) {
        crate::contacts::CONTACTS
    } else {
        service
    }
}

/// An event made or saved here: as the person left it, and as it was before (`None` for a new
/// one) — what a conflict is merged against, and where a move is made from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventSave {
    pub event: Event,
    pub base: Option<Event>,
    pub create: bool,
    /// Alerts set to exactly these; `None` leaves Apple's.
    pub alerts: Option<Vec<i64>>,
    /// Whether the repeat is set (to `repeat`, `None` for never) or left as Apple holds it.
    pub repeat_changed: bool,
    pub repeat: Option<EventRepeat>,
    /// For one occurrence of a repeating event: which events the change is for.
    pub scope: Option<Scope>,
    /// Show As set to free (`true`) or busy (`false`); `None` leaves Apple's. Absent in a
    /// change queued before there was a Show As, which leaves it as it was.
    #[serde(default)]
    pub free: Option<bool>,
    /// Made by a connected app, for an event with no guests: sent only while it still has none
    /// ([`HAS_GUESTS`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
}

/// Why a connected app's change to an event is turned down as it is sent: guests were added
/// after it was made here, and Apple would email them.
pub const HAS_GUESTS: &str =
    "This event has guests now, and a connected app never changes one that does: they would be emailed.";

impl EventSave {
    /// A later save of the same event, not yet sent, laid over this one: one save, from the
    /// event as this one began from it.
    fn then(self, later: Self) -> Self {
        Self {
            event: later.event,
            base: self.base,
            create: self.create,
            alerts: later.alerts.or(self.alerts),
            repeat_changed: self.repeat_changed || later.repeat_changed,
            repeat: if later.repeat_changed {
                later.repeat
            } else {
                self.repeat
            },
            scope: later.scope,
            free: later.free.or(self.free),
            alone: self.alone || later.alone,
        }
    }
}

/// Show As as a save still waiting to be sent left it, if one set it: what the event shows as
/// here until Apple has it. Read from Apple instead, an event set to Free and opened again
/// before the save went showed Busy — and a save from that form put it back.
pub fn waiting_free(library: &Library, guid: &str) -> quince_core::Result<Option<bool>> {
    let Some(event) = library.event(guid)? else {
        return Ok(None);
    };
    Ok(library
        .outbox_pending(&queue_of(&event.calendar_guid))?
        .into_iter()
        .filter(|p| p.record == guid && p.kind == "save")
        .filter_map(|p| serde_json::from_str::<EventSave>(&p.payload).ok()?.free)
        .next_back())
}

/// An event deleted here — with its scope, for one of a repeating series.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventDelete {
    pub event: Event,
    pub scope: Option<Scope>,
    /// As [`EventSave::alone`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
}

/// An answer to an invitation given here: Accept, Maybe or Decline, for one occurrence or a
/// whole series, and the inbox notifications about the event it takes away with it, as
/// icloud.com takes them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventReply {
    pub event: Event,
    pub answer: Answer,
    pub scope: Option<Scope>,
    #[serde(default)]
    pub inbox: Vec<String>,
}

/// A notification taken out of the inbox here (OK), with the event it was about.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InboxDismiss {
    pub guid: String,
    pub event: InboxEvent,
}

/// What a dismissed notification was about, kept so a refused one can say so.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InboxEvent {
    pub guid: String,
    pub title: String,
}

/// Where the library keeps Calendar's inbox as the last pass read it (`app_state`): Apple's
/// whole list each time, a few dozen notifications at most.
const INBOX_KEY: &str = "calendar.inbox";

/// Calendar's inbox as Apple last answered it, kept for the window to read offline.
pub fn store_inbox(library: &mut Library, items: &[InboxItem]) -> quince_core::Result<()> {
    library.set_state(INBOX_KEY, &json(&items)?)
}

/// Notifications taken out of the stored inbox once Apple has the answer or the OK: kept, they
/// came back with their buttons the moment the queued change was sent, until the next pass.
fn forget_inbox(
    library: &mut Library,
    gone: impl Fn(&InboxItem) -> bool,
) -> quince_core::Result<()> {
    let Some(stored) = library.state(INBOX_KEY)? else {
        return Ok(());
    };
    let Ok(items) = serde_json::from_str::<Vec<InboxItem>>(&stored) else {
        return Ok(());
    };
    let kept: Vec<InboxItem> = items.into_iter().filter(|i| !gone(i)).collect();
    store_inbox(library, &kept)
}

/// Calendar's inbox as shown: as Apple last answered it, less what was answered or dismissed
/// here and has not reached Apple yet.
pub fn inbox(library: &Library) -> quince_core::Result<Vec<InboxItem>> {
    let stored: Vec<InboxItem> = library
        .state(INBOX_KEY)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    if stored.is_empty() {
        return Ok(stored);
    }
    let mut gone = std::collections::HashSet::new();
    let mut answered = std::collections::HashSet::new();
    for p in library.outbox_pending(CALENDAR)? {
        match p.kind.as_str() {
            "dismiss" => {
                if let Ok(d) = serde_json::from_str::<InboxDismiss>(&p.payload) {
                    gone.insert(d.guid);
                }
            }
            "reply" => {
                if let Ok(r) = serde_json::from_str::<EventReply>(&p.payload) {
                    gone.extend(r.inbox);
                    answered.insert(r.event.guid);
                }
            }
            _ => {}
        }
    }
    Ok(stored
        .into_iter()
        .filter(|i| !gone.contains(&i.guid) && !answered.contains(&i.event_guid))
        .collect())
}

/// The answer to event `guid` given here and not yet at Apple, the newest: what the event shows
/// as this account's answer until Apple has it.
pub fn waiting_answer(library: &Library, guid: &str) -> quince_core::Result<Option<Answer>> {
    Ok(library
        .outbox_pending(CALENDAR)?
        .into_iter()
        .filter(|p| p.kind == "reply")
        .filter_map(|p| serde_json::from_str::<EventReply>(&p.payload).ok())
        .filter(|r| {
            r.event.guid == guid
                || (r.scope == Some(Scope::All)
                    && quince_icloud::calendar::series_of(&r.event.guid)
                        == quince_icloud::calendar::series_of(guid))
        })
        .map(|r| r.answer)
        .next_back())
}

/// An answer given here: shown at once, sent behind. One not yet sent for the same event and
/// scope is answered again in its place.
pub fn record_event_reply(library: &mut Library, reply: EventReply) -> quince_core::Result<()> {
    let guid = reply.event.guid.clone();
    library.atomically(|l| {
        let waiting = last_word(l, CALENDAR, &guid, "reply")?.and_then(|p| {
            serde_json::from_str::<EventReply>(&p.payload)
                .ok()
                .map(|r| (p, r))
        });
        if let Some((p, before)) = waiting {
            if p.tries == 0 && before.scope == reply.scope {
                let mut inbox = before.inbox;
                inbox.extend(
                    reply
                        .inbox
                        .iter()
                        .filter(|g| !inbox.contains(g))
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                let merged = EventReply {
                    inbox,
                    ..reply.clone()
                };
                if l.outbox_amend(p.id, &json(&merged)?)? {
                    return Ok(());
                }
            }
        }
        l.outbox_append(CALENDAR, &guid, "reply", &json(&reply)?)?;
        Ok(())
    })
}

/// A notification dismissed here: gone from the inbox at once, from Apple's behind.
pub fn record_inbox_dismiss(library: &mut Library, item: &InboxItem) -> quince_core::Result<()> {
    let d = InboxDismiss {
        guid: item.guid.clone(),
        event: InboxEvent {
            guid: item.event_guid.clone(),
            title: item.title.clone(),
        },
    };
    library.outbox_append(CALENDAR, &item.guid, "dismiss", &json(&d)?)?;
    Ok(())
}

// --- Recording: the desktop's commands. Each records the change and lays it over the library
// as one transaction, so a crash leaves both or neither.

/// An event made or saved here: shown at once, sent behind. Saves not yet sent and still the
/// last word on the event, for the same events of a series, are one save; one already on its
/// way is followed by the next, made from what it sends.
pub fn record_event_save(library: &mut Library, save: EventSave) -> quince_core::Result<()> {
    let guid = save.event.guid.clone();
    let queue = queue_of(&save.event.calendar_guid);
    library.atomically(|l| {
        let waiting = last_word(l, &queue, &guid, "save")?.and_then(|p| {
            serde_json::from_str::<EventSave>(&p.payload)
                .ok()
                .map(|s| (p, s))
        });
        let (save, whole) = match waiting {
            // A connected app's and the person's own are never one: the first is sent only while
            // the event has no guests, and would hold the other back with it.
            Some((p, before))
                if p.tries == 0 && before.scope == save.scope && before.alone == save.alone =>
            {
                let merged = before.then(save);
                if !l.outbox_amend(p.id, &json(&merged)?)? {
                    l.outbox_append(&queue, &guid, "save", &json(&merged)?)?;
                }
                // Over the one it joins, which the library already shows: what the form
                // holds now is the whole of it, a field put back as it was included.
                (merged, true)
            }
            Some((_, before)) => {
                let after = EventSave {
                    base: Some(before.event),
                    create: false,
                    ..save
                };
                l.outbox_append(&queue, &guid, "save", &json(&after)?)?;
                (after, false)
            }
            None => {
                l.outbox_append(&queue, &guid, "save", &json(&save)?)?;
                (save, false)
            }
        };
        lay_event(l, &save, !whole)
    })
}

/// A save laid over the library. `merging`, as the send will settle it: a field this save left
/// as its base had it shows the library's — another device's change, from a pass that landed
/// after the save was made — rather than the older value the save carried. Not merging, the
/// save is shown whole.
fn lay_event(l: &mut Library, s: &EventSave, merging: bool) -> quince_core::Result<()> {
    if !l
        .calendars()?
        .iter()
        .any(|c| c.guid == s.event.calendar_guid)
    {
        return Ok(());
    }
    let current = l.event(&s.event.guid)?;
    let mut event = match (&s.base, &current) {
        (Some(base), Some(current)) if merging => {
            quince_icloud::calendar::merge_edit(base, &s.event, current)
        }
        _ => s.event.clone(),
    };
    // Apple's tag for it stays what the library last heard of Apple's own version.
    event.etag = current.and_then(|e| e.etag);
    l.put_events(std::slice::from_ref(&event))?;
    // Made here, it has no guests: Skykeep invites nobody.
    if s.create && l.event_guests(&event.guid)?.is_none() {
        l.set_event_guests(&[(event.guid, false)])?;
    }
    Ok(())
}

/// What a save of event `guid` is made from: the event as the form opened it, when it says —
/// not the library's copy at save time, which a pass may have brought another device's change
/// into while the form was open. A create, or a window that sends none, has the library's.
pub fn save_base(guid: &str, opened: Option<Event>, stored: Option<Event>) -> Option<Event> {
    match opened {
        Some(opened) if opened.guid == guid => Some(opened),
        _ => stored,
    }
}

/// The tag a save is sent with: its base's, the version it was made from — never the library's
/// newest. Sent against a newer one, Apple took a save made from an older version whole, and
/// another device's change to a field it left alone was lost; against its base's, Apple answers
/// that it has changed, and the save is merged with what Apple holds.
fn sent_etag(s: &EventSave) -> Option<String> {
    match &s.base {
        Some(base) => base.etag.clone(),
        None => s.event.etag.clone(),
    }
}

/// An event deleted here — the one day, those after it, or the whole series.
pub fn record_event_delete(
    library: &mut Library,
    event: &Event,
    scope: Option<Scope>,
) -> quince_core::Result<()> {
    record_delete(library, event, scope, false)
}

/// [`record_event_delete`] for a connected app: made only while the event has no guests.
pub fn record_event_delete_alone(
    library: &mut Library,
    event: &Event,
    scope: Option<Scope>,
) -> quince_core::Result<()> {
    record_delete(library, event, scope, true)
}

fn record_delete(
    library: &mut Library,
    event: &Event,
    scope: Option<Scope>,
    alone: bool,
) -> quince_core::Result<()> {
    library.atomically(|l| {
        let d = EventDelete {
            event: event.clone(),
            scope,
            alone,
        };
        l.outbox_append(
            &queue_of(&event.calendar_guid),
            &event.guid,
            "delete",
            &json(&d)?,
        )?;
        lay_event_delete(l, &d)
    })
}

fn lay_event_delete(l: &mut Library, d: &EventDelete) -> quince_core::Result<()> {
    let gone = deleted_with(l, &d.event, d.scope)?;
    l.forget_events(&gone)
}

/// The stored events a delete of `event` takes: what goes at Apple goes here — the whole series
/// for all of it, this day and those after for this-and-future, not just the one day.
pub fn deleted_with(
    l: &Library,
    event: &Event,
    scope: Option<Scope>,
) -> quince_core::Result<Vec<String>> {
    use quince_icloud::calendar::series_of;
    let series = series_of(&event.guid).to_string();
    Ok(match scope {
        Some(Scope::All | Scope::Future) => {
            let mut gone = Vec::new();
            for (g, _) in l.events_starting_between(i64::MIN / 2, i64::MAX / 2)? {
                if series_of(&g) != series {
                    continue;
                }
                let keep = scope == Some(Scope::Future)
                    && l.event(&g)?.is_some_and(|e| e.starts_at < event.starts_at);
                if !keep {
                    gone.push(g);
                }
            }
            gone
        }
        _ => vec![event.guid.clone()],
    })
}

/// A file taken off an event here: gone from its attachments at once, from Apple's behind.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventDetach {
    pub event: Event,
    /// The attachment's id, as Apple lists it on the event.
    pub id: String,
    /// Its name, for a refusal to say which file it was.
    pub name: String,
}

/// A file taken off an iCloud event here: recorded, sent behind.
pub fn record_event_detach(library: &mut Library, detach: &EventDetach) -> quince_core::Result<()> {
    library.outbox_append(CALENDAR, &detach.event.guid, "detach", &json(detach)?)?;
    Ok(())
}

/// The attachments of event `guid` taken off here and not yet at Apple: not shown meanwhile.
pub fn waiting_detached(library: &Library, guid: &str) -> quince_core::Result<Vec<String>> {
    Ok(library
        .outbox_pending(CALENDAR)?
        .into_iter()
        .filter(|p| p.kind == "detach" && p.record == guid)
        .filter_map(|p| serde_json::from_str::<EventDetach>(&p.payload).ok())
        .map(|d| d.id)
        .collect())
}

/// Lay one waiting change to an event over the library, whichever account's queue it is in.
pub fn lay(l: &mut Library, p: &Pending) -> quince_core::Result<()> {
    match p.kind.as_str() {
        "save" => {
            if let Ok(s) = serde_json::from_str::<EventSave>(&p.payload) {
                lay_event(l, &s, true)?;
            }
        }
        "delete" => {
            if let Ok(d) = serde_json::from_str::<EventDelete>(&p.payload) {
                lay_event_delete(l, &d)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Lay every change still waiting in `queue` over what a sync pass just stored, in the order
/// they were made.
pub fn replay(library: &mut Library, queue: &str) -> quince_core::Result<()> {
    for p in library.outbox_pending(queue)? {
        lay(library, &p)?;
    }
    Ok(())
}

/// Every change still waiting in `queue` but `except`, laid over the library: what Apple
/// answered for one just sent is stored, and what still waits behind it stays as made.
pub fn replay_except(library: &mut Library, queue: &str, except: i64) -> quince_core::Result<()> {
    for p in library.outbox_pending(queue)? {
        if p.id != except {
            lay(library, &p)?;
        }
    }
    Ok(())
}

// --- Queueing the phone's state: its rows are the change already shown, so nothing is laid.

/// An event as it is on the phone now (`save.create` for one made there, under the id the phone
/// gave it). Whether anything was queued: nothing while what waits already says exactly this.
/// What waits is followed as on the desktop: unsent and the last word, for the same events of a
/// series, it becomes one save; otherwise this goes behind it, made from what it sends.
pub fn queue_phone_save(l: &mut Library, save: EventSave) -> quince_core::Result<bool> {
    let guid = save.event.guid.clone();
    let newest = l.outbox_waiting(CALENDAR, &guid, "save")?.pop();
    let last = match &newest {
        Some(p) => last_word(l, CALENDAR, &guid, "save")?.is_some_and(|w| w.id == p.id),
        None => false,
    };
    let waiting = newest.and_then(|p| {
        serde_json::from_str::<EventSave>(&p.payload)
            .ok()
            .map(|s| (p, s))
    });
    let save = match waiting {
        Some((_, before))
            if before.event == save.event
                && before.scope == save.scope
                // What isn't in the event's own row counts as much: an alert changed while an
                // earlier save waited was dropped here, and never rang.
                && (save.alerts.is_none() || before.alerts == save.alerts)
                && (save.free.is_none() || before.free == save.free)
                && (!save.repeat_changed
                    || (before.repeat_changed && before.repeat == save.repeat)) =>
        {
            return Ok(false);
        }
        Some((p, before)) if last && p.tries == 0 && before.scope == save.scope => {
            let merged = before.then(save);
            if l.outbox_amend(p.id, &json(&merged)?)? {
                return Ok(true);
            }
            merged
        }
        Some((_, before)) => EventSave {
            base: Some(before.event),
            create: false,
            ..save
        },
        None => save,
    };
    l.outbox_append(CALENDAR, &guid, "save", &json(&save)?)?;
    Ok(true)
}

/// An event deleted on the phone, as it last was. Queued once.
pub fn queue_phone_delete(
    l: &mut Library,
    event: &Event,
    scope: Option<Scope>,
) -> quince_core::Result<bool> {
    if last_word(l, CALENDAR, &event.guid, "delete")?.is_some() {
        return Ok(false);
    }
    let d = EventDelete {
        event: event.clone(),
        scope,
        alone: false,
    };
    l.outbox_append(CALENDAR, &event.guid, "delete", &json(&d)?)?;
    Ok(true)
}

// --- Sending.

/// Turned down ([`HAS_GUESTS`]) if Apple holds anyone invited to `event`, or anyone who
/// organises it.
async fn without_guests(
    client: &quince_icloud::calendar::CalendarClient<'_>,
    event: &Event,
) -> Result<(), Error> {
    if client.guests(event).await?.is_empty() {
        Ok(())
    } else {
        Err(Error::Refused(HAS_GUESTS.into()))
    }
}

/// One queued change to an iCloud calendar sent. Answers Apple's own version of what it saved
/// (none for a delete), for the caller to keep: the desktop stores it in its library, the phone
/// writes it into the row as the row's new base.
pub async fn send(
    library: &LibraryLock,
    http: &reqwest::Client,
    root: &str,
    params: Vec<(String, String)>,
    p: &Pending,
) -> Result<Vec<Event>, Error> {
    use quince_icloud::calendar::CalendarClient;
    use quince_icloud::sync::{calendar_ctag, save_event_merging};
    match p.kind.as_str() {
        "save" => {
            let s: EventSave = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let (event, ctag, from) = {
                let l = library.lock().await;
                let mut event = s.event.clone();
                event.etag = sent_etag(&s);
                let ctag = calendar_ctag(&l, &event.calendar_guid);
                // Saved to another calendar than it was in: a move, from there.
                let from = s
                    .base
                    .as_ref()
                    .map(|b| b.calendar_guid.clone())
                    .filter(|old| *old != event.calendar_guid)
                    .map(|old| {
                        let tag = calendar_ctag(&l, &old);
                        (old, tag)
                    });
                (event, ctag, from)
            };
            if s.alone {
                // Asked of Apple as it is now, where the event was before this save.
                let known = s.base.as_ref().unwrap_or(&s.event);
                without_guests(&CalendarClient::new(http, root, params.clone()), known).await?;
            }
            // A create sent again — its answer lost — merges against itself: no change.
            let base = s.base.clone().or_else(|| s.create.then(|| s.event.clone()));
            save_event_merging(
                http,
                root,
                params,
                ctag.as_deref(),
                &event,
                base.as_ref(),
                s.alerts.as_deref(),
                s.repeat_changed.then_some(s.repeat.as_ref()),
                s.scope,
                from.as_ref()
                    .map(|(old, tag)| (old.as_str(), tag.as_deref())),
                s.free,
            )
            .await
        }
        "detach" => {
            let d: EventDetach = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let ctag = calendar_ctag(&*library.lock().await, &d.event.calendar_guid);
            let answer = CalendarClient::new(http, root, params)
                .detach(&d.event, ctag.as_deref(), &d.id)
                .await?;
            Ok(answer
                .events
                .into_iter()
                .filter(|e| e.guid == d.event.guid)
                .collect())
        }
        "delete" => {
            let d: EventDelete = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let mut event = d.event.clone();
            let ctag = calendar_ctag(&*library.lock().await, &event.calendar_guid);
            let client = CalendarClient::new(http, root, params);
            if d.alone {
                without_guests(&client, &event).await?;
            }
            match client
                .delete_event_scoped(&event, ctag.as_deref(), d.scope)
                .await
            {
                Err(Error::Conflict) => {
                    // Changed at Apple since it was read: deleted all the same, as asked, against
                    // Apple's newest version — or done already, if it is gone.
                    let Some(theirs) = client.current_event(&event).await? else {
                        return Ok(Vec::new());
                    };
                    event.etag = theirs.etag;
                    let ctag = client
                        .current_ctag(&event.calendar_guid)
                        .await
                        .ok()
                        .flatten();
                    client
                        .delete_event_scoped(&event, ctag.as_deref(), d.scope)
                        .await
                        .map(|()| Vec::new())
                }
                other => other.map(|()| Vec::new()),
            }
        }
        "reply" => {
            let r: EventReply = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let ctag = calendar_ctag(&*library.lock().await, &r.event.calendar_guid);
            let client = CalendarClient::new(http, root, params);
            let answer = client
                .reply(&r.event, ctag.as_deref(), r.answer, r.scope)
                .await?;
            // Answered: the notifications about it go, as icloud.com takes them away. One that
            // can't be taken now is taken by the next answer or OK, or stays to be seen.
            let day = quince_icloud::calendar::day_of(
                r.event.starts_at,
                quince_icloud::calendar::event_zone(&r.event).as_deref(),
            );
            for guid in &r.inbox {
                let _ = client.dismiss(guid, &day).await;
            }
            forget_inbox(&mut *library.lock().await, |i| {
                r.inbox.contains(&i.guid) || i.event_guid == r.event.guid
            })?;
            Ok(answer
                .events
                .into_iter()
                .filter(|e| e.guid == r.event.guid)
                .collect())
        }
        "dismiss" => {
            let d: InboxDismiss = serde_json::from_str(&p.payload).map_err(|e| unreadable(&e))?;
            let today = jiff::Zoned::now().date().to_string();
            CalendarClient::new(http, root, params)
                .dismiss(&d.guid, &today)
                .await?;
            forget_inbox(&mut *library.lock().await, |i| i.guid == d.guid)?;
            Ok(Vec::new())
        }
        other => Err(Error::Refused(format!(
            "Skykeep does not know how to send “{other}”."
        ))),
    }
}

#[cfg(test)]
mod tests;
