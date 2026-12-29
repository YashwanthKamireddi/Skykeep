//! Connections: the other programs on this computer that use the library through Skykeep — an
//! AI app over MCP first, later a calendar app over CalDAV — kept in the library (migration
//! 65). This is the storage only: who is connected, what each may use, the changes waiting
//! for the person to allow, and what each program read and wrote. What a request may do is
//! decided by the broker (crates/quince-connect), from what is stored here and nothing else,
//! so what Settings shows is exactly what is enforced.
//!
//! Nothing here is reachable by a connected program: every change to it comes from Skykeep's
//! own window (src-tauri connections.rs) or from the broker recording what happened.

use crate::{Library, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

/// The services a connection can be given, in the order Settings lists them.
pub const SERVICES: [&str; 6] = [
    "notes",
    "reminders",
    "calendar",
    "contacts",
    "drive",
    "photos",
];

/// The services a connection can only read: Off or Read Only is all Settings offers.
pub const READ_ONLY: [&str; 3] = ["contacts", "drive", "photos"];

/// How long the activity of a connection is kept, in seconds: 30 days.
pub const ACTIVITY_KEPT: i64 = 30 * 86_400;

/// The most lines Activity keeps, whatever their age: a program reading in a loop can't grow
/// the library without end. A write still waiting to sync is always kept.
pub const ACTIVITY_ROWS: i64 = 20_000;

/// What kind of program a connection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// An AI app, over MCP (`skykeep mcp`).
    Mcp,
    /// A calendar or tasks app, over CalDAV.
    Dav,
    /// A script, over the command line.
    Cli,
}

impl Kind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Mcp => "mcp",
            Kind::Dav => "dav",
            Kind::Cli => "cli",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "mcp" => Some(Kind::Mcp),
            "dav" => Some(Kind::Dav),
            "cli" => Some(Kind::Cli),
            _ => None,
        }
    }
}

/// What a connection may do with one service, named after what happens, as Apple names its
/// Calendar access: Off, Read Only, Read and Add, Full Access. Deleting is not a level (it
/// always asks), and sharing is never allowed to an AI app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Off,
    Read,
    Add,
    Full,
}

impl Level {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Read => "read",
            Level::Add => "add",
            Level::Full => "full",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Level::Off),
            "read" => Some(Level::Read),
            "add" => Some(Level::Add),
            "full" => Some(Level::Full),
            _ => None,
        }
    }
}

/// Why a connection is paused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Paused {
    /// The person paused it.
    You,
    /// It made more changes in ten minutes than its limit.
    Limit,
    /// It was not used for three months.
    Unused,
}

impl Paused {
    fn as_str(self) -> &'static str {
        match self {
            Paused::You => "you",
            Paused::Limit => "limit",
            Paused::Unused => "unused",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "you" => Some(Paused::You),
            "limit" => Some(Paused::Limit),
            "unused" => Some(Paused::Unused),
            _ => None,
        }
    }
}

/// One connected program, as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: String,
    /// The name the person gave it, never one the program claims.
    pub name: String,
    pub kind: Kind,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    /// Removed: its key no longer works. Kept so its activity still names it.
    pub removed_at: Option<i64>,
    pub paused_at: Option<i64>,
    pub paused_why: Option<Paused>,
    pub ask_changes: bool,
    pub ask_after_others: bool,
    /// Changes allowed in ten minutes before it pauses itself; 0 is no limit.
    pub change_limit: i64,
    pub pause_unused: bool,
    pub old_key_at: Option<i64>,
    /// Each service it may use, in [`SERVICES`]' order; a service not here is Off.
    pub access: Vec<(String, Level)>,
    #[serde(skip)]
    pub key_hash: String,
}

impl Client {
    /// Its level for `service`.
    #[must_use]
    pub fn level(&self, service: &str) -> Level {
        self.access
            .iter()
            .find(|(s, _)| s == service)
            .map_or(Level::Off, |(_, l)| *l)
    }
}

/// The options a connection can be given in Settings, each left as it is when absent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    pub ask_changes: Option<bool>,
    pub ask_after_others: Option<bool>,
    pub change_limit: Option<i64>,
    pub pause_unused: Option<bool>,
}

/// A change waiting for the person to allow, as recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub id: i64,
    pub client_id: String,
    pub session: String,
    pub service: String,
    pub verb: String,
    pub tool: String,
    pub summary: String,
    /// JSON: every item the change touches.
    pub items: String,
    /// `asks` (the connection asks before changes), `shared` (it writes where others may see
    /// it) or `others` (it read what others may have written).
    pub why: String,
    pub why_detail: Option<String>,
    pub created_at: i64,
    pub expires_at: i64,
    pub decided_at: Option<i64>,
    pub decision: Option<String>,
}

/// An approval to record.
#[derive(Debug, Clone)]
pub struct NewApproval<'a> {
    pub client_id: &'a str,
    pub session: &'a str,
    pub service: &'a str,
    pub verb: &'a str,
    pub tool: &'a str,
    pub summary: &'a str,
    pub items: &'a str,
    pub why: &'a str,
    pub why_detail: Option<&'a str>,
    pub created_at: i64,
    pub expires_at: i64,
}

/// What a connection did, to record.
#[derive(Debug, Clone)]
pub struct NewActivity<'a> {
    pub client_id: &'a str,
    pub at: i64,
    pub service: &'a str,
    pub tool: &'a str,
    /// `read`, `write`, `denied` or `failed`.
    pub what: &'a str,
    pub sentence: &'a str,
    /// The same sentence in parts (JSON), for the window to say in its reader's language.
    pub words: Option<&'a str>,
    pub items: &'a str,
    pub count: i64,
    pub reason: Option<&'a str>,
    pub request_id: Option<&'a str>,
}

/// One outbox entry a write made, to record with its activity.
#[derive(Debug, Clone)]
pub struct NewChange<'a> {
    pub outbox_id: i64,
    pub service: &'a str,
    pub record: &'a str,
    pub kind: &'a str,
    pub payload: &'a str,
    pub own_entry: bool,
    pub undo: &'a str,
}

/// One outbox entry a write made, and where it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: i64,
    pub activity_id: i64,
    /// While it is still in the outbox.
    pub outbox_id: Option<i64>,
    pub service: String,
    pub record: String,
    pub kind: String,
    #[serde(skip)]
    pub payload: String,
    pub own_entry: bool,
    #[serde(skip)]
    pub undo: String,
    /// `waiting`, `synced`, `refused`, `replaced` or `undone`.
    pub state: String,
}

/// One line of a connection's activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: i64,
    pub client_id: String,
    pub at: i64,
    pub service: String,
    pub tool: String,
    pub what: String,
    pub sentence: String,
    /// JSON: the sentence in parts; `None` for a line kept before there were parts.
    #[serde(skip)]
    pub words: Option<String>,
    /// JSON: the items read or written.
    pub items: String,
    pub count: i64,
    pub reason: Option<String>,
    pub request_id: Option<String>,
    #[serde(skip)]
    pub answer: Option<String>,
    pub changes: Vec<Change>,
}

impl Activity {
    /// Where a write stands, from its changes: refused if Apple refused any of it, waiting
    /// while any of it waits, undone once all of it is, synced otherwise. `None` for a read
    /// or a request turned down.
    #[must_use]
    pub fn state(&self) -> Option<&'static str> {
        if self.what != "write" || self.changes.is_empty() {
            return None;
        }
        let any = |s: &str| self.changes.iter().any(|c| c.state == s);
        Some(if any("refused") {
            "refused"
        } else if any("waiting") {
            "waiting"
        } else if self.changes.iter().all(|c| c.state == "undone") {
            "undone"
        } else {
            "synced"
        })
    }
}

const CLIENT_COLUMNS: &str = "id, name, kind, key_hash, created_at, last_used_at, removed_at,
     paused_at, paused_why, ask_changes, ask_after_others, change_limit, pause_unused, old_key_at";

fn client_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Client> {
    let kind: String = r.get(2)?;
    let paused: Option<String> = r.get(8)?;
    Ok(Client {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: Kind::parse(&kind).unwrap_or(Kind::Mcp),
        key_hash: r.get(3)?,
        created_at: r.get(4)?,
        last_used_at: r.get(5)?,
        removed_at: r.get(6)?,
        paused_at: r.get(7)?,
        paused_why: paused.as_deref().and_then(Paused::parse),
        ask_changes: r.get::<_, i64>(9)? != 0,
        ask_after_others: r.get::<_, i64>(10)? != 0,
        change_limit: r.get(11)?,
        pause_unused: r.get::<_, i64>(12)? != 0,
        old_key_at: r.get(13)?,
        access: Vec::new(),
    })
}

const APPROVAL_COLUMNS: &str = "id, client_id, session, service, verb, tool, summary, items, why,
     why_detail, created_at, expires_at, decided_at, decision";

fn approval_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Approval> {
    Ok(Approval {
        id: r.get(0)?,
        client_id: r.get(1)?,
        session: r.get(2)?,
        service: r.get(3)?,
        verb: r.get(4)?,
        tool: r.get(5)?,
        summary: r.get(6)?,
        items: r.get(7)?,
        why: r.get(8)?,
        why_detail: r.get(9)?,
        created_at: r.get(10)?,
        expires_at: r.get(11)?,
        decided_at: r.get(12)?,
        decision: r.get(13)?,
    })
}

const ACTIVITY_COLUMNS: &str =
    "id, client_id, at, service, tool, what, sentence, items, count, reason, \
     request_id, answer, words";

fn activity_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Activity> {
    Ok(Activity {
        id: r.get(0)?,
        client_id: r.get(1)?,
        at: r.get(2)?,
        service: r.get(3)?,
        tool: r.get(4)?,
        what: r.get(5)?,
        sentence: r.get(6)?,
        items: r.get(7)?,
        count: r.get(8)?,
        reason: r.get(9)?,
        request_id: r.get(10)?,
        answer: r.get(11)?,
        words: r.get(12)?,
        changes: Vec::new(),
    })
}

const CHANGE_COLUMNS: &str =
    "id, activity_id, outbox_id, service, record, kind, payload, own_entry, undo, state";

fn change_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Change> {
    Ok(Change {
        id: r.get(0)?,
        activity_id: r.get(1)?,
        outbox_id: r.get(2)?,
        service: r.get(3)?,
        record: r.get(4)?,
        kind: r.get(5)?,
        payload: r.get(6)?,
        own_entry: r.get::<_, i64>(7)? != 0,
        undo: r.get(8)?,
        state: r.get(9)?,
    })
}

/// Said when something is asked of a service this module does not know.
fn unknown(what: &str) -> crate::Error {
    crate::Error::Io(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        what.to_string(),
    ))
}

impl Library {
    // --- Connected programs.

    /// A program connected, with every service Off and the options' defaults.
    pub fn connection_add(
        &mut self,
        id: &str,
        name: &str,
        kind: Kind,
        key_hash: &str,
        now: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO connection_clients (id, name, kind, key_hash, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, name, kind.as_str(), key_hash, now],
        )?;
        Ok(())
    }

    /// Every connection, removed ones too (their activity still names them), oldest first.
    pub fn connections(&self) -> Result<Vec<Client>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CLIENT_COLUMNS} FROM connection_clients ORDER BY created_at, id"
        ))?;
        let mut clients = stmt
            .query_map([], client_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for c in &mut clients {
            c.access = self.connection_access(&c.id)?;
        }
        Ok(clients)
    }

    /// One connection, by id.
    pub fn connection(&self, id: &str) -> Result<Option<Client>> {
        let client = self
            .conn
            .query_row(
                &format!("SELECT {CLIENT_COLUMNS} FROM connection_clients WHERE id = ?1"),
                params![id],
                client_row,
            )
            .optional()?;
        let Some(mut client) = client else {
            return Ok(None);
        };
        client.access = self.connection_access(id)?;
        Ok(Some(client))
    }

    fn connection_access(&self, id: &str) -> Result<Vec<(String, Level)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT service, level FROM connection_access WHERE client_id = ?1")?;
        let rows = stmt.query_map(params![id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut access: Vec<(String, Level)> = rows
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(s, l)| {
                // Whatever is stored, one that can only be read is only read.
                let level = Level::parse(&l)?;
                let read_only = READ_ONLY.contains(&s.as_str());
                Some((
                    s,
                    if read_only {
                        level.min(Level::Read)
                    } else {
                        level
                    },
                ))
            })
            .collect();
        access.sort_by_key(|(s, _)| SERVICES.iter().position(|x| x == s));
        Ok(access)
    }

    /// A connection's name, as the person gives it.
    pub fn connection_rename(&mut self, id: &str, name: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE connection_clients SET name = ?2 WHERE id = ?1",
            params![id, name],
        )? == 1)
    }

    /// What a connection may do with `service`. Off takes the service away altogether; more
    /// than reading one of [`READ_ONLY`] is refused.
    pub fn connection_set_level(&mut self, id: &str, service: &str, level: Level) -> Result<()> {
        if !SERVICES.contains(&service) {
            return Err(unknown(&format!("no service is called {service}")));
        }
        if level > Level::Read && READ_ONLY.contains(&service) {
            return Err(unknown(&format!("{service} can only be Off or Read Only")));
        }
        if level == Level::Off {
            self.conn.execute(
                "DELETE FROM connection_access WHERE client_id = ?1 AND service = ?2",
                params![id, service],
            )?;
        } else {
            self.conn.execute(
                "INSERT INTO connection_access (client_id, service, level) VALUES (?1, ?2, ?3)
                 ON CONFLICT (client_id, service) DO UPDATE SET level = excluded.level",
                params![id, service, level.as_str()],
            )?;
        }
        Ok(())
    }

    /// A connection's options, each given one set and the rest left as they are.
    pub fn connection_set_options(&mut self, id: &str, options: &Options) -> Result<()> {
        let flag = |b: Option<bool>| b.map(i64::from);
        self.conn.execute(
            "UPDATE connection_clients SET
                 ask_changes = coalesce(?2, ask_changes),
                 ask_after_others = coalesce(?3, ask_after_others),
                 change_limit = coalesce(?4, change_limit),
                 pause_unused = coalesce(?5, pause_unused)
             WHERE id = ?1",
            params![
                id,
                flag(options.ask_changes),
                flag(options.ask_after_others),
                options.change_limit.map(|n| n.max(0)),
                flag(options.pause_unused),
            ],
        )?;
        Ok(())
    }

    /// Removed: its key stops working at once, and the approvals it was waiting on go.
    pub fn connection_remove(&mut self, id: &str, now: i64) -> Result<bool> {
        let tx = self.conn.savepoint()?;
        let n = tx.execute(
            "UPDATE connection_clients SET removed_at = ?2 WHERE id = ?1 AND removed_at IS NULL",
            params![id, now],
        )?;
        tx.execute(
            "UPDATE connection_approvals SET decided_at = ?2, decision = 'deny'
             WHERE client_id = ?1 AND decided_at IS NULL",
            params![id, now],
        )?;
        tx.execute(
            "DELETE FROM connection_access WHERE client_id = ?1",
            params![id],
        )?;
        tx.commit()?;
        Ok(n == 1)
    }

    /// Every connection forgotten, with its access, approvals and activity: signed out, no
    /// program keeps a way in, whether or not the account's copy stays on this computer.
    pub fn connections_forget_all(&mut self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM connection_changes; DELETE FROM connection_activity;
             DELETE FROM connection_approvals; DELETE FROM connection_access;
             DELETE FROM connection_clients;",
        )?;
        Ok(())
    }

    /// Whether any connection is live (not removed): the only time Skykeep listens for one.
    pub fn connections_any(&self) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM connection_clients WHERE removed_at IS NULL)",
            [],
            |r| r.get(0),
        )?)
    }

    /// Paused, for `why`. Already paused, it stays paused for the first reason.
    pub fn connection_pause(&mut self, id: &str, why: Paused, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE connection_clients SET paused_at = ?2, paused_why = ?3
             WHERE id = ?1 AND paused_at IS NULL AND removed_at IS NULL",
            params![id, now, why.as_str()],
        )? == 1)
    }

    /// Resumed. Counted as used now, so one paused for being unused is not paused again at once.
    pub fn connection_resume(&mut self, id: &str, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE connection_clients SET paused_at = NULL, paused_why = NULL,
                    last_used_at = max(coalesce(last_used_at, 0), ?2)
             WHERE id = ?1 AND removed_at IS NULL",
            params![id, now],
        )? == 1)
    }

    /// The program asked something with this connection's key.
    pub fn connection_used(&mut self, id: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE connection_clients SET last_used_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    /// A removed connection's key was tried.
    pub fn connection_old_key(&mut self, id: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE connection_clients SET old_key_at = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    /// Every connection that may pause when unused and was last used (or, never used, made)
    /// before `before`, paused now. Answers those paused, for one notice each.
    pub fn connections_pause_unused(&mut self, before: i64, now: i64) -> Result<Vec<Client>> {
        let ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM connection_clients
                 WHERE pause_unused != 0 AND paused_at IS NULL AND removed_at IS NULL
                   AND coalesce(last_used_at, created_at) < ?1",
            )?;
            let rows = stmt.query_map(params![before], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut paused = Vec::new();
        for id in ids {
            if self.connection_pause(&id, Paused::Unused, now)? {
                if let Some(c) = self.connection(&id)? {
                    paused.push(c);
                }
            }
        }
        Ok(paused)
    }

    // --- Changes waiting for the person.

    /// A change recorded as waiting for the person, answering its id.
    pub fn approval_add(&mut self, a: &NewApproval<'_>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO connection_approvals (client_id, session, service, verb, tool, summary,
                                               items, why, why_detail, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                a.client_id,
                a.session,
                a.service,
                a.verb,
                a.tool,
                a.summary,
                a.items,
                a.why,
                a.why_detail,
                a.created_at,
                a.expires_at
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// One approval, by id.
    pub fn approval(&self, id: i64) -> Result<Option<Approval>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {APPROVAL_COLUMNS} FROM connection_approvals WHERE id = ?1"),
                params![id],
                approval_row,
            )
            .optional()?)
    }

    /// Every change still waiting for the person at `now`, oldest first.
    pub fn approvals_waiting(&self, now: i64) -> Result<Vec<Approval>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {APPROVAL_COLUMNS} FROM connection_approvals
             WHERE decided_at IS NULL AND expires_at > ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![now], approval_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The person's answer, `allow` or `deny`, taken only while the approval still waits:
    /// one that timed out or was answered already stays as it was. Whether it was taken.
    pub fn approval_decide(&mut self, id: i64, allow: bool, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE connection_approvals SET decided_at = ?2, decision = ?3
             WHERE id = ?1 AND decided_at IS NULL AND expires_at > ?2",
            params![id, now, if allow { "allow" } else { "deny" }],
        )? == 1)
    }

    /// Every approval past its time with no answer, recorded as expired (a no). Answers their
    /// ids. Run at start too: a waiting request does not outlive the app that held it.
    pub fn approvals_expire(&mut self, now: i64) -> Result<Vec<i64>> {
        let ids: Vec<i64> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM connection_approvals WHERE decided_at IS NULL AND expires_at <= ?1",
            )?;
            let rows = stmt.query_map(params![now], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        self.conn.execute(
            "UPDATE connection_approvals SET decided_at = ?1, decision = 'expired'
             WHERE decided_at IS NULL AND expires_at <= ?1",
            params![now],
        )?;
        Ok(ids)
    }

    /// One approval settled as expired, if still unanswered: its wait ended (timed out, or the
    /// chat that asked closed first).
    pub fn approval_expire(&mut self, id: i64, now: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE connection_approvals SET decided_at = ?2, decision = 'expired'
             WHERE id = ?1 AND decided_at IS NULL",
            params![id, now],
        )? == 1)
    }

    /// Every approval not yet answered, expired at once: the app is starting, and whatever
    /// asked for them went with the run that ended.
    pub fn approvals_expire_all(&mut self, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE connection_approvals SET decided_at = ?1, decision = 'expired'
             WHERE decided_at IS NULL",
            params![now],
        )?;
        Ok(())
    }

    // --- Activity.

    /// What a connection did, answering its id. A request id already recorded for the same
    /// connection is refused by the library (a unique index): see [`Self::activity_by_request`].
    pub fn activity_add(&mut self, a: &NewActivity<'_>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO connection_activity (client_id, at, service, tool, what, sentence, items,
                                              count, reason, request_id, words)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                a.client_id,
                a.at,
                a.service,
                a.tool,
                a.what,
                a.sentence,
                a.items,
                a.count,
                a.reason,
                a.request_id,
                a.words
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        // Past the most kept: the oldest go, but never a write still waiting to sync.
        self.conn.execute(
            "DELETE FROM connection_activity WHERE id <= ?1 - ?2 AND id NOT IN
               (SELECT activity_id FROM connection_changes WHERE state = 'waiting')",
            params![id, ACTIVITY_ROWS],
        )?;
        Ok(id)
    }

    /// A read recorded: folded into the service's line before it when that is the same
    /// connection's read with the same tool in the same minute (a model reading page after page makes one
    /// line, not hundreds), else a new line. `said` says the read for a total count — its
    /// sentence, and the same in parts (JSON); the items kept are the first 50. Answers the
    /// line's id.
    pub fn activity_read(
        &mut self,
        client_id: &str,
        at: i64,
        service: &str,
        tool: &str,
        items: &[(String, String)],
        said: impl Fn(i64) -> (String, String),
    ) -> Result<i64> {
        let last: Option<(i64, i64, String)> = self
            .conn
            .query_row(
                "SELECT id, count, items FROM connection_activity
                 WHERE client_id = ?1 AND tool = ?2 AND what = 'read' AND at / 60 = ?3 / 60
                   AND id = (SELECT max(id) FROM connection_activity
                             WHERE client_id = ?1 AND service = ?4)",
                params![client_id, tool, at, service],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let new = i64::try_from(items.len()).unwrap_or(i64::MAX);
        let listed = |kept: Vec<serde_json::Value>| {
            let mut kept = kept;
            for (id, title) in items {
                if kept.len() >= 50 {
                    break;
                }
                if !kept.iter().any(|k| k["id"] == id.as_str()) {
                    kept.push(serde_json::json!({ "id": id, "title": title }));
                }
            }
            serde_json::Value::Array(kept).to_string()
        };
        if let Some((id, count, kept)) = last {
            let kept: Vec<serde_json::Value> = serde_json::from_str(&kept).unwrap_or_default();
            let total = count.saturating_add(new);
            let (sentence, words) = said(total);
            self.conn.execute(
                "UPDATE connection_activity SET count = ?2, items = ?3, sentence = ?4, at = ?5,
                        words = ?6
                 WHERE id = ?1",
                params![id, total, listed(kept), sentence, at, words],
            )?;
            return Ok(id);
        }
        let (sentence, words) = said(new);
        self.activity_add(&NewActivity {
            client_id,
            at,
            service,
            tool,
            what: "read",
            sentence: &sentence,
            words: Some(&words),
            items: &listed(Vec::new()),
            count: new,
            reason: None,
            request_id: None,
        })
    }

    /// One outbox entry a write made, with what undoes it, waiting.
    pub fn activity_change_add(&mut self, activity: i64, c: &NewChange<'_>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO connection_changes (activity_id, outbox_id, service, record, kind,
                                             payload, own_entry, undo, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'waiting')",
            params![
                activity,
                c.outbox_id,
                c.service,
                c.record,
                c.kind,
                c.payload,
                i64::from(c.own_entry),
                c.undo
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// What a write answered the program, kept for a retry with the same request id.
    pub fn activity_set_answer(&mut self, id: i64, answer: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE connection_activity SET answer = ?2 WHERE id = ?1",
            params![id, answer],
        )?;
        Ok(())
    }

    /// A change's new state: `undone` once Undo has taken it back.
    pub fn activity_change_state(&mut self, change: i64, state: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE connection_changes SET state = ?2 WHERE id = ?1",
            params![change, state],
        )?;
        Ok(())
    }

    /// One line of activity, with its changes.
    pub fn activity(&self, id: i64) -> Result<Option<Activity>> {
        let one = self
            .conn
            .query_row(
                &format!("SELECT {ACTIVITY_COLUMNS} FROM connection_activity WHERE id = ?1"),
                params![id],
                activity_row,
            )
            .optional()?;
        let Some(mut one) = one else { return Ok(None) };
        one.changes = self.activity_changes(id)?;
        Ok(Some(one))
    }

    /// The activity a connection recorded under its own request id, if any.
    pub fn activity_by_request(&self, client: &str, request_id: &str) -> Result<Option<Activity>> {
        let id: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM connection_activity WHERE client_id = ?1 AND request_id = ?2",
                params![client, request_id],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => self.activity(id),
            None => Ok(None),
        }
    }

    /// Activity newest first: one connection's or everyone's, at most `limit` lines, only
    /// lines before `before` when given (the next page).
    pub fn activities(
        &self,
        client: Option<&str>,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Activity>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ACTIVITY_COLUMNS} FROM connection_activity
             WHERE (?1 IS NULL OR client_id = ?1) AND (?2 IS NULL OR id < ?2)
             ORDER BY id DESC LIMIT ?3"
        ))?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut lines = stmt
            .query_map(params![client, before, limit], activity_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for line in &mut lines {
            line.changes = self.activity_changes(line.id)?;
        }
        Ok(lines)
    }

    fn activity_changes(&self, activity: i64) -> Result<Vec<Change>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {CHANGE_COLUMNS} FROM connection_changes WHERE activity_id = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![activity], change_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Activity older than `before` let go of, with its changes, and approvals answered as
    /// long ago. Activity is kept [`ACTIVITY_KEPT`].
    pub fn activity_prune(&mut self, before: i64) -> Result<usize> {
        let n = self.conn.execute(
            "DELETE FROM connection_activity WHERE at < ?1",
            params![before],
        )?;
        self.conn.execute(
            "DELETE FROM connection_approvals WHERE decided_at IS NOT NULL AND decided_at < ?1",
            params![before],
        )?;
        Ok(n)
    }

    /// Every line of activity let go of, the person's Clear Activity: a write still waiting
    /// to sync stays, so its Undo is not lost with the list.
    pub fn activity_clear(&mut self) -> Result<()> {
        self.conn.execute(
            "DELETE FROM connection_activity WHERE id NOT IN
               (SELECT activity_id FROM connection_changes WHERE state = 'waiting')",
            [],
        )?;
        Ok(())
    }

    /// The outbox entry `id` as it stands, if it is still there: (tries, refused, payload).
    pub fn outbox_entry(&self, id: i64) -> Result<Option<(i64, bool, String)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT tries, refused_at IS NOT NULL, payload FROM outbox WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }

    /// The newest outbox entry, its id: what a write made comes after it.
    pub fn outbox_last_id(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT coalesce(max(id), 0) FROM outbox", [], |r| r.get(0))?)
    }

    /// Every outbox entry for `record` after `after`, oldest first: what one write made.
    pub fn outbox_made_since(
        &self,
        after: i64,
        record: &str,
    ) -> Result<Vec<crate::outbox::Pending>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, service, record, kind, payload, tries, faults FROM outbox
             WHERE id > ?1 AND record = ?2 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![after, record], |r| {
            Ok(crate::outbox::Pending {
                id: r.get(0)?,
                service: r.get(1)?,
                record: r.get(2)?,
                kind: r.get(3)?,
                payload: r.get(4)?,
                tries: r.get(5)?,
                faults: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library_with(id: &str) -> Library {
        let mut lib = Library::in_memory().unwrap();
        lib.connection_add(id, "Claude", Kind::Mcp, "hash", 100)
            .unwrap();
        lib
    }

    /// A new connection can use nothing; a level given is the one read back, and Off takes
    /// the service away. Removed, its access goes with it at once.
    #[test]
    fn a_connection_starts_with_nothing_and_keeps_what_it_is_given() {
        let mut lib = library_with("c1");
        let c = lib.connection("c1").unwrap().unwrap();
        assert!(c.access.is_empty());
        assert_eq!(c.level("notes"), Level::Off);
        assert!(c.ask_changes && c.ask_after_others && c.pause_unused);
        assert_eq!(c.change_limit, 20);
        lib.connection_set_level("c1", "reminders", Level::Full)
            .unwrap();
        lib.connection_set_level("c1", "notes", Level::Read)
            .unwrap();
        let c = lib.connection("c1").unwrap().unwrap();
        assert_eq!(
            c.access,
            vec![
                ("notes".to_string(), Level::Read),
                ("reminders".to_string(), Level::Full)
            ],
            "in Settings' order"
        );
        lib.connection_set_level("c1", "notes", Level::Off).unwrap();
        assert_eq!(
            lib.connection("c1").unwrap().unwrap().level("notes"),
            Level::Off
        );
        assert!(lib.connection_set_level("c1", "mail", Level::Read).is_err());
        assert!(lib.connection_remove("c1", 200).unwrap());
        let c = lib.connection("c1").unwrap().unwrap();
        assert_eq!(c.removed_at, Some(200));
        assert!(c.access.is_empty(), "removed, it can use nothing");
        assert!(!lib.connection_remove("c1", 300).unwrap(), "once");
    }

    /// Unused for long enough, a connection pauses once, for that reason; one used since, one
    /// the person keeps on, or one paused already, is left alone.
    #[test]
    fn unused_connections_pause_once() {
        let mut lib = library_with("old");
        lib.connection_add("used", "Cursor", Kind::Mcp, "h", 100)
            .unwrap();
        lib.connection_add("kept", "LM Studio", Kind::Mcp, "h", 100)
            .unwrap();
        lib.connection_used("used", 5_000).unwrap();
        lib.connection_set_options(
            "kept",
            &Options {
                pause_unused: Some(false),
                ..Options::default()
            },
        )
        .unwrap();
        let paused = lib.connections_pause_unused(1_000, 6_000).unwrap();
        assert_eq!(
            paused.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["old"]
        );
        assert_eq!(paused[0].paused_why, Some(Paused::Unused));
        assert!(lib
            .connections_pause_unused(1_000, 7_000)
            .unwrap()
            .is_empty());
        // Resumed, it counts as used now and is not paused again by the same check.
        assert!(lib.connection_resume("old", 8_000).unwrap());
        assert!(lib
            .connections_pause_unused(1_000, 9_000)
            .unwrap()
            .is_empty());
    }

    /// An approval is answered once, only while it waits; past its time it is a no.
    #[test]
    fn an_approval_is_answered_once_and_expires_to_a_no() {
        let mut lib = library_with("c1");
        let ask = |lib: &mut Library, created: i64| {
            lib.approval_add(&NewApproval {
                client_id: "c1",
                session: "s",
                service: "reminders",
                verb: "create",
                tool: "reminders_create",
                summary: "Claude wants to add a reminder",
                items: "[]",
                why: "asks",
                why_detail: None,
                created_at: created,
                expires_at: created + 180,
            })
            .unwrap()
        };
        let a = ask(&mut lib, 1_000);
        let b = ask(&mut lib, 1_000);
        assert_eq!(lib.approvals_waiting(1_010).unwrap().len(), 2);
        assert!(lib.approval_decide(a, true, 1_020).unwrap());
        assert!(!lib.approval_decide(a, false, 1_030).unwrap(), "answered");
        assert_eq!(
            lib.approval(a).unwrap().unwrap().decision.as_deref(),
            Some("allow")
        );
        assert!(!lib.approval_decide(b, true, 1_180).unwrap(), "too late");
        assert_eq!(lib.approvals_expire(1_180).unwrap(), vec![b]);
        assert_eq!(
            lib.approval(b).unwrap().unwrap().decision.as_deref(),
            Some("expired")
        );
        assert!(lib.approvals_waiting(1_180).unwrap().is_empty());
        // Removed while one waits: that one is a no.
        let c = ask(&mut lib, 2_000);
        lib.connection_remove("c1", 2_010).unwrap();
        assert_eq!(
            lib.approval(c).unwrap().unwrap().decision.as_deref(),
            Some("deny")
        );
    }

    /// Contacts, Drive and Photos can be Off or Read Only and nothing more, whoever asks; and a
    /// library from before keeps every app's access and its activity, but for Contacts, taken
    /// back to Read Only where more had been chosen.
    #[test]
    fn what_can_only_be_read_is_and_older_access_is_kept() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        let before = 75;
        crate::migrate_with(
            &mut conn,
            &crate::schema::MIGRATIONS[..before],
            crate::schema::FIXUPS,
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO connection_clients (id, name, kind, key_hash, created_at)
                 VALUES ('c1', 'Claude', 'mcp', 'hash', 1), ('c2', 'Cursor', 'mcp', 'hash2', 2);
             INSERT INTO connection_access (client_id, service, level)
                 VALUES ('c1', 'notes', 'full'), ('c1', 'calendar', 'read'),
                        ('c1', 'contacts', 'full'), ('c1', 'reminders', 'full'),
                        ('c2', 'contacts', 'add');
             INSERT INTO connection_activity (id, client_id, at, service, tool, what, sentence)
                 VALUES (7, 'c1', 5, 'notes', 'notes_search', 'read', 'read 3 notes');
             INSERT INTO connection_changes
                    (activity_id, service, record, kind, payload, own_entry, undo, state)
                 VALUES (7, 'notes', 'N1', 'create', '{}', 1, '{}', 'synced');",
        )
        .unwrap();
        crate::migrate_with(&mut conn, crate::schema::MIGRATIONS, crate::schema::FIXUPS).unwrap();
        let access: Vec<(String, String, String)> = conn
            .prepare("SELECT client_id, service, level FROM connection_access ORDER BY 1, 2")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let row = |c: &str, s: &str, l: &str| (c.to_string(), s.to_string(), l.to_string());
        assert_eq!(
            access,
            [
                row("c1", "calendar", "read"),
                row("c1", "contacts", "read"),
                row("c1", "notes", "full"),
                row("c1", "reminders", "full"),
                row("c2", "contacts", "read")
            ]
        );
        let lines: i64 = conn
            .query_row(
                "SELECT count(*) FROM connection_activity a JOIN connection_changes c
                 ON c.activity_id = a.id WHERE a.id = 7",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(lines, 1, "activity and its changes kept");
        // Still the connection's: gone with it.
        conn.execute("DELETE FROM connection_clients WHERE id = 'c2'", [])
            .unwrap();
        let left: i64 = conn
            .query_row(
                "SELECT count(*) FROM connection_access WHERE client_id = 'c2'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);

        let mut lib = library_with("c1");
        for service in READ_ONLY {
            assert_eq!(
                lib.connection("c1").unwrap().unwrap().level(service),
                Level::Off
            );
            lib.connection_set_level("c1", service, Level::Read)
                .unwrap();
            for level in [Level::Add, Level::Full] {
                assert!(lib.connection_set_level("c1", service, level).is_err());
                assert!(
                    lib.conn
                        .execute(
                            "UPDATE connection_access SET level = ?1 WHERE service = ?2",
                            params![level.as_str(), service],
                        )
                        .is_err(),
                    "nor by the table itself"
                );
            }
            assert_eq!(
                lib.connection("c1").unwrap().unwrap().level(service),
                Level::Read
            );
        }
    }

    fn write(lib: &mut Library, outbox: i64, request: Option<&str>) -> i64 {
        let a = lib
            .activity_add(&NewActivity {
                client_id: "c1",
                at: 1_000,
                service: "reminders",
                tool: "reminders_create",
                what: "write",
                sentence: "added “Milk” to Groceries",
                words: Some(r#"{"key":"did","act":"reminderAdd","count":1,"title":"Milk"}"#),
                items: "[]",
                count: 1,
                reason: None,
                request_id: request,
            })
            .unwrap();
        lib.activity_change_add(
            a,
            &NewChange {
                outbox_id: outbox,
                service: "reminders",
                record: "R1",
                kind: "create",
                payload: "{}",
                own_entry: true,
                undo: "{}",
            },
        )
        .unwrap();
        a
    }

    /// A write's state is what its outbox entry did: waiting, then synced once Apple took it,
    /// or refused; sent again, it waits again; replaced before it went, it says so; and Undo's
    /// own "undone" is never overwritten by the entry leaving.
    #[test]
    fn a_write_follows_its_outbox_entry() {
        let mut lib = library_with("c1");
        let state = |lib: &Library, a: i64| lib.activity(a).unwrap().unwrap().state();

        let sent = lib
            .outbox_append("reminders", "R1", "create", "{}")
            .unwrap();
        let a = write(&mut lib, sent, Some("req-1"));
        assert_eq!(state(&lib, a), Some("waiting"));
        let taken = lib.outbox_take("reminders").unwrap().unwrap();
        lib.outbox_done(taken.id).unwrap();
        assert_eq!(state(&lib, a), Some("synced"));
        assert_eq!(lib.activity(a).unwrap().unwrap().changes[0].outbox_id, None);

        let refused = lib
            .outbox_append("reminders", "R2", "create", "{}")
            .unwrap();
        let b = write(&mut lib, refused, None);
        lib.outbox_take("reminders").unwrap();
        lib.outbox_refuse(refused, "no").unwrap();
        assert_eq!(state(&lib, b), Some("refused"));
        assert!(lib.outbox_resend(refused).unwrap());
        assert_eq!(state(&lib, b), Some("waiting"), "sent again");
        let again = lib.activity(b).unwrap().unwrap().changes[0]
            .outbox_id
            .unwrap();
        assert_ne!(again, refused);
        let taken = lib.outbox_take("reminders").unwrap().unwrap();
        lib.outbox_refuse(taken.id, "still no").unwrap();
        lib.outbox_discard(taken.id).unwrap();
        assert_eq!(state(&lib, b), Some("refused"), "let go of, still refused");

        let tick = lib.outbox_push("reminders", "R3", "done", "true").unwrap();
        let c = write(&mut lib, tick, None);
        lib.outbox_push("reminders", "R3", "done", "false").unwrap();
        let line = lib.activity(c).unwrap().unwrap();
        assert_eq!(line.changes[0].state, "replaced");

        let undone = lib
            .outbox_append("reminders", "R4", "create", "{}")
            .unwrap();
        let d = write(&mut lib, undone, None);
        let change = lib.activity(d).unwrap().unwrap().changes[0].id;
        lib.activity_change_state(change, "undone").unwrap();
        assert!(lib.outbox_withdraw(undone).unwrap());
        assert_eq!(state(&lib, d), Some("undone"));

        // A retry with the same request id finds the first; a second line under it is refused.
        assert_eq!(
            lib.activity_by_request("c1", "req-1").unwrap().unwrap().id,
            a
        );
        assert!(lib
            .activity_add(&NewActivity {
                client_id: "c1",
                at: 1,
                service: "reminders",
                tool: "reminders_create",
                what: "write",
                sentence: "",
                words: None,
                items: "[]",
                count: 0,
                reason: None,
                request_id: Some("req-1"),
            })
            .is_err());
    }

    /// Activity older than 30 days goes; Clear Activity keeps a write still waiting, so its
    /// Undo is not lost.
    #[test]
    fn activity_is_kept_thirty_days_and_clear_keeps_what_waits() {
        let mut lib = library_with("c1");
        let synced = lib
            .outbox_append("reminders", "R1", "create", "{}")
            .unwrap();
        let old = write(&mut lib, synced, None);
        lib.conn
            .execute(
                "UPDATE connection_activity SET at = 10 WHERE id = ?1",
                [old],
            )
            .unwrap();
        let waiting = lib
            .outbox_append("reminders", "R2", "create", "{}")
            .unwrap();
        let kept = write(&mut lib, waiting, None);
        assert_eq!(lib.activity_prune(500).unwrap(), 1);
        assert!(lib.activity(old).unwrap().is_none());
        lib.activity_add(&NewActivity {
            client_id: "c1",
            at: 2_000,
            service: "notes",
            tool: "notes_search",
            what: "read",
            sentence: "read 3 notes",
            words: None,
            items: "[]",
            count: 3,
            reason: None,
            request_id: None,
        })
        .unwrap();
        lib.activity_clear().unwrap();
        let left = lib.activities(None, None, 10).unwrap();
        assert_eq!(left.iter().map(|a| a.id).collect::<Vec<_>>(), vec![kept]);
    }

    /// Reads by one connection with one tool in one minute are one line with a count; another
    /// tool, another minute or a write in between starts a new line.
    #[test]
    fn reads_fold_into_one_line_a_minute() {
        let mut lib = library_with("c1");
        let items = |ids: &[&str]| -> Vec<(String, String)> {
            ids.iter()
                .map(|i| ((*i).to_string(), format!("t{i}")))
                .collect()
        };
        let say = |n: i64| {
            (
                format!("read {n} notes"),
                format!(r#"{{"key":"read","noun":"note","count":{n}}}"#),
            )
        };
        let a = lib
            .activity_read("c1", 600, "notes", "notes_search", &items(&["a", "b"]), say)
            .unwrap();
        let b = lib
            .activity_read("c1", 630, "notes", "notes_search", &items(&["b", "c"]), say)
            .unwrap();
        assert_eq!(a, b);
        let line = lib.activity(a).unwrap().unwrap();
        assert_eq!((line.count, line.sentence.as_str()), (4, "read 4 notes"));
        assert_eq!(
            line.words.as_deref(),
            Some(r#"{"key":"read","noun":"note","count":4}"#),
            "the parts are folded with the sentence, for the total"
        );
        let kept: Vec<serde_json::Value> = serde_json::from_str(&line.items).unwrap();
        assert_eq!(kept.len(), 3, "each item once");
        let other_tool = lib
            .activity_read("c1", 640, "notes", "notes_get", &items(&["a"]), say)
            .unwrap();
        assert_ne!(other_tool, a);
        let next_minute = lib
            .activity_read("c1", 700, "notes", "notes_get", &items(&["a"]), say)
            .unwrap();
        assert_ne!(next_minute, other_tool);
    }

    /// Past the most lines kept, the oldest go — but a write still waiting to sync stays.
    #[test]
    fn activity_never_grows_past_its_cap() {
        let mut lib = library_with("c1");
        let id = lib
            .outbox_append("reminders", "R1", "create", "{}")
            .unwrap();
        let waiting = write(&mut lib, id, None);
        for n in 0..(ACTIVITY_ROWS + 50) {
            lib.activity_add(&NewActivity {
                client_id: "c1",
                at: n,
                service: "notes",
                tool: "notes_search",
                what: "denied",
                sentence: "tried",
                words: None,
                items: "[]",
                count: 0,
                reason: None,
                request_id: None,
            })
            .unwrap();
        }
        let n: i64 = lib
            .conn
            .query_row("SELECT count(*) FROM connection_activity", [], |r| r.get(0))
            .unwrap();
        assert!(n <= ACTIVITY_ROWS + 1, "{n}");
        assert!(
            lib.activity(waiting).unwrap().is_some(),
            "the waiting write kept"
        );
    }

    /// Signing out keeping the copy still forgets every connection.
    #[test]
    fn every_connection_can_be_forgotten_at_once() {
        let mut lib = library_with("c1");
        assert!(lib.connections_any().unwrap());
        let id = lib.outbox_append("notes", "N", "create", "{}").unwrap();
        write(&mut lib, id, None);
        lib.connections_forget_all().unwrap();
        assert!(!lib.connections_any().unwrap());
        assert!(lib.activities(None, None, 10).unwrap().is_empty());
        assert_eq!(
            lib.outbox_count().unwrap(),
            1,
            "the change itself still goes to Apple"
        );
    }

    /// Signed out, every connection goes with the account, so the next account's data is
    /// never open to a program the last account allowed.
    #[test]
    fn signing_out_forgets_every_connection() {
        let mut lib = library_with("c1");
        lib.connection_set_level("c1", "notes", Level::Full)
            .unwrap();
        let id = lib.outbox_append("notes", "N", "create", "{}").unwrap();
        write(&mut lib, id, None);
        lib.forget_account().unwrap();
        assert!(lib.connections().unwrap().is_empty());
        assert!(lib.activities(None, None, 10).unwrap().is_empty());
    }
}
