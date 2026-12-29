//! Calendar on the phone, sent by the desktop's own code. Android's Calendar is the store: an
//! event changed there (its row marked dirty) is handed over here as it is now, against the
//! event as last read from Apple, queued in the engine's outbox and sent with
//! `quince_sync::calendar::send` — by its id, against the version it was made from, merged with
//! Apple's copy when that changed since — so an event far from today is edited and deleted as
//! one inside the span the phone reads. What Apple kept comes back for the row's new base.

use crate::contacts::{SendState, Settled};
use crate::{event_of, failed, runtime, Account, ChangeKind, EngineError, Ev, Repeat};
use quince_icloud::calendar::{is_occurrence, CalendarClient, EventRepeat, Guest, Scope};
use quince_sync::calendar::{self as shared, EventSave, CALENDAR};
use std::collections::HashMap;
use tokio::sync::Mutex;

static PASS: Mutex<()> = Mutex::const_new(());

/// One event changed on the phone (or one occurrence of a repeating event, whose id is
/// `<series>__<start>`): as it is now, and as it was last read from Apple (`base`).
#[derive(uniffi::Record, Clone)]
pub struct PhoneEvent {
    pub kind: ChangeKind,
    pub guid: String,
    pub event: Option<Ev>,
    pub base: Option<Ev>,
    /// A new event's repeat, when the phone gave it one iCloud can keep.
    pub repeat: Option<Repeat>,
    /// Whether `base` says what the event's link was. A base kept before links were has none to
    /// say: the link is read from Apple before the change is queued, so it isn't lost.
    pub base_has_url: bool,
    /// The alerts set on the phone, minutes before the start (`0` at its time, an all-day
    /// event's from its day's midnight, negative after it); `None` leaves Apple's.
    pub alerts: Option<Vec<i64>>,
    /// Whether an edit set the repeat (to `repeat`, `None` for never) or left Apple's. A new
    /// event's repeat is always `repeat`.
    pub repeat_changed: bool,
    /// For one occurrence of a repeating event, which events the change is for, as an iPhone
    /// asks; `None` is this one alone.
    pub scope: Option<EventScope>,
    /// The link set on the phone, empty for none; `None` leaves Apple's.
    pub url: Option<String>,
    /// Show As set on the phone (`true` free, `false` busy); `None` leaves Apple's.
    pub free: Option<bool>,
}

/// Which events of a series a change to one occurrence is for: "This Event", "All Future
/// Events", or the whole series.
#[derive(uniffi::Enum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum EventScope {
    This,
    Future,
    All,
}

/// What an event has beyond the phone's row for it, as Apple holds it now: its detail and its
/// editor ask.
#[derive(uniffi::Record)]
pub struct EventExtras {
    pub repeat: Option<Repeat>,
    pub alerts: Vec<i64>,
    pub url: Option<String>,
    /// Shows as free rather than busy (Show As).
    pub free: bool,
    /// The organizer first, then by name.
    pub guests: Vec<EventGuest>,
    /// The names of the files attached.
    pub attachments: Vec<String>,
}

/// Someone invited to an event: at least one of `name` and `email`, unless Apple gave neither.
#[derive(uniffi::Record)]
pub struct EventGuest {
    pub name: Option<String>,
    pub email: Option<String>,
    pub status: GuestStatus,
    pub organizer: bool,
    pub me: bool,
}

/// A guest's answer.
#[derive(uniffi::Enum, Clone, Copy, PartialEq, Eq, Debug)]
pub enum GuestStatus {
    Accepted,
    Declined,
    Tentative,
    /// No answer yet, or one Skykeep doesn't know.
    Pending,
}

fn guest_back(g: Guest) -> EventGuest {
    EventGuest {
        name: g.name,
        email: g.email,
        status: match g.status {
            "accepted" => GuestStatus::Accepted,
            "declined" => GuestStatus::Declined,
            "tentative" => GuestStatus::Tentative,
            _ => GuestStatus::Pending,
        },
        organizer: g.is_organizer,
        me: g.is_me,
    }
}

/// What sending came to: where each change is, and Apple's own version of each event it saved,
/// for the phone's rows to take as their base however far from today they are.
#[derive(uniffi::Record)]
pub struct CalendarSent {
    pub settled: Vec<Settled>,
    pub kept: Vec<Ev>,
}

pub(crate) fn ev_of(e: quince_core::calendar::Event) -> Ev {
    Ev {
        guid: e.guid,
        calendar_guid: e.calendar_guid,
        title: e.title,
        location: e.location,
        starts_at: e.starts_at,
        ends_at: e.ends_at,
        all_day: e.all_day,
        timezone: e.timezone,
        notes: e.notes,
        url: e.url,
        etag: e.etag,
    }
}

fn repeat_of(r: &Repeat) -> EventRepeat {
    EventRepeat {
        freq: r.freq.clone(),
        interval: r.interval,
        count: r.count,
        week_days: r.week_days.clone(),
        position: r.position.clone(),
        month_days: r.month_days.clone(),
        months: r.months.clone(),
        until: r.until.clone(),
    }
}

/// Which events a change to `c` is for: one occurrence of a repeating event alone ("This
/// Event") unless the phone asked for the rest of the series. A repeat can't be set on one
/// occurrence alone, so a repeat changed there is for it and the ones after it, as on an iPhone.
fn scope_of(c: &PhoneEvent) -> Option<Scope> {
    if !is_occurrence(&c.guid) {
        return None;
    }
    Some(match c.scope {
        Some(EventScope::Future) => Scope::Future,
        Some(EventScope::All) => Scope::All,
        _ if c.repeat_changed && c.kind == ChangeKind::Update => Scope::Future,
        _ => Scope::This,
    })
}

fn repeat_back(r: EventRepeat) -> Repeat {
    Repeat {
        freq: r.freq,
        interval: r.interval,
        count: r.count,
        week_days: r.week_days,
        position: r.position,
        month_days: r.month_days,
        months: r.months,
        until: r.until,
    }
}

/// The change as the desktop's outbox holds one. `base` is the phone's base with its link
/// filled in.
fn save_of(c: &PhoneEvent, base: Option<&Ev>) -> Result<EventSave, String> {
    let ev = c
        .event
        .as_ref()
        .ok_or_else(|| "This event has nothing in it.".to_string())?;
    if c.kind == ChangeKind::Create {
        let repeat = c.repeat.as_ref().map(repeat_of);
        // New: no version of Apple's to be made against.
        let mut event = event_of(ev, &c.guid, None);
        event.etag = None;
        event.url = c.url.clone().filter(|u| !u.is_empty());
        return Ok(EventSave {
            event,
            base: None,
            create: true,
            alerts: c.alerts.clone(),
            repeat_changed: repeat.is_some(),
            repeat,
            scope: None,
            free: c.free,
            alone: false,
        });
    }
    let base = base.map(|b| event_of(b, &c.guid, b.etag.clone()));
    let mut event = event_of(ev, &c.guid, base.as_ref().and_then(|b| b.etag.clone()));
    if let Some(b) = &base {
        // The link isn't in the phone's row: as the base had it, so it is left as Apple has it.
        event.url.clone_from(&b.url);
        // Apple moves a whole series, never one occurrence alone: it stays in its calendar.
        if is_occurrence(&c.guid) {
            event.calendar_guid.clone_from(&b.calendar_guid);
        }
    }
    if let Some(url) = &c.url {
        event.url = Some(url.clone()).filter(|u| !u.is_empty());
    }
    Ok(EventSave {
        event,
        base,
        create: false,
        alerts: c.alerts.clone(),
        repeat_changed: c.repeat_changed,
        repeat: if c.repeat_changed {
            c.repeat.as_ref().map(repeat_of)
        } else {
            None
        },
        scope: scope_of(c),
        free: c.free,
        alone: false,
    })
}

impl Account {
    /// Runs a change to the calendars themselves, given them as Apple has them at this moment.
    fn on_calendars<T>(
        &self,
        change: impl AsyncFnOnce(
            &CalendarClient<'_>,
            &[quince_core::calendar::Calendar],
        ) -> quince_icloud::Result<T>,
    ) -> Result<T, EngineError> {
        let (http, root, params) = self
            .service("calendar")
            .ok_or_else(|| failed("Apple hasn't offered a calendar service for this account."))?;
        let client = CalendarClient::new(&http, &root, params);
        let today = jiff::Zoned::now().date().to_string();
        runtime().block_on(async {
            let _one = PASS.lock().await;
            let now = client
                .startup(&today, &today, "UTC")
                .await
                .map_err(failed)?;
            change(&client, &now.calendars).await.map_err(failed)
        })
    }
}

#[uniffi::export]
impl Account {
    /// What `event` has beyond the phone's row, asked of Apple once: what its detail shows, and
    /// its editor, so an edit that leaves its repeat and alerts is never taken for one that
    /// clears them.
    pub fn event_extras(&self, event: Ev) -> Result<EventExtras, EngineError> {
        let (http, root, params) = self
            .service("calendar")
            .ok_or_else(|| failed("Apple hasn't offered a calendar service for this account."))?;
        let client = CalendarClient::new(&http, &root, params);
        let e = event_of(&event, &event.guid, event.etag.clone());
        let d = runtime().block_on(client.details(&e)).map_err(failed)?;
        Ok(EventExtras {
            repeat: d.repeat.map(repeat_back),
            alerts: d.alerts,
            url: d.url,
            free: d.free,
            guests: d.guests.into_iter().map(guest_back).collect(),
            attachments: d.attachments.into_iter().map(|a| a.name).collect(),
        })
    }

    /// Add Calendar, as on an iPhone: made in iCloud with this name and colour (`#rrggbb`), and
    /// its id once Apple shows it. A name another calendar has is refused.
    pub fn calendar_make(&self, title: String, colour: String) -> Result<String, EngineError> {
        self.on_calendars(async |client, now| {
            let guid = client.create_calendar(&title, now).await?;
            // Made with Apple's next colour; the one chosen is set after. Should that not take,
            // the calendar is there all the same, in Apple's colour.
            let _ = client
                .update_calendar(&guid, None, Some(&colour), now)
                .await;
            Ok(guid)
        })
    }

    /// A calendar renamed or recoloured in iCloud.
    pub fn calendar_change(
        &self,
        guid: String,
        title: Option<String>,
        colour: Option<String>,
    ) -> Result<(), EngineError> {
        self.on_calendars(async |client, now| {
            client
                .update_calendar(&guid, title.as_deref(), colour.as_deref(), now)
                .await
        })
    }

    /// A calendar deleted from iCloud with every event in it. The default one is refused.
    pub fn calendar_remove(&self, guid: String) -> Result<(), EngineError> {
        self.on_calendars(
            async |client, now| match now.iter().find(|c| c.guid == guid) {
                Some(c) => client.delete_calendar(c).await,
                None => Ok(()),
            },
        )
    }

    /// The phone's changes to events sent to iCloud, as the desktop sends its own: each queued
    /// in the engine's outbox, then sent by id, merged with what changed elsewhere. Where each
    /// is now, in the order given, and what Apple kept of each saved.
    pub fn calendar_send(&self, changes: Vec<PhoneEvent>) -> Result<CalendarSent, EngineError> {
        let (lock, account) = self.library()?;
        let service = self.service("calendar");
        let mut unqueued: HashMap<String, String> = HashMap::new();
        let mut later: Vec<String> = Vec::new();
        // A base kept before links were: Apple's link read first, by the event's id. Not read
        // now (offline), the change waits for the next pass rather than lose the link.
        let mut bases: HashMap<String, Ev> = HashMap::new();
        for c in &changes {
            let Some(base) = c.base.as_ref() else {
                continue;
            };
            if c.base_has_url || c.kind != ChangeKind::Update {
                continue;
            }
            let found = service.as_ref().map(|(http, root, params)| {
                let client = CalendarClient::new(http, root, params.clone());
                runtime().block_on(client.current_event(&event_of(base, &c.guid, None)))
            });
            match found {
                Some(Ok(theirs)) => {
                    let mut filled = base.clone();
                    filled.url = theirs.and_then(|t| t.url);
                    bases.insert(c.guid.clone(), filled);
                }
                _ => later.push(c.guid.clone()),
            }
        }
        runtime().block_on(async {
            let mut l = lock.lock().await;
            l.atomically(|l| {
                for c in &changes {
                    if later.contains(&c.guid) {
                        continue;
                    }
                    let queued = match c.kind {
                        ChangeKind::Delete => {
                            let was = c.base.as_ref().or(c.event.as_ref());
                            match was {
                                Some(e) => {
                                    let event = event_of(e, &c.guid, e.etag.clone());
                                    shared::queue_phone_delete(l, &event, scope_of(c))
                                        .map(|_| ())
                                        .map_err(|e| e.to_string())
                                }
                                None => Err("This event can't be found to delete.".into()),
                            }
                        }
                        ChangeKind::Create | ChangeKind::Update => {
                            let base = bases.get(&c.guid).or(c.base.as_ref());
                            save_of(c, base).and_then(|save| {
                                shared::queue_phone_save(l, save)
                                    .map(|_| ())
                                    .map_err(|e| e.to_string())
                            })
                        }
                    };
                    if let Err(why) = queued {
                        unqueued.insert(c.guid.clone(), why);
                    }
                }
                Ok::<_, quince_core::Error>(())
            })
            .map_err(failed)
        })?;
        let kept = std::sync::Mutex::new(Vec::new());
        let report = match &service {
            None => quince_sync::queue::Report {
                outcome: quince_sync::queue::Outcome::Later,
                sent: false,
                refused: Vec::new(),
            },
            Some((http, root, params)) => runtime().block_on(async {
                quince_sync::queue::drain_as(&lock, CALENDAR, &PASS, &account, |p| {
                    let (kept, lock) = (&kept, &lock);
                    async move {
                        let back = shared::send(lock, http, root, params.clone(), &p).await?;
                        kept.lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .extend(back);
                        Ok(())
                    }
                })
                .await
            }),
        };
        for (_, why) in &report.refused {
            crate::log::error(&crate::log::redact(why));
        }
        let pending = runtime()
            .block_on(async { lock.lock().await.outbox_pending(CALENDAR) })
            .map_err(failed)?;
        let settled = changes
            .iter()
            .map(|c| {
                let guid = c.guid.clone();
                let state = if let Some(reason) = unqueued.get(&guid) {
                    SendState::Refused {
                        reason: reason.clone(),
                    }
                } else if later.contains(&guid) || pending.iter().any(|p| p.record == guid) {
                    SendState::Waiting
                } else if let Some((_, reason)) =
                    report.refused.iter().rev().find(|(r, _)| *r == guid)
                {
                    SendState::Refused {
                        reason: reason.clone(),
                    }
                } else {
                    SendState::Sent
                };
                Settled { guid, state }
            })
            .collect();
        let kept = kept
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .into_iter()
            .map(ev_of)
            .collect();
        Ok(CalendarSent { settled, kept })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(guid: &str, calendar: &str, title: &str) -> Ev {
        Ev {
            guid: guid.into(),
            calendar_guid: calendar.into(),
            title: title.into(),
            location: None,
            starts_at: 1_900_000_000,
            ends_at: 1_900_003_600,
            all_day: false,
            timezone: Some("UTC".into()),
            notes: None,
            url: Some("https://example.com/meet".into()),
            etag: Some("v1".into()),
        }
    }

    /// An edit from the phone is the desktop's save: against the base's tag, the link the phone
    /// can't show kept as the base had it, one occurrence changed alone and never moved out of
    /// its series' calendar.
    #[test]
    fn a_phone_edit_is_the_desktops_save() {
        let base = ev("S__1900000000", "work", "Standup");
        let mut now = ev("S__1900000000", "home", "Standup, moved");
        now.url = None;
        now.etag = None;
        let c = PhoneEvent {
            kind: ChangeKind::Update,
            guid: base.guid.clone(),
            event: Some(now),
            base: Some(base.clone()),
            repeat: None,
            base_has_url: true,
            alerts: None,
            repeat_changed: false,
            scope: None,
            url: None,
            free: None,
        };
        let s = save_of(&c, c.base.as_ref()).unwrap();
        assert_eq!(s.event.etag.as_deref(), Some("v1"));
        assert_eq!(s.event.url, base.url);
        assert_eq!(s.free, None, "Show As not touched is left to Apple");
        let linked = PhoneEvent {
            url: Some("https://example.com/new".into()),
            free: Some(true),
            ..c.clone()
        };
        let set = save_of(&linked, linked.base.as_ref()).unwrap();
        assert_eq!(set.event.url.as_deref(), Some("https://example.com/new"));
        assert_eq!(set.base.unwrap().url, base.url, "the base stays as read");
        assert_eq!(set.free, Some(true));
        let cleared = PhoneEvent {
            url: Some(String::new()),
            ..c.clone()
        };
        let set = save_of(&cleared, cleared.base.as_ref()).unwrap();
        assert_eq!(set.event.url, None);
        assert_eq!(s.event.calendar_guid, "work");
        assert_eq!(s.scope, Some(Scope::This));
        assert!(!s.create && !s.repeat_changed);

        let made = PhoneEvent {
            kind: ChangeKind::Create,
            guid: "NEW".into(),
            event: Some(ev("", "work", "Lunch")),
            base: None,
            repeat: None,
            base_has_url: true,
            alerts: Some(vec![15]),
            repeat_changed: false,
            scope: None,
            url: None,
            free: None,
        };
        let s = save_of(&made, None).unwrap();
        assert!(s.create && s.base.is_none() && s.event.etag.is_none());
        assert_eq!(s.event.guid, "NEW");
        assert_eq!(s.alerts, Some(vec![15]));
    }

    /// "All Future Events" from the phone is Apple's own split of the series, a repeat changed on
    /// one occurrence is for it and the ones after it, and alerts go only when the phone set them.
    #[test]
    fn a_phone_change_for_future_events_splits_the_series() {
        let base = ev("S__1900000000", "work", "Standup");
        let mut c = PhoneEvent {
            kind: ChangeKind::Update,
            guid: base.guid.clone(),
            event: Some(ev("S__1900000000", "work", "Standup, later")),
            base: Some(base.clone()),
            repeat: None,
            base_has_url: true,
            alerts: None,
            repeat_changed: false,
            scope: Some(EventScope::Future),
            url: None,
            free: None,
        };
        let s = save_of(&c, c.base.as_ref()).unwrap();
        assert_eq!(s.scope, Some(Scope::Future));
        assert_eq!(s.alerts, None);
        assert!(!s.repeat_changed);

        c.scope = None;
        c.repeat_changed = true;
        c.alerts = Some(vec![]);
        let s = save_of(&c, c.base.as_ref()).unwrap();
        assert_eq!(s.scope, Some(Scope::Future));
        assert!(s.repeat_changed && s.repeat.is_none());
        assert_eq!(s.alerts, Some(vec![]));

        let one = PhoneEvent {
            kind: ChangeKind::Delete,
            guid: "ONE".into(),
            event: None,
            base: Some(ev("ONE", "work", "Lunch")),
            repeat: None,
            base_has_url: true,
            alerts: None,
            repeat_changed: false,
            scope: Some(EventScope::Future),
            url: None,
            free: None,
        };
        assert_eq!(scope_of(&one), None);
        let series = PhoneEvent {
            guid: base.guid.clone(),
            ..one
        };
        assert_eq!(scope_of(&series), Some(Scope::Future));
    }
}
