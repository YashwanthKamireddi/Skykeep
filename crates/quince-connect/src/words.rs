//! What a connection did, asks to do or read, in parts — a key and typed facts — so the window
//! says each in its reader's language (src/locales, `connections.words`) and no English sentence
//! reaches a person who reads another. The English each says (`wants`, `did`, `english`) is for
//! the AI app, which reads English, and for what has no window to say it (skykeep_status, and
//! the sentence kept beside the parts).

use serde::{Deserialize, Serialize};

/// A service's name in English, for the AI app; the window names it in its own language.
#[must_use]
pub fn service_name(service: &str) -> &'static str {
    match service {
        "notes" => "Notes",
        "reminders" => "Reminders",
        "calendar" => "Calendar",
        "contacts" => "Contacts",
        _ => "Skykeep",
    }
}

fn quoted(title: &str) -> String {
    format!("“{title}”")
}

/// What a change does, to what kind of thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Act {
    /// Adds reminders to a list.
    ReminderAdd,
    /// Ticks reminders off.
    ReminderComplete,
    /// Puts reminders that were ticked off back.
    ReminderUncomplete,
    /// Adds a note to a folder.
    NoteAdd,
    /// Adds text at the end of a note.
    NoteAppend,
    /// Adds an event to a calendar.
    EventAdd,
}

/// One change, in parts: what it does, in which service and by which of the policy's verbs, to
/// how many items, the one item's title when there is one, and where it goes (a list, a folder,
/// a calendar). The app's name is not in it: the window has it beside, as the person named it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub act: Act,
    pub service: String,
    pub verb: String,
    pub count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

impl Action {
    fn title(&self) -> String {
        quoted(self.title.as_deref().unwrap_or_default())
    }

    fn place(&self) -> &str {
        self.place.as_deref().unwrap_or_default()
    }

    /// What it asks for, after "wants to": "add 3 reminders to Groceries".
    #[must_use]
    pub fn wants(&self) -> String {
        let one = self.count == 1;
        match self.act {
            Act::ReminderAdd if one => format!("add a reminder to {}", self.place()),
            Act::ReminderAdd => format!("add {} reminders to {}", self.count, self.place()),
            Act::ReminderComplete if one => format!("complete {}", self.title()),
            Act::ReminderComplete => format!("complete {} reminders", self.count),
            Act::ReminderUncomplete if one => format!("mark as not done {}", self.title()),
            Act::ReminderUncomplete => format!("mark as not done {} reminders", self.count),
            Act::NoteAdd => format!("add a note to {}", self.place()),
            Act::NoteAppend => format!("add to the note {}", self.title()),
            Act::EventAdd => format!("add an event to {}", self.place()),
        }
    }

    /// What it did, for Activity: "added “Milk” to Groceries".
    #[must_use]
    pub fn did(&self) -> String {
        let one = self.count == 1;
        match self.act {
            Act::ReminderAdd if one => format!("added {} to {}", self.title(), self.place()),
            Act::ReminderAdd => format!("added {} reminders to {}", self.count, self.place()),
            Act::ReminderComplete if one => format!("completed {}", self.title()),
            Act::ReminderComplete => format!("completed {} reminders", self.count),
            Act::ReminderUncomplete if one => format!("marked as not done {}", self.title()),
            Act::ReminderUncomplete => format!("marked as not done {} reminders", self.count),
            Act::NoteAdd => format!("added the note {} to {}", self.title(), self.place()),
            Act::NoteAppend => format!("added to the note {}", self.title()),
            Act::EventAdd => format!("added the event {} to {}", self.title(), self.place()),
        }
    }
}

/// What kind of thing a read handed over, counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Noun {
    Note,
    Reminder,
    Event,
    Contact,
}

impl Noun {
    fn english(self, n: i64) -> String {
        let (one, many) = match self {
            Noun::Note => ("note", "notes"),
            Noun::Reminder => ("reminder", "reminders"),
            Noun::Event => ("event", "events"),
            Noun::Contact => ("contact", "contacts"),
        };
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    }
}

/// A line of Activity, in parts: what the app did, read, or was turned down for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Line {
    /// It made a change.
    Did {
        #[serde(flatten)]
        action: Action,
    },
    /// It asked for a change, and the person turned it down or didn't answer in time.
    Wanted {
        #[serde(flatten)]
        action: Action,
    },
    /// It read items: how many of a kind, or one thing by its title.
    Read {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        noun: Option<Noun>,
        count: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// It tried to read a service it may not.
    TriedRead { service: String },
    /// It tried to change a service it may not.
    TriedChange { service: String },
    /// A change it asked for couldn't be made (an item not found, a bad argument).
    CouldntChange { service: String },
}

impl Line {
    /// The line in English, after the app's name: "read 12 notes".
    #[must_use]
    pub fn english(&self) -> String {
        match self {
            Line::Did { action } => action.did(),
            Line::Wanted { action } => format!("wanted to {}", action.wants()),
            Line::Read {
                noun: Some(noun),
                count,
                ..
            } => format!("read {}", noun.english(*count)),
            Line::Read {
                noun: None, title, ..
            } => format!("read {}", title.as_deref().map(quoted).unwrap_or_default()),
            Line::TriedRead { service } => format!("tried to read {}", service_name(service)),
            Line::TriedChange { service } => format!("tried to change {}", service_name(service)),
            Line::CouldntChange { service } => {
                format!("couldn't change {}", service_name(service))
            }
        }
    }

    /// The parts as the library keeps them beside the sentence.
    #[must_use]
    pub fn json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// One line under an item on the card, in parts: when it is due, which list it is in, how much
/// text it adds, or when an event is. Times are unix seconds; a day's reminder is that day's
/// midnight UTC, as Apple keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum About {
    /// Due on a day (`all_day`) or at a time.
    Due { at: i64, all_day: bool },
    /// In a list: a reminder ticked off.
    InList { place: String },
    /// Adds this many characters to a note.
    Adds { characters: i64 },
    /// An event: whole days (local midnight to the midnight after the last), or a start and end.
    When { start: i64, end: i64, all_day: bool },
}

/// Whose text a connection read lately, that someone else may have written: once read, its
/// changes ask first, and the card says why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// One of the account's own notes, which may be shared out.
    Note,
    /// A note someone shared with this account; `owner` names them when Apple did.
    NoteShared,
    /// A reminder in a list that may be shared.
    Reminder,
    /// An event in a calendar someone else keeps.
    EventTheirs,
    /// An event that may be an invitation from someone else.
    EventInvite,
}

/// What the connection read that others may have written, in parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Others {
    pub from: Source,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

impl Others {
    /// In English: "“Trip plan”, a note Asha shared with you".
    #[must_use]
    pub fn english(&self) -> String {
        let title = quoted(&self.title);
        match (self.from, self.owner.as_deref()) {
            (Source::Note, _) => format!("{title}, a note that may be shared with others"),
            (Source::NoteShared, Some(owner)) => format!("{title}, a note {owner} shared with you"),
            (Source::NoteShared, None) => format!("{title}, a note someone shared with you"),
            (Source::Reminder, _) => {
                format!("{title}, a reminder in a list that may be shared with others")
            }
            (Source::EventTheirs, _) => {
                format!("{title}, an event in a calendar someone else keeps")
            }
            (Source::EventInvite, _) => {
                format!("{title}, an event that may be an invitation from someone else")
            }
        }
    }

    /// The card's reason in English, naming the app: why this change asks first.
    #[must_use]
    pub fn why(&self, name: &str) -> String {
        format!(
            "{name} read {}. Text someone else wrote could steer {name}. Allow this change?",
            self.english()
        )
    }
}

/// Where a change writes that may be shared with other people, in parts: the lists, folder or
/// calendar it writes into, or the note it adds to (`note`), which is named in quotes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shared {
    pub places: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub note: bool,
}

impl Shared {
    /// One list, folder or calendar.
    #[must_use]
    pub fn place(name: &str) -> Self {
        Self {
            places: vec![name.to_string()],
            note: false,
        }
    }

    /// "Groceries may be shared with others: …", in English.
    #[must_use]
    pub fn english(&self) -> String {
        let places = self
            .places
            .iter()
            .map(|p| if self.note { quoted(p) } else { p.clone() })
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{places} may be shared with others: whatever is written there can be seen by everyone it is shared with."
        )
    }
}

/// "Allow adding to Groceries for the next 30 minutes", in parts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AllowFor {
    pub place: String,
    pub minutes: i64,
}

impl AllowFor {
    #[must_use]
    pub fn english(&self) -> String {
        format!(
            "Allow adding to {} for the next {} minutes",
            self.place, self.minutes
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn add(count: i64, title: Option<&str>) -> Action {
        Action {
            act: Act::ReminderAdd,
            service: "reminders".into(),
            verb: "create".into(),
            count,
            title: title.map(str::to_string),
            place: Some("Groceries".into()),
        }
    }

    /// Every change says, in English, exactly what Skykeep said before it had parts: the AI app
    /// and skykeep_status read the same words.
    #[test]
    fn the_english_is_what_it_always_was() {
        assert_eq!(add(1, Some("Milk")).wants(), "add a reminder to Groceries");
        assert_eq!(add(3, None).wants(), "add 3 reminders to Groceries");
        assert_eq!(add(1, Some("Milk")).did(), "added “Milk” to Groceries");
        assert_eq!(add(3, None).did(), "added 3 reminders to Groceries");
        let tick = |act, count, title: Option<&str>| Action {
            act,
            service: "reminders".into(),
            verb: "complete".into(),
            count,
            title: title.map(str::to_string),
            place: None,
        };
        assert_eq!(
            tick(Act::ReminderComplete, 1, Some("Call the bank")).did(),
            "completed “Call the bank”"
        );
        assert_eq!(
            tick(Act::ReminderUncomplete, 2, None).wants(),
            "mark as not done 2 reminders"
        );
        let wanted = Line::Wanted {
            action: add(3, None),
        };
        assert_eq!(wanted.english(), "wanted to add 3 reminders to Groceries");
        let read = Line::Read {
            noun: Some(Noun::Note),
            count: 12,
            title: None,
        };
        assert_eq!(read.english(), "read 12 notes");
        let one = Line::Read {
            noun: None,
            count: 1,
            title: Some("Trip plan".into()),
        };
        assert_eq!(one.english(), "read “Trip plan”");
        assert_eq!(
            Line::TriedRead {
                service: "notes".into()
            }
            .english(),
            "tried to read Notes"
        );
        let others = Others {
            from: Source::NoteShared,
            title: "Trip plan".into(),
            owner: Some("Asha".into()),
        };
        assert_eq!(
            others.why("Claude"),
            "Claude read “Trip plan”, a note Asha shared with you. Text someone else wrote could steer Claude. Allow this change?"
        );
    }

    /// The parts as the window reads them: a key, and camelCase facts, nothing in a sentence.
    #[test]
    fn the_parts_are_a_key_and_facts() {
        let line = Line::Did {
            action: add(1, Some("Milk")),
        };
        assert_eq!(
            serde_json::to_value(&line).unwrap(),
            json!({ "key": "did", "act": "reminderAdd", "service": "reminders", "verb": "create",
                    "count": 1, "title": "Milk", "place": "Groceries" })
        );
        assert_eq!(
            serde_json::from_str::<Line>(&line.json()).unwrap(),
            line,
            "kept and read back whole"
        );
        assert_eq!(
            serde_json::to_value(Line::Read {
                noun: Some(Noun::Reminder),
                count: 2,
                title: None
            })
            .unwrap(),
            json!({ "key": "read", "noun": "reminder", "count": 2 })
        );
        assert_eq!(
            serde_json::to_value(About::Due {
                at: 86_400,
                all_day: true
            })
            .unwrap(),
            json!({ "key": "due", "at": 86_400, "allDay": true })
        );
        assert_eq!(
            serde_json::to_value(About::InList {
                place: "Home".into()
            })
            .unwrap(),
            json!({ "key": "inList", "place": "Home" })
        );
        assert_eq!(
            serde_json::to_value(Others {
                from: Source::EventInvite,
                title: "Lunch".into(),
                owner: None
            })
            .unwrap(),
            json!({ "from": "eventInvite", "title": "Lunch" })
        );
    }
}
