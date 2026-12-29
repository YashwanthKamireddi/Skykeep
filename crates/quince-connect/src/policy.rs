//! What a connection may do, from the level the person chose for each service and nothing
//! else: one function, so the page in Settings and the broker can never disagree.

use quince_core::connections::Level;
use serde::Serialize;

/// What a request does to a service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verb {
    Read,
    /// Adds something new.
    Create,
    /// Changes something already there.
    Edit,
    /// Ticks a reminder off, or puts it back.
    Complete,
    Delete,
    /// Shares, invites or sends: reaches other people.
    Share,
}

impl Verb {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Verb::Read => "read",
            Verb::Create => "create",
            Verb::Edit => "edit",
            Verb::Complete => "complete",
            Verb::Delete => "delete",
            Verb::Share => "share",
        }
    }

    /// Every verb, in the order Settings explains them.
    pub const ALL: [Verb; 6] = [
        Verb::Read,
        Verb::Create,
        Verb::Edit,
        Verb::Complete,
        Verb::Delete,
        Verb::Share,
    ];
}

/// The answer for one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    /// Waits for the person to allow it in Skykeep.
    Ask,
    Deny,
}

/// What `level` lets a connection do with `verb`, when it asks before changes (`ask_changes`)
/// or not:
///
/// - Read Only: reads.
/// - Read and Add: reads, and adds (asking first unless the person turned that off).
/// - Full Access: reads, adds and changes (asking first likewise); deletes always ask.
/// - Sharing, inviting and sending are never allowed: each reaches people outside, the way
///   out of an injected instruction.
#[must_use]
pub fn decide(level: Level, verb: Verb, ask_changes: bool) -> Decision {
    let ask_or_allow = if ask_changes {
        Decision::Ask
    } else {
        Decision::Allow
    };
    match verb {
        Verb::Read if level >= Level::Read => Decision::Allow,
        Verb::Create if level >= Level::Add => ask_or_allow,
        Verb::Edit | Verb::Complete if level >= Level::Full => ask_or_allow,
        Verb::Delete if level >= Level::Full => Decision::Ask,
        _ => Decision::Deny,
    }
}

/// What `level` lets a connection of `kind` do with `verb`. CalDAV clients time out quickly
/// on blocking approval prompts, so `Kind::Dav` enforces `level` directly without asking.
#[must_use]
pub fn decide_for_kind(
    kind: quince_core::connections::Kind,
    level: Level,
    verb: Verb,
    ask_changes: bool,
) -> Decision {
    if kind == quince_core::connections::Kind::Dav {
        return match verb {
            Verb::Read if level >= Level::Read => Decision::Allow,
            Verb::Create if level >= Level::Add => Decision::Allow,
            Verb::Edit | Verb::Complete | Verb::Delete if level >= Level::Full => Decision::Allow,
            _ => Decision::Deny,
        };
    }
    decide(level, verb, ask_changes)
}

/// The level that would allow `verb`, for telling the person what to choose.
#[must_use]
pub fn level_for(verb: Verb) -> Option<Level> {
    match verb {
        Verb::Read => Some(Level::Read),
        Verb::Create => Some(Level::Add),
        Verb::Edit | Verb::Complete | Verb::Delete => Some(Level::Full),
        Verb::Share => None,
    }
}

/// The level's name as Settings shows it.
#[must_use]
pub fn level_name(level: Level) -> &'static str {
    match level {
        Level::Off => "Off",
        Level::Read => "Read Only",
        Level::Add => "Read and Add",
        Level::Full => "Full Access",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every level against every verb, asking first and not: the whole table, so a change to
    /// it is a change seen here.
    #[test]
    fn each_level_allows_what_its_name_says() {
        use Decision::{Allow as A, Ask as Q, Deny as D};
        let table = [
            // read, create, edit, complete, delete, share — asking first, then not.
            (Level::Off, [D, D, D, D, D, D], [D, D, D, D, D, D]),
            (Level::Read, [A, D, D, D, D, D], [A, D, D, D, D, D]),
            (Level::Add, [A, Q, D, D, D, D], [A, A, D, D, D, D]),
            (Level::Full, [A, Q, Q, Q, Q, D], [A, A, A, A, Q, D]),
        ];
        for (level, asking, trusting) in table {
            for (i, verb) in Verb::ALL.iter().enumerate() {
                assert_eq!(decide(level, *verb, true), asking[i], "{level:?} {verb:?}");
                assert_eq!(
                    decide(level, *verb, false),
                    trusting[i],
                    "{level:?} {verb:?}"
                );
            }
        }
    }

    #[test]
    fn dav_enforces_levels_directly_without_asking() {
        use quince_core::connections::Kind;
        use Decision::{Allow as A, Deny as D};
        let table = [
            // read, create, edit, complete, delete, share
            (Level::Off, [D, D, D, D, D, D]),
            (Level::Read, [A, D, D, D, D, D]),
            (Level::Add, [A, A, D, D, D, D]),
            (Level::Full, [A, A, A, A, A, D]),
        ];
        for (level, expected) in table {
            for (i, verb) in Verb::ALL.iter().enumerate() {
                assert_eq!(
                    decide_for_kind(Kind::Dav, level, *verb, true),
                    expected[i],
                    "dav ask=true {level:?} {verb:?}"
                );
                assert_eq!(
                    decide_for_kind(Kind::Dav, level, *verb, false),
                    expected[i],
                    "dav ask=false {level:?} {verb:?}"
                );
            }
        }
        assert_eq!(
            decide_for_kind(Kind::Mcp, Level::Full, Verb::Delete, false),
            Decision::Ask
        );
    }
}
