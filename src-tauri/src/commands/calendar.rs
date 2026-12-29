//! Calendar commands: events, invitations, attachments and calendars.

use crate::accounts::{account_now, still_owned};
use crate::commands::calendar_feeds::{subscribed_events, Feeds};
use crate::commands::files::{hand_over_attachment, saved_attachment};
use crate::state::{state_dir, Auth, Data, UiResult, CALENDAR_PASS, SYNCED};
use crate::{apps, attachment_name, dav, grants, move_into_place, outbox, refresh, saving};
use quince_core::calendar::{Calendar, Event};
use std::time::Duration;
use tauri::{Emitter, Manager, State};
use tokio::sync::Mutex;

/// Refresh the calendar window `[from, to]` (both `YYYY-MM-DD`) from Apple.
///
/// The interface does not wait on this to render: it reads the library, which still holds
/// the last good data while a refresh is in flight or failing.
#[tauri::command]
pub(crate) async fn calendar_sync(
    from: String,
    to: String,
    timezone: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<quince_icloud::sync::SyncSummary> {
    dav::widen_window(&app, &from, &to).await;
    // Calendars turned off in Settings' Apps Using iCloud: what is here is what is shown.
    if !quince_sync::switch::is_on(&data.0, "calendar").await {
        return Ok(quince_icloud::sync::SyncSummary::default());
    }
    // Take what the sync needs and release the auth lock before the network work, so a slow
    // refresh cannot block the heartbeat or a sign-out.
    let account = account_now(&auth).await;
    let (http, root, params) = {
        let client = auth.client.lock().await;
        let root = client
            .session()
            .service_url("calendar")
            .ok_or("Apple hasn't offered a calendar service for this account.")?;
        (client.http().clone(), root, client.service_params())
    };

    // Asked of Apple unlocked; the library is held only to store the answer.
    let _one = CALENDAR_PASS.lock().await;
    let fetched =
        quince_icloud::sync::fetch_calendar(&http, &root, params.clone(), &from, &to, &timezone)
            .await
            .map_err(|e| e.to_string())?;
    // Calendar's inbox, as icloud.com reads it beside the window: one small read a pass. Not
    // answered, the inbox stays as last read.
    let inbox = quince_icloud::calendar::CalendarClient::new(&http, &root, params)
        .inbox(&from, &to, &timezone)
        .await
        .ok();
    let summary = {
        // Stored as one transaction, so the screens read beside it (`lock_for_pass`).
        let mut library = data.0.lock_for_pass().await;
        still_owned(&library, account.as_deref())?;
        // Changes still on their way to Apple stay as made here — stored with the pass, as one.
        // In place, as `refresh::store` does, so the worker's other tasks are handed on.
        tokio::task::block_in_place(|| {
            library.atomically(|library| {
                let summary = quince_icloud::sync::apply_calendar(library, fetched)?;
                if let Some(inbox) = &inbox {
                    outbox::store_inbox(library, inbox)?;
                }
                outbox::replay(library, outbox::CALENDAR)?;
                Ok::<_, quince_icloud::Error>(summary)
            })
        })
        .map_err(|e| e.to_string())?
    };
    // Apple answered: whatever waits to be sent goes now.
    outbox::kick();
    Ok(summary)
}

/// What the interface sends to create or change an event.
///
/// The guid is what decides which it is: absent means a new event, present means saving
/// changes to one Apple already has.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EventDraft {
    guid: Option<String>,
    calendar_guid: String,
    title: String,
    location: Option<String>,
    starts_at: i64,
    ends_at: i64,
    all_day: bool,
    timezone: Option<String>,
    notes: Option<String>,
    url: Option<String>,
    /// Set the alerts to exactly these, minutes before the start (`0` at the time); absent,
    /// the event's alerts are left as Apple holds them.
    #[serde(default)]
    alerts: Option<Vec<i64>>,
    /// For one occurrence of a repeating event: which events the change is for.
    #[serde(default)]
    scope: Option<quince_icloud::calendar::Scope>,
    /// Set the repeat to this — `None` for never — when `repeat_changed`; otherwise the event
    /// keeps the repeat Apple holds.
    #[serde(default)]
    repeat: Option<quince_icloud::calendar::EventRepeat>,
    #[serde(default)]
    repeat_changed: bool,
    /// The event as the form opened it, Apple's tag with it: what this save was made from.
    /// Absent (an older window, or a create), the library's copy at save time stands in.
    #[serde(default)]
    base: Option<Event>,
    /// Show As: free (`true`) or busy (`false`); absent, the event keeps what Apple holds.
    #[serde(default)]
    free: Option<bool>,
}

/// Everything an event write needs from the session, with the auth lock released first.
pub(crate) async fn calendar_context(
    auth: &State<'_, Auth>,
) -> Result<(reqwest::Client, String, Vec<(String, String)>), String> {
    let client = auth.client.lock().await;
    let root = client
        .session()
        .service_url("calendar")
        .ok_or("Apple hasn't offered a calendar service for this account.")?;
    Ok((client.http().clone(), root, client.service_params()))
}

/// Create an event, or save changes to one.
///
/// Apple takes the whole event on every write, so an edit sends the event as it should end
/// up rather than a patch. What comes back from Apple is what gets stored.
/// An event's alerts as Apple holds them: minutes before its start, `0` at the time.
#[tauri::command]
pub(crate) async fn event_alerts(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<i64>> {
    let event = data
        .0
        .read(|library| library.event(&guid))
        .await
        .map_err(|e| e.to_string())?;
    let Some(event) = event else {
        return Ok(Vec::new());
    };
    if dav::is_account_event(&event) {
        return Ok(dav::alerts_of(&data, &event).await);
    }
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    quince_icloud::calendar::CalendarClient::new(&http, &root, params)
        .alerts(&event)
        .await
        .map_err(|e| e.to_string())
}

/// An event's guests and their answers, as Apple holds them, the organizer first. Read only.
#[tauri::command]
pub(crate) async fn event_guests(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_icloud::calendar::Guest>> {
    let event = data
        .0
        .read(|library| library.event(&guid))
        .await
        .map_err(|e| e.to_string())?;
    let Some(event) = event else {
        return Ok(Vec::new());
    };
    if dav::is_account_event(&event) {
        return Ok(dav::guests_of(&data, &event).await);
    }
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    let mut guests = quince_icloud::calendar::CalendarClient::new(&http, &root, params)
        .guests(&event)
        .await
        .map_err(|e| e.to_string())?;
    // Answered here and not yet sent: the answer given, not Apple's older one.
    let waiting = data
        .0
        .read(|library| outbox::waiting_answer(library, &guid))
        .await
        .map_err(|e| e.to_string())?;
    if let Some(answer) = waiting {
        for g in guests.iter_mut().filter(|g| g.is_me && !g.is_organizer) {
            g.status = answer.status();
        }
    }
    Ok(guests)
}

/// Calendar's inbox: invitations, updates, cancellations, guests' answers and changes to shared
/// calendars, newest first, as the last pass read them, less what was answered or dismissed here.
#[tauri::command]
pub(crate) async fn calendar_inbox(
    data: State<'_, Data>,
) -> UiResult<Vec<quince_icloud::calendar::InboxItem>> {
    data.0.read(outbox::inbox).await.map_err(|e| e.to_string())
}

/// Answer an invitation — Accept, Maybe or Decline — as Calendar does: shown at once, sent
/// behind (the event saved with this account's answer), and its notifications gone from the
/// inbox with it. One occurrence of a repeating invitation is answered for itself or the series.
#[tauri::command]
pub(crate) async fn event_reply(
    guid: String,
    answer: quince_icloud::calendar::Answer,
    scope: Option<quince_icloud::calendar::Scope>,
    data: State<'_, Data>,
) -> UiResult<()> {
    use quince_icloud::calendar::{is_occurrence, series_of, Scope};
    if is_occurrence(&guid) && scope.is_none() {
        return Err(
            "This is one occurrence of a repeating event. Say whether the answer is for this event alone."
                .into(),
        );
    }
    {
        let mut library = data.0.lock().await;
        let inbox = outbox::inbox(&library).map_err(|e| e.to_string())?;
        // The event as the library holds it, or — beyond the days read — as its invitation
        // describes it, which says where Apple keeps it.
        let event = match library.event(&guid).map_err(|e| e.to_string())? {
            Some(event) => event,
            None => inbox
                .iter()
                .find(|i| i.event_guid == guid)
                .and_then(|i| {
                    Some(Event {
                        guid: guid.clone(),
                        calendar_guid: i.calendar_guid.clone()?,
                        title: i.title.clone(),
                        starts_at: i.starts_at?,
                        ends_at: i.ends_at.or(i.starts_at)?,
                        all_day: i.all_day,
                        timezone: i.timezone.clone(),
                        ..Default::default()
                    })
                })
                .ok_or("That invitation is no longer in your calendar.")?,
        };
        if dav::is_account_event(&event) {
            return Err("Answer this invitation from the calendar it came to.".into());
        }
        let series = series_of(&guid);
        let notes = inbox
            .iter()
            .filter(|i| {
                i.event_guid == guid
                    || (scope == Some(Scope::All) && series_of(&i.event_guid) == series)
            })
            .map(|i| i.guid.clone())
            .collect();
        outbox::record_event_reply(
            &mut library,
            outbox::EventReply {
                event,
                answer,
                scope,
                inbox: notes,
            },
        )
        .map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// Take a notification out of Calendar's inbox (its OK): here at once, at Apple behind.
#[tauri::command]
pub(crate) async fn inbox_dismiss(guid: String, data: State<'_, Data>) -> UiResult<()> {
    {
        let mut library = data.0.lock().await;
        let item = outbox::inbox(&library)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|i| i.guid == guid);
        // Already gone: nothing to take away.
        let Some(item) = item else { return Ok(()) };
        outbox::record_inbox_dismiss(&mut library, &item).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// Whether an event shows as free rather than busy, as Apple holds it (Calendar's Show As).
#[tauri::command]
pub(crate) async fn event_free(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<bool> {
    let (event, waiting) = data
        .0
        .read(|library| Ok((library.event(&guid)?, outbox::waiting_free(library, &guid)?)))
        .await
        .map_err(|e| e.to_string())?;
    let Some(event) = event else { return Ok(false) };
    // Set here and not yet sent: what was set, not Apple's older answer.
    if let Some(free) = waiting {
        return Ok(free);
    }
    if dav::is_account_event(&event) {
        return Ok(dav::free_of(&data, &event).await);
    }
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    quince_icloud::calendar::CalendarClient::new(&http, &root, params)
        .free_of(&event)
        .await
        .map_err(|e| e.to_string())
}

/// The iCloud event `guid` as the library holds it, for a change to its attachments: not one of
/// another account's calendars, and not one day of a repeating event (its files are the
/// series').
async fn attachable_event(data: &Data, guid: &str) -> UiResult<Event> {
    let event = data
        .0
        .read(|library| library.event(guid))
        .await
        .map_err(|e| e.to_string())?
        .ok_or("That event is no longer in your calendar.")?;
    if dav::is_account_event(&event) {
        return Err("Files are attached to events in iCloud calendars.".into());
    }
    Ok(event)
}

/// The files attached to an event, as Apple holds them, less those taken off here and not yet
/// at Apple. Read only. Another account's event has none here.
#[tauri::command]
pub(crate) async fn event_attachments(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_icloud::calendar::Attachment>> {
    let Ok(event) = attachable_event(&data, &guid).await else {
        return Ok(Vec::new());
    };
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    let mut found = quince_icloud::calendar::CalendarClient::new(&http, &root, params)
        .attachments(&event)
        .await
        .map_err(|e| e.to_string())?;
    let gone = data
        .0
        .read(|library| outbox::waiting_detached(library, &guid))
        .await
        .map_err(|e| e.to_string())?;
    found.retain(|a| !gone.contains(&a.id));
    Ok(found)
}

/// Open an event's attachment in the app this computer uses for it, as a note's opens: fetched
/// signed in — Apple's link answers only with the account's id beside it (`?dsid=`, as
/// icloud.com opens it; without, 421) — saved under its own name, and handed over. Opened
/// before, it is handed over from where it was saved: an attachment never changes under its id.
#[tauri::command]
pub(crate) async fn event_attachment_open(
    guid: String,
    id: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    let folder: String = id.chars().filter(char::is_ascii_alphanumeric).collect();
    if folder.is_empty() {
        return Err("That attachment is not one Skykeep knows.".into());
    }
    let dir = state_dir(&app).join("event-files").join(&folder);
    if let Some(path) = saved_attachment(&dir).await {
        return hand_over_attachment(&app, &path).await;
    }
    let event = attachable_event(&data, &guid).await?;
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    let dsid = params
        .iter()
        .find(|(k, _)| k == "dsid")
        .map(|(_, v)| v.clone())
        .ok_or("Sign in again to open this file.")?;
    let found = quince_icloud::calendar::CalendarClient::new(&http, &root, params)
        .attachments(&event)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|a| a.id == id)
        .ok_or("This file is no longer attached to the event.")?;
    let url = found
        .url
        .clone()
        .ok_or("iCloud hasn't finished saving this file yet.")?;
    let url = format!(
        "{url}{}dsid={dsid}",
        if url.contains('?') { '&' } else { '?' }
    );
    let download = match quince_icloud::download::open(&http, &url)
        .await
        .map_err(|e| e.to_string())?
    {
        quince_icloud::download::Opened::Sending(d) => d,
        quince_icloud::download::Opened::Refused(code) => {
            return Err(format!(
                "iCloud didn\u{2019}t send this file (status {code}). Try again in a moment."
            ));
        }
    };
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    // Written beside it and renamed into place, as a note's: a file cut short is never the one
    // a later open finds.
    let partial = dir.join(".partial");
    let _ = tokio::fs::remove_file(&partial).await;
    download
        .save(&partial, |_| {})
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o600))
            .await
            .map_err(|e| e.to_string())?;
    }
    let path = dir.join(attachment_name(Some(&found.name), &folder));
    move_into_place(&partial, &path)
        .await
        .map_err(|e| e.to_string())?;
    saving::mark_from_internet(&path);
    hand_over_attachment(&app, &path).await
}

/// Attach a file chosen in the system's dialog (or dropped) to an event, as icloud.com attaches
/// one: up to 20 MB, up to 20 an event. Sent at once, as a note's file is: it is the file's
/// bytes, read now. Answers the event's attachments as Apple then holds them.
#[tauri::command]
pub(crate) async fn event_attach_file(
    guid: String,
    path: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_icloud::calendar::Attachment>> {
    use quince_icloud::calendar::{is_occurrence, ATTACHMENTS_MOST, ATTACHMENT_MOST_BYTES};
    grants::take_read(&path)?;
    let name = std::path::Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if crate::send::not_sent(&name) {
        return Err(format!(
            "{name} is a system file, so it wasn\u{2019}t attached."
        ));
    }
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("{name} is a folder. Attach the files in it."));
    }
    if meta.len() > ATTACHMENT_MOST_BYTES {
        return Err(format!(
            "{name} is larger than 20 MB, the most iCloud attaches to an event."
        ));
    }
    let event = attachable_event(&data, &guid).await?;
    if is_occurrence(&guid) {
        return Err("Files can\u{2019}t be attached to one day of a repeating event here.".into());
    }
    // A change to it still on its way needs nothing of this: the file goes against the event
    // as Apple holds it now, and the change, sent after, is merged with it.
    let ctag = data
        .0
        .read(|library| {
            Ok(quince_icloud::sync::calendar_ctag(
                library,
                &event.calendar_guid,
            ))
        })
        .await
        .map_err(|e| e.to_string())?;
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    let client = quince_icloud::calendar::CalendarClient::new(&http, &root, params);
    if client
        .attachments(&event)
        .await
        .map_err(|e| e.to_string())?
        .len()
        >= ATTACHMENTS_MOST
    {
        return Err("An event can have at most 20 attachments.".into());
    }
    let bytes = tokio::fs::read(&path).await.map_err(|e| e.to_string())?;
    let kept = client
        .attach(&event, ctag.as_deref(), &name, bytes)
        .await
        .map_err(|e| e.to_string())?;
    {
        let mut library = data.0.lock().await;
        library
            .atomically(|l| {
                quince_icloud::sync::store_events(l, kept.events)?;
                outbox::replay(l, outbox::CALENDAR)?;
                Ok::<_, quince_icloud::Error>(())
            })
            .map_err(|e| e.to_string())?;
    }
    let mut found = client
        .attachments(&event)
        .await
        .map_err(|e| e.to_string())?;
    // One taken off here and not yet at Apple stays off.
    let gone = data
        .0
        .read(|library| outbox::waiting_detached(library, &guid))
        .await
        .map_err(|e| e.to_string())?;
    found.retain(|a| !gone.contains(&a.id));
    Ok(found)
}

/// Take a file off an event: gone here at once, at Apple behind (the outbox).
#[tauri::command]
pub(crate) async fn event_detach(
    guid: String,
    id: String,
    name: String,
    data: State<'_, Data>,
) -> UiResult<()> {
    let event = attachable_event(&data, &guid).await?;
    if quince_icloud::calendar::is_occurrence(&guid) {
        return Err("Files can\u{2019}t be taken off one day of a repeating event here.".into());
    }
    {
        let mut library = data.0.lock().await;
        outbox::record_event_detach(&mut library, &outbox::EventDetach { event, id, name })
            .map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// How an event repeats, as Apple holds it.
#[tauri::command]
pub(crate) async fn event_repeat(
    guid: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<Option<quince_icloud::calendar::EventRepeat>> {
    let event = data
        .0
        .read(|library| library.event(&guid))
        .await
        .map_err(|e| e.to_string())?;
    let Some(event) = event else { return Ok(None) };
    if dav::is_account_event(&event) {
        return Ok(dav::repeat_of(&data, &event).await);
    }
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    quince_icloud::calendar::CalendarClient::new(&http, &root, params)
        .repeat_of(&event)
        .await
        .map_err(|e| e.to_string())
}

/// Create an event, or save changes to one: in the library at once, and sent behind
/// (outbox.rs) — where a change made on another device since is merged, as Calendar settles
/// two edits, one occurrence of a repeating event included. Offline, it waits, across a
/// restart. Answers the event's id, chosen here for a new one.
#[tauri::command]
pub(crate) async fn event_save(draft: EventDraft, data: State<'_, Data>) -> UiResult<String> {
    save_event(&data, draft).await
}

/// [`event_save`]'s work, shared with events asked for from the command line.
async fn save_event(data: &Data, draft: EventDraft) -> UiResult<String> {
    let title = draft.title.trim();
    if title.is_empty() {
        return Err("An event needs a title.".into());
    }
    if draft.ends_at < draft.starts_at {
        return Err("An event can't end before it starts.".into());
    }
    // Apple's guids are uppercase UUIDs; a new event needs one before it can be addressed.
    let was_saved = draft.guid.is_some();
    let guid = draft.guid.unwrap_or_else(|| {
        if quince_core::dav::is_dav(&draft.calendar_guid) {
            dav::new_event_guid(&draft.calendar_guid)
        } else {
            uuid::Uuid::new_v4().to_string().to_uppercase()
        }
    });
    {
        let mut library = data.0.lock().await;
        let existing = library.event(&guid).map_err(|e| e.to_string())?;
        // An event opened as one already saved, and no longer here: deleted on another device
        // since. Saved, it came back as new on every device, without its alerts or guests.
        if was_saved && existing.is_none() && !quince_icloud::calendar::is_occurrence(&guid) {
            return Err("This event was deleted on another device, so it wasn’t saved.".into());
        }
        // Made from the event as the form showed it, not as the library holds it now: a pass
        // that landed while the form was open brought another device's change, and a base
        // taken now would make this save overwrite it.
        let opened = draft.base.filter(|_| was_saved);
        let base = outbox::save_base(&guid, opened, existing.clone());
        let event = Event {
            guid: guid.clone(),
            calendar_guid: draft.calendar_guid,
            title: title.to_string(),
            location: draft.location.filter(|s| !s.trim().is_empty()),
            starts_at: draft.starts_at,
            ends_at: draft.ends_at,
            all_day: draft.all_day,
            timezone: draft.timezone,
            url: draft.url.filter(|s| !s.trim().is_empty()),
            notes: draft.notes.filter(|s| !s.trim().is_empty()),
            etag: base.as_ref().and_then(|e| e.etag.clone()),
        };
        outbox::record_event_save(
            &mut library,
            outbox::EventSave {
                event,
                create: existing.is_none() && !was_saved,
                base,
                alerts: draft.alerts,
                repeat_changed: draft.repeat_changed,
                repeat: draft.repeat,
                scope: draft.scope,
                free: draft.free,
                alone: false,
            },
        )
        .map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(guid)
}

/// Delete an event — for one of a repeating series, with its scope said. Gone here at once
/// (the whole series, or this day and those after, as asked), deleted at Apple behind.
#[tauri::command]
pub(crate) async fn event_delete(
    guid: String,
    scope: Option<quince_icloud::calendar::Scope>,
    data: State<'_, Data>,
) -> UiResult<()> {
    if quince_icloud::calendar::is_occurrence(&guid) && scope.is_none() {
        return Err(
            "This is one occurrence of a repeating event. Say whether to delete this event alone."
                .into(),
        );
    }
    {
        let mut library = data.0.lock().await;
        let event = library
            .event(&guid)
            .map_err(|e| e.to_string())?
            .ok_or("That event is no longer in the local library.")?;
        outbox::record_event_delete(&mut library, &event, scope).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// Events overlapping `[from, to]`, as unix seconds. Read straight from the library.
#[tauri::command]
pub(crate) async fn calendar_events(
    from: i64,
    to: i64,
    data: State<'_, Data>,
    occasions: State<'_, Occasions>,
    feeds_state: State<'_, Feeds>,
) -> UiResult<Vec<Event>> {
    let (mut events, people) = data
        .0
        .read(|library| {
            Ok((
                library.events_between(from, to)?,
                // Only who has a birthday, and their names: every card built whole was most of
                // the cost of reading a month.
                library.contacts_with_birthdays()?,
            ))
        })
        .await
        .map_err(|e| e.to_string())?;
    // Birthdays and holidays, as a phone draws them: neither is an iCloud calendar.
    events.extend(quince_icloud::occasions::birthdays(&people, from, to));
    events.extend(quince_icloud::occasions::holidays(
        &occasions.feed.lock().await.1,
        from,
        to,
    ));
    events.extend(subscribed_events(&feeds_state, from, to).await);
    events.sort_by(|a, b| {
        a.starts_at
            .cmp(&b.starts_at)
            .then_with(|| a.title.cmp(&b.title))
    });
    Ok(events)
}

/// Events holding every word of `query`, soonest first — and birthdays and holidays in the
/// year either side of now, which are found the same way.
#[tauri::command]
pub(crate) async fn calendar_search(
    query: String,
    data: State<'_, Data>,
    occasions: State<'_, Occasions>,
    feeds_state: State<'_, Feeds>,
) -> UiResult<Vec<Event>> {
    let words = quince_core::fold::words(&query);
    // A read beside any sync pass, as every pure read is (see `auth_status`).
    let (mut found, people) = data
        .0
        .read(|library| {
            Ok((
                library.search_events(&query)?,
                library.contacts_with_birthdays()?,
            ))
        })
        .await
        .map_err(|e| e.to_string())?;
    if !words.is_empty() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        let (from, to) = (now - 366 * 86_400, now + 366 * 86_400);
        let feed = occasions.feed.lock().await;
        let subscribed = subscribed_events(&feeds_state, from, to).await;
        let extra = quince_icloud::occasions::birthdays(&people, from, to)
            .into_iter()
            .chain(quince_icloud::occasions::holidays(&feed.1, from, to))
            .chain(subscribed)
            .filter(|e| quince_core::fold::holds_all(&quince_core::fold::fold(&e.title), &words));
        found.extend(extra);
        found.sort_by_key(|e| e.starts_at);
    }
    Ok(found)
}

/// The holiday feed for this machine's region, and its name, kept beside the library.
pub(crate) struct Occasions {
    pub(crate) feed: Mutex<(Option<String>, Vec<quince_icloud::occasions::Holiday>)>,
}

/// How long a copy of the holiday feed is used before asking Apple for a fresh one.
const HOLIDAYS_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Keep the holiday feed: read the copy on disk at once, and fetch a fresh one when that copy
/// is a week old or missing — then once a day after, in case it ages while Quince runs.
pub(crate) fn spawn_holidays(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let path = state_dir(&app).join("holidays.ics");
        if let Ok(text) = std::fs::read_to_string(&path) {
            *app.state::<Occasions>().feed.lock().await =
                quince_icloud::occasions::parse_feed(&text);
        }
        let Ok(http) = quince_auth::apple_only().build() else {
            return;
        };
        loop {
            let stale = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .map_or(true, |t| {
                    t.elapsed().map_or(true, |age| age > HOLIDAYS_KEPT)
                });
            if stale {
                if let Some((region, lang)) = quince_icloud::occasions::this_machines_feed() {
                    if let Ok(text) =
                        quince_icloud::occasions::fetch_feed(&http, &region, &lang).await
                    {
                        std::fs::write(&path, &text).ok();
                        *app.state::<Occasions>().feed.lock().await =
                            quince_icloud::occasions::parse_feed(&text);
                        // Holidays are the calendar's; no other screen reads them.
                        app.emit(
                            SYNCED,
                            refresh::status_changed(&app.state::<Data>().0, &["calendar"]).await,
                        )
                        .ok();
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(24 * 60 * 60)).await;
        }
    });
}

/// After a calendar was made, changed or removed: Apple's own list of calendars, kept here,
/// so the sidebar shows what iCloud now holds rather than what was asked for.
async fn calendars_from_apple(
    client: &quince_icloud::calendar::CalendarClient<'_>,
    data: &Data,
) -> UiResult<()> {
    let today = jiff::Zoned::now().date().to_string();
    let snap = client
        .startup(&today, &today, "UTC")
        .await
        .map_err(|e| e.to_string())?;
    if snap.calendars.is_empty() {
        // An empty answer is never taken as "every calendar is gone".
        return Ok(());
    }
    data.0
        .lock()
        .await
        .put_calendars(&snap.calendars)
        .map_err(|e| e.to_string())
}

/// New Calendar, as on icloud.com: Apple's next unused colour, a name no other calendar has.
#[tauri::command]
pub(crate) async fn calendar_create(
    title: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<String> {
    let _one = CALENDAR_PASS.lock().await;
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    let client = quince_icloud::calendar::CalendarClient::new(&http, &root, params);
    let existing = data.0.lock().await.calendars().map_err(|e| e.to_string())?;
    let guid = client
        .create_calendar(&title, &existing)
        .await
        .map_err(|e| e.to_string())?;
    calendars_from_apple(&client, &data).await?;
    Ok(guid)
}

/// Rename or recolour a calendar.
#[tauri::command]
pub(crate) async fn calendar_update(
    guid: String,
    title: Option<String>,
    colour: Option<String>,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    if quince_core::dav::is_dav(&guid) {
        return dav::update_calendar(&app, &data, &guid, title.as_deref(), colour.as_deref()).await;
    }
    let _one = CALENDAR_PASS.lock().await;
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    let client = quince_icloud::calendar::CalendarClient::new(&http, &root, params);
    let existing = data.0.lock().await.calendars().map_err(|e| e.to_string())?;
    client
        .update_calendar(&guid, title.as_deref(), colour.as_deref(), &existing)
        .await
        .map_err(|e| e.to_string())?;
    calendars_from_apple(&client, &data).await
}

/// The calendar new events go in, chosen as in Calendar's Settings › General: set at Apple,
/// read back, and every window told — a new event anywhere goes in it from now on. Calendars
/// of other accounts have no default at Apple to set.
#[tauri::command]
pub(crate) async fn calendar_set_default(
    guid: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    if quince_core::dav::is_dav(&guid) {
        return Err("Only an iCloud calendar can be the default.".into());
    }
    {
        let _one = CALENDAR_PASS.lock().await;
        quince_sync::switch::ensure_on(&data.0, "calendar").await?;
        let (http, root, params) = calendar_context(&auth).await?;
        let client = quince_icloud::calendar::CalendarClient::new(&http, &root, params);
        client
            .set_default_calendar(&guid)
            .await
            .map_err(|e| e.to_string())?;
        calendars_from_apple(&client, &data).await?;
    }
    app.emit(
        SYNCED,
        refresh::status_changed(&data.0, &["calendar"]).await,
    )
    .ok();
    Ok(())
}

/// Delete a calendar and its events, once the person has confirmed it in the window.
#[tauri::command]
pub(crate) async fn calendar_delete(
    guid: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    if quince_core::dav::is_dav(&guid) {
        return dav::delete_calendar(&app, &data, &guid).await;
    }
    let _one = CALENDAR_PASS.lock().await;
    quince_sync::switch::ensure_on(&data.0, "calendar").await?;
    let (http, root, params) = calendar_context(&auth).await?;
    let client = quince_icloud::calendar::CalendarClient::new(&http, &root, params);
    let calendar = data
        .0
        .lock()
        .await
        .calendars()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|c| c.guid == guid)
        .ok_or("That calendar is no longer here.")?;
    client
        .delete_calendar(&calendar)
        .await
        .map_err(|e| e.to_string())?;
    calendars_from_apple(&client, &data).await
}

#[tauri::command]
pub(crate) async fn calendar_list(
    data: State<'_, Data>,
    occasions: State<'_, Occasions>,
    feeds_state: State<'_, Feeds>,
) -> UiResult<Vec<Calendar>> {
    // The library is let go before the holiday feed and subscriptions are waited for: held
    // across them, every other screen's read queued behind those locks too.
    let (mut calendars, any_birthdays) = data
        .0
        .read(|library| Ok((library.calendars()?, library.any_birthday()?)))
        .await
        .map_err(|e| e.to_string())?;
    let holidays = {
        let feed = occasions.feed.lock().await;
        (!feed.1.is_empty()).then(|| feed.0.clone().unwrap_or_else(|| "Holidays".into()))
    };
    calendars.extend(quince_icloud::occasions::calendars(
        holidays.as_deref(),
        any_birthdays,
    ));
    calendars.extend(
        feeds_state
            .subs
            .lock()
            .await
            .iter()
            .zip(0..)
            .map(|((s, _), i)| s.calendar(i)),
    );
    Ok(calendars)
}

/// The calendar an event asked for goes in: the one named, which must take writes; else the one
/// Apple marks as the default; else the first that takes writes, as Calendar's new event does.
fn calendar_for(
    calendars: &[quince_core::calendar::Calendar],
    asked: Option<&str>,
) -> UiResult<String> {
    let writable = || calendars.iter().filter(|c| c.writable);
    match asked {
        Some(id) if writable().any(|c| c.guid == id) => Ok(id.to_string()),
        Some(id) => Err(format!("No calendar you can add to has the id {id}.")),
        None => writable()
            .find(|c| c.is_default)
            .or_else(|| writable().next())
            .map(|c| c.guid.clone())
            .ok_or_else(|| {
                "An event has to go in a calendar, and this account has none you can add to.".into()
            }),
    }
}

/// An asked-for event's start and end. Timed: as given, an hour long when no end is given.
/// All day: from the midnight that starts the start's day to the midnight after the last day,
/// in `zone` — the shape Calendar's form saves; an end exactly at a midnight ends the day before,
/// so the app's own exclusive end means the same here.
fn event_span(new: &apps::NewEvent, zone: &jiff::tz::TimeZone) -> UiResult<(i64, i64)> {
    if !new.all_day {
        return Ok((new.starts_at, new.ends_at.unwrap_or(new.starts_at + 3600)));
    }
    let day = |t: i64| -> UiResult<jiff::civil::Date> {
        Ok(jiff::Timestamp::from_second(t)
            .map_err(|e| e.to_string())?
            .to_zoned(zone.clone())
            .date())
    };
    let first = day(new.starts_at)?;
    let last = day(new
        .ends_at
        .map_or(new.starts_at, |e| (e - 1).max(new.starts_at)))?;
    let midnight = |d: jiff::civil::Date| -> UiResult<i64> {
        Ok(d.to_zoned(zone.clone())
            .map_err(|e| e.to_string())?
            .timestamp()
            .as_second())
    };
    let after = last.tomorrow().map_err(|e| e.to_string())?;
    Ok((midnight(first)?, midnight(after)?))
}

/// An event another program asked for (`--create-event`): into the calendar named or the
/// account's default, in this computer's time zone, made by Calendar's own save path and shown
/// at once in a Calendar window that is open.
pub async fn create_event_asked(app: &tauri::AppHandle, new: &apps::NewEvent) -> UiResult<String> {
    let data = app.state::<Data>();
    let calendar_guid = {
        let library = data.0.lock().await;
        let calendars = library.calendars().map_err(|e| e.to_string())?;
        calendar_for(&calendars, new.calendar.as_deref())?
    };
    let zone = jiff::tz::TimeZone::system();
    let (starts_at, ends_at) = event_span(new, &zone)?;
    let draft = EventDraft {
        guid: None,
        calendar_guid,
        title: new.title.clone(),
        location: None,
        starts_at,
        ends_at,
        all_day: new.all_day,
        timezone: Some(zone.iana_name().unwrap_or("UTC").to_string()),
        notes: None,
        url: None,
        alerts: None,
        scope: None,
        repeat: None,
        repeat_changed: false,
        base: None,
        free: None,
    };
    let made = save_event(&data, draft).await?;
    let report = refresh::status_changed(&data.0, &["calendar"]).await;
    app.emit(SYNCED, &report).ok();
    Ok(made)
}

#[cfg(test)]
mod tests {

    /// An event asked for goes in the calendar named, if it takes writes; else Apple's default;
    /// else the first that takes writes. Never a feed or a read-only shared calendar.
    #[test]
    fn an_event_asked_for_goes_in_the_right_calendar() {
        use quince_core::calendar::Calendar;
        let cal = |guid: &str, writable: bool, is_default: bool| Calendar {
            guid: guid.into(),
            title: guid.into(),
            colour: None,
            ctag: None,
            sort_order: 0,
            enabled: true,
            writable,
            is_default,
        };
        let cals = [
            cal("feed", false, false),
            cal("a", true, false),
            cal("home", true, true),
        ];
        assert_eq!(super::calendar_for(&cals, None).unwrap(), "home");
        assert_eq!(super::calendar_for(&cals, Some("a")).unwrap(), "a");
        assert!(super::calendar_for(&cals, Some("feed")).is_err());
        assert!(super::calendar_for(&cals, Some("gone")).is_err());
        assert_eq!(super::calendar_for(&cals[..2], None).unwrap(), "a");
        assert!(super::calendar_for(&cals[..1], None).is_err());
    }

    /// Timed: an hour by default. All day: whole local days, midnight to midnight, the end
    /// read as Calendar's own exclusive end; checked in a zone ahead of UTC.
    #[test]
    fn an_asked_for_event_spans_what_calendar_would_save() {
        let zone = jiff::tz::TimeZone::fixed(jiff::tz::offset(5));
        let at = |s: &str| -> i64 { s.parse::<jiff::Timestamp>().unwrap().as_second() };
        let new = |start: &str, end: Option<&str>, all_day: bool| crate::apps::NewEvent {
            title: "x".into(),
            starts_at: at(start),
            ends_at: end.map(at),
            calendar: None,
            all_day,
        };
        let span = |n| super::event_span(&n, &zone).unwrap();
        // 10:00 local = 05:00Z.
        assert_eq!(
            span(new("2026-11-20T05:00:00Z", None, false)),
            (at("2026-11-20T05:00:00Z"), at("2026-11-20T06:00:00Z"))
        );
        // 02:00 local on the 21st (21:00Z on the 20th): the 21st, local midnight to midnight.
        let day21 = (at("2026-11-20T19:00:00Z"), at("2026-11-21T19:00:00Z"));
        assert_eq!(span(new("2026-11-20T21:00:00Z", None, true)), day21);
        // An end at the next local midnight is the app's exclusive end: still one day.
        assert_eq!(
            span(new(
                "2026-11-20T21:00:00Z",
                Some("2026-11-21T19:00:00Z"),
                true
            )),
            day21
        );
        // An end inside the 22nd: two days.
        assert_eq!(
            span(new(
                "2026-11-20T21:00:00Z",
                Some("2026-11-22T03:00:00Z"),
                true
            )),
            (day21.0, at("2026-11-22T19:00:00Z"))
        );
    }
}
