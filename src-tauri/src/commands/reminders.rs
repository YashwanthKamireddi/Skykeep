//! Reminders commands: lists, reminders, and their pictures.

use crate::accounts::owned_by;
use crate::commands::search::read_for_search;
use crate::scheme::percent_decode;
use crate::state::{
    cloudkit_context, settle, state_dir, Auth, Data, UiResult, REMINDERS_PASS, SYNCED,
};
use crate::{alerts, apps, asked_as, dav, media_file_id, outbox, refresh};
use quince_core::reminders::{Reminder, ReminderList, SmartList};
use quince_core::Library;
use tauri::{Emitter, Manager, State};

/// The HTTP client, CloudKit root and query parameters, with the auth lock released before
/// any network work so a slow sync cannot block the heartbeat or a sign-out.
/// Re-read reminders after a write, so what is on screen is what Apple stored.
///
/// A delta from the stored sync token: a list change moves records other than the one written,
/// and the walk since the token brings those back too, with each changed list's sections. A
/// whole-zone pass here walked years of completed reminders and every list's membership file
/// after each tag, link, reorder or repeat, and the reminder's next edit queued behind it. A
/// token Apple refused starts the walk over from the beginning on its own.
pub(crate) async fn resync_reminders(
    http: &reqwest::Client,
    root: &str,
    params: Vec<(String, String)>,
    data: &State<'_, Data>,
) -> Result<(), String> {
    refresh_reminders(http, root, params, data, false).await
}

pub(crate) async fn refresh_reminders(
    http: &reqwest::Client,
    root: &str,
    params: Vec<(String, String)>,
    data: &State<'_, Data>,
    whole: bool,
) -> Result<(), String> {
    let _one = REMINDERS_PASS.lock().await;
    let since = if whole {
        None
    } else {
        data.0
            .lock()
            .await
            .sync_token("reminders")
            .map_err(|e| e.to_string())?
    };
    let asked_for = asked_as(&params);
    let fetched = quince_icloud::reminders::fetch_cloudkit(http, root, params, since.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    {
        // Stored as one transaction, so the screens read beside it (`lock_for_pass`).
        let mut library = data.0.lock_for_pass().await;
        owned_by(&library, asked_for.as_deref())?;
        // Changes still on their way to Apple stay as made here — stored with the pass, as one.
        // In place, as `refresh::store` does: a whole list's records and alarms are disk and
        // CPU work that would otherwise hold up every task queued on this worker.
        tokio::task::block_in_place(|| {
            library.atomically(|library| {
                quince_icloud::reminders::apply_cloudkit(library, fetched)?;
                quince_sync::reminders::replay(library)?;
                Ok::<_, quince_icloud::Error>(())
            })
        })
        .map_err(|e| e.to_string())?;
    }
    alerts::changed();
    Ok(())
}

/// The reminder picture a `quince://` request asks for: `rimg/<UUID>`, the `Attachment/`
/// record it stands for.
pub(crate) fn reminder_image_part(path: &str) -> Option<String> {
    let path = percent_decode(path.trim_start_matches('/'));
    let id = path.strip_prefix("rimg/")?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
        .then(|| format!("Attachment/{id}"))
}

/// A reminder's picture as the window can draw it: from disk when fetched before, from Apple
/// when not, and a HEIC (what an iPhone takes) made a JPEG once — the engine draws no HEIC.
pub(crate) async fn reminder_image_shown(
    app: &tauri::AppHandle,
    attachment: &str,
) -> Result<Vec<u8>, String> {
    let dir = state_dir(app).join("reminder-media");
    let safe = media_file_id(attachment);
    let shown = dir.join(format!("{safe}-shown"));
    if let Ok(bytes) = tokio::fs::read(&shown).await {
        return Ok(bytes);
    }
    quince_sync::switch::ensure_on(&app.state::<Data>().0, "reminders").await?;
    let (http, root, params) = {
        let auth = app.state::<Auth>();
        let client = auth.client.lock().await;
        let root = client
            .session()
            .service_url("ckdatabasews")
            .ok_or("no CloudKit")?;
        (client.http().clone(), root, client.service_params())
    };
    let bytes = quince_icloud::reminders::more::attachment_file(&http, &root, params, attachment)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("no such picture")?;
    let bytes = if quince_media::is_heif(&bytes) {
        crate::cpu::run(move || quince_media::heic_to_jpeg(&bytes))
            .await
            .map_err(|e| e.to_string())??
    } else {
        bytes
    };
    tokio::fs::create_dir_all(&dir).await.ok();
    let part = shown.with_extension("part");
    if tokio::fs::write(&part, &bytes).await.is_ok() {
        let _ = tokio::fs::rename(&part, &shown).await;
    }
    Ok(bytes)
}

/// What every entry in the Reminders sidebar is holding.
#[tauri::command]
pub(crate) async fn reminder_counts(
    until: i64,
    data: State<'_, Data>,
) -> UiResult<quince_core::reminders::ReminderCounts> {
    data.0
        .read(|library| library.reminder_counts(until))
        .await
        .map_err(|e| e.to_string())
}

/// Reminders still to do holding every word of `query`, across every enabled list.
#[tauri::command]
pub(crate) async fn reminders_search(
    query: String,
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<Vec<Reminder>> {
    // On the search reader, so a sync pass holding the library does not hold the list up.
    let (dir, q) = (state_dir(&app), query.clone());
    let read = tauri::async_runtime::spawn_blocking(move || {
        read_for_search(&dir, |l| l.search_reminders(&q))
    })
    .await
    .map_err(|e| e.to_string())?;
    match read {
        Some(found) => found,
        None => data
            .0
            .lock()
            .await
            .search_reminders(&query)
            .map_err(|e| e.to_string()),
    }
}

/// The headings inside one reminders list, in the order they were made.
#[tauri::command]
pub(crate) async fn reminder_sections(
    list_guid: String,
    data: State<'_, Data>,
) -> UiResult<Vec<quince_core::reminders::ReminderSection>> {
    data.0
        .read(|library| library.reminder_sections(&list_guid))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn reminder_lists(data: State<'_, Data>) -> UiResult<Vec<ReminderList>> {
    data.0
        .read(Library::reminder_lists)
        .await
        .map_err(|e| e.to_string())
}

/// The folders lists are filed under.
#[tauri::command]
pub(crate) async fn reminder_groups(
    data: State<'_, Data>,
) -> UiResult<Vec<quince_core::reminders::ReminderGroup>> {
    data.0
        .read(Library::reminder_groups)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn reminders_in(
    list_guid: String,
    include_done: bool,
    data: State<'_, Data>,
) -> UiResult<Vec<Reminder>> {
    data.0
        .read(|library| library.reminders_in(&list_guid, include_done))
        .await
        .map_err(|e| e.to_string())
}

/// Tick a reminder off, or put it back.
///
/// Writes to Apple first and only then refreshes locally, so the interface never shows a
/// state Apple has not accepted.
#[tauri::command]
pub(crate) async fn reminder_set_done(
    guid: String,
    list_guid: String,
    done: bool,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    set_done(&auth, &data, &guid, &list_guid, done).await
}

/// What only iCloud's lists keep: tags, links, early alerts, sections, a hand order, a repeat
/// set by rule, a list's icon. A list of another account (dav_tasks.rs) holds tasks, and its
/// server keeps none of these; the window offers none of them there.
pub(crate) fn icloud_only(guid: &str) -> UiResult<()> {
    if quince_core::dav::is_dav(guid) {
        Err("This list’s server doesn’t keep that.".into())
    } else {
        Ok(())
    }
}

/// What the window is told when a reminder it acted on is not in the library at all: deleted
/// on another device and synced away, or still a stand-in for one being added. Not a sentence
/// for a person — the window answers it by quietly reading the list again (RemindersView).
pub const REMINDER_GONE: &str = "reminder-gone";

/// The stored reminder a write is made against, found by its id alone.
///
/// The window also sends the list it saw the reminder in, and that used to be required to
/// match. It goes stale without anything being wrong: moved to another list on the phone and
/// synced in, or moved here with a tick queued behind the move, the reminder was still there
/// and still the one meant — and the write was refused with a red "no longer in the local
/// library" over a list that plainly showed it. A record id belongs to one reminder whatever
/// list holds it, and the write goes to the list the record is in now.
fn reminder_to_write(
    library: &Library,
    guid: &str,
) -> Result<quince_core::reminders::Reminder, String> {
    library
        .reminder(guid)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| REMINDER_GONE.to_string())
}

#[cfg(test)]
mod reminder_write_tests {
    use super::*;
    use quince_core::reminders::{Reminder, ReminderList};

    fn library() -> Library {
        let mut lib = Library::in_memory().unwrap();
        let list = |g: &str| ReminderList {
            guid: g.into(),
            title: g.into(),
            enabled: true,
            ..Default::default()
        };
        lib.put_reminder_lists(&[list("A"), list("B")]).unwrap();
        lib.put_reminders(&[Reminder {
            guid: "r".into(),
            list_guid: "A".into(),
            title: "r".into(),
            ..Default::default()
        }])
        .unwrap();
        lib
    }

    #[test]
    fn a_reminder_is_found_by_its_id_whatever_list_holds_it() {
        let mut lib = library();
        assert_eq!(reminder_to_write(&lib, "r").unwrap().list_guid, "A");
        // Moved on the phone and synced in while the window still showed it under A.
        lib.put_reminders(&[Reminder {
            guid: "r".into(),
            list_guid: "B".into(),
            title: "r".into(),
            ..Default::default()
        }])
        .unwrap();
        let found = reminder_to_write(&lib, "r").unwrap();
        assert_eq!(
            found.list_guid, "B",
            "the write goes where the record is now"
        );
    }

    #[test]
    fn one_truly_gone_is_reported_for_a_quiet_reread_not_as_a_sentence() {
        let mut lib = library();
        lib.forget_reminders(&["r".into()], &[]).unwrap();
        assert_eq!(reminder_to_write(&lib, "r").unwrap_err(), REMINDER_GONE);
        // A stand-in for a reminder still being added is not in the library either.
        assert_eq!(
            reminder_to_write(&lib, "pending:1").unwrap_err(),
            REMINDER_GONE
        );
    }
}

/// Tick a reminder off or put it back — from the window, or from an alert's button.
///
/// In the library at once and queued for Apple (see outbox.rs): the window never waits on the
/// network. A repeating one ticked moves on to its next date here at once; Apple, sent the
/// tick behind, keeps the day's history and moves its own copy on — once.
pub(crate) async fn set_done(
    _auth: &State<'_, Auth>,
    data: &State<'_, Data>,
    guid: &str,
    // Where the caller saw it; the record says where it is now (reminder_to_write).
    _list_guid: &str,
    done: bool,
) -> UiResult<()> {
    {
        // Shown and queued together (quince_sync::reminders::record_reminder_tick): a repeating
        // one moves on to its next date, or completes on the last of its series.
        let mut library = data.0.lock().await;
        let reminder = reminder_to_write(&library, guid)?;
        outbox::record_reminder_tick(
            &mut library,
            &reminder,
            done,
            jiff::Timestamp::now().as_second(),
        )
        .map_err(|e| e.to_string())?;
    }
    outbox::kick();
    alerts::changed();
    Ok(())
}

/// Set or clear how often a reminder comes back.
///
/// Kept apart from the ordinary edit because a repeat is not a field: it is its own record
/// that has to be written, linked and retired in the right order.
#[tauri::command]
pub(crate) async fn reminder_set_repeat(
    guid: String,
    // The list the window saw it in: a hint that can be stale, never checked (reminder_to_write).
    #[allow(unused_variables)] list_guid: String,
    repeat: Option<quince_icloud::reminders::Repeat>,
    // End Repeat On Date, in seconds; absent repeats for ever.
    end_at: Option<i64>,
    // A weekly repeat's weekdays, 1 Sunday … 7 Saturday; absent falls on the due date's day.
    days_of_week: Option<Vec<i64>>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    icloud_only(&guid)?;
    quince_sync::switch::ensure_on(&data.0, "reminders").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;

    let reminder = {
        let library = data.0.lock().await;
        reminder_to_write(&library, &guid)?
    };

    quince_icloud::reminders::set_repeat_until_cloudkit(
        &http,
        &root,
        params.clone(),
        &reminder,
        repeat,
        end_at,
        days_of_week.as_deref().unwrap_or(&[]),
    )
    .await
    .map_err(|e| e.to_string())?;
    settle(resync_reminders(&http, &root, params, &data).await)
}

/// Dated reminders inside a window, for the calendar grid.
#[tauri::command]
pub(crate) async fn reminders_due_between(
    from: i64,
    to: i64,
    data: State<'_, Data>,
) -> UiResult<Vec<Reminder>> {
    data.0
        .read(|library| library.reminders_due_between(from, to))
        .await
        .map_err(|e| e.to_string())
}

/// Add a reminder to a list.
///
/// Writes to Apple first, then refreshes locally, so nothing appears on screen that Apple
/// has not accepted.
#[tauri::command]
pub(crate) async fn reminder_create(
    list_guid: String,
    title: String,
    // What the view it was typed into implies, as on the phone: added in Today it is due
    // today, in Flagged it is flagged. Without it the new reminder belonged to neither, and
    // vanished from the view it was typed into the moment it was made.
    due_at: Option<i64>,
    all_day: Option<bool>,
    flagged: Option<bool>,
    data: State<'_, Data>,
) -> UiResult<String> {
    // Said now, not when the queue reaches Apple: nothing to send would be refused there.
    if title.trim().is_empty() {
        return Err("A reminder needs a title.".into());
    }
    if list_guid.trim().is_empty() {
        return Err("A reminder has to go in a list, and this account has none yet.".into());
    }
    create_reminder(
        &data,
        outbox::Create {
            list_guid,
            title,
            due_at,
            all_day,
            flagged,
            notes: None,
            priority: None,
        },
    )
    .await
}

/// A reminder made: in the library at once under a name chosen here, and queued for Apple
/// (outbox.rs) — made offline, it is there now and reaches Apple when Apple can be reached,
/// once. The list it went into is kept as the one last added to, where a reminder asked for
/// with no list goes (`create_reminder_asked`). Reminders' own form and the command line both
/// come here, so one made either way is the same.
async fn create_reminder(data: &Data, new: outbox::Create) -> UiResult<String> {
    let guid = {
        let mut library = data.0.lock().await;
        let list = new.list_guid.clone();
        let guid = outbox::record_reminder_create(&mut library, &new).map_err(|e| e.to_string())?;
        // Remembered, not required: a failure here leaves the reminder made.
        let _ = library.set_state(LAST_REMINDER_LIST, &list);
        guid
    };
    outbox::kick();
    alerts::changed();
    Ok(guid)
}

/// Where a reminder asked for goes: the list `asked` for, which must be one in use; else the
/// one `last` added to, if still in use; else the first in use, in the account's own order.
fn list_for(
    lists: &[quince_core::reminders::ReminderList],
    asked: Option<&str>,
    last: Option<&str>,
) -> UiResult<String> {
    let in_use = |guid: &str| lists.iter().any(|l| l.enabled && l.guid == guid);
    match asked {
        Some(id) if in_use(id) => Ok(id.to_string()),
        Some(id) => Err(format!("No list in use has the id {id}.")),
        None => last
            .filter(|g| in_use(g))
            .map(ToString::to_string)
            .or_else(|| lists.iter().find(|l| l.enabled).map(|l| l.guid.clone()))
            .ok_or_else(|| "A reminder has to go in a list, and this account has none yet.".into()),
    }
}

/// The list a reminder was last added to, as Skykeep's own state.
const LAST_REMINDER_LIST: &str = quince_sync::reminders::LAST_LIST;

/// A reminder another program asked for (`--create-reminder`, #49): into the list named, which
/// must be one of the account's lists in use; else the list last added to; else the first in
/// use, as the quick capture chooses. Checked as the form checks it, then made by the same path.
pub async fn create_reminder_asked(
    app: &tauri::AppHandle,
    new: &apps::NewReminder,
) -> UiResult<String> {
    let data = app.state::<Data>();
    let list_guid = {
        let library = data.0.lock().await;
        let lists = library.reminder_lists().map_err(|e| e.to_string())?;
        let last = library.state(LAST_REMINDER_LIST).ok().flatten();
        list_for(&lists, new.list.as_deref(), last.as_deref())?
    };
    if new.title.trim().is_empty() {
        return Err("A reminder needs a title.".into());
    }
    let made = create_reminder(
        &data,
        outbox::Create {
            list_guid,
            title: new.title.clone(),
            due_at: new.due_at,
            all_day: new.due_at.map(|_| new.all_day),
            flagged: Some(new.flagged),
            notes: None,
            priority: None,
        },
    )
    .await?;
    // Reminders' window, if open, shows it at once.
    let report = refresh::status_changed(&data.0, &["reminders"]).await;
    app.emit(SYNCED, &report).ok();
    Ok(made)
}

/// Edit a reminder another program asked to change (`--edit-reminder`), through the same outbox
/// path Reminders uses. A move validates that the destination list is in use and on the same
/// account.
pub async fn edit_reminder_asked(
    app: &tauri::AppHandle,
    edit: &apps::EditReminder,
) -> UiResult<()> {
    if edit.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err("A reminder needs a title.".into());
    }
    let data = app.state::<Data>();
    {
        let mut library = data.0.lock().await;
        let reminder = reminder_to_write(&library, &edit.id)?;
        if let Some(to) = edit.list.as_deref() {
            let lists = library.reminder_lists().map_err(|e| e.to_string())?;
            if !lists.iter().any(|l| l.enabled && l.guid == to) {
                return Err(format!("No list in use has the id {to}."));
            }
            let account = |list: &str| quince_core::dav::account_of(list).map(str::to_string);
            if account(to) != account(&reminder.list_guid) {
                return Err("A reminder can only move to another list of the same account.".into());
            }
        }
        let patch = quince_icloud::reminders::ReminderEdit {
            title: edit.title.clone(),
            notes: edit.notes.clone(),
            due_at: edit.due_at,
            all_day: edit.all_day,
            flagged: edit.flagged,
            completed: None,
            priority: edit.priority,
            list_guid: edit.list.clone(),
            parent_guid: None,
        };
        outbox::record_reminder_edit(&mut library, &reminder, &patch).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    alerts::changed();
    let report = refresh::status_changed(&data.0, &["reminders"]).await;
    app.emit(SYNCED, &report).ok();
    Ok(())
}

/// Delete a reminder another program asked to remove (`--delete-reminder`), through the same
/// outbox path Reminders uses.
pub async fn delete_reminder_asked(app: &tauri::AppHandle, id: &str) -> UiResult<()> {
    let data = app.state::<Data>();
    {
        let mut library = data.0.lock().await;
        let reminder = reminder_to_write(&library, id)?;
        outbox::record_reminder_delete_kept(&mut library, &reminder).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    alerts::changed();
    let report = refresh::status_changed(&data.0, &["reminders"]).await;
    app.emit(SYNCED, &report).ok();
    Ok(())
}

#[tauri::command]
pub(crate) async fn reminder_delete(
    guid: String,
    // The list the window saw it in: a hint that can be stale, never checked (reminder_to_write).
    #[allow(unused_variables)] list_guid: String,
    data: State<'_, Data>,
) -> UiResult<()> {
    // Gone from the library at once, its subtasks with it, as on the phone; queued for Apple.
    let gone = {
        let mut library = data.0.lock().await;
        let reminder = reminder_to_write(&library, &guid)?;
        outbox::record_reminder_delete_kept(&mut library, &reminder).map_err(|e| e.to_string())?
    };
    // Kept for Undo, as it was, while this window is open: the last few deletes only.
    {
        let mut kept = DELETED_REMINDERS.lock().unwrap_or_else(|e| e.into_inner());
        kept.retain(|d| d.reminder.guid != guid);
        kept.push(gone);
        let over = kept.len().saturating_sub(DELETES_KEPT);
        kept.drain(..over);
    }
    outbox::kick();
    alerts::changed();
    Ok(())
}

/// How many deleted reminders Undo can bring back, the latest first.
const DELETES_KEPT: usize = 20;

/// The reminders deleted here, as they were, for Undo. In memory only: Undo is for the
/// moment after a delete, as on the Mac; later, the reminder is in Recently Deleted.
static DELETED_REMINDERS: std::sync::Mutex<Vec<quince_sync::reminders::Delete>> =
    std::sync::Mutex::new(Vec::new());

/// Undo a delete: the reminder back in its list at once, its subtasks with it, as they were.
/// Not sent yet, the delete is taken off the queue; sent, a restore follows it to Apple.
#[tauri::command]
pub(crate) async fn reminder_undelete(guid: String, data: State<'_, Data>) -> UiResult<()> {
    let deleted = {
        let mut kept = DELETED_REMINDERS.lock().unwrap_or_else(|e| e.into_inner());
        let at = kept
            .iter()
            .rposition(|d| d.reminder.guid == guid)
            .ok_or("That reminder can’t be brought back from here any more.")?;
        kept.remove(at)
    };
    {
        let mut library = data.0.lock().await;
        outbox::record_reminder_restore(&mut library, &deleted).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    alerts::changed();
    Ok(())
}

/// How many reminders in a list were ticked off before `before` (seconds; none for any
/// time): what Clear's confirmation counts.
#[tauri::command]
pub(crate) async fn reminders_completed_count(
    list_guid: String,
    before: Option<i64>,
    data: State<'_, Data>,
) -> UiResult<usize> {
    data.0
        .read(|library| library.completed_in(&list_guid, before).map(|r| r.len()))
        .await
        .map_err(|e| e.to_string())
}

/// Clear, as a list's Completed line has it on the Mac and the iPhone: the list's reminders
/// ticked off before `before` (none for All Completed) gone at once and queued for Apple, each
/// as a delete made here is. Answers how many went.
#[tauri::command]
pub(crate) async fn reminder_clear_completed(
    list_guid: String,
    before: Option<i64>,
    data: State<'_, Data>,
) -> UiResult<usize> {
    let gone = {
        let mut library = data.0.lock().await;
        outbox::record_clear_completed(&mut library, &list_guid, before)
            .map_err(|e| e.to_string())?
    };
    outbox::kick();
    alerts::changed();
    Ok(gone)
}

/// Apply an edit — title, notes, due date, flag, completion — in one write.
#[tauri::command]
pub(crate) async fn reminder_edit(
    guid: String,
    // The list the window saw it in: a hint that can be stale, never checked (reminder_to_write).
    #[allow(unused_variables)] list_guid: String,
    edit: quince_icloud::reminders::ReminderEdit,
    data: State<'_, Data>,
) -> UiResult<()> {
    if edit.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Err("A reminder needs a title.".into());
    }
    // In the library at once and queued for Apple (outbox.rs). Sent, it is one write of the
    // fields changed, its subtasks follow a move, and a date carries its alert, as on the
    // phone — whenever Apple can be reached.
    {
        let mut library = data.0.lock().await;
        let reminder = reminder_to_write(&library, &guid)?;
        // A list of another account is another server: a reminder moves only within its own.
        let account = |list: &str| quince_core::dav::account_of(list).map(str::to_string);
        if let Some(to) = edit.list_guid.as_deref() {
            if account(to) != account(&reminder.list_guid) {
                return Err("A reminder can only move to another list of the same account.".into());
            }
        }
        outbox::record_reminder_edit(&mut library, &reminder, &edit).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    alerts::changed();
    Ok(())
}

/// One of Apple's smart lists. `until` is the end of today in the viewer's own timezone,
/// which the interface knows and the backend does not.
#[tauri::command]
pub(crate) async fn reminders_smart(
    kind: SmartList,
    until: i64,
    data: State<'_, Data>,
) -> UiResult<Vec<Reminder>> {
    data.0
        .read(|library| library.reminders_smart(kind, until))
        .await
        .map_err(|e| e.to_string())
}

/// Create, rename or delete a list, then re-read so the sidebar matches Apple.
#[tauri::command]
pub(crate) async fn reminder_list_create(
    title: String,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    quince_sync::switch::ensure_on(&data.0, "reminders").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    quince_icloud::reminders::create_list_cloudkit(&http, &root, params.clone(), &title)
        .await
        .map_err(|e| e.to_string())?;
    settle(resync_reminders(&http, &root, params, &data).await)
}

#[tauri::command]
pub(crate) async fn reminder_list_rename(
    list_guid: String,
    title: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    // Another account's list is renamed on its own server.
    if quince_core::dav::is_dav(&list_guid) {
        return dav::update_list(&app, &data, &list_guid, Some(title.trim()), None).await;
    }
    quince_sync::switch::ensure_on(&data.0, "reminders").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    quince_icloud::reminders::rename_list_cloudkit(
        &http,
        &root,
        params.clone(),
        &list_guid,
        &title,
    )
    .await
    .map_err(|e| e.to_string())?;
    settle(resync_reminders(&http, &root, params, &data).await)
}

/// Move a reminder within its list, before another or to the end, as a drag does.
#[tauri::command]
pub(crate) async fn reminder_reorder(
    list_guid: String,
    guid: String,
    before: Option<String>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    icloud_only(&list_guid)?;
    quince_sync::switch::ensure_on(&data.0, "reminders").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    quince_icloud::reminders::reorder_cloudkit(
        &http,
        &root,
        params.clone(),
        &list_guid,
        &guid,
        before.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;
    settle(resync_reminders(&http, &root, params, &data).await)
}

/// A list's colour, one of Apple's twelve, as Show List Info sets it.
#[tauri::command]
pub(crate) async fn reminder_list_colour(
    list_guid: String,
    colour: String,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    // Another account's list is recoloured on its own server.
    if quince_core::dav::is_dav(&list_guid) {
        return dav::update_list(&app, &data, &list_guid, None, Some(&colour)).await;
    }
    quince_sync::switch::ensure_on(&data.0, "reminders").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    quince_icloud::reminders::set_list_colour_cloudkit(
        &http,
        &root,
        params.clone(),
        &list_guid,
        &colour,
    )
    .await
    .map_err(|e| e.to_string())?;
    settle(resync_reminders(&http, &root, params, &data).await)
}

/// How a list orders its reminders, as Sort By sets it on the Mac and the iPhone: kept on the
/// list in iCloud, so the phone sorts the list the same way. Shown at once, sent behind.
#[tauri::command]
pub(crate) async fn reminder_list_sort(
    list_guid: String,
    sorting: String,
    data: State<'_, Data>,
) -> UiResult<()> {
    if !quince_icloud::reminders::is_list_sorting(&sorting) {
        return Err(format!(
            "“{sorting}” isn't one of the ways a list can be sorted."
        ));
    }
    {
        let mut library = data.0.lock().await;
        if !library
            .reminder_lists()
            .map_err(|e| e.to_string())?
            .iter()
            .any(|l| l.guid == list_guid)
        {
            return Err("That list is no longer in iCloud.".into());
        }
        outbox::record_list_sort(&mut library, &list_guid, &sorting).map_err(|e| e.to_string())?;
    }
    outbox::kick();
    Ok(())
}

/// A list's icon, one of Apple's named ones, or none for the plain list.
#[tauri::command]
pub(crate) async fn reminder_list_emblem(
    list_guid: String,
    emblem: Option<String>,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    icloud_only(&list_guid)?;
    quince_sync::switch::ensure_on(&data.0, "reminders").await?;
    let (http, root, params) = cloudkit_context(&auth).await?;
    quince_icloud::reminders::set_list_emblem_cloudkit(
        &http,
        &root,
        params.clone(),
        &list_guid,
        emblem.as_deref(),
    )
    .await
    .map_err(|e| e.to_string())?;
    settle(resync_reminders(&http, &root, params, &data).await)
}

#[tauri::command]
pub(crate) async fn reminder_list_delete(list_guid: String, data: State<'_, Data>) -> UiResult<()> {
    icloud_only(&list_guid)?;
    // Gone at once, its reminders with it, and deleted at Apple behind: the window never waits
    // on Apple, and a delete made offline or just before quitting still happens.
    outbox::record_list_delete(&mut *data.0.lock().await, &list_guid).map_err(|e| e.to_string())?;
    outbox::kick();
    Ok(())
}

#[cfg(test)]
mod tests {

    /// #49: a reminder asked for with no list goes where the last one went; a list that has gone
    /// or is out of use is never chosen; a list named must be one in use.
    #[test]
    fn a_reminder_asked_for_goes_in_the_right_list() {
        use quince_core::reminders::ReminderList;
        let list = |guid: &str, enabled: bool| ReminderList {
            guid: guid.into(),
            title: guid.into(),
            enabled,
            ..Default::default()
        };
        let lists = [list("off", false), list("a", true), list("b", true)];
        assert_eq!(super::list_for(&lists, Some("b"), Some("a")).unwrap(), "b");
        assert!(super::list_for(&lists, Some("off"), None).is_err());
        assert!(super::list_for(&lists, Some("gone"), None).is_err());
        assert_eq!(super::list_for(&lists, None, Some("b")).unwrap(), "b");
        assert_eq!(super::list_for(&lists, None, Some("gone")).unwrap(), "a");
        assert_eq!(super::list_for(&lists, None, Some("off")).unwrap(), "a");
        assert_eq!(super::list_for(&lists, None, None).unwrap(), "a");
        assert!(super::list_for(&[list("off", false)], None, None).is_err());
    }
}
