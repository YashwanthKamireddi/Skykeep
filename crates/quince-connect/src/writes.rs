//! The write tools: each checked against the library and turned into a plan (what it will
//! change, in words for the approval card), then made exactly as Skykeep's own windows make
//! the same change — the same `record_*` call, so it shows at once and reaches Apple through
//! the one outbox, in order, with or without a network. Each outbox entry a write makes is
//! recorded beside its activity line with what undoes it.
//!
//! What is never written: a note or folder someone shares with you (Skykeep doesn't write
//! those), a locked note, guests on an event, or an event that has any or that someone else
//! organises (Apple would email them) — checked here as the library knows it, and once more of
//! the account itself as the change is sent (quince-sync calendar.rs `alone`). Text written has its
//! hidden steering characters taken out, as text read does.
//!
//! What may still reach other people: a reminder list, a calendar, or one of your own notes or
//! folders can be shared out by you. The library keeps whom each reaches, as Apple last said
//! (quince-core sharing.rs). A write into a place known to be the person's alone follows the
//! level they chose; one into a place shared — or not known, never assumed private — is planned
//! with where it reaches ([`Plan::shared`]), and the broker asks the person before it, whatever
//! the connection's Ask First setting, the card saying whom it reaches.
//!
//! The plan is made twice: once to ask, and again under the library's lock right before it is
//! made, so nothing that changed while the person was deciding (a note locked, a list deleted,
//! the connection paused) is written over.

use crate::args::Args;
use crate::guard::visible;
use crate::policy::Verb;
use crate::protocol::ToolError;
use crate::reads::library_error;
use crate::times;
use crate::words::{About, Act, Action, Changed, Consequence, Fact, Field, Priority, Shared};
use jiff::tz::TimeZone;
use quince_core::calendar::Event;
use quince_core::reminders::Reminder;
use quince_core::sharing::{Place, Sharing};
use quince_core::Library;
use quince_icloud::calendar::Scope;
use quince_icloud::reminders::ReminderEdit;
use quince_sync::calendar::{EventSave, CALENDAR};
use quince_sync::notes::NOTES;
use quince_sync::reminders::REMINDERS;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The `app_state` key holding the list a reminder was last added to: where one asked for
/// with no list goes, as Skykeep's quick capture and command line choose.
pub use quince_sync::reminders::LAST_LIST;

/// A write, checked and ready.
#[derive(Debug, Clone)]
pub struct Plan {
    pub service: &'static str,
    pub verb: Verb,
    /// Where it adds (a list, a folder, a calendar), by id and name: what "allow adding to
    /// Groceries for this chat" is scoped to.
    pub into: Option<(String, String)>,
    /// What it does, in parts (words.rs): the card's title and Activity's line, each said in
    /// the reader's language; [`Plan::wants`] and [`Plan::did`] say it in English.
    pub action: Action,
    /// Every item, as the approval card lists them.
    pub items: Vec<Item>,
    /// Where it writes, when that place is shared with other people or may be ("Groceries",
    /// shared with 2 people): the card says so, and the write always asks first. `None` when
    /// every place it writes into is known to be the person's alone.
    pub shared: Option<Shared>,
    /// Whether it can be taken back, where the person should know before allowing it.
    pub consequence: Option<Consequence>,
    /// For a change to what is already there: all of it as it was when planned, which must be
    /// what it still is when the change is made.
    before: Option<String>,
    steps: Vec<Step>,
}

impl Plan {
    /// Whether this plan, made again right before writing, is the same change as `allowed`,
    /// for what the person saw: and where it writes reaches no wider than when it was allowed
    /// — a change that went ahead without asking because its place was the person's alone, or
    /// one allowed for a list shared with 2, isn't written once it reaches more.
    #[must_use]
    pub fn same_as(&self, allowed: &Plan) -> bool {
        self.service == allowed.service
            && self.verb == allowed.verb
            && self.into == allowed.into
            && self.items == allowed.items
            && self.action == allowed.action
            && self.before == allowed.before
            && self.reach_rank() <= allowed.reach_rank()
    }

    /// How widely where it writes reaches, for comparing two plans of one change: the
    /// person's alone, then not known, then people (more is wider; uncounted widest of them),
    /// then anyone with the link.
    #[must_use]
    pub fn reach_rank(&self) -> u64 {
        match &self.shared {
            None => 0,
            Some(Shared { reach: None, .. }) => 1,
            Some(Shared {
                reach: Some(Sharing::People { count: Some(n) }),
                ..
            }) => 2 + u64::from(*n),
            Some(Shared {
                reach: Some(Sharing::People { count: None }),
                ..
            }) => u64::MAX - 1,
            Some(Shared {
                reach: Some(Sharing::Public),
                ..
            }) => u64::MAX,
            // Never planned: a place that is the person's alone is left out of `shared`.
            Some(Shared {
                reach: Some(Sharing::Private),
                ..
            }) => 1,
        }
    }

    /// Whether everything is already as asked: there is nothing to write, so nothing to ask.
    #[must_use]
    pub fn nothing(&self) -> bool {
        self.steps.iter().all(|s| matches!(s, Step::Nothing { .. }))
    }

    /// What the program wants, in English, after "wants to": "add 3 reminders to Groceries".
    #[must_use]
    pub fn wants(&self) -> String {
        self.action.wants()
    }

    /// What it did, in English, for the program: "added “Milk” to Groceries".
    #[must_use]
    pub fn did(&self) -> String {
        self.action.did()
    }
}

/// One item a write touches, for the person to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub title: String,
    /// One line under the title, in English: a due date, a time, or how much text is added.
    pub detail: Option<String>,
    /// The same line in parts, for the window to say in its reader's language.
    pub about: Option<About>,
    /// The whole text added, for the card to show when opened up: never only its start.
    pub full: Option<String>,
}

/// How much text an item adds, in parts.
fn adds_about(text: &str) -> About {
    About::Adds {
        characters: i64::try_from(text.chars().count()).unwrap_or(i64::MAX),
    }
}

/// "adds 12,400 characters".
fn adds(text: &str) -> String {
    let n = text.chars().count();
    let mut digits = n.to_string();
    let mut grouped = String::new();
    while digits.len() > 3 {
        let tail = digits.split_off(digits.len() - 3);
        grouped = format!(",{tail}{grouped}");
    }
    if n == 1 {
        "adds 1 character".into()
    } else {
        format!("adds {digits}{grouped} characters")
    }
}

#[derive(Debug, Clone)]
enum Step {
    CreateReminder(quince_sync::reminders::Create),
    Tick {
        guid: String,
        done: bool,
    },
    CreateNote {
        folder: Option<String>,
        text: String,
    },
    AppendNote {
        guid: String,
        appended: String,
    },
    CreateEvent(Box<Event>),
    EditReminder {
        guid: String,
        edit: Box<ReminderEdit>,
    },
    DeleteReminder {
        guid: String,
    },
    /// The event as it will be.
    SaveEvent {
        event: Box<Event>,
        scope: Option<Scope>,
    },
    DeleteEvent {
        guid: String,
        scope: Option<Scope>,
    },
    /// Already as asked.
    Nothing {
        guid: String,
        title: String,
    },
}

/// What undoes one outbox entry a write made, kept beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Undo {
    ReminderCreate {
        made: ReminderMade,
    },
    Tick {
        done: bool,
        completed_at: Option<i64>,
        due_at: Option<i64>,
    },
    NoteCreate {
        body: String,
    },
    NoteAppend {
        appended: String,
    },
    EventCreate {
        made: EventMade,
    },
    /// Every field as it was before the change and as the change left it: those that differ are
    /// what it wrote.
    ReminderEdit {
        was: ReminderFields,
        now: ReminderFields,
    },
    ReminderDelete {
        deleted: Box<quince_sync::reminders::Delete>,
    },
    EventEdit {
        was: Box<Event>,
        now: Box<Event>,
        scope: Option<Scope>,
    },
    /// Every stored event the delete took, as they were.
    EventDelete {
        events: Vec<Event>,
    },
}

/// One thing a write made: the item, and the outbox entry it made or joined (none when there
/// was nothing to change, a reminder already ticked).
#[derive(Debug, Clone)]
pub struct Made {
    pub id: String,
    pub title: String,
    pub entry: Option<Entry>,
}

/// An outbox entry a write made or joined.
#[derive(Debug, Clone)]
pub struct Entry {
    pub outbox_id: i64,
    pub service: String,
    pub kind: String,
    pub payload: String,
    /// Made by this write, rather than joined to one already waiting (the person's own typing).
    pub own: bool,
    pub undo: Undo,
}

fn bad(code: &str, message: impl Into<String>, next: impl Into<String>) -> ToolError {
    ToolError::new(code, message, next)
}

/// Whom `guid`, a place of the kind `place`, reaches besides the person; `None` not known.
fn reach(library: &Library, place: Place, guid: &str) -> Result<Option<Sharing>, ToolError> {
    library.sharing(place, guid).map_err(|e| library_error(&e))
}

/// A title cut to what a card or a sentence can hold.
fn short(title: &str) -> String {
    let t: String = title
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(80)
        .collect();
    if t.trim().is_empty() {
        "Untitled".into()
    } else {
        t
    }
}

/// Check the write tool `tool` against `library` and plan it.
pub fn plan(
    library: &Library,
    tool: &str,
    args: &Args,
    zone: &TimeZone,
    new_event_id: &dyn Fn(&str) -> String,
) -> Result<Plan, ToolError> {
    match tool {
        "reminders_create" => reminders_create(library, args, zone),
        "reminders_complete" => reminders_complete(library, args),
        "reminders_update" => reminders_update(library, args, zone),
        "reminders_delete" => reminders_delete(library, args),
        "notes_create" => notes_create(library, args),
        "notes_append" => notes_append(library, args),
        "calendar_create_event" => calendar_create_event(library, args, zone, new_event_id),
        "calendar_update_event" => calendar_update_event(library, args, zone),
        "calendar_delete_event" => calendar_delete_event(library, args, zone),
        other => Err(bad(
            "unknown_tool",
            format!("There is no write tool called {other}."),
            "List the tools again and use one of those.",
        )),
    }
}

/// The list a reminder asked for goes in: the one named, which must be in use; else the one
/// last added to, if still in use; else the first in use — as `--create-reminder` chooses.
fn list_for(library: &Library, asked: Option<&str>) -> Result<(String, String), ToolError> {
    let lists: Vec<_> = library
        .reminder_lists()
        .map_err(|e| library_error(&e))?
        .into_iter()
        .filter(|l| l.enabled)
        .collect();
    let named = |id: &str| lists.iter().find(|l| l.guid == id);
    let found = match asked {
        Some(id) => named(id).ok_or_else(|| {
            bad(
                "not_found",
                format!("No list in use has the id {id}."),
                "Call reminders_list to see the lists and their ids.",
            )
        })?,
        None => {
            let last = library.state(LAST_LIST).ok().flatten();
            last.as_deref()
                .and_then(named)
                .or_else(|| lists.first())
                .ok_or_else(|| {
                    bad(
                        "no_list",
                        "This iCloud account has no reminder lists yet.",
                        "Ask the person to make a list in Reminders first.",
                    )
                })?
        }
    };
    Ok((found.guid.clone(), visible(&found.title)))
}

fn no_title() -> ToolError {
    bad(
        "bad_argument",
        "A title of 1 to 1,000 characters is needed.",
        "Give it a short title.",
    )
}

/// A title given, its hidden characters and outer spaces taken out.
fn title_given(args: &Args) -> Result<Option<String>, ToolError> {
    let Some(title) = args.opt_text("title")? else {
        return Ok(None);
    };
    let title = visible(title.trim());
    if title.trim().is_empty() || title.chars().count() > 1000 {
        return Err(no_title());
    }
    Ok(Some(title))
}

/// A text given, of at most `most` characters, its hidden characters taken out.
fn text_given(args: &Args, name: &str, most: usize) -> Result<Option<String>, ToolError> {
    let text = args
        .opt_text(name)?
        .map(|t| visible(&t))
        .filter(|t| !t.trim().is_empty());
    if text.as_ref().is_some_and(|t| t.chars().count() > most) {
        return Err(bad(
            "too_long",
            format!("{name} can hold up to {most} characters."),
            "Shorten it, or put the text in a note with notes_create.",
        ));
    }
    Ok(text)
}

/// A due date given: when, and whether it is a day rather than a time. A day is kept at that
/// day's midnight UTC, as Apple keeps it.
fn due_given(args: &Args) -> Result<Option<(i64, bool)>, ToolError> {
    let Some(due) = args.opt_text("due")? else {
        return Ok(None);
    };
    Ok(Some(match times::parse_day(&due) {
        Some(day) => (
            times::midnight(day, &TimeZone::UTC)
                .map_err(|e| bad("bad_argument", e, "Give due as a date like 2026-12-15."))?,
            true,
        ),
        None => (
            times::parse_instant(&due, "due")
                .map_err(|e| bad("bad_argument", e, "Call again with due in that form."))?,
            false,
        ),
    }))
}

/// The fields a change takes away (`clear`), each one of `from` and not also given a new value.
fn cleared(args: &Args, from: &'static [&'static str]) -> Result<Vec<&'static str>, ToolError> {
    if args.0.get("clear").is_none_or(Value::is_null) {
        return Ok(Vec::new());
    }
    let gone = args.list("clear", 0, from.len(), |v| {
        from.iter()
            .find(|f| Some(**f) == v.as_str())
            .copied()
            .ok_or_else(|| {
                bad(
                    "bad_argument",
                    format!("clear takes only {}.", from.join(" and ")),
                    "Leave the other fields as they are, or give them a new value.",
                )
            })
    })?;
    for name in &gone {
        if args.opt_text(name)?.is_some() {
            return Err(bad(
                "bad_argument",
                format!("{name} is both given and cleared."),
                format!("Give {name} a value, or name it in clear, not both."),
            ));
        }
    }
    Ok(gone)
}

/// A long text on the card, cut: the whole of what is written is under it, opened up.
fn on_card(text: &str) -> String {
    const LONG: usize = 200;
    if text.chars().count() <= LONG {
        return text.to_string();
    }
    let start: String = text.chars().take(LONG).collect();
    format!("{}…", start.trim_end())
}

fn text_fact(text: Option<&str>) -> Fact {
    text.filter(|t| !t.trim().is_empty())
        .map_or(Fact::None, |t| Fact::Text {
            text: on_card(&visible(t)),
        })
}

/// A field on the card, where it changes.
fn changed(changes: &mut Vec<Changed>, field: Field, differs: bool, from: Fact, to: Fact) {
    if differs {
        changes.push(Changed { field, from, to });
    }
}

/// An item as the card lists an update: each field from what it is to what it will be, and
/// under it, whole, the new notes and any other new text the card cuts. Nothing is written that
/// the person can't see before allowing it.
fn updated(
    title: &str,
    changes: Vec<Changed>,
    texts: &[(Field, Option<&str>)],
    zone: &TimeZone,
) -> Item {
    let whole: Vec<&str> = texts
        .iter()
        .filter(|(field, _)| changes.iter().any(|c| c.field == *field))
        .filter_map(|(field, text)| text.map(|t| (*field, t)))
        .filter(|(field, text)| *field == Field::Notes || on_card(text) != *text)
        .map(|(_, text)| text)
        .collect();
    let full = (!whole.is_empty()).then(|| whole.join("\n\n"));
    let detail = changes
        .iter()
        .map(|c| c.english(zone))
        .collect::<Vec<_>>()
        .join("; ");
    Item {
        title: short(&visible(title)),
        detail: Some(detail),
        about: Some(About::Changes { changes }),
        full,
    }
}

fn nothing_given(takes: &str) -> ToolError {
    bad(
        "bad_argument",
        "Nothing to change was given.",
        format!("Give at least one of {takes}."),
    )
}

/// What of a reminder a connected app can change, to tell what it changed from what was
/// changed since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderFields {
    title: String,
    notes: Option<String>,
    due_at: Option<i64>,
    all_day: bool,
    flagged: bool,
    priority: i64,
    list: String,
    parent: Option<String>,
}

impl ReminderFields {
    fn of(r: &Reminder) -> Self {
        Self {
            title: r.title.clone(),
            notes: r.notes.clone().filter(|n| !n.is_empty()),
            due_at: r.due_at,
            all_day: r.all_day && r.due_at.is_some(),
            flagged: r.flagged,
            priority: Priority::of_apple(r.priority).apple(),
            list: r.list_guid.clone(),
            parent: r.parent_guid.clone(),
        }
    }

    fn due(&self) -> (Option<i64>, bool) {
        (self.due_at, self.all_day)
    }

    /// The edit that takes a reminder from here to `to`: only the fields that differ, so what
    /// it holds beside them (its repeat above all) is left as Apple has it.
    fn edit_to(&self, to: &Self) -> ReminderEdit {
        let moved = self.list != to.list;
        ReminderEdit {
            title: (self.title != to.title).then(|| to.title.clone()),
            notes: (self.notes != to.notes).then(|| to.notes.clone()),
            due_at: (self.due() != to.due()).then_some(to.due_at),
            all_day: (self.due() != to.due()).then_some(to.all_day),
            flagged: (self.flagged != to.flagged).then_some(to.flagged),
            priority: (self.priority != to.priority).then_some(to.priority),
            list_guid: moved.then(|| to.list.clone()),
            parent_guid: (self.parent != to.parent).then(|| to.parent.clone()),
            completed: None,
        }
    }

    /// From here, what a change made of `was` into `now` is put back to: each field it changed
    /// that still holds what it wrote. And whether every one of them does.
    fn put_back(&self, was: &Self, now: &Self) -> (Self, bool) {
        let (mut to, mut whole) = (self.clone(), true);
        macro_rules! back {
            ($($f:ident),*) => {
                if ($(&was.$f,)*) != ($(&now.$f,)*) {
                    if ($(&self.$f,)*) == ($(&now.$f,)*) {
                        $(to.$f.clone_from(&was.$f);)*
                    } else {
                        whole = false;
                    }
                }
            };
        }
        back!(title);
        back!(notes);
        back!(due_at, all_day);
        back!(flagged);
        back!(priority);
        back!(list, parent);
        (to, whole)
    }
}

/// Reminders' lists in use, by id and name: a reminder in a list turned off is not there for a
/// connection.
fn lists_in_use(library: &Library) -> Result<Vec<(String, String)>, ToolError> {
    Ok(library
        .reminder_lists()
        .map_err(|e| library_error(&e))?
        .into_iter()
        .filter(|l| l.enabled)
        .map(|l| (l.guid, visible(&l.title)))
        .collect())
}

/// The reminder `id`, in a list in use, and that list's name.
fn reminder_named(
    library: &Library,
    lists: &[(String, String)],
    id: &str,
) -> Result<(Reminder, String), ToolError> {
    library
        .reminder(id)
        .map_err(|e| library_error(&e))?
        .and_then(|r| {
            let list = lists.iter().find(|(g, _)| *g == r.list_guid)?.1.clone();
            Some((r, list))
        })
        .ok_or_else(|| {
            bad(
                "not_found",
                format!("No reminder has the id {id}."),
                "Call reminders_list and use the ids it gives.",
            )
        })
}

/// Whom each list, once, reaches besides the person.
fn lists_reach(
    library: &Library,
    lists: Vec<(String, String)>,
) -> Result<Vec<(String, Option<Sharing>)>, ToolError> {
    let mut seen: Vec<String> = Vec::new();
    let mut places = Vec::new();
    for (id, title) in lists {
        if !seen.contains(&id) {
            places.push((title, reach(library, Place::ReminderList, &id)?));
            seen.push(id);
        }
    }
    Ok(places)
}

fn reminders_update(library: &Library, args: &Args, zone: &TimeZone) -> Result<Plan, ToolError> {
    const FIELDS: &[&str] = &[
        "id", "title", "notes", "due", "flagged", "priority", "list", "clear",
    ];
    let lists = lists_in_use(library)?;
    let (mut items, mut steps) = (Vec::new(), Vec::new());
    let mut before: Vec<ReminderFields> = Vec::new();
    let mut into: Vec<(String, String)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for v in args.list("reminders", 1, 25, |v| Ok(v.clone()))? {
        let one = Args(&v);
        one.only(FIELDS)?;
        if !FIELDS[1..]
            .iter()
            .any(|f| v.get(f).is_some_and(|x| !x.is_null()))
        {
            return Err(nothing_given(
                "title, notes, due, flagged, priority, list and clear",
            ));
        }
        let id = one.text("id")?;
        if seen.contains(&id) {
            return Err(bad(
                "bad_argument",
                format!("The reminder {id} is given twice."),
                "Give each reminder once, with every change to it.",
            ));
        }
        let (r, list_title) = reminder_named(library, &lists, &id)?;
        let was = ReminderFields::of(&r);
        let mut to = was.clone();
        let gone = cleared(&one, &["due", "notes"])?;
        if let Some(title) = title_given(&one)? {
            to.title = title;
        }
        if let Some(notes) = text_given(&one, "notes", 10_000)? {
            to.notes = Some(notes);
        } else if gone.contains(&"notes") {
            to.notes = None;
        }
        if let Some((at, all_day)) = due_given(&one)? {
            (to.due_at, to.all_day) = (Some(at), all_day);
        } else if gone.contains(&"due") && was.due_at.is_some() {
            // A repeat counts from its date: without one there is nothing to repeat.
            if crate::reads::repeats(library, &r)? {
                return Err(bad(
                    "repeats",
                    format!("“{}” repeats, and taking its date away would end the repeat.", short(&visible(&r.title))),
                    "Give it a new due date, which keeps the repeat, or ask the person to stop the repeat in Reminders.",
                ));
            }
            (to.due_at, to.all_day) = (None, false);
        }
        if let Some(flagged) = one.flag("flagged")? {
            to.flagged = flagged;
        }
        if let Some(word) = one.one_of("priority", Priority::WORDS)? {
            to.priority = Priority::named(word).apple();
        }
        let mut to_title = list_title.clone();
        if let Some(list) = one.opt_text("list")? {
            to_title = lists
                .iter()
                .find(|(g, _)| *g == list)
                .map(|(_, t)| t.clone())
                .ok_or_else(|| {
                    bad(
                        "not_found",
                        format!("No list in use has the id {list}."),
                        "Call reminders_list to see the lists and their ids.",
                    )
                })?;
            if quince_core::dav::account_of(&list) != quince_core::dav::account_of(&was.list) {
                return Err(bad(
                    "other_account",
                    format!("{to_title} is in another account, and a reminder can't be moved between accounts."),
                    "Move it to a list of the same account, or add a new reminder there with reminders_create.",
                ));
            }
            if list != was.list {
                // Moved on its own, a subtask leaves its parent, as on the phone.
                to.parent = None;
                to.list = list;
            }
        }
        let day = |f: &ReminderFields| {
            f.due_at.map_or(Fact::None, |at| Fact::Day {
                at,
                all_day: f.all_day,
            })
        };
        let level = |f: &ReminderFields| Fact::Priority {
            level: Priority::of_apple(f.priority),
        };
        let mut c = Vec::new();
        changed(
            &mut c,
            Field::Title,
            was.title != to.title,
            text_fact(Some(&was.title)),
            text_fact(Some(&to.title)),
        );
        changed(
            &mut c,
            Field::Notes,
            was.notes != to.notes,
            text_fact(was.notes.as_deref()),
            text_fact(to.notes.as_deref()),
        );
        changed(
            &mut c,
            Field::Due,
            was.due() != to.due(),
            day(&was),
            day(&to),
        );
        changed(
            &mut c,
            Field::Flag,
            was.flagged != to.flagged,
            Fact::Flag { on: was.flagged },
            Fact::Flag { on: to.flagged },
        );
        changed(
            &mut c,
            Field::Priority,
            was.priority != to.priority,
            level(&was),
            level(&to),
        );
        changed(
            &mut c,
            Field::List,
            was.list != to.list,
            text_fact(Some(&list_title)),
            text_fact(Some(&to_title)),
        );
        into.push((was.list.clone(), list_title));
        into.push((to.list.clone(), to_title));
        steps.push(if was == to {
            Step::Nothing {
                guid: id.clone(),
                title: visible(&r.title),
            }
        } else {
            Step::EditReminder {
                guid: id.clone(),
                edit: Box::new(was.edit_to(&to)),
            }
        });
        items.push(updated(
            &r.title,
            c,
            &[
                (Field::Title, Some(&to.title)),
                (Field::Notes, to.notes.as_deref()),
            ],
            zone,
        ));
        before.push(was);
        seen.push(id);
    }
    Ok(Plan {
        service: REMINDERS,
        verb: Verb::Edit,
        shared: Shared::of(lists_reach(library, into)?, false),
        into: None,
        action: reminders_action(Act::ReminderUpdate, Verb::Edit, &items),
        items,
        consequence: None,
        before: serde_json::to_string(&before).ok(),
        steps,
    })
}

fn reminders_action(act: Act, verb: Verb, items: &[Item]) -> Action {
    Action {
        act,
        service: REMINDERS.into(),
        verb: verb.as_str().into(),
        count: i64::try_from(items.len()).unwrap_or(i64::MAX),
        title: (items.len() == 1).then(|| short(&items[0].title)),
        place: None,
    }
}

fn reminders_delete(library: &Library, args: &Args) -> Result<Plan, ToolError> {
    let ids = args.list("ids", 1, 25, |v| {
        v.as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .ok_or_else(|| {
                bad(
                    "bad_argument",
                    "ids takes reminder ids.",
                    "Use ids from reminders_list.",
                )
            })
    })?;
    let lists = lists_in_use(library)?;
    let (mut items, mut steps) = (Vec::new(), Vec::new());
    let mut before: Vec<ReminderFields> = Vec::new();
    let mut into: Vec<(String, String)> = Vec::new();
    let mut seen: Vec<&String> = Vec::new();
    for id in &ids {
        let (r, list) = reminder_named(library, &lists, id)?;
        // A subtask whose own reminder goes too goes with it.
        let with_parent = r.parent_guid.as_ref().is_some_and(|p| ids.contains(p));
        if seen.contains(&id) || with_parent {
            continue;
        }
        seen.push(id);
        let subtasks: Vec<String> = library
            .subtasks_of(id)
            .map_err(|e| library_error(&e))?
            .iter()
            .map(|c| visible(&c.title))
            .collect();
        let detail = match subtasks.len() {
            0 => list.clone(),
            1 => format!("{list}; its subtask goes with it"),
            n => format!("{list}; its {n} subtasks go with it"),
        };
        items.push(Item {
            title: short(&visible(&r.title)),
            detail: Some(detail),
            about: Some(About::Goes {
                place: list.clone(),
                subtasks: i64::try_from(subtasks.len()).unwrap_or(i64::MAX),
            }),
            full: (!subtasks.is_empty()).then(|| subtasks.join("\n")),
        });
        before.push(ReminderFields::of(&r));
        into.push((r.list_guid, list));
        steps.push(Step::DeleteReminder { guid: id.clone() });
    }
    Ok(Plan {
        service: REMINDERS,
        verb: Verb::Delete,
        shared: Shared::of(lists_reach(library, into)?, false),
        into: None,
        action: reminders_action(Act::ReminderDelete, Verb::Delete, &items),
        items,
        consequence: Some(Consequence::UndoInActivity),
        before: serde_json::to_string(&before).ok(),
        steps,
    })
}

fn reminders_create(library: &Library, args: &Args, zone: &TimeZone) -> Result<Plan, ToolError> {
    let (list, list_title) = list_for(library, args.opt_text("list")?.as_deref())?;
    let wanted = args.list("reminders", 1, 25, |v| {
        let one = Args(v);
        one.only(&["title", "notes", "due", "flagged", "priority"])?;
        let title = title_given(&one)?.ok_or_else(no_title)?;
        let due = due_given(&one)?;
        Ok(quince_sync::reminders::Create {
            list_guid: list.clone(),
            title,
            due_at: due.map(|(at, _)| at),
            all_day: due.map(|(_, all_day)| all_day),
            flagged: Some(one.flag("flagged")?.unwrap_or(false)),
            notes: text_given(&one, "notes", 10_000)?,
            priority: one
                .one_of("priority", Priority::WORDS)?
                .map(|w| Priority::named(w).apple()),
        })
    })?;
    let items = wanted
        .iter()
        .map(|c| {
            let due = c.due_at.map(|at| (at, c.all_day == Some(true)));
            Item {
                title: c.title.clone(),
                detail: due.map(|(d, all_day)| {
                    if all_day {
                        format!("Due {}", times::day_in(d, &TimeZone::UTC))
                    } else {
                        format!("Due {}", times::instant_in(d, zone))
                    }
                }),
                about: due.map(|(at, all_day)| About::Due { at, all_day }),
                full: c.notes.clone(),
            }
        })
        .collect::<Vec<_>>();
    let action = Action {
        act: Act::ReminderAdd,
        service: REMINDERS.into(),
        verb: Verb::Create.as_str().into(),
        count: i64::try_from(wanted.len()).unwrap_or(i64::MAX),
        title: (wanted.len() == 1).then(|| short(&wanted[0].title)),
        place: Some(list_title.clone()),
    };
    let reaches = reach(library, Place::ReminderList, &list)?;
    Ok(Plan {
        service: REMINDERS,
        verb: Verb::Create,
        shared: Shared::of(vec![(list_title.clone(), reaches)], false),
        into: Some((list.clone(), list_title)),
        action,
        items,
        consequence: None,
        before: None,
        steps: wanted.into_iter().map(Step::CreateReminder).collect(),
    })
}

fn reminders_complete(library: &Library, args: &Args) -> Result<Plan, ToolError> {
    let done = args.flag("done")?.unwrap_or(true);
    let ids = args.list("ids", 1, 50, |v| {
        v.as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .ok_or_else(|| {
                bad(
                    "bad_argument",
                    "ids takes reminder ids.",
                    "Use ids from reminders_list.",
                )
            })
    })?;
    let mut steps = Vec::new();
    let mut items = Vec::new();
    // Which day of a repeating one it is for: ticked by the person while this waited, it has
    // moved on, and its next day is not what they are allowing.
    let mut before = Vec::new();
    // Each list a reminder is in, once, by id and name.
    let mut lists: Vec<(String, String)> = Vec::new();
    // Lists in use only: a reminder in a list turned off is not there for a connection, as
    // for reading it or adding to its list.
    let titles: Vec<(String, String)> = library
        .reminder_lists()
        .map_err(|e| library_error(&e))?
        .into_iter()
        .filter(|l| l.enabled)
        .map(|l| (l.guid, visible(&l.title)))
        .collect();
    for id in ids {
        let r = library
            .reminder(&id)
            .map_err(|e| library_error(&e))?
            .filter(|r| titles.iter().any(|(g, _)| *g == r.list_guid))
            .ok_or_else(|| {
                bad(
                    "not_found",
                    format!("No reminder has the id {id}."),
                    "Call reminders_list and use the ids it gives.",
                )
            })?;
        if steps
            .iter()
            .any(|s| matches!(s, Step::Tick { guid, .. } if *guid == id))
        {
            continue;
        }
        let list = titles
            .iter()
            .find(|(g, _)| *g == r.list_guid)
            .map_or_else(|| "Reminders".to_string(), |(_, t)| t.clone());
        if !lists.iter().any(|(id, _)| *id == r.list_guid) {
            lists.push((r.list_guid.clone(), list.clone()));
        }
        items.push(Item {
            title: visible(&r.title),
            about: Some(About::InList {
                place: list.clone(),
            }),
            detail: Some(list),
            full: None,
        });
        before.push((r.due_at, r.completed_at));
        steps.push(Step::Tick { guid: id, done });
    }
    let action = Action {
        act: if done {
            Act::ReminderComplete
        } else {
            Act::ReminderUncomplete
        },
        service: REMINDERS.into(),
        verb: Verb::Complete.as_str().into(),
        count: i64::try_from(items.len()).unwrap_or(i64::MAX),
        title: (items.len() == 1).then(|| short(&items[0].title)),
        place: None,
    };
    let places = lists
        .into_iter()
        .map(|(id, title)| Ok((title, reach(library, Place::ReminderList, &id)?)))
        .collect::<Result<Vec<_>, ToolError>>()?;
    Ok(Plan {
        service: REMINDERS,
        verb: Verb::Complete,
        shared: Shared::of(places, false),
        into: None,
        action,
        items,
        consequence: None,
        before: serde_json::to_string(&before).ok(),
        steps,
    })
}

/// The folder a note asked for goes in: one this library holds, not Recently Deleted and not
/// one someone shares; none named, Notes' default folder.
fn folder_for(
    library: &Library,
    asked: Option<&str>,
) -> Result<(Option<String>, String), ToolError> {
    let folders = library.note_folders().map_err(|e| library_error(&e))?;
    match asked {
        None | Some(quince_icloud::notes::DEFAULT_FOLDER) => Ok((None, "Notes".into())),
        Some(quince_core::notes::TRASH_FOLDER) => Err(bad(
            "bad_argument",
            "A note can't be made in Recently Deleted.",
            "Leave folder out, or use a folder id from skykeep_status.",
        )),
        Some(id) if quince_core::notes::is_shared(id) => Err(bad(
            "shared",
            "That folder is shared with you by someone else, and Skykeep doesn't write into notes others share.",
            "Leave folder out to add the note to the person's own Notes.",
        )),
        Some(id) => folders
            .iter()
            .find(|f| f.guid == id)
            .map(|f| (Some(id.to_string()), visible(&f.title)))
            .ok_or_else(|| {
                bad(
                    "not_found",
                    format!("No Notes folder has the id {id}."),
                    "Call skykeep_status to see the folders and their ids.",
                )
            }),
    }
}

fn notes_create(library: &Library, args: &Args) -> Result<Plan, ToolError> {
    let text = visible(&args.text("text")?);
    if text.chars().count() > 100_000 {
        return Err(bad(
            "too_long",
            "A note added this way can hold up to 100,000 characters.",
            "Split the text into several notes.",
        ));
    }
    let (folder, folder_title) = folder_for(library, args.opt_text("folder")?.as_deref())?;
    let (title, _) = quince_icloud::notes::title_and_snippet(&text);
    let title = short(&title);
    let folder_id = folder
        .clone()
        .unwrap_or_else(|| quince_icloud::notes::DEFAULT_FOLDER.into());
    let reaches = reach(library, Place::NoteFolder, &folder_id)?;
    Ok(Plan {
        service: NOTES,
        verb: Verb::Create,
        shared: Shared::of(vec![(folder_title.clone(), reaches)], false),
        into: Some((folder_id, folder_title.clone())),
        action: Action {
            act: Act::NoteAdd,
            service: NOTES.into(),
            verb: Verb::Create.as_str().into(),
            count: 1,
            title: Some(title.clone()),
            place: Some(folder_title.clone()),
        },
        items: vec![Item {
            title,
            detail: Some(adds(&text)),
            about: Some(adds_about(&text)),
            full: Some(text.clone()),
        }],
        consequence: None,
        before: None,
        steps: vec![Step::CreateNote { folder, text }],
    })
}

fn notes_append(library: &Library, args: &Args) -> Result<Plan, ToolError> {
    let id = args.text("id")?;
    let text = visible(&args.text("text")?);
    let note = library
        .note(&id)
        .map_err(|e| library_error(&e))?
        .filter(|n| n.folder_guid.as_deref() != Some(quince_core::notes::TRASH_FOLDER))
        .ok_or_else(|| {
            bad(
                "not_found",
                format!("No note has the id {id}."),
                "Find the note with notes_search and use the id it gives.",
            )
        })?;
    if note.locked {
        return Err(bad(
            "locked",
            "This note is locked, and Skykeep never changes a locked note for another app.",
            "Ask the person to add the text in Notes themselves.",
        ));
    }
    if quince_core::notes::is_shared(&id) || note.shared_by.is_some() {
        return Err(bad(
            "shared",
            "Someone else shares this note with the person, and Skykeep doesn't write into notes others share: what is written there reaches them.",
            "Add a new note with notes_create instead.",
        ));
    }
    if !note.editable {
        return Err(bad(
            "read_only",
            "This note holds formatting Skykeep can't rewrite safely, so it stays read-only.",
            "Add a new note with notes_create instead.",
        ));
    }
    let body = library
        .note_body(&id)
        .map_err(|e| library_error(&e))?
        .unwrap_or_default();
    if body.chars().count() + text.chars().count() > 1_000_000 {
        return Err(bad(
            "too_long",
            "The note would be too long.",
            "Add a new note instead.",
        ));
    }
    let appended = if body.is_empty() || body.ends_with('\n') {
        text.clone()
    } else {
        format!("\n{text}")
    };
    let title = short(&visible(&note.title));
    let reaches = reach(library, Place::Note, &id)?;
    Ok(Plan {
        service: NOTES,
        verb: Verb::Edit,
        shared: Shared::of(vec![(title.clone(), reaches)], true),
        into: None,
        action: Action {
            act: Act::NoteAppend,
            service: NOTES.into(),
            verb: Verb::Edit.as_str().into(),
            count: 1,
            title: Some(title.clone()),
            place: None,
        },
        items: vec![Item {
            title,
            detail: Some(adds(&text)),
            about: Some(adds_about(&text)),
            full: Some(text.clone()),
        }],
        consequence: None,
        before: None,
        steps: vec![Step::AppendNote { guid: id, appended }],
    })
}

fn calendar_create_event(
    library: &Library,
    args: &Args,
    zone: &TimeZone,
    new_event_id: &dyn Fn(&str) -> String,
) -> Result<Plan, ToolError> {
    let title = title_given(args)?.ok_or_else(no_title)?;
    let location = text_given(args, "location", 1_000)?;
    let notes = text_given(args, "notes", 10_000)?;
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    let writable = || calendars.iter().filter(|c| c.writable);
    let calendar = match args.opt_text("calendar")? {
        Some(id) => writable().find(|c| c.guid == id).ok_or_else(|| {
            bad(
                "not_found",
                format!("No calendar you can add to has the id {id}."),
                "Call calendar_events to see the calendars; use one with writable true.",
            )
        })?,
        None => writable()
            .find(|c| c.is_default)
            .or_else(|| writable().next())
            .ok_or_else(|| {
                bad(
                    "no_calendar",
                    "This iCloud account has no calendar that takes new events.",
                    "Ask the person to make a calendar in Calendar first.",
                )
            })?,
    };
    let all_day = args.flag("allDay")?.unwrap_or(false);
    let start = args.text("start")?;
    let end = args.opt_text("end")?;
    let (starts_at, ends_at, when) = if all_day {
        let day = |s: &str, field: &str| {
            times::parse_day(s).ok_or_else(|| {
                bad(
                    "bad_argument",
                    format!("With allDay, {field} is a date like 2026-12-15, not \"{s}\"."),
                    format!("Call again with {field} as a plain date."),
                )
            })
        };
        let first = day(&start, "start")?;
        let last = match &end {
            Some(e) => day(e, "end")?,
            None => first,
        };
        if last < first {
            return Err(bad(
                "bad_argument",
                "An event can't end before it starts.",
                "Give an end on or after the start.",
            ));
        }
        let after = last
            .tomorrow()
            .map_err(|e| bad("bad_argument", e.to_string(), "Use a nearer date."))?;
        let at =
            |d| times::midnight(d, zone).map_err(|e| bad("bad_argument", e, "Use another date."));
        (at(first)?, at(after)?, format!("{first}"))
    } else {
        let parse = |s: &str, field: &str| {
            times::parse_instant(s, field)
                .map_err(|e| bad("bad_argument", e, "Call again with the time in that form."))
        };
        let starts_at = parse(&start, "start")?;
        let ends_at = match &end {
            Some(e) => parse(e, "end")?,
            None => starts_at + 3600,
        };
        if ends_at < starts_at {
            return Err(bad(
                "bad_argument",
                "An event can't end before it starts.",
                "Give an end after the start.",
            ));
        }
        (starts_at, ends_at, times::instant_in(starts_at, zone))
    };
    let calendar_title = visible(&calendar.title);
    // The card's own line holds the start of a title only: a longer one is under it, whole.
    let long = (short(&title) != title).then(|| title.clone());
    let more: Vec<String> = [&long, &location, &notes]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let event = Event {
        guid: new_event_id(&calendar.guid),
        calendar_guid: calendar.guid.clone(),
        title: title.clone(),
        location,
        starts_at,
        ends_at,
        all_day,
        timezone: Some(zone.iana_name().unwrap_or("UTC").to_string()),
        url: None,
        notes,
        etag: None,
    };
    let reaches = reach(library, Place::Calendar, &calendar.guid)?;
    Ok(Plan {
        service: CALENDAR,
        verb: Verb::Create,
        shared: Shared::of(vec![(calendar_title.clone(), reaches)], false),
        into: Some((calendar.guid.clone(), calendar_title.clone())),
        action: Action {
            act: Act::EventAdd,
            service: CALENDAR.into(),
            verb: Verb::Create.as_str().into(),
            count: 1,
            title: Some(short(&title)),
            place: Some(calendar_title.clone()),
        },
        items: vec![Item {
            title: short(&title),
            detail: Some(when),
            about: Some(About::When {
                start: starts_at,
                end: ends_at,
                all_day,
            }),
            full: (!more.is_empty()).then(|| more.join("\n\n")),
        }],
        consequence: None,
        before: None,
        steps: vec![Step::CreateEvent(Box::new(event))],
    })
}

/// Which days of a repeating event a change is for, as the tools take it.
pub const SCOPES: &[&str] = &["this", "future", "all"];

/// The event `id`, one a connected app may change: in a calendar that takes changes, with no
/// guests and organised by nobody else, as far as the library was ever told — and where it
/// wasn't, not changed.
fn event_open(library: &Library, id: &str) -> Result<Event, ToolError> {
    let event = library
        .event(id)
        .map_err(|e| library_error(&e))?
        .ok_or_else(|| {
            bad(
                "not_found",
                format!("No event has the id {id}."),
                "Call calendar_events and use the ids it gives; an event moved or changed since has a new one.",
            )
        })?;
    let title = short(&visible(&event.title));
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    if !calendars
        .iter()
        .any(|c| c.writable && c.guid == event.calendar_guid)
    {
        return Err(bad(
            "read_only",
            format!("“{title}” is in a calendar that can only be read."),
            "Only its owner can change it. To keep a copy, add one to the person's own calendar with calendar_create_event.",
        ));
    }
    match crate::reads::has_guests(library, &event)? {
        Some(false) => Ok(event),
        Some(true) => Err(bad(
            "has_guests",
            format!("“{title}” has guests, or someone else organises it: they would be emailed about a change, so an AI app can't change or delete it."),
            "Ask the person to do it themselves in Calendar.",
        )),
        None => Err(bad(
            "guests_unknown",
            format!("Skykeep hasn't read yet whether “{title}” has guests, who would be emailed about a change."),
            "Ask the person to open Calendar in Skykeep at that date, then try again in a minute.",
        )),
    }
}

/// Which days a change to `event` is for: none said for one that doesn't repeat, and always
/// said for one that does.
fn scope_for(library: &Library, event: &Event, args: &Args) -> Result<Option<Scope>, ToolError> {
    let asked = args.one_of("scope", SCOPES)?;
    if !quince_icloud::calendar::is_occurrence(&event.guid) {
        // Made to repeat here and not sent yet: its days have no ids of their own to change.
        let queue = quince_sync::calendar::queue_of(&event.calendar_guid);
        let becoming = library
            .outbox_waiting(&queue, &event.guid, "save")
            .map_err(|e| library_error(&e))?
            .iter()
            .filter_map(|p| serde_json::from_str::<EventSave>(&p.payload).ok())
            .any(|s| s.repeat_changed && s.repeat.is_some());
        if becoming {
            return Err(bad(
                "not_synced",
                "This event was just made to repeat, and iCloud doesn't have it yet.",
                "Try again in a minute, with its id from calendar_events.",
            ));
        }
        return Ok(None);
    }
    match asked {
        Some("this") => Ok(Some(Scope::This)),
        Some("future") => Ok(Some(Scope::Future)),
        Some("all") => Ok(Some(Scope::All)),
        _ => Err(bad(
            "scope_needed",
            format!("“{}” repeats, and scope doesn't say which of its events are meant.", short(&visible(&event.title))),
            "Ask the person, then call again with scope this (only this one), future (this one and all after it) or all (the whole series).",
        )),
    }
}

/// When an event is, in one value: a start is never one side's and an end the other's.
fn when_of(e: &Event) -> (i64, i64, bool, Option<&str>) {
    (e.starts_at, e.ends_at, e.all_day, e.timezone.as_deref())
}

fn span(e: &Event) -> Fact {
    Fact::Span {
        start: e.starts_at,
        end: e.ends_at,
        all_day: e.all_day,
    }
}

/// An event as it was, for telling whether it is still: Apple's tag for it aside, which changes
/// with things nobody sees.
fn event_before(e: &Event) -> Option<String> {
    let e = Event {
        etag: None,
        ..e.clone()
    };
    serde_json::to_string(&e).ok()
}

/// `to`'s times set as `start`, `end` and `allDay` ask: a start alone moves the event and keeps
/// its length, an end alone changes how long it is.
fn set_when(to: &mut Event, args: &Args, zone: &TimeZone) -> Result<(), ToolError> {
    let was = to.clone();
    let all_day = args.flag("allDay")?.unwrap_or(was.all_day);
    let (start, end) = (args.opt_text("start")?, args.opt_text("end")?);
    if start.is_none() && end.is_none() && all_day == was.all_day {
        return Ok(());
    }
    let backwards = || {
        bad(
            "bad_argument",
            "An event can't end before it starts.",
            "Give an end after the start; to move the whole event, give only start.",
        )
    };
    let far = |e: String| bad("bad_argument", e, "Use a nearer date.");
    to.all_day = all_day;
    if all_day {
        let given = |s: &Option<String>, field: &str| {
            s.as_deref()
                .map(|s| {
                    times::parse_day(s).ok_or_else(|| {
                        bad(
                            "bad_argument",
                            format!("This is an all-day event, so {field} is a date like 2026-12-15, not \"{s}\"."),
                            "Call again with a plain date, or with allDay false to give it a time.",
                        )
                    })
                })
                .transpose()
        };
        let day = |at: i64| {
            jiff::Timestamp::from_second(at)
                .map(|t| t.to_zoned(zone.clone()).date())
                .map_err(|e| far(e.to_string()))
        };
        let old_first = day(was.starts_at)?;
        let old_last = day((was.ends_at - 1).max(was.starts_at))?;
        let first = given(&start, "start")?;
        let last = match (given(&end, "end")?, first) {
            (Some(last), _) => last,
            (None, None) => old_last,
            (None, Some(first)) => {
                let length = old_first.until(old_last).map_err(|e| far(e.to_string()))?;
                first.checked_add(length).map_err(|e| far(e.to_string()))?
            }
        };
        let first = first.unwrap_or(old_first);
        if last < first {
            return Err(backwards());
        }
        let after = last.tomorrow().map_err(|e| far(e.to_string()))?;
        to.starts_at = times::midnight(first, zone).map_err(far)?;
        to.ends_at = times::midnight(after, zone).map_err(far)?;
    } else {
        let given = |s: &Option<String>, field: &str| {
            s.as_deref()
                .map(|s| {
                    times::parse_instant(s, field).map_err(|_| {
                        bad(
                            "bad_argument",
                            format!("This event has a time, so {field} is a time with an offset like 2026-12-15T09:00:00+05:30, not \"{s}\"."),
                            "Call again with the time in that form, or with allDay true to give dates.",
                        )
                    })
                })
                .transpose()
        };
        let first = given(&start, "start")?;
        let last = given(&end, "end")?;
        if was.all_day && first.is_none() {
            return Err(bad(
                "bad_argument",
                "An all-day event needs a start time to stop being one.",
                "Call again with allDay false and start as a time with an offset.",
            ));
        }
        to.starts_at = first.unwrap_or(was.starts_at);
        to.ends_at = match (last, first) {
            (Some(last), _) => last,
            (None, Some(first)) if was.all_day => first + 3600,
            (None, Some(first)) => first + (was.ends_at - was.starts_at),
            (None, None) => was.ends_at,
        };
        if to.ends_at < to.starts_at {
            return Err(backwards());
        }
    }
    if all_day != was.all_day {
        to.timezone = Some(zone.iana_name().unwrap_or("UTC").to_string());
    }
    Ok(())
}

/// The calendar an event is moved to, by name: one that takes changes, in iCloud as the event
/// is. A repeating event isn't moved (Apple moves only the whole of one, never its days).
fn move_event(
    library: &Library,
    to: &mut Event,
    id: String,
    scope: Option<Scope>,
) -> Result<(), ToolError> {
    if id == to.calendar_guid {
        return Ok(());
    }
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    if !calendars.iter().any(|c| c.writable && c.guid == id) {
        return Err(bad(
            "not_found",
            format!("No calendar you can add to has the id {id}."),
            "Call calendar_events to see the calendars; use one with writable true.",
        ));
    }
    if scope.is_some() {
        return Err(bad(
            "repeats",
            "A repeating event can't be moved to another calendar here.",
            "Leave calendar out, or ask the person to move it in Calendar.",
        ));
    }
    if quince_core::dav::is_dav(&id) || quince_core::dav::is_dav(&to.calendar_guid) {
        return Err(bad(
            "other_account",
            "Only an event in iCloud can be moved, and only to another iCloud calendar.",
            "Leave calendar out, or ask the person to move it in Calendar.",
        ));
    }
    to.calendar_guid = id;
    Ok(())
}

/// The calendars an event is in and goes to, each by name with whom it reaches.
fn calendars_reach(
    library: &Library,
    ids: &[&str],
) -> Result<Vec<(String, Option<Sharing>)>, ToolError> {
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    let mut places = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        if !ids[..i].contains(id) {
            places.push((
                calendar_name(&calendars, id),
                reach(library, Place::Calendar, id)?,
            ));
        }
    }
    Ok(places)
}

fn calendar_name(calendars: &[quince_core::calendar::Calendar], id: &str) -> String {
    calendars
        .iter()
        .find(|c| c.guid == id)
        .map_or_else(|| "Calendar".to_string(), |c| visible(&c.title))
}

fn event_action(act: [Act; 3], verb: Verb, scope: Option<Scope>, title: &str) -> Action {
    Action {
        act: match scope {
            None | Some(Scope::This) => act[0],
            Some(Scope::Future) => act[1],
            Some(Scope::All) => act[2],
        },
        service: CALENDAR.into(),
        verb: verb.as_str().into(),
        count: 1,
        title: Some(short(&visible(title))),
        place: None,
    }
}

/// Whether a change to an event can be taken back only until it is sent: a series split at a
/// day, or moved, comes back from Apple with other days than the ones it was made to.
fn one_way(scope: Option<Scope>, was: &Event, now: &Event) -> bool {
    scope == Some(Scope::Future) || (scope == Some(Scope::All) && when_of(was) != when_of(now))
}

fn calendar_update_event(
    library: &Library,
    args: &Args,
    zone: &TimeZone,
) -> Result<Plan, ToolError> {
    const FIELDS: &[&str] = &[
        "title", "start", "end", "allDay", "location", "notes", "calendar", "clear",
    ];
    let mut takes = vec!["id", "scope", "requestId"];
    takes.extend(FIELDS);
    args.only(&takes)?;
    if !FIELDS
        .iter()
        .any(|f| args.0.get(f).is_some_and(|x| !x.is_null()))
    {
        return Err(nothing_given(
            "title, start, end, allDay, location, notes, calendar and clear",
        ));
    }
    let was = event_open(library, &args.text("id")?)?;
    let scope = scope_for(library, &was, args)?;
    let mut to = was.clone();
    let gone = cleared(args, &["location", "notes"])?;
    if let Some(title) = title_given(args)? {
        to.title = title;
    }
    if let Some(location) = text_given(args, "location", 1_000)? {
        to.location = Some(location);
    } else if gone.contains(&"location") {
        to.location = None;
    }
    if let Some(notes) = text_given(args, "notes", 10_000)? {
        to.notes = Some(notes);
    } else if gone.contains(&"notes") {
        to.notes = None;
    }
    set_when(&mut to, args, zone)?;
    if let Some(id) = args.opt_text("calendar")? {
        move_event(library, &mut to, id, scope)?;
    }
    let calendars = library.calendars().map_err(|e| library_error(&e))?;
    let calendar = |e: &Event| text_fact(Some(&calendar_name(&calendars, &e.calendar_guid)));
    let mut c = Vec::new();
    changed(
        &mut c,
        Field::Title,
        was.title != to.title,
        text_fact(Some(&was.title)),
        text_fact(Some(&to.title)),
    );
    changed(
        &mut c,
        Field::When,
        when_of(&was) != when_of(&to),
        span(&was),
        span(&to),
    );
    changed(
        &mut c,
        Field::Location,
        was.location != to.location,
        text_fact(was.location.as_deref()),
        text_fact(to.location.as_deref()),
    );
    changed(
        &mut c,
        Field::Notes,
        was.notes != to.notes,
        text_fact(was.notes.as_deref()),
        text_fact(to.notes.as_deref()),
    );
    changed(
        &mut c,
        Field::Calendar,
        was.calendar_guid != to.calendar_guid,
        calendar(&was),
        calendar(&to),
    );
    let acts = [
        Act::EventUpdate,
        Act::EventUpdateFuture,
        Act::EventUpdateAll,
    ];
    let places = calendars_reach(library, &[&was.calendar_guid, &to.calendar_guid])?;
    let same = c.is_empty();
    let item = updated(
        &was.title,
        c,
        &[
            (Field::Title, Some(&to.title)),
            (Field::Location, to.location.as_deref()),
            (Field::Notes, to.notes.as_deref()),
        ],
        zone,
    );
    Ok(Plan {
        service: CALENDAR,
        verb: Verb::Edit,
        shared: Shared::of(places, false),
        into: None,
        action: event_action(acts, Verb::Edit, scope, &was.title),
        items: vec![item],
        consequence: one_way(scope, &was, &to).then_some(Consequence::CantUndo),
        before: event_before(&was),
        steps: vec![if same {
            Step::Nothing {
                title: visible(&was.title),
                guid: was.guid,
            }
        } else {
            Step::SaveEvent {
                event: Box::new(to),
                scope,
            }
        }],
    })
}

fn calendar_delete_event(
    library: &Library,
    args: &Args,
    zone: &TimeZone,
) -> Result<Plan, ToolError> {
    args.only(&["id", "scope", "requestId"])?;
    let e = event_open(library, &args.text("id")?)?;
    let scope = scope_for(library, &e, args)?;
    let detail = if e.all_day {
        times::day_in(e.starts_at, zone)
    } else {
        times::instant_in(e.starts_at, zone)
    };
    let acts = [
        Act::EventDelete,
        Act::EventDeleteFuture,
        Act::EventDeleteAll,
    ];
    Ok(Plan {
        service: CALENDAR,
        verb: Verb::Delete,
        shared: Shared::of(calendars_reach(library, &[&e.calendar_guid])?, false),
        into: None,
        action: event_action(acts, Verb::Delete, scope, &e.title),
        items: vec![Item {
            title: short(&visible(&e.title)),
            detail: Some(detail),
            about: Some(About::When {
                start: e.starts_at,
                end: e.ends_at,
                all_day: e.all_day,
            }),
            full: None,
        }],
        consequence: Some(Consequence::CantUndo),
        before: event_before(&e),
        steps: vec![Step::DeleteEvent {
            guid: e.guid,
            scope,
        }],
    })
}

/// Why a plan could not be made: the library failed, or something it writes into is no longer
/// as planned (refused, with the next step).
#[derive(Debug)]
pub enum Failure {
    Library(quince_core::Error),
    Refused(ToolError),
}

impl From<quince_core::Error> for Failure {
    fn from(e: quince_core::Error) -> Self {
        Failure::Library(e)
    }
}

impl Failure {
    #[must_use]
    pub fn into_error(self) -> ToolError {
        match self {
            Failure::Refused(e) => e,
            Failure::Library(e) => bad(
                "not_saved",
                format!("Skykeep couldn't save this change: {e}"),
                "Nothing was changed. Try again in a moment.",
            ),
        }
    }
}

/// Make `plan` in `l`, which the caller holds in one transaction with whatever it records
/// beside it: all of it or none. Each place written into is checked again first.
pub fn apply(l: &mut Library, plan: &Plan, now: i64) -> Result<Vec<Made>, Failure> {
    let mut made = Vec::new();
    for step in &plan.steps {
        check_step(l, step)?;
        made.push(apply_step(l, step, now)?);
    }
    Ok(made)
}

/// The place a step writes into, as it is now: still there, still writable by Skykeep.
fn check_step(l: &Library, step: &Step) -> Result<(), Failure> {
    let refused = |code: &str, why: &str| {
        Err(Failure::Refused(bad(
            code,
            why.to_string(),
            "Nothing was changed. Check what changed, and ask again if it is still wanted.",
        )))
    };
    match step {
        Step::CreateReminder(c) => {
            if !l
                .reminder_lists()?
                .iter()
                .any(|x| x.enabled && x.guid == c.list_guid)
            {
                return refused("not_found", "The list is no longer there.");
            }
        }
        Step::Nothing { .. } => {}
        Step::SaveEvent { event, .. } => {
            event_open(l, &event.guid).map_err(Failure::Refused)?;
        }
        Step::DeleteEvent { guid, .. } => {
            event_open(l, guid).map_err(Failure::Refused)?;
        }
        Step::Tick { guid, .. }
        | Step::EditReminder { guid, .. }
        | Step::DeleteReminder { guid } => {
            let lists = l.reminder_lists()?;
            let in_use = l
                .reminder(guid)?
                .is_some_and(|r| lists.iter().any(|x| x.enabled && x.guid == r.list_guid));
            if !in_use {
                return refused("not_found", "The reminder is no longer there.");
            }
        }
        Step::CreateNote { folder, .. } => {
            if let Some(f) = folder {
                if quince_core::notes::is_shared(f)
                    || !l.note_folders()?.iter().any(|x| x.guid == *f)
                {
                    return refused("not_found", "The folder is no longer there.");
                }
            }
        }
        Step::AppendNote { guid, .. } => {
            let Some(n) = l.note(guid)? else {
                return refused("not_found", "The note is no longer there.");
            };
            if n.locked {
                return refused(
                    "locked",
                    "The note was locked; Skykeep never changes a locked note for another app.",
                );
            }
            if quince_core::notes::is_shared(guid) || n.shared_by.is_some() {
                return refused(
                    "shared",
                    "The note is shared with the person by someone else.",
                );
            }
            if !n.editable || n.folder_guid.as_deref() == Some(quince_core::notes::TRASH_FOLDER) {
                return refused("read_only", "The note can't be changed safely any more.");
            }
        }
        Step::CreateEvent(e) => {
            if !l
                .calendars()?
                .iter()
                .any(|c| c.writable && c.guid == e.calendar_guid)
            {
                return refused(
                    "not_found",
                    "The calendar is no longer there, or no longer takes new events.",
                );
            }
        }
    }
    Ok(())
}

/// A reminder as it was made, to tell later whether anyone changed it since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReminderMade {
    title: String,
    notes: Option<String>,
    due_at: Option<i64>,
    flagged: bool,
    completed: bool,
    list: String,
    priority: i64,
}

impl ReminderMade {
    fn of(r: &quince_core::reminders::Reminder) -> Self {
        Self {
            title: r.title.clone(),
            notes: r.notes.clone().filter(|n| !n.is_empty()),
            due_at: r.due_at,
            flagged: r.flagged,
            completed: r.completed_at.is_some(),
            list: r.list_guid.clone(),
            priority: r.priority,
        }
    }
}

/// The error for something a step was to change that is gone.
fn gone_now(what: &str) -> Failure {
    Failure::Refused(bad(
        "not_found",
        format!("The {what} is no longer there."),
        "Nothing was changed. Read again to see what is there now.",
    ))
}

/// An event as it was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventMade {
    title: String,
    calendar: String,
    starts_at: i64,
    ends_at: i64,
    all_day: bool,
    location: Option<String>,
    notes: Option<String>,
}

impl EventMade {
    fn of(e: &quince_core::calendar::Event) -> Self {
        Self {
            title: e.title.clone(),
            calendar: e.calendar_guid.clone(),
            starts_at: e.starts_at,
            ends_at: e.ends_at,
            all_day: e.all_day,
            location: e.location.clone().filter(|x| !x.is_empty()),
            notes: e.notes.clone().filter(|x| !x.is_empty()),
        }
    }
}

fn apply_step(l: &mut Library, step: &Step, now: i64) -> Result<Made, Failure> {
    let before = l.outbox_last_id()?;
    let (id, title, undo) = match step {
        Step::CreateReminder(create) => {
            let guid = quince_sync::reminders::record_reminder_create(l, create)?;
            // Remembered, as the window remembers it: the next one asked with no list goes here.
            l.set_state(LAST_LIST, &create.list_guid)?;
            let made = l
                .reminder(&guid)?
                .map(|r| ReminderMade::of(&r))
                .ok_or_else(|| {
                    Failure::Refused(bad(
                        "not_saved",
                        "The reminder could not be made.",
                        "Try again.",
                    ))
                })?;
            (guid, create.title.clone(), Undo::ReminderCreate { made })
        }
        Step::Tick { guid, done } => {
            let Some(r) = l.reminder(guid)? else {
                return Ok(Made {
                    id: guid.clone(),
                    title: String::new(),
                    entry: None,
                });
            };
            let title = visible(&r.title);
            if r.completed_at.is_some() == *done {
                // Already as asked: nothing to change, nothing queued.
                return Ok(Made {
                    id: guid.clone(),
                    title,
                    entry: None,
                });
            }
            let undo = Undo::Tick {
                done: *done,
                completed_at: r.completed_at,
                due_at: r.due_at,
            };
            quince_sync::reminders::record_reminder_tick(l, &r, *done, now)?;
            (guid.clone(), title, undo)
        }
        Step::Nothing { guid, title } => {
            return Ok(Made {
                id: guid.clone(),
                title: title.clone(),
                entry: None,
            })
        }
        Step::EditReminder { guid, edit } => {
            let r = l.reminder(guid)?.ok_or_else(|| gone_now("reminder"))?;
            quince_sync::reminders::record_reminder_edit(l, &r, edit)?;
            let now = l.reminder(guid)?.ok_or_else(|| gone_now("reminder"))?;
            let undo = Undo::ReminderEdit {
                was: ReminderFields::of(&r),
                now: ReminderFields::of(&now),
            };
            (guid.clone(), visible(&now.title), undo)
        }
        Step::DeleteReminder { guid } => {
            let r = l.reminder(guid)?.ok_or_else(|| gone_now("reminder"))?;
            let deleted = Box::new(quince_sync::reminders::record_reminder_delete_kept(l, &r)?);
            (
                guid.clone(),
                visible(&r.title),
                Undo::ReminderDelete { deleted },
            )
        }
        Step::SaveEvent { event, scope } => {
            let was = l.event(&event.guid)?.ok_or_else(|| gone_now("event"))?;
            save_event(l, &was, (**event).clone(), *scope)?;
            let now = l.event(&event.guid)?.ok_or_else(|| gone_now("event"))?;
            (
                event.guid.clone(),
                visible(&now.title),
                Undo::EventEdit {
                    was: Box::new(was),
                    now: Box::new(now),
                    scope: *scope,
                },
            )
        }
        Step::DeleteEvent { guid, scope } => {
            let e = l.event(guid)?.ok_or_else(|| gone_now("event"))?;
            let mut events = Vec::new();
            for g in quince_sync::calendar::deleted_with(l, &e, *scope)? {
                events.extend(l.event(&g)?);
            }
            quince_sync::calendar::record_event_delete_alone(l, &e, *scope)?;
            (
                guid.clone(),
                visible(&e.title),
                Undo::EventDelete { events },
            )
        }
        Step::CreateNote { folder, text } => {
            let guid = quince_sync::notes::record_note_create(l, folder.clone(), text)?;
            let (title, _) = quince_icloud::notes::title_and_snippet(text);
            (guid, title, Undo::NoteCreate { body: text.clone() })
        }
        Step::AppendNote { guid, appended } => {
            let body = l.note_body(guid)?.unwrap_or_default();
            let title = l.note(guid)?.map(|n| visible(&n.title)).unwrap_or_default();
            quince_sync::notes::record_note_save(
                l,
                guid,
                &format!("{body}{appended}"),
                None,
                None,
                None,
            )?;
            (
                guid.clone(),
                title,
                Undo::NoteAppend {
                    appended: appended.clone(),
                },
            )
        }
        Step::CreateEvent(event) => {
            let base = quince_sync::calendar::save_base(&event.guid, None, l.event(&event.guid)?);
            quince_sync::calendar::record_event_save(
                l,
                EventSave {
                    event: (**event).clone(),
                    base,
                    create: true,
                    alerts: None,
                    repeat_changed: false,
                    repeat: None,
                    scope: None,
                    free: None,
                    alone: false,
                },
            )?;
            let made = l
                .event(&event.guid)?
                .map_or_else(|| EventMade::of(event), |e| EventMade::of(&e));
            (
                event.guid.clone(),
                event.title.clone(),
                Undo::EventCreate { made },
            )
        }
    };
    // The entry this step made; or, where it joined one already waiting (more typing in a
    // note the person is editing), that one — never taken back whole by Undo.
    let made = l.outbox_made_since(before, &id)?;
    let entry = match made.into_iter().last() {
        Some(p) => Some((p, true)),
        None => l
            .outbox_all_pending()?
            .into_iter()
            .rfind(|p| p.record == id)
            .map(|p| (p, false)),
    };
    Ok(Made {
        id,
        title,
        entry: entry.map(|(p, own)| Entry {
            outbox_id: p.id,
            service: p.service,
            kind: p.kind,
            payload: p.payload,
            own,
            undo,
        }),
    })
}

/// An event saved as `event`, made from `was`: sent only while it has no guests.
fn save_event(
    l: &mut Library,
    was: &Event,
    event: Event,
    scope: Option<Scope>,
) -> quince_core::Result<()> {
    let save = EventSave {
        event,
        base: Some(was.clone()),
        create: false,
        alerts: None,
        repeat_changed: false,
        repeat: None,
        scope,
        free: None,
        alone: true,
    };
    quince_sync::calendar::record_event_save(l, save)
}

/// `current` with what a change made of `was` into `now` put back: each field it changed that
/// still holds what it wrote. And whether every one of them does.
fn event_put_back(current: &Event, was: &Event, now: &Event) -> (Event, bool) {
    let (mut to, mut whole) = (current.clone(), true);
    macro_rules! back {
        ($f:ident) => {
            if was.$f != now.$f {
                if current.$f == now.$f {
                    to.$f.clone_from(&was.$f);
                } else {
                    whole = false;
                }
            }
        };
    }
    back!(title);
    back!(location);
    back!(notes);
    back!(calendar_guid);
    if when_of(was) != when_of(now) {
        if when_of(current) == when_of(now) {
            (to.starts_at, to.ends_at, to.all_day) = (was.starts_at, was.ends_at, was.all_day);
            to.timezone.clone_from(&was.timezone);
        } else {
            whole = false;
        }
    }
    (to, whole)
}

/// What Undo did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undone {
    /// Taken off the outbox before it was sent: Apple never heard of it.
    Dropped,
    /// The opposite change queued behind it.
    Reversed,
    /// The same, for the fields nobody changed since; the others left as they are now.
    InPart,
}

/// Why part of an update, or all of it, was not put back.
pub const CHANGED_AGAIN: &str = "What was changed again since stays as it is now.";

fn changed_again() -> ToolError {
    bad(
        "changed_since",
        CHANGED_AGAIN,
        "Change it back in Skykeep's own window if it should be as it was.",
    )
}

/// Undo one recorded change. Still waiting and exactly as this write queued it: dropped from
/// the outbox and taken off the library, as if never made. Sent (or joined to the person's own
/// change, or being sent now): the opposite change is queued, as Skykeep's own windows would
/// make it. Refused or replaced: there is nothing in iCloud to undo, and it says so.
///
/// Something made here and changed since — by the person, on another device, or by anyone — is
/// never deleted by Undo: that would take their later edits with it.
pub fn undo(
    l: &mut Library,
    change: &quince_core::connections::Change,
    now: i64,
) -> Result<Undone, ToolError> {
    let gone = |what: &str| {
        bad(
            "nothing_to_undo",
            what.to_string(),
            "Nothing needs undoing.",
        )
    };
    match change.state.as_str() {
        "refused" => {
            return Err(gone(
                "Apple refused this change, so nothing changed in iCloud.",
            ))
        }
        "replaced" => {
            return Err(gone(
                "A later change to the same item took this one's place before it was sent.",
            ))
        }
        "undone" => return Err(gone("This change is already undone.")),
        _ => {}
    }
    let op: Undo = serde_json::from_str(&change.undo).map_err(|_| {
        bad(
            "cannot_undo",
            "Skykeep can't tell how to undo this change.",
            "Change it back in Skykeep's own window.",
        )
    })?;
    let failed = |e: quince_core::Error| {
        bad(
            "not_saved",
            format!("Skykeep couldn't undo this: {e}"),
            "Try again in a moment.",
        )
    };
    l.atomically(|l| {
        if !unchanged_since_made(l, &op, change)? {
            return Ok(Err(bad(
                "changed_since",
                "This was changed after it was added, so Undo won't delete it: that would take the later changes with it.",
                "Delete it in Skykeep's own window if it should go.",
            )));
        }
        let entry = match change.outbox_id {
            Some(id) => l.outbox_entry(id)?,
            None => None,
        };
        let untouched = matches!(&entry, Some((0, false, payload)) if *payload == change.payload);
        // Notes' own save already takes a waiting change back when the text returns to what it
        // was typed over; the opposite change does that, and never drops the person's typing.
        let droppable = change.own_entry && untouched && droppable(l, &op, &change.record)?;
        let outcome = if droppable && l.outbox_withdraw(change.outbox_id.unwrap_or(-1))? {
            unlay(l, &op, &change.record)?;
            Ok(Undone::Dropped)
        } else {
            reverse(l, &op, &change.record, now)?
        };
        if outcome.is_ok() {
            l.activity_change_state(change.id, "undone")?;
        }
        Ok::<_, quince_core::Error>(outcome)
    })
    .map_err(failed)?
}

/// Whether a change still waiting can be taken off the outbox and the library as if never
/// made: an update only while every field it wrote is as it wrote it.
fn droppable(l: &Library, op: &Undo, record: &str) -> quince_core::Result<bool> {
    Ok(match op {
        // A reminder's own restore takes a waiting delete back (`reverse`).
        Undo::NoteAppend { .. } | Undo::ReminderDelete { .. } => false,
        // A tick took the place of one of the person's own still waiting: taken off the outbox,
        // it would leave neither, and iCloud never told. Only a repeating reminder moved on to
        // its next day has no opposite to send.
        Undo::Tick { due_at, .. } => l.reminder(record)?.is_some_and(|r| r.due_at != *due_at),
        Undo::ReminderEdit { was, now } => match l.reminder(record)? {
            Some(r) => {
                let (to, whole) = ReminderFields::of(&r).put_back(was, now);
                whole && list_there(l, &to.list)?
            }
            None => false,
        },
        // A save made after it carries the whole event, this change in it: taking this one off
        // the outbox would leave that one to make it.
        Undo::EventEdit { was, now, .. } => {
            let queue = quince_sync::calendar::queue_of(&now.calendar_guid);
            l.outbox_waiting(&queue, record, "save")?.len() == 1
                && l.event(record)?
                    .is_some_and(|e| event_put_back(&e, was, now).1)
        }
        Undo::EventDelete { events } => {
            let calendars = l.calendars()?;
            events
                .iter()
                .all(|e| calendars.iter().any(|c| c.guid == e.calendar_guid))
        }
        _ => true,
    })
}

fn list_there(l: &Library, list: &str) -> quince_core::Result<bool> {
    Ok(l.reminder_lists()?
        .iter()
        .any(|x| x.enabled && x.guid == list))
}

/// Whether something this write made is still exactly as it was made, with nothing else
/// waiting to change it: only then may Undo take it away.
fn unchanged_since_made(
    l: &Library,
    op: &Undo,
    change: &quince_core::connections::Change,
) -> quince_core::Result<bool> {
    let record = change.record.as_str();
    // Anything else of anyone's still on its way for the same item is a change since.
    let others = l
        .outbox_all_pending()?
        .into_iter()
        .any(|p| p.record == record && Some(p.id) != change.outbox_id);
    Ok(match op {
        Undo::ReminderCreate { made } => {
            !others
                && l.subtasks_of(record)?.is_empty()
                && l.reminder(record)?
                    .is_none_or(|r| ReminderMade::of(&r) == *made)
        }
        Undo::NoteCreate { body } => !others && l.note_body(record)?.is_none_or(|b| b == *body),
        Undo::EventCreate { made } => {
            // Guests invited since would be emailed that it is cancelled.
            !others
                && !l.series_has_guests(quince_icloud::calendar::series_of(record))?
                && l.event_guests(record)? != Some(true)
                && l.event(record)?.is_none_or(|e| EventMade::of(&e) == *made)
        }
        // A tick is put back, and added text taken off, only as made: each checks its own.
        // An update puts back only the fields that are as it left them, and a delete is only
        // brought back.
        Undo::Tick { .. }
        | Undo::NoteAppend { .. }
        | Undo::ReminderEdit { .. }
        | Undo::ReminderDelete { .. }
        | Undo::EventEdit { .. }
        | Undo::EventDelete { .. } => true,
    })
}

/// A change taken off the outbox before it was sent, taken off the library too.
fn unlay(l: &mut Library, op: &Undo, record: &str) -> quince_core::Result<()> {
    match op {
        Undo::ReminderCreate { .. } => l.forget_reminders(&[record.to_string()], &[]),
        Undo::Tick {
            completed_at,
            due_at,
            ..
        } => {
            let Some(mut r) = l.reminder(record)? else {
                return Ok(());
            };
            r.completed_at = *completed_at;
            r.due_at = *due_at;
            l.put_reminder_local(&r)
        }
        Undo::NoteCreate { .. } => l.forget_notes(&[record.to_string()]),
        Undo::EventCreate { .. } => l.forget_events(&[record.to_string()]),
        Undo::ReminderEdit { was, now } => {
            let Some(mut r) = l.reminder(record)? else {
                return Ok(());
            };
            let (to, _) = ReminderFields::of(&r).put_back(was, now);
            // Its subtasks moved with it, and come back with it.
            if to.list != r.list_guid {
                for mut child in l.subtasks_of(record)? {
                    child.list_guid.clone_from(&to.list);
                    l.put_reminder_local(&child)?;
                }
            }
            (r.title, r.notes, r.flagged) = (to.title, to.notes, to.flagged);
            (r.due_at, r.all_day, r.priority) = (to.due_at, to.all_day, to.priority);
            (r.list_guid, r.parent_guid) = (to.list, to.parent);
            l.put_reminder_local(&r)
        }
        Undo::EventEdit { was, now, .. } => match l.event(record)? {
            Some(e) => l.put_events(&[event_put_back(&e, was, now).0]),
            None => Ok(()),
        },
        Undo::EventDelete { events } => {
            l.put_events(events)?;
            // Only an event without guests is ever deleted this way.
            let alone: Vec<(String, bool)> =
                events.iter().map(|e| (e.guid.clone(), false)).collect();
            l.set_event_guests(&alone)
        }
        // Never dropped (see `droppable`).
        Undo::NoteAppend { .. } | Undo::ReminderDelete { .. } => Ok(()),
    }
}

fn gone_since() -> ToolError {
    bad(
        "cannot_undo",
        "This isn't there any more, so there is nothing to change back.",
        "Nothing needs undoing.",
    )
}

/// A change iCloud has, that nothing here can take back.
fn sent_for_good() -> ToolError {
    bad(
        "cannot_undo",
        "iCloud already has this change, and Skykeep can't take it back.",
        "Change it back in Calendar.",
    )
}

/// The opposite change, queued as Skykeep's own windows queue it.
fn reverse(
    l: &mut Library,
    op: &Undo,
    record: &str,
    now: i64,
) -> quince_core::Result<Result<Undone, ToolError>> {
    match op {
        Undo::ReminderCreate { .. } => {
            if let Some(r) = l.reminder(record)? {
                quince_sync::reminders::record_reminder_delete(l, &r)?;
            }
        }
        Undo::Tick { done, due_at, .. } => {
            let Some(r) = l.reminder(record)? else {
                return Ok(Ok(Undone::Reversed));
            };
            if r.due_at != *due_at {
                return Ok(Err(bad(
                    "cannot_undo",
                    "This repeating reminder has moved on to its next date, and that can't be taken back from here.",
                    "Change its date in Reminders if it needs to go back.",
                )));
            }
            if (r.completed_at.is_some()) == *done {
                quince_sync::reminders::record_reminder_tick(l, &r, !done, now)?;
            }
        }
        Undo::NoteCreate { .. } => {
            if let Some(n) = l.note(record)? {
                quince_sync::notes::record_note_delete(l, &n)?;
            }
        }
        Undo::NoteAppend { appended } => {
            let body = l.note_body(record)?.unwrap_or_default();
            let Some(before) = body.strip_suffix(appended.as_str()) else {
                return Ok(Err(bad(
                    "cannot_undo",
                    "The note has changed since, and the added text is no longer at its end.",
                    "Remove the added text in Notes.",
                )));
            };
            quince_sync::notes::record_note_save(l, record, before, None, None, None)?;
        }
        Undo::EventCreate { .. } => {
            if let Some(e) = l.event(record)? {
                quince_sync::calendar::record_event_delete_alone(l, &e, None)?;
            }
        }
        Undo::ReminderEdit { was, now } => {
            let Some(r) = l.reminder(record)? else {
                return Ok(Err(gone_since()));
            };
            let current = ReminderFields::of(&r);
            let (mut to, mut whole) = current.put_back(was, now);
            if to.list != current.list && !list_there(l, &to.list)? {
                (to.list, to.parent) = (current.list.clone(), current.parent.clone());
                whole = false;
            }
            if to == current {
                return Ok(Err(changed_again()));
            }
            quince_sync::reminders::record_reminder_edit(l, &r, &current.edit_to(&to))?;
            if !whole {
                return Ok(Ok(Undone::InPart));
            }
        }
        Undo::ReminderDelete { deleted } => {
            if l.reminder(record)?.is_some() {
                return Ok(Err(bad(
                    "nothing_to_undo",
                    "This reminder is already back.",
                    "Nothing needs undoing.",
                )));
            }
            if !list_there(l, &deleted.reminder.list_guid)? {
                return Ok(Err(bad(
                    "cannot_undo",
                    "The list this was in is gone, so it can't be brought back.",
                    "Add it again in another list.",
                )));
            }
            let queue = quince_sync::reminders::queue_of(&deleted.reminder.list_guid);
            let waiting = |l: &Library| l.outbox_waiting(&queue, record, "delete").map(|w| w.len());
            let before = waiting(l)?;
            quince_sync::reminders::record_reminder_restore(l, deleted)?;
            if waiting(l)? < before {
                return Ok(Ok(Undone::Dropped));
            }
        }
        Undo::EventEdit { was, now, scope } => {
            if one_way(*scope, was, now) {
                return Ok(Err(sent_for_good()));
            }
            let Some(e) = l.event(record)? else {
                return Ok(Err(gone_since()));
            };
            let (to, whole) = event_put_back(&e, was, now);
            if to == e {
                return Ok(Err(changed_again()));
            }
            // Guests added since would be emailed about this too.
            if event_open(l, record).is_err() {
                return Ok(Err(bad(
                    "cannot_undo",
                    "This event can't be changed back from here: it has guests now, or its calendar can't be changed.",
                    "Change it back in Calendar.",
                )));
            }
            save_event(l, &e, to, *scope)?;
            if !whole {
                return Ok(Ok(Undone::InPart));
            }
        }
        Undo::EventDelete { .. } => return Ok(Err(sent_for_good())),
    }
    Ok(Ok(Undone::Reversed))
}

/// Whether Undo could still take a change back, for the window to offer it: a delete of an
/// event, or a change that split or moved a series, only until it is sent.
#[must_use]
pub fn undoable(change: &quince_core::connections::Change) -> bool {
    match change.state.as_str() {
        "waiting" => true,
        "synced" => match serde_json::from_str(&change.undo) {
            Ok(Undo::EventDelete { .. }) | Err(_) => false,
            Ok(Undo::EventEdit { was, now, scope }) => !one_way(scope, &was, &now),
            Ok(_) => true,
        },
        _ => false,
    }
}

/// The answer a write gives, from its activity line as it stands now: a retry with the same
/// request id gets it again, with where each change stands by then.
#[must_use]
pub fn answer(activity: &quince_core::connections::Activity, message: &str) -> Value {
    let items: Vec<(String, String)> = serde_json::from_str::<Vec<Value>>(&activity.items)
        .unwrap_or_default()
        .iter()
        .map(|i| {
            (
                i["id"].as_str().unwrap_or_default().to_string(),
                i["title"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let item_status = |id: &str| {
        activity
            .changes
            .iter()
            .rfind(|c| c.record == id)
            .map_or("unchanged", |c| status_word(&c.state))
    };
    let status = activity.state().map_or("unchanged", status_word);
    json!({
        "status": status,
        "activity": activity.id,
        "message": message,
        "items": items.iter().map(|(id, title)| json!({
            "id": id, "title": title, "status": item_status(id),
        })).collect::<Vec<_>>(),
    })
}

/// The outbox's state in the words a program reads: queued, sent, refused, replaced, undone.
#[must_use]
pub fn status_word(state: &str) -> &'static str {
    match state {
        "waiting" => "queued",
        "synced" => "sent",
        "refused" => "refused",
        "replaced" => "replaced",
        "undone" => "undone",
        _ => "unchanged",
    }
}
