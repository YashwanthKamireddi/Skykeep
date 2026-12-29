//! Skykeep as six apps on one engine: Notes, Reminders, Calendar, Contacts, Drive and Photos,
//! each a window of its own, opened from its own launcher entry (`skykeep --app notes`) — one
//! process, one sign-in, one library and one sync behind all of them, as Microsoft 365 is one
//! install with Word and Excel each in the Start menu.
//!
//! Each window is known to the desktop as its app: on Wayland it says its own app ID, so a
//! dock shows Notes and Reminders as two apps with their own icons, each matched to its own
//! launcher entry — not six windows under one Skykeep icon. (Measured: GTK 3.24's
//! `gdk_wayland_window_set_application_id` sets it per window, within one process.)

use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

/// The apps: the key the window and the engine use, and the name a person sees.
pub const APPS: [(&str, &str); 6] = [
    ("notes", "Notes"),
    ("reminders", "Reminders"),
    ("calendar", "Calendar"),
    ("contacts", "Contacts"),
    ("drivews", "Drive"),
    ("photos", "Photos"),
];

/// The app a command line asks for: `--app notes` (or `--app=notes`); the Drive app answers
/// to "drive" as well as its engine's own "drivews".
pub fn asked(args: &[String]) -> Option<&'static str> {
    let named = args.iter().enumerate().find_map(|(i, a)| {
        a.strip_prefix("--app=")
            .map(ToString::to_string)
            .or_else(|| (a == "--app").then(|| args.get(i + 1).cloned()).flatten())
    })?;
    let named = if named == "drive" {
        "drivews".to_string()
    } else {
        named
    };
    APPS.iter()
        .find(|(key, _)| *key == named)
        .map(|(key, _)| *key)
}

/// What a command line names an app by: its key, but "drive" for Drive, as its launcher entry
/// says it. `asked` takes either.
#[cfg(any(windows, test))]
pub fn launch_name(key: &str) -> &str {
    if key == "drivews" {
        "drive"
    } else {
        key
    }
}

/// What can be started new from outside a window — a launcher action, the taskbar's jump list:
/// the word after `--new`, what it is called, and the app it belongs to. A note and a reminder
/// are the quick capture's (intake.rs); an event is Calendar's own, made in its window.
pub const NEW: [(&str, &str, &str); 3] = [
    ("note", "New Note", "notes"),
    ("reminder", "New Reminder", "reminders"),
    ("event", "New Event", "calendar"),
];

/// What a launcher action asks for: `--new reminder`, `--new note` or `--new event` (or
/// `--new=note`).
pub fn new_asked(args: &[String]) -> Option<&'static str> {
    let named = args.iter().enumerate().find_map(|(i, a)| {
        a.strip_prefix("--new=")
            .map(ToString::to_string)
            .or_else(|| (a == "--new").then(|| args.get(i + 1).cloned()).flatten())
    })?;
    NEW.iter()
        .find(|(kind, _, _)| *kind == named)
        .map(|(kind, _, _)| *kind)
}

/// A reminder named on a command line by another program — a desktop bar's widget, a launcher,
/// a script — so it is ticked off, put back, edited, deleted or shown through Skykeep's own edit
/// path, and the change reaches Apple through the outbox as one made in Reminders does (#35):
/// `--complete-reminder <id>`, `--uncomplete-reminder <id>`, `--delete-reminder <id>`, or
/// `--reminder <id>` (alone or with `--app reminders`) to open Reminders on it. Each also takes
/// `--flag=<id>`.
///
/// A new one (#49): `--create-reminder <title> [--list <list id>] [--due <unix seconds>]
/// [--all-day] [--flagged]`, made exactly as one typed into Reminders — in the library at once,
/// queued for Apple (`reminder_create`). Without `--list`, into the list last added to, as the
/// quick capture does; `--all-day` only with a due date.
///
/// An edit: `--edit-reminder <id>` with one or more of `--title <text>`, `--notes <text>`,
/// `--clear-notes`, `--due <unix seconds>`, `--clear-due`, `--all-day`, `--no-all-day`,
/// `--flagged`, `--unflagged`, `--priority <0|1|5|9>` or `--list <list id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReminderAsk {
    Complete(String),
    Uncomplete(String),
    Delete(String),
    Show(String),
    Create(NewReminder),
    Edit(EditReminder),
    /// Asked for wrongly: said on stderr, nothing made.
    Refused(String),
}

/// A reminder another program asks to be made (`--create-reminder`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReminder {
    pub title: String,
    pub list: Option<String>,
    pub due_at: Option<i64>,
    pub all_day: bool,
    pub flagged: bool,
}

/// Fields another program asks to change on an existing reminder (`--edit-reminder`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditReminder {
    pub id: String,
    pub title: Option<String>,
    pub notes: Option<Option<String>>,
    pub due_at: Option<Option<i64>>,
    pub all_day: Option<bool>,
    pub flagged: Option<bool>,
    pub priority: Option<i64>,
    pub list: Option<String>,
}

/// The value after `flag` (`flag <v>` or `flag=<v>`), if there is one that is not another flag.
fn value_of(args: &[String], flag: &str) -> Option<String> {
    let with = format!("{flag}=");
    args.iter()
        .enumerate()
        .find_map(|(i, a)| {
            a.strip_prefix(&with)
                .map(ToString::to_string)
                .or_else(|| (a == flag).then(|| args.get(i + 1).cloned()).flatten())
        })
        .filter(|v| !v.is_empty() && !v.starts_with("--"))
}

/// What a command line asks of one reminder, if anything.
pub fn reminder_asked(args: &[String]) -> Option<ReminderAsk> {
    if let Some(ask) = create_asked(args) {
        return Some(ask);
    }
    if let Some(ask) = edit_asked(args) {
        return Some(ask);
    }
    value_of(args, "--complete-reminder")
        .map(ReminderAsk::Complete)
        .or_else(|| value_of(args, "--uncomplete-reminder").map(ReminderAsk::Uncomplete))
        .or_else(|| value_of(args, "--delete-reminder").map(ReminderAsk::Delete))
        .or_else(|| value_of(args, "--reminder").map(ReminderAsk::Show))
}

/// A note another program asks to be made (#49's shape for Notes): `--create-note <text>
/// [--folder <folder id>]`, made as Notes makes one — its first line the title — into the
/// folder named, or Notes' own default folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteAsk {
    Create {
        text: String,
        folder: Option<String>,
    },
    /// Asked for wrongly: said on stderr, nothing made.
    Refused(String),
}

/// `--create-note`, if asked.
pub fn note_asked(args: &[String]) -> Option<NoteAsk> {
    let text = flag_text(args, "--create-note")?;
    if text.trim().is_empty() {
        return Some(NoteAsk::Refused("A note needs something in it.".into()));
    }
    Some(NoteAsk::Create {
        text,
        folder: value_of(args, "--folder"),
    })
}

/// Make what [`note_asked`] found, printing the new note's id when `this_launch` made it.
pub fn on_note(app: &AppHandle, ask: NoteAsk, this_launch: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match ask {
            NoteAsk::Refused(why) => eprintln!("skykeep: {why}"),
            NoteAsk::Create { text, folder } => {
                match crate::commands::notes::create_note_asked(&app, &text, folder.as_deref())
                    .await
                {
                    Ok(guid) if this_launch => println!("{guid}"),
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("skykeep: {e}");
                        quiet!("a command line's note could not be made: {e}");
                    }
                }
            }
        }
    });
}

/// An event another program asks to be made: `--create-event <title> --start <unix seconds>
/// [--end <unix seconds>] [--calendar <id>] [--all-day]`, made as Calendar makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEvent {
    pub title: String,
    pub starts_at: i64,
    /// Absent: an hour after the start, or the start's day when all day, as Calendar's default.
    pub ends_at: Option<i64>,
    pub calendar: Option<String>,
    pub all_day: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventAsk {
    Create(NewEvent),
    /// Asked for wrongly: said on stderr, nothing made.
    Refused(String),
}

/// `--create-event`, if asked.
pub fn event_asked(args: &[String]) -> Option<EventAsk> {
    let title = flag_text(args, "--create-event")?;
    if title.trim().is_empty() {
        return Some(EventAsk::Refused("An event needs a title.".into()));
    }
    let time = |flag: &str| match value_of(args, flag) {
        None => Ok(None),
        Some(v) => v
            .parse::<i64>()
            .map(Some)
            .map_err(|_| format!("{flag} takes a time in seconds since 1970, not \"{v}\".")),
    };
    let (starts_at, ends_at) = match (time("--start"), time("--end")) {
        (Ok(Some(start)), Ok(end)) => (start, end),
        (Ok(None), _) => return Some(EventAsk::Refused("An event needs --start.".into())),
        (Err(why), _) | (_, Err(why)) => return Some(EventAsk::Refused(why)),
    };
    if ends_at.is_some_and(|end| end < starts_at) {
        return Some(EventAsk::Refused(
            "An event can't end before it starts.".into(),
        ));
    }
    Some(EventAsk::Create(NewEvent {
        title,
        starts_at,
        ends_at,
        calendar: value_of(args, "--calendar"),
        all_day: args.iter().any(|a| a == "--all-day"),
    }))
}

/// Make what [`event_asked`] found, printing the new event's id when `this_launch` made it.
pub fn on_event(app: &AppHandle, ask: EventAsk, this_launch: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        match ask {
            EventAsk::Refused(why) => eprintln!("skykeep: {why}"),
            EventAsk::Create(new) => {
                match crate::commands::calendar::create_event_asked(&app, &new).await {
                    Ok(guid) if this_launch => println!("{guid}"),
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("skykeep: {e}");
                        quiet!("a command line's event could not be made: {e}");
                    }
                }
            }
        }
    });
}

/// The text given to `flag` (`flag <text>` or `flag=<text>`) when `flag` is there at all: empty
/// when nothing follows it (said as refused by the caller, never taken for no flag). After "=",
/// taken as given even when it starts with "--".
fn flag_text(args: &[String], flag: &str) -> Option<String> {
    let with = format!("{flag}=");
    let at = args
        .iter()
        .position(|a| a == flag || a.starts_with(&with))?;
    Some(match args[at].strip_prefix(&with) {
        Some(t) => t.to_string(),
        None => args
            .get(at + 1)
            .filter(|t| !t.starts_with("--"))
            .cloned()
            .unwrap_or_default(),
    })
}

/// `--create-reminder`, if asked: the reminder, or why it can't be made. The title is taken
/// as given, even one starting with "--" (`--create-reminder=--x`), but never empty.
fn create_asked(args: &[String]) -> Option<ReminderAsk> {
    let title = flag_text(args, "--create-reminder")?;
    if title.trim().is_empty() {
        return Some(ReminderAsk::Refused("A reminder needs a title.".into()));
    }
    let due_at = match value_of(args, "--due") {
        Some(v) => match v.parse::<i64>() {
            Ok(n) => Some(n),
            Err(_) => {
                return Some(ReminderAsk::Refused(format!(
                    "--due takes Unix seconds (UTC), not \"{v}\"."
                )))
            }
        },
        None => None,
    };
    Some(ReminderAsk::Create(NewReminder {
        title,
        list: value_of(args, "--list"),
        due_at,
        all_day: due_at.is_some() && args.iter().any(|a| a == "--all-day"),
        flagged: args.iter().any(|a| a == "--flagged"),
    }))
}

/// `--edit-reminder`, if asked: the fields to change, or why the edit is refused.
fn edit_asked(args: &[String]) -> Option<ReminderAsk> {
    let id = flag_text(args, "--edit-reminder")?;
    if id.trim().is_empty() {
        return Some(ReminderAsk::Refused(
            "--edit-reminder takes a reminder id.".into(),
        ));
    }
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let title = flag_text(args, "--title");
    if title.as_deref().is_some_and(|t| t.trim().is_empty()) {
        return Some(ReminderAsk::Refused("A reminder needs a title.".into()));
    }
    let raw_notes = flag_text(args, "--notes");
    let clear_notes = has("--clear-notes");
    if raw_notes.is_some() && clear_notes {
        return Some(ReminderAsk::Refused(
            "Use either --notes or --clear-notes, not both.".into(),
        ));
    }
    let notes = if clear_notes {
        Some(None)
    } else {
        raw_notes.map(Some)
    };
    let raw_due = value_of(args, "--due");
    let clear_due = has("--clear-due");
    if raw_due.is_some() && clear_due {
        return Some(ReminderAsk::Refused(
            "Use either --due or --clear-due, not both.".into(),
        ));
    }
    let due_at = if clear_due {
        Some(None)
    } else if let Some(v) = raw_due {
        match v.parse::<i64>() {
            Ok(n) => Some(Some(n)),
            Err(_) => {
                return Some(ReminderAsk::Refused(format!(
                    "--due takes Unix seconds (UTC), not \"{v}\"."
                )))
            }
        }
    } else {
        None
    };
    let set_all_day = has("--all-day");
    let clear_all_day = has("--no-all-day");
    if set_all_day && clear_all_day {
        return Some(ReminderAsk::Refused(
            "Use either --all-day or --no-all-day, not both.".into(),
        ));
    }
    if set_all_day && clear_due {
        return Some(ReminderAsk::Refused(
            "Use either --all-day or --clear-due, not both.".into(),
        ));
    }
    let all_day = if set_all_day {
        Some(true)
    } else if clear_all_day {
        Some(false)
    } else {
        None
    };
    let set_flagged = has("--flagged");
    let clear_flagged = has("--unflagged");
    if set_flagged && clear_flagged {
        return Some(ReminderAsk::Refused(
            "Use either --flagged or --unflagged, not both.".into(),
        ));
    }
    let flagged = if set_flagged {
        Some(true)
    } else if clear_flagged {
        Some(false)
    } else {
        None
    };
    let priority = match value_of(args, "--priority") {
        Some(v) => match v.parse::<i64>() {
            Ok(n @ (0 | 1 | 5 | 9)) => Some(n),
            _ => {
                return Some(ReminderAsk::Refused(format!(
                    "--priority takes 0 (none), 1 (high), 5 (medium) or 9 (low), not \"{v}\"."
                )))
            }
        },
        None => None,
    };
    let list = value_of(args, "--list");
    if title.is_none()
        && notes.is_none()
        && due_at.is_none()
        && all_day.is_none()
        && flagged.is_none()
        && priority.is_none()
        && list.is_none()
    {
        return Some(ReminderAsk::Refused(
            "Say what to change on the reminder (--title, --notes, --due, --list, --flagged, --priority)."
                .into(),
        ));
    }
    Some(ReminderAsk::Edit(EditReminder {
        id,
        title,
        notes,
        due_at,
        all_day,
        flagged,
        priority,
        list,
    }))
}

/// Do what [`reminder_asked`] found. A tick is made as the notification's Mark as Completed
/// makes it (`crate::set_done`: shown and queued together, a repeating one moving to its next
/// date), after the session is taken up again, so it reaches Apple even when this launch opened
/// no window. Asked for what is already so, it does nothing, so a widget can repeat itself.
///
/// A reminder asked to be made is made through `crate::create_reminder`, as Reminders makes
/// one; its id is printed on stdout when `this_launch` made it (a launch handed to a Skykeep
/// already running can't print the other's answer — the asking program reads the library).
pub fn on_reminder(app: &AppHandle, ask: ReminderAsk, this_launch: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let data = app.state::<crate::state::Data>();
        let (id, done) = match &ask {
            ReminderAsk::Complete(id) => (id, Some(true)),
            ReminderAsk::Uncomplete(id) => (id, Some(false)),
            ReminderAsk::Show(id) => (id, None),
            ReminderAsk::Refused(why) => {
                eprintln!("skykeep: {why}");
                return;
            }
            ReminderAsk::Create(new) => {
                match crate::commands::reminders::create_reminder_asked(&app, new).await {
                    Ok(guid) if this_launch => println!("{guid}"),
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("skykeep: {e}");
                        quiet!("a command line's reminder could not be made: {e}");
                    }
                }
                return;
            }
            ReminderAsk::Edit(edit) => {
                if let Err(e) = crate::commands::auth::auth_resume(
                    app.clone(),
                    app.state::<crate::state::Auth>(),
                )
                .await
                {
                    quiet!("the session could not be taken up for a command line's edit: {e}");
                }
                if let Err(e) = crate::commands::reminders::edit_reminder_asked(&app, edit).await {
                    eprintln!("skykeep: {e}");
                    quiet!("a command line's reminder could not be edited: {e}");
                }
                return;
            }
            ReminderAsk::Delete(id) => {
                if let Err(e) = crate::commands::auth::auth_resume(
                    app.clone(),
                    app.state::<crate::state::Auth>(),
                )
                .await
                {
                    quiet!("the session could not be taken up for a command line's delete: {e}");
                }
                if let Err(e) = crate::commands::reminders::delete_reminder_asked(&app, id).await {
                    eprintln!("skykeep: {e}");
                    quiet!("a command line's reminder could not be deleted: {e}");
                }
                return;
            }
        };
        let found = data.0.lock().await.reminder(id).ok().flatten();
        let Some(reminder) = found else {
            quiet!("a command line named a reminder the library does not hold");
            return;
        };
        let Some(done) = done else {
            reveal(
                &app,
                "reminders",
                &serde_json::json!({
                    "screen": "reminders",
                    "id": reminder.guid,
                    "within": reminder.list_guid,
                }),
            );
            return;
        };
        if reminder.completed_at.is_some() == done {
            return;
        }
        let auth = app.state::<crate::state::Auth>();
        if let Err(e) =
            crate::commands::auth::auth_resume(app.clone(), app.state::<crate::state::Auth>()).await
        {
            quiet!("the session could not be taken up for a command line's tick: {e}");
        }
        if let Err(e) = crate::commands::reminders::set_done(
            &auth,
            &data,
            &reminder.guid,
            &reminder.list_guid,
            done,
        )
        .await
        {
            quiet!("a command line's reminder could not be ticked: {e}");
            return;
        }
        // Reminders' window, if open, shows it at once.
        let report = crate::refresh::status_changed(&data.0, &["reminders"]).await;
        app.emit(crate::state::SYNCED, &report).ok();
    });
}

/// The calendar and contact files a command line hands over — opened from a file manager,
/// as a path (`%F`, Windows) or a `file://` URI (`%U`) — made absolute against `cwd`, the
/// directory the launch came from. Only files of the kinds Skykeep opens are taken; any
/// other argument is someone else's business.
pub fn files_asked(args: &[String], cwd: &std::path::Path) -> Vec<std::path::PathBuf> {
    paths_asked(args, cwd)
        .into_iter()
        .filter(|path| {
            path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "ics" | "ical" | "icalendar" | "vcf" | "vcard"
                )
            })
        })
        .collect()
}

/// Every file or folder a launch names (a path or a `file://` URI), made absolute.
pub fn paths_asked(args: &[String], cwd: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut skip_next = false;
    let mut out = Vec::new();
    for a in args.iter().skip(1) {
        if std::mem::take(&mut skip_next) {
            continue;
        }
        if a == "--app" || a == "--new" {
            skip_next = true;
            continue;
        }
        if a.starts_with('-') {
            continue;
        }
        let path = match a.strip_prefix("file://") {
            Some(uri) => {
                // `file:///home/a/b.ics`, or `file://localhost/…`; on Windows `file:///C:/…`.
                let uri = uri.strip_prefix("localhost").unwrap_or(uri);
                let decoded = percent_decoded(uri);
                let decoded = if cfg!(windows) {
                    decoded.trim_start_matches('/').to_string()
                } else {
                    decoded
                };
                std::path::PathBuf::from(decoded)
            }
            None if a.contains("://") => continue,
            None => std::path::PathBuf::from(a),
        };
        out.push(if path.is_absolute() {
            path
        } else {
            cwd.join(path)
        });
    }
    out
}

/// `%20` and the rest of a URI's escapes turned back into the bytes they stand for.
fn percent_decoded(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() && s.is_char_boundary(i + 3) {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn label(key: &str) -> String {
    format!("app-{key}")
}

/// Told to Calendar's window to start a new event, as its own + button does.
const NEW_EVENT: &str = "quince://new-event";

/// "New Event" from outside the window (`skykeep --new event`, the taskbar's jump list):
/// Calendar's window, with a new event started in it. A window being made is asked in its
/// address; one already there is told.
pub fn new_event(app: &AppHandle) {
    if app.get_webview_window(&label("calendar")).is_some() {
        open(app, "calendar");
        app.emit_to(label("calendar").as_str(), NEW_EVENT, ()).ok();
    } else {
        make(app, "calendar", "&new=event");
    }
}

/// The app ID a window of `key` is known by: the app's own launcher entry's name, as the
/// desktop matches them (`<identifier>.Notes.desktop`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn app_id(app: &AppHandle, key: &str) -> String {
    let name = APPS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(key, |(_, n)| *n);
    format!("{}.{name}", app.config().identifier)
}

/// The app's window, brought to the front, or made: its own window, showing that app alone.
pub fn open(app: &AppHandle, key: &str) {
    if let Some(w) = app.get_webview_window(&label(key)) {
        crate::timing::mark(format_args!("app {key} asked"));
        // Still drawing its first frame: it shows itself once drawn (or by its fallback), so
        // asking again — a second click on its tile — never shows it blank.
        if crate::first_show::owing(w.label()) {
            return;
        }
        w.unminimize().ok();
        show(&w);
        return;
    }
    make(app, key, "");
}

/// Each app's own icon (packaging/icons/apps, made by its make.py), for its window: the
/// taskbar button and Alt-Tab on Windows and X11. Wayland docks take the launcher's, which
/// names the same icon.
fn icon_of(key: &str) -> Option<tauri::image::Image<'static>> {
    let bytes: &'static [u8] = match key {
        "notes" => include_bytes!("../../packaging/icons/apps/notes-256.png"),
        "reminders" => include_bytes!("../../packaging/icons/apps/reminders-256.png"),
        "calendar" => include_bytes!("../../packaging/icons/apps/calendar-256.png"),
        "contacts" => include_bytes!("../../packaging/icons/apps/contacts-256.png"),
        "drivews" => include_bytes!("../../packaging/icons/apps/drive-256.png"),
        "photos" => include_bytes!("../../packaging/icons/apps/photos-256.png"),
        _ => return None,
    };
    tauri::image::Image::from_bytes(bytes).ok()
}

/// The app's window made, hidden until drawn; `asking` is added to its address.
fn make(app: &AppHandle, key: &str, asking: &str) {
    make_as(
        app,
        key,
        &label(key),
        asking,
        (1040.0, 720.0),
        (480.0, 400.0),
    );
}

/// A window of `key`'s app made as `label`, hidden until drawn, `size` at first and never
/// under `least`: an app's own window, or a note's ([`note_window_open`]).
fn make_as(
    app: &AppHandle,
    key: &str,
    label: &str,
    asking: &str,
    size: (f64, f64),
    least: (f64, f64),
) {
    let Some((key, name)) = APPS.iter().find(|(k, _)| *k == key).copied() else {
        return;
    };
    crate::timing::mark(format_args!("app {key} asked"));
    let made = WebviewWindowBuilder::new(
        app,
        label,
        WebviewUrl::App(format!("index.html?app={key}{asking}").into()),
    )
    .title(name)
    .inner_size(size.0, size.1)
    .min_inner_size(least.0, least.1)
    // Shown by its own window_ready, once it has drawn: never a blank frame.
    .visible(false)
    .build();
    crate::timing::mark(format_args!("app {key} window made"));
    let window = match made {
        Ok(w) => {
            crate::first_show::owe(&w);
            // The size and place it was left at, now that it is made (#62).
            crate::windows::restore_window_state(&w);
            // Its title bar in the appearance chosen, not the system's, from its first frame.
            crate::appearance::dress(&w);
            w
        }
        Err(e) => {
            quiet!("the {name} window could not be made: {e}");
            crate::timing::mark(format_args!("app {key} window NOT made: {e}"));
            crate::diagnostics::note(&format!("window: the {name} window could not be made: {e}"));
            return;
        }
    };
    // Its own icon, set on the window made: an icon that could not be set never costs the window.
    if let Some(icon) = icon_of(key) {
        let _ = window.set_icon(icon);
    }
    // Its own app ID on Wayland, said each time it is mapped (own_app_id). make() runs on the
    // main thread or hands this there: GTK is only touched from it.
    #[cfg(target_os = "linux")]
    {
        let (w, id) = (window.clone(), app_id(app, key));
        app.run_on_main_thread(move || own_app_id(&w, id)).ok();
    }
    if crate::windows::tiling_compositor() {
        window.set_decorations(false).ok();
    }
    // On Windows, its own taskbar button, before it is ever shown (taskbar.rs).
    #[cfg(windows)]
    crate::taskbar::name_window(&window, key);
    // Shown by its window_ready once drawn; if that never comes (a page slow to load, a
    // keyring that does not answer), shown anyway — but only while that first show is still
    // owed: closed meanwhile, it stays closed (first_show).
    crate::first_show::fallback(&window);
}

/// How long a closed window — an app's, or the whole-library one — is kept, put away, before
/// its memory is given back. Reopened within it, a window is back at once; after it, it is made
/// again in about half a second. A minute: in the tray Skykeep is its engine, not its windows
/// (#11) — ten minutes kept each closed window's web view, 100 MB or more, long after use.
pub const KEPT: std::time::Duration = std::time::Duration::from_secs(60);

/// When each put-away app window was closed: shown again, it is taken off the list, so a
/// window closed, reopened and closed again is kept the full while from its last close.
static PUT_AWAY: std::sync::Mutex<Vec<(String, std::time::Instant)>> =
    std::sync::Mutex::new(Vec::new());

/// A closed window, kept hidden for a while and then closed for good if it was not opened again
/// meanwhile. The whole-library window too: `show_window` makes it again when it is next asked
/// for, and the app goes on behind the tray with no window at all (lib.rs, `ExitRequested`).
pub fn put_away(window: &tauri::Window) {
    let label = window.label().to_string();
    // Closed: nothing that comes later (its page drawing, a fallback) shows it again.
    crate::first_show::settle(&label);
    let at = std::time::Instant::now();
    {
        let mut list = PUT_AWAY
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        list.retain(|(l, _)| *l != label);
        list.push((label.clone(), at));
    }
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(KEPT).await;
        let still = PUT_AWAY
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|(l, t)| *l == label && *t == at);
        if still {
            PUT_AWAY
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .retain(|(l, _)| *l != label);
            if let Some(w) = app.get_webview_window(&label) {
                if !w.is_visible().unwrap_or(true) {
                    #[cfg(windows)]
                    crate::taskbar::unname_window(&w);
                    w.destroy().ok();
                }
            }
        }
    });
}

/// An app's window put on screen and focused, and taken off the put-away list.
pub fn show(window: &tauri::WebviewWindow) {
    PUT_AWAY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .retain(|(l, _)| l != window.label());
    crate::first_show::settle(window.label());
    crate::timing::mark(format_args!("{} shown", window.label()));
    crate::login::shown();
    window.show().ok();
    window.set_focus().ok();
}

/// On Wayland, the window says it is its app, not Skykeep as a whole: the dock and taskbar
/// show the app's own icon from it. Said each time the window is mapped, from GTK's own
/// map-event: GDK drops an app ID set before the window's Wayland toplevel exists, and a window
/// is given a new toplevel every time it is shown. Set once after `show()` instead (until
/// 0.1.24), it raced the map: a window made fresh (first open, after its minute put away, after
/// a restart) went on saying Skykeep's ID, and the dock lost the app's icon.
#[cfg(target_os = "linux")]
fn own_app_id(window: &tauri::WebviewWindow, id: String) {
    use gtk::prelude::*;
    let Ok(gtk_window) = window.gtk_window() else {
        return;
    };
    let said = id.clone();
    gtk_window.connect_map_event(move |w, _| {
        say_app_id(w, &said);
        gtk::glib::Propagation::Proceed
    });
    // Already on screen (it never is when made, but a map before this would be missed).
    if gtk_window.is_mapped() {
        say_app_id(&gtk_window, &id);
    }
}

#[cfg(target_os = "linux")]
fn say_app_id(gtk_window: &impl gtk::prelude::IsA<gtk::Widget>, id: &str) {
    use glib::translate::ToGlibPtr;
    use gtk::prelude::*;
    extern "C" {
        fn gdk_wayland_window_set_application_id(
            window: *mut gdk::ffi::GdkWindow,
            id: *const std::ffi::c_char,
        );
    }
    let Some(gdk_window) = gtk_window.window() else {
        return;
    };
    // X11 has no app ID; the call is Wayland's alone.
    if gdk_window.display().type_().name() != "GdkWaylandDisplay" {
        return;
    }
    let Ok(id) = std::ffi::CString::new(id) else {
        return;
    };
    let raw: *mut gdk::ffi::GdkWindow = gdk_window.to_glib_none().0;
    // SAFETY: a live, mapped GdkWindow of a Wayland display, and a NUL-terminated id that GDK
    // copies before returning.
    unsafe { gdk_wayland_window_set_application_id(raw, id.as_ptr()) };
}

/// Open an app's window from the interface (the tray, a search result for another app).
/// Async, as every command that can make a window: a synchronous command runs on the main
/// thread, and making a window there waits on the event loop it is blocking. On Windows that
/// deadlocked, and the launcher's tiles opened nothing (#33); the tray, on the loop, worked.
#[tauri::command]
pub async fn app_open(key: String, app: AppHandle) {
    open(&app, &key);
}

/// An item shown in its app's own window: Calendar's Show in Reminders, a download's Show, a
/// reminder's alert, a result from the desktop's search. The one way any of them is handed over.
/// An open window is told (`quince://reveal`, as its page listens from the moment it loads); a
/// window made for it finds the request in its address, so it never misses it while loading.
pub fn reveal(app: &AppHandle, key: &str, reveal: &serde_json::Value) {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    if let Some(w) = app.get_webview_window(&label(key)) {
        w.unminimize().ok();
        show(&w);
        app.emit_to(label(key).as_str(), REVEAL, reveal).ok();
        return;
    }
    let asked = URL_SAFE_NO_PAD.encode(reveal.to_string());
    make(app, key, &format!("&reveal={asked}"));
}

/// [`reveal`], asked from a page.
#[tauri::command]
pub async fn app_reveal(key: String, reveal: serde_json::Value, app: AppHandle) {
    self::reveal(&app, &key, &reveal);
}

/// What a page is told to show (Library.tsx listens for it).
const REVEAL: &str = "quince://reveal";

/// Skykeep's own window: the account, each app's sync, Backup, storage and settings — what
/// the Skykeep icon, a click on the tray, a plain launch and an app's account card all open
/// (the sign-in while signed out). Skykeep is the account; the six apps are the apps
/// (ARCHITECTURE.md, Desktop shell).
pub fn open_skykeep(app: &AppHandle) {
    crate::windows::show_window(app);
}

/// When the whole-library window last lost the focus (`main_focused`).
static MAIN_LEFT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// How recently the window may have lost the focus and still count as in front for a click on
/// the tray: the click itself moves the focus to the panel first (the taskbar on Windows, some
/// bars on Linux), a few milliseconds before the click is heard.
const CLICK_TOOK_FOCUS: std::time::Duration = std::time::Duration::from_millis(400);

/// The whole-library window gained or lost the focus.
pub fn main_focused(focused: bool) {
    let mut left = MAIN_LEFT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *left = (!focused).then(std::time::Instant::now);
}

/// Whether a window counts as in front for a click on the tray: on screen, not minimized, and
/// focused, or focused until the click itself took the focus away.
fn in_front(
    visible: bool,
    minimized: bool,
    focused: bool,
    lost: Option<std::time::Duration>,
) -> bool {
    visible && !minimized && (focused || lost.is_some_and(|ago| ago <= CLICK_TOOK_FOCUS))
}

/// A click on the tray's icon: Skykeep's window closes when it is in front, as a menu bar
/// app's does on a Mac; otherwise it is opened, or brought forward from behind other windows,
/// as a taskbar button does.
pub fn toggle_skykeep(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let lost = *MAIN_LEFT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if in_front(
            window.is_visible().unwrap_or(false),
            window.is_minimized().unwrap_or(false),
            window.is_focused().unwrap_or(false),
            lost.map(|at| at.elapsed()),
        ) {
            // Closed as its own close button closes it (put away behind the tray).
            window.close().ok();
            return;
        }
    }
    open_skykeep(app);
}

/// The event that asks a page to write down what is still being typed (`src/lib/flush.ts`).
const FLUSH: &str = "quince://flush";

/// How long each window has to answer `FLUSH`. The windows are asked together, so this is
/// also the longest any quit, sign-out or close waits: a page that is hung, or still loading
/// and not listening yet, costs half a second and never holds Skykeep open.
pub const FLUSH_WITHIN: std::time::Duration = std::time::Duration::from_millis(500);

/// The asks waiting for answers, by number: a sign-out and a quit at the same moment each
/// hear only their own windows.
static ASKS: std::sync::Mutex<Vec<(u64, std::sync::mpsc::Sender<String>)>> =
    std::sync::Mutex::new(Vec::new());
static NEXT_ASK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Every window asked to write down what is typed in it, then waited for, each up to
/// `FLUSH_WITHIN`, before it is closed or Skykeep ends.
///
/// Notes saves a pause after the last key, so for about a second a note's last words live only
/// in its page. Quit `_exit`s, sign-out destroys the app windows and a close with no tray
/// closes for real; none of them runs the page's own cleanup, and those words were lost
/// (desktop audit C1). Blocks, so never call it on the main thread: on Linux the page's answer
/// reaches Rust through the main loop, which would be waiting here.
pub fn flush_windows(app: &AppHandle, labels: &[String]) {
    let id = NEXT_ASK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (tx, rx) = std::sync::mpsc::channel();
    asks().push((id, tx));
    let asked: std::collections::HashSet<String> = labels
        .iter()
        .filter(|label| app.emit_to(label.as_str(), FLUSH, id).is_ok())
        .cloned()
        .collect();
    let silent = await_answers(asked, &rx, std::time::Instant::now() + FLUSH_WITHIN);
    if !silent.is_empty() {
        quiet!(
            "{} window(s) did not answer the flush in time",
            silent.len()
        );
    }
    asks().retain(|(n, _)| *n != id);
}

/// Every open window's label: what quitting and signing out ask.
pub fn every_window(app: &AppHandle) -> Vec<String> {
    app.webview_windows().into_keys().collect()
}

fn asks() -> std::sync::MutexGuard<'static, Vec<(u64, std::sync::mpsc::Sender<String>)>> {
    ASKS.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The windows in `waiting` that had not answered by `deadline`.
fn await_answers(
    mut waiting: std::collections::HashSet<String>,
    answers: &std::sync::mpsc::Receiver<String>,
    deadline: std::time::Instant,
) -> std::collections::HashSet<String> {
    while !waiting.is_empty() {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match answers.recv_timeout(left) {
            Ok(label) => {
                waiting.remove(&label);
            }
            Err(_) => break,
        }
    }
    waiting
}

/// A page's answer to `FLUSH`: what it held is in the library now.
#[tauri::command]
pub fn window_flushed(window: tauri::WebviewWindow, id: u64) {
    if let Some((_, tx)) = asks().iter().find(|(n, _)| *n == id) {
        tx.send(window.label().to_string()).ok();
    }
}

/// Signed out: every app's window goes, and every note's, so the one sign-in is Skykeep's own
/// window's and nothing of the account stays on screen.
pub fn close_all(app: &AppHandle) {
    for (key, _) in APPS {
        if let Some(w) = app.get_webview_window(&label(key)) {
            w.destroy().ok();
        }
    }
    for (label, w) in app.webview_windows() {
        if is_note_window(&label) {
            w.destroy().ok();
        }
    }
}

/// How every note's own window is labelled: this, then the note's id.
pub const NOTE_WINDOW: &str = "note-";

/// Whether `label` is a note's own window.
pub fn is_note_window(label: &str) -> bool {
    label.starts_with(NOTE_WINDOW)
}

/// The label of `guid`'s own window, when it is a note id: letters, digits and dashes, as
/// Apple's record names are (a label takes nothing else), never empty, never cut short — a
/// longer one is refused rather than two notes sharing a window.
fn note_window_label(guid: &str) -> Option<String> {
    let fits = !guid.is_empty()
        && guid.len() <= 64
        && guid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    fits.then(|| format!("{NOTE_WINDOW}{guid}"))
}

/// A note opened in a window of its own, as Notes on a Mac opens one: a note double-clicked in
/// the list "opens in its own window" (support.apple.com/guide/notes/apd8b73d28be/mac), and
/// Window > Open Note in New Window does it for the selected one. The note alone, with its
/// bar. One per note: asked
/// again, the one there comes forward. Made as an app's window is (`make`): hidden until drawn,
/// then put back at the size and place the last note window was left (lib.rs: the window-state
/// plugin knows them all as one, outside its window-ready hook, #62). Closed, it is closed for
/// good once the page has written down what was typed (lib.rs, `CloseRequested`).
#[tauri::command]
pub async fn note_window_open(app: AppHandle, guid: String) -> Result<(), String> {
    let label = note_window_label(&guid).ok_or("That note can’t be opened in a window.")?;
    if let Some(w) = app.get_webview_window(&label) {
        // Still drawing its first frame: it shows itself once drawn.
        if crate::first_show::owing(&label) {
            return Ok(());
        }
        w.unminimize().ok();
        show(&w);
        return Ok(());
    }
    make_as(
        &app,
        "notes",
        &label,
        &format!("&float={guid}"),
        (460.0, 580.0),
        (300.0, 240.0),
    );
    if app.get_webview_window(&label).is_none() {
        return Err("The note’s window couldn’t be opened.".into());
    }
    Ok(())
}

/// Skykeep's window, asked from a page (an app's account card, Ctrl+,).
#[tauri::command]
pub async fn settings_open(app: AppHandle) {
    open_skykeep(&app);
}

#[cfg(test)]
mod tests {

    /// No synchronous command can make a window. A synchronous command runs on the main thread,
    /// and making a window there waits on the event loop it blocks: on Windows the launcher's
    /// tiles opened nothing (#33). Read from the sources, so a new command is held to it too.
    #[test]
    fn no_synchronous_command_can_make_a_window() {
        let makers = [
            "WebviewWindowBuilder",
            "make(",
            "open(&app",
            "reveal(&app",
            "show_window(",
            "make_main(",
            "capture(",
            "new_event(",
            "open_skykeep(",
            "toggle_skykeep(",
        ];
        let sources = [
            ("apps.rs", include_str!("apps.rs")),
            ("intake.rs", include_str!("intake.rs")),
            ("lib.rs", include_str!("lib.rs")),
        ];
        // Called only by the main window, about itself: it exists, so show_window shows it.
        let exempt = ["window_ready"];
        let mut offenders = Vec::new();
        for (file, source) in sources {
            // As written, whatever the checkout's line endings (Windows checks out \r\n).
            let source = source.replace("\r\n", "\n");
            // The code, not its tests (this test names the makers it looks for).
            let code = source
                .split("#[cfg(test)]\nmod tests {")
                .next()
                .unwrap_or(&source);
            for part in code.split("#[tauri::command]").skip(1) {
                // The function the attribute marks, up to its closing brace at line start.
                let Some(start) = part.find("fn ") else {
                    continue;
                };
                let head = &part[..start];
                let body = part[start..].split("\n}").next().unwrap_or("");
                if head.contains("async") {
                    continue;
                }
                let name: String = body[3..]
                    .chars()
                    .take_while(|c| *c == '_' || c.is_alphanumeric())
                    .collect();
                if !exempt.contains(&name.as_str()) && makers.iter().any(|m| body.contains(m)) {
                    offenders.push(format!("{file}: {name}"));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "synchronous commands that can make a window: {offenders:?}"
        );
    }

    /// A closed window's web view, and its web process, are freed on Linux only from wry 0.57.3,
    /// the first release that holds the view weakly in its IPC handler (tauri-apps/wry#1939, ours;
    /// it was kept patched in third_party until then). Before it, every app window opened and
    /// closed left a web process of 80-125 MB running until Skykeep quit. Older fails here, so a
    /// downgrade can't bring the leak back.
    #[test]
    fn wry_frees_closed_windows() {
        // Read as lines: a Windows checkout ends them with \r\n.
        let lock = include_str!("../../Cargo.lock").replace("\r\n", "\n");
        let entry = lock
            .split("[[package]]")
            .find(|p| p.contains("\nname = \"wry\"\n"))
            .expect("wry in Cargo.lock");
        let version: Vec<u64> = entry
            .lines()
            .find_map(|l| l.strip_prefix("version = \""))
            .and_then(|v| v.strip_suffix('"'))
            .expect("wry's version")
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect();
        assert!(
            version >= vec![0, 57, 3],
            "wry {version:?} keeps closed windows' web processes alive"
        );
        assert!(entry.contains("source = \"registry+"), "wry from crates.io");
    }

    #[test]
    fn every_app_has_its_own_icon() {
        for (key, _) in super::APPS {
            let icon = super::icon_of(key).unwrap_or_else(|| panic!("{key} has no icon"));
            assert_eq!((icon.width(), icon.height()), (256, 256), "{key}");
        }
    }
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_launcher_entry_names_its_app() {
        assert_eq!(asked(&args(&["skykeep", "--app", "notes"])), Some("notes"));
        assert_eq!(
            asked(&args(&["skykeep", "--app=reminders"])),
            Some("reminders")
        );
        assert_eq!(
            asked(&args(&["skykeep", "--app", "drive"])),
            Some("drivews")
        );
        assert_eq!(asked(&args(&["skykeep", "--background"])), None);
        assert_eq!(asked(&args(&["skykeep", "--app", "mail"])), None);
        assert_eq!(asked(&args(&["skykeep", "--app"])), None);
    }

    /// A quit waits for every window's answer, and no longer than the deadline for one that
    /// never answers: the answers that came are taken, the silent window is named.
    #[test]
    fn a_flush_waits_for_each_answer_up_to_its_deadline() {
        use std::time::{Duration, Instant};
        let (tx, rx) = std::sync::mpsc::channel();
        let waiting = ["app-notes", "main", "app-photos"]
            .map(String::from)
            .into_iter()
            .collect();
        let late = tx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            late.send("main".to_string()).ok();
        });
        tx.send("app-notes".to_string()).ok();
        let started = Instant::now();
        let silent = await_answers(waiting, &rx, started + Duration::from_millis(300));
        let took = started.elapsed();
        assert_eq!(silent, ["app-photos".to_string()].into_iter().collect());
        assert!(
            took >= Duration::from_millis(290),
            "gave up early: {took:?}"
        );
        assert!(
            took < Duration::from_secs(2),
            "waited past the deadline: {took:?}"
        );

        // Everyone answering ends the wait at once, not at the deadline.
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send("main".to_string()).ok();
        let started = Instant::now();
        let silent = await_answers(
            ["main".to_string()].into_iter().collect(),
            &rx,
            started + Duration::from_secs(5),
        );
        assert!(silent.is_empty());
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn another_program_can_name_a_reminder() {
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--complete-reminder", "R1"])),
            Some(ReminderAsk::Complete("R1".into()))
        );
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--uncomplete-reminder=R2"])),
            Some(ReminderAsk::Uncomplete("R2".into()))
        );
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--delete-reminder", "R4"])),
            Some(ReminderAsk::Delete("R4".into()))
        );
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--delete-reminder=R5"])),
            Some(ReminderAsk::Delete("R5".into()))
        );
        assert_eq!(
            reminder_asked(&args(&[
                "skykeep",
                "--app",
                "reminders",
                "--reminder",
                "R3"
            ])),
            Some(ReminderAsk::Show("R3".into()))
        );
        // No id, or another flag where the id should be: nothing is asked.
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--complete-reminder"])),
            None
        );
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--reminder", "--app", "reminders"])),
            None
        );
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--app", "reminders"])),
            None
        );
    }

    /// Another program asks for an event: a start is needed, an end only when given, and a
    /// time that isn't a number or an end before the start is refused.
    #[test]
    fn another_program_can_make_an_event() {
        assert_eq!(
            event_asked(&args(&[
                "skykeep",
                "--create-event",
                "Dentist",
                "--start",
                "1795000000",
                "--end=1795003600",
                "--calendar",
                "C1",
                "--all-day"
            ])),
            Some(EventAsk::Create(NewEvent {
                title: "Dentist".into(),
                starts_at: 1_795_000_000,
                ends_at: Some(1_795_003_600),
                calendar: Some("C1".into()),
                all_day: true,
            }))
        );
        assert_eq!(
            event_asked(&args(&["skykeep", "--create-event", "x", "--start", "10"])),
            Some(EventAsk::Create(NewEvent {
                title: "x".into(),
                starts_at: 10,
                ends_at: None,
                calendar: None,
                all_day: false,
            }))
        );
        assert_eq!(event_asked(&args(&["skykeep", "--app", "calendar"])), None);
        for bad in [
            vec!["skykeep", "--create-event", "--start", "10"],
            vec!["skykeep", "--create-event", "x"],
            vec!["skykeep", "--create-event", "x", "--start", "tomorrow"],
            vec![
                "skykeep",
                "--create-event",
                "x",
                "--start",
                "10",
                "--end",
                "soon",
            ],
            vec![
                "skykeep",
                "--create-event",
                "x",
                "--start",
                "10",
                "--end",
                "9",
            ],
        ] {
            assert!(
                matches!(event_asked(&args(&bad)), Some(EventAsk::Refused(_))),
                "{bad:?} should be refused"
            );
        }
    }

    /// Another program asks for a note: its text, and a folder only when named.
    #[test]
    fn another_program_can_make_a_note() {
        assert_eq!(
            note_asked(&args(&[
                "skykeep",
                "--create-note",
                "Groceries\nmilk",
                "--folder",
                "F1"
            ])),
            Some(NoteAsk::Create {
                text: "Groceries\nmilk".into(),
                folder: Some("F1".into()),
            })
        );
        assert_eq!(
            note_asked(&args(&["skykeep", "--create-note=--dash"])),
            Some(NoteAsk::Create {
                text: "--dash".into(),
                folder: None,
            })
        );
        assert_eq!(note_asked(&args(&["skykeep", "--app", "notes"])), None);
        for bad in [
            vec!["skykeep", "--create-note"],
            vec!["skykeep", "--create-note", "  "],
            vec!["skykeep", "--create-note", "--folder", "F1"],
        ] {
            assert!(
                matches!(note_asked(&args(&bad)), Some(NoteAsk::Refused(_))),
                "{bad:?} should be refused"
            );
        }
    }

    /// #49: another program asks for a reminder to be made, with the flags the widget sends.
    #[test]
    fn another_program_can_make_a_reminder() {
        assert_eq!(
            reminder_asked(&args(&[
                "skykeep",
                "--create-reminder",
                "Buy milk",
                "--list",
                "L1",
                "--due",
                "1795000000",
                "--all-day",
                "--flagged"
            ])),
            Some(ReminderAsk::Create(NewReminder {
                title: "Buy milk".into(),
                list: Some("L1".into()),
                due_at: Some(1_795_000_000),
                all_day: true,
                flagged: true,
            }))
        );
        // The title after "=", even one that looks like a flag; no list or date: the defaults.
        assert_eq!(
            reminder_asked(&args(&["skykeep", "--create-reminder=--weird title"])),
            Some(ReminderAsk::Create(NewReminder {
                title: "--weird title".into(),
                list: None,
                due_at: None,
                all_day: false,
                flagged: false,
            }))
        );
        // All day only means something with a date.
        assert!(matches!(
            reminder_asked(&args(&["skykeep", "--create-reminder", "x", "--all-day"])),
            Some(ReminderAsk::Create(NewReminder { all_day: false, .. }))
        ));
        // No title, an empty one, or a date that isn't a number: refused, nothing made.
        for bad in [
            vec!["skykeep", "--create-reminder"],
            vec!["skykeep", "--create-reminder="],
            vec!["skykeep", "--create-reminder", "   "],
            vec!["skykeep", "--create-reminder", "x", "--due", "tomorrow"],
        ] {
            assert!(
                matches!(reminder_asked(&args(&bad)), Some(ReminderAsk::Refused(_))),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn another_program_can_edit_a_reminder() {
        assert_eq!(
            reminder_asked(&args(&[
                "skykeep",
                "--edit-reminder",
                "R1",
                "--title",
                "Call bank",
                "--notes",
                "Bring ID",
                "--due",
                "1795000000",
                "--all-day",
                "--flagged",
                "--priority",
                "1",
                "--list",
                "L2"
            ])),
            Some(ReminderAsk::Edit(EditReminder {
                id: "R1".into(),
                title: Some("Call bank".into()),
                notes: Some(Some("Bring ID".into())),
                due_at: Some(Some(1_795_000_000)),
                all_day: Some(true),
                flagged: Some(true),
                priority: Some(1),
                list: Some("L2".into()),
            }))
        );
        assert_eq!(
            reminder_asked(&args(&[
                "skykeep",
                "--edit-reminder=R2",
                "--clear-notes",
                "--clear-due",
                "--no-all-day",
                "--unflagged",
                "--title=--dash"
            ])),
            Some(ReminderAsk::Edit(EditReminder {
                id: "R2".into(),
                title: Some("--dash".into()),
                notes: Some(None),
                due_at: Some(None),
                all_day: Some(false),
                flagged: Some(false),
                priority: None,
                list: None,
            }))
        );
        for bad in [
            vec!["skykeep", "--edit-reminder"],
            vec!["skykeep", "--edit-reminder="],
            vec!["skykeep", "--edit-reminder", "R1"],
            vec!["skykeep", "--edit-reminder", "R1", "--title", "   "],
            vec!["skykeep", "--edit-reminder", "R1", "--due", "tomorrow"],
            vec![
                "skykeep",
                "--edit-reminder",
                "R1",
                "--due",
                "10",
                "--clear-due",
            ],
            vec![
                "skykeep",
                "--edit-reminder",
                "R1",
                "--all-day",
                "--clear-due",
            ],
            vec![
                "skykeep",
                "--edit-reminder",
                "R1",
                "--all-day",
                "--no-all-day",
            ],
            vec![
                "skykeep",
                "--edit-reminder",
                "R1",
                "--notes",
                "a",
                "--clear-notes",
            ],
            vec![
                "skykeep",
                "--edit-reminder",
                "R1",
                "--flagged",
                "--unflagged",
            ],
            vec!["skykeep", "--edit-reminder", "R1", "--priority", "3"],
        ] {
            assert!(
                matches!(reminder_asked(&args(&bad)), Some(ReminderAsk::Refused(_))),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn a_launcher_action_asks_for_a_quick_capture() {
        assert_eq!(
            new_asked(&args(&["skykeep", "--new", "reminder"])),
            Some("reminder")
        );
        assert_eq!(new_asked(&args(&["skykeep", "--new=note"])), Some("note"));
        assert_eq!(
            new_asked(&args(&["skykeep", "--new", "event"])),
            Some("event")
        );
        assert_eq!(new_asked(&args(&["skykeep", "--new", "contact"])), None);
        assert_eq!(new_asked(&args(&["skykeep", "--new"])), None);
        assert_eq!(new_asked(&args(&["skykeep", "--app", "notes"])), None);
    }

    /// What a Start-menu shortcut or a jump-list task says on its command line (taskbar.rs,
    /// packaging/windows) is what the parsers take: every app, and every new thing in its app.
    #[test]
    fn each_launch_line_reaches_what_it_names() {
        for (key, _) in APPS {
            assert_eq!(
                asked(&args(&["skykeep", "--app", launch_name(key)])),
                Some(key)
            );
        }
        for (kind, _, key) in NEW {
            assert_eq!(new_asked(&args(&["skykeep", "--new", kind])), Some(kind));
            assert!(APPS.iter().any(|(k, _)| *k == key));
        }
    }

    /// Windows paths and links, as Explorer and a browser hand them over.
    #[cfg(windows)]
    #[test]
    fn opened_files_are_taken_as_windows_paths_or_uris() {
        let cwd = std::path::Path::new(r"C:\Users\a\Downloads");
        let got = files_asked(
            &args(&[
                "skykeep",
                "invite.ics",
                r"C:\Temp\Card.VCF",
                "file:///C:/Users/a/My%20Events.ics",
                "notes.txt",
            ]),
            cwd,
        );
        assert_eq!(
            got,
            vec![
                std::path::PathBuf::from(r"C:\Users\a\Downloads\invite.ics"),
                std::path::PathBuf::from(r"C:\Temp\Card.VCF"),
                std::path::PathBuf::from("C:/Users/a/My Events.ics"),
            ]
        );
    }

    /// Linux paths and links, as a file manager hands them over.
    #[cfg(not(windows))]
    #[test]
    fn opened_files_are_taken_as_paths_or_uris() {
        let cwd = std::path::Path::new("/home/a/Downloads");
        let got = files_asked(
            &args(&[
                "skykeep",
                "--app",
                "calendar",
                "invite.ics",
                "/tmp/Card.VCF",
                "file:///home/a/My%20Events.ics",
                "notes.txt",
                "https://example.com/x.ics",
            ]),
            cwd,
        );
        assert_eq!(
            got,
            vec![
                std::path::PathBuf::from("/home/a/Downloads/invite.ics"),
                std::path::PathBuf::from("/tmp/Card.VCF"),
                std::path::PathBuf::from("/home/a/My Events.ics"),
            ]
        );
        assert!(files_asked(&args(&["skykeep", "--app", "x.ics"]), cwd).is_empty());
    }

    /// A click on the tray closes Skykeep's window only when it is in front: focused, or
    /// focused until the click took the focus to the panel. Behind other windows, minimized or
    /// hidden, the click brings it forward instead.
    #[test]
    fn a_tray_click_closes_only_a_window_in_front() {
        use std::time::Duration;
        let ms = |n| Some(Duration::from_millis(n));
        assert!(in_front(true, false, true, None));
        assert!(
            in_front(true, false, false, ms(30)),
            "the click took the focus"
        );
        assert!(
            !in_front(true, false, false, ms(5000)),
            "behind other windows"
        );
        assert!(!in_front(true, false, false, None));
        assert!(!in_front(true, true, true, None), "minimized");
        assert!(!in_front(false, false, true, None), "hidden");
    }

    /// A note's window is named for the note alone: an id that is not one, or one too long to
    /// name it whole, opens nothing rather than another note's window.
    #[test]
    fn a_note_window_is_named_for_its_note() {
        let id = "5F2C2B0E-8C1A-4E57-9B1D-0D3A6C9E7F11";
        assert_eq!(
            note_window_label(id).as_deref(),
            Some("note-5F2C2B0E-8C1A-4E57-9B1D-0D3A6C9E7F11")
        );
        assert!(is_note_window(&note_window_label(id).unwrap()));
        assert!(!is_note_window(&label("notes")));
        for refused in ["", "a/b", "a b", "../x", "app-notes?x", "é"] {
            assert_eq!(note_window_label(refused), None, "{refused:?}");
        }
        assert_eq!(note_window_label(&"a".repeat(65)), None);
        assert!(note_window_label(&"a".repeat(64)).is_some());
    }
}
