//! Changes made on this computer that Apple has not yet taken. The library shows each at once;
//! the app sends them behind it, in the order they were made, and keeps them here — across a
//! restart, or while offline — until Apple has them.
//!
//! A change is recorded here in the same library as the records it changes, before anything
//! is sent: a crash at any point after the command returned finds it still waiting. One being
//! sent is counted as tried *before* it goes, so a change that may already be at Apple is never
//! rewritten in place — later edits queue behind it instead. One Apple turns down for good is
//! kept, marked refused, until the person sends it again or lets it go: never dropped unseen.

use crate::problem::{Kind, Problem};
use crate::{Library, Result};
use rusqlite::{params, OptionalExtension};

/// One change waiting for Apple.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub id: i64,
    /// Which part of iCloud it is for: "reminders", "notes", "contacts".
    pub service: String,
    /// The record it changes.
    pub record: String,
    /// What it does, in the service's own words: "done", "save", "create", …
    pub kind: String,
    /// The change itself, as JSON.
    pub payload: String,
    /// How many times it has been sent (or begun to be).
    pub tries: i64,
    /// How many of those met a fault rather than an Apple out of reach (`outbox_retry`).
    pub faults: i64,
}

/// A change Apple turned down for good, kept with its reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub change: Pending,
    pub reason: String,
    /// The kind of the refusal, for the window's words; `None` for one refused before kinds
    /// were kept, or by a newer version with a kind this one doesn't know.
    pub kind: Option<Kind>,
    pub made_at: i64,
    pub refused_at: i64,
}

const COLUMNS: &str = "id, service, record, kind, payload, tries, faults";

fn pending(r: &rusqlite::Row<'_>) -> rusqlite::Result<Pending> {
    Ok(Pending {
        id: r.get(0)?,
        service: r.get(1)?,
        record: r.get(2)?,
        kind: r.get(3)?,
        payload: r.get(4)?,
        tries: r.get(5)?,
        faults: r.get(6)?,
    })
}

impl Library {
    /// Queue a change. One still waiting of the same kind on the same record and never sent is
    /// replaced, and the new one goes to the back: only the last word on a field needs to reach
    /// Apple (ticked, unticked, ticked is ticked).
    pub fn outbox_push(
        &mut self,
        service: &str,
        record: &str,
        kind: &str,
        payload: &str,
    ) -> Result<i64> {
        let tx = self.conn.savepoint()?;
        tx.execute(
            "DELETE FROM outbox WHERE service = ?1 AND record = ?2 AND kind = ?3 AND tries = 0
               AND refused_at IS NULL",
            params![service, record, kind],
        )?;
        tx.execute(
            "INSERT INTO outbox (service, record, kind, payload, made_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![service, record, kind, payload, jiff::Timestamp::now().as_second()],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    /// Queue a change at the back, whatever else waits.
    pub fn outbox_append(
        &mut self,
        service: &str,
        record: &str,
        kind: &str,
        payload: &str,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO outbox (service, record, kind, payload, made_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![service, record, kind, payload, jiff::Timestamp::now().as_second()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Rewrite a waiting change where it stands in the queue — only while it has never been
    /// sent. Whether it was: `false` means it may be on its way, and the caller queues anew.
    pub fn outbox_amend(&mut self, id: i64, payload: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE outbox SET payload = ?2 WHERE id = ?1 AND tries = 0 AND refused_at IS NULL",
            params![id, payload],
        )?;
        Ok(n == 1)
    }

    /// What is left of a change once Apple has answered part of it — a batch where some records
    /// were taken and others were not — rewritten where it stands, whether or not it was sent:
    /// only ever to less of the same change, so nothing that may be at Apple is lost, and a
    /// send again (or a refusal said) is of what Apple has not taken. Whether it was waiting.
    pub fn outbox_narrow(&mut self, id: i64, payload: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE outbox SET payload = ?2 WHERE id = ?1 AND refused_at IS NULL",
            params![id, payload],
        )?;
        Ok(n == 1)
    }

    /// A record renamed where it lives — a task moved to another list of a calendar account is
    /// a new file there — and every change still queued for it following it: by record, and
    /// wherever a payload names it. Left behind, a tick or a delete made just after the move
    /// found nothing under the old name and was refused as deleted elsewhere.
    pub fn outbox_rename(&mut self, service: &str, from: &str, to: &str) -> Result<()> {
        let quoted = |s: &str| serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""));
        self.conn.execute(
            "UPDATE outbox SET record = CASE WHEN record = ?2 THEN ?3 ELSE record END,
                               payload = replace(payload, ?4, ?5)
             WHERE service = ?1 AND (record = ?2 OR instr(payload, ?4) > 0)",
            params![service, from, to, quoted(from), quoted(to)],
        )?;
        Ok(())
    }

    /// What is waiting (not refused) for one record of one kind, oldest first.
    pub fn outbox_waiting(&self, service: &str, record: &str, kind: &str) -> Result<Vec<Pending>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM outbox WHERE service = ?1 AND record = ?2 AND kind = ?3
               AND refused_at IS NULL ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![service, record, kind], pending)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// What is waiting for one service, oldest first. Refused changes are not waiting.
    pub fn outbox_pending(&self, service: &str) -> Result<Vec<Pending>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM outbox WHERE service = ?1 AND refused_at IS NULL ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![service], pending)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Everything waiting, every service, oldest first.
    pub fn outbox_all_pending(&self) -> Result<Vec<Pending>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM outbox WHERE refused_at IS NULL ORDER BY id"
        ))?;
        let rows = stmt.query_map([], pending)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// The oldest change waiting for a service, counted as tried before it goes: from here on
    /// it may reach Apple, so it is never amended or replaced, only followed.
    pub fn outbox_take(&mut self, service: &str) -> Result<Option<Pending>> {
        let tx = self.conn.savepoint()?;
        let next = tx
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM outbox WHERE service = ?1 AND refused_at IS NULL
                     ORDER BY id LIMIT 1"
                ),
                params![service],
                pending,
            )
            .optional()?;
        let Some(mut next) = next else {
            return Ok(None);
        };
        tx.execute(
            "UPDATE outbox SET tries = tries + 1 WHERE id = ?1",
            params![next.id],
        )?;
        tx.commit()?;
        next.tries += 1;
        Ok(Some(next))
    }

    /// Every change not yet at Apple — waiting or refused — whatever its service.
    pub fn outbox_count(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT count(*) FROM outbox", [], |r| r.get(0))?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    /// Every change still on its way to Apple, whatever its service: refused ones are not
    /// (they wait for the person to send them again or let them go), so nothing that waits on
    /// this — Update and Restart — waits on them (#254).
    pub fn outbox_waiting_count(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM outbox WHERE refused_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    /// Apple has it: no longer waiting.
    pub fn outbox_done(&mut self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Not taken this time; tried again later. The reason is kept for the record, and a
    /// `fault` (anything but Apple out of reach) counted toward the change's last try.
    pub fn outbox_retry(&mut self, id: i64, error: &str, fault: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE outbox SET error = ?2, faults = faults + ?3 WHERE id = ?1",
            params![id, error, i64::from(fault)],
        )?;
        Ok(())
    }

    /// Turned down for good: kept, with why, and no longer sent.
    /// Its kind is kept beside the words, for the window to say in the reader's language.
    pub fn outbox_refuse(&mut self, id: i64, why: impl Into<Problem>) -> Result<()> {
        let why = why.into();
        self.conn.execute(
            "UPDATE outbox SET error = ?2, error_kind = ?3, refused_at = ?4 WHERE id = ?1",
            params![
                id,
                why.detail,
                why.kind.code(),
                jiff::Timestamp::now().as_second()
            ],
        )?;
        Ok(())
    }

    /// The changes queued after `id` for the same record, held with it: sent ahead of it, they
    /// went to a record iCloud never took (a note's edits after its refused making), each turned
    /// down on its own, and its Try Again then went behind them. Of one `kind` only, when given.
    /// Answers how many were held.
    pub fn outbox_hold_after(
        &mut self,
        id: i64,
        kind: Option<&str>,
        why: impl Into<Problem>,
    ) -> Result<usize> {
        let why = why.into();
        Ok(self.conn.execute(
            "UPDATE outbox SET error = ?2, error_kind = ?3, refused_at = ?4
             WHERE refused_at IS NULL AND id > ?1 AND (?5 IS NULL OR kind = ?5)
               AND (service, record) = (SELECT service, record FROM outbox WHERE id = ?1)",
            params![
                id,
                why.detail,
                why.kind.code(),
                jiff::Timestamp::now().as_second(),
                kind
            ],
        )?)
    }

    /// The newest change still waiting for `record` in `service` (not refused), by the index:
    /// never every waiting change of the service read to find it.
    pub fn outbox_last_for(&self, service: &str, record: &str) -> Result<Option<Pending>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM outbox
             WHERE service = ?1 AND record = ?2 AND refused_at IS NULL
             ORDER BY id DESC LIMIT 1"
        ))?;
        Ok(stmt
            .query_row(params![service, record], pending)
            .optional()?)
    }

    /// Every refused change, oldest first.
    pub fn outbox_refused(&self) -> Result<Vec<Refused>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS}, coalesce(error, ''), made_at, refused_at, error_kind FROM outbox
             WHERE refused_at IS NOT NULL ORDER BY id"
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok(Refused {
                change: pending(r)?,
                reason: r.get(7)?,
                kind: r
                    .get::<_, Option<String>>(10)?
                    .as_deref()
                    .and_then(Kind::from_code),
                made_at: r.get(8)?,
                refused_at: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// One refused change, by id.
    pub fn outbox_refused_one(&self, id: i64) -> Result<Option<Refused>> {
        Ok(self
            .outbox_refused()?
            .into_iter()
            .find(|r| r.change.id == id))
    }

    /// A refused change sent again, at the back of the queue, as if just made.
    pub fn outbox_resend(&mut self, id: i64) -> Result<bool> {
        let tx = self.conn.savepoint()?;
        let row = tx
            .query_row(
                "SELECT service, record FROM outbox WHERE id = ?1 AND refused_at IS NOT NULL",
                params![id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((service, record)) = row else {
            return Ok(false);
        };
        // One held with an earlier change goes with that one: sent without it, the words the
        // earlier one added would read as taken out elsewhere.
        let id: i64 = tx.query_row(
            "SELECT coalesce((SELECT max(e.id) FROM outbox e JOIN outbox me ON me.id = ?1
                 WHERE me.error_kind = ?2 AND e.refused_at IS NOT NULL AND e.id < me.id
                   AND e.service = me.service AND e.record = me.record
                   AND coalesce(e.error_kind, '') != ?2), ?1)",
            params![id, Kind::Held.code()],
            |r| r.get(0),
        )?;
        // It, and the refused changes to the same record queued after it (held with it,
        // `outbox_hold_after`), go to the back of the queue in their own order: its later edits
        // never go ahead of it.
        let ids: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM outbox WHERE refused_at IS NOT NULL AND service = ?1
                   AND record = ?2 AND id >= ?3 ORDER BY id",
            )?;
            let rows = stmt.query_map(params![service, record, id], |r| r.get(0))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for old in ids {
            tx.execute(
                "INSERT INTO outbox (service, record, kind, payload, made_at)
                 SELECT service, record, kind, payload, ?2 FROM outbox WHERE id = ?1",
                params![old, jiff::Timestamp::now().as_second()],
            )?;
            // A connection's write sent again is that same write, waiting again (connections.rs):
            // its activity follows the new entry rather than staying "refused".
            let again = tx.last_insert_rowid();
            tx.execute(
                "UPDATE connection_changes SET outbox_id = ?2, state = 'waiting' WHERE outbox_id = ?1",
                params![old, again],
            )?;
            tx.execute("DELETE FROM outbox WHERE id = ?1", params![old])?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// A refused change let go of, by the person's choice.
    pub fn outbox_discard(&mut self, id: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM outbox WHERE id = ?1 AND refused_at IS NOT NULL",
            params![id],
        )?;
        Ok(())
    }

    /// A waiting change taken back before any of it was sent: gone from the queue. False when
    /// it may already be on its way (or is not waiting), and so cannot be taken back.
    pub fn outbox_withdraw(&mut self, id: i64) -> Result<bool> {
        let n = self.conn.execute(
            "DELETE FROM outbox WHERE id = ?1 AND tries = 0 AND refused_at IS NULL",
            params![id],
        )?;
        Ok(n == 1)
    }

    /// A change taken to send that reached nothing at Apple — it failed before its first
    /// write — counted as never tried, so it can still be taken back.
    pub fn outbox_untry(&mut self, id: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE outbox SET tries = 0 WHERE id = ?1 AND refused_at IS NULL",
            params![id],
        )?;
        Ok(())
    }

    /// A reminder ticked or unticked here, before Apple hears of it.
    pub fn set_reminder_completed(&mut self, guid: &str, at: Option<i64>) -> Result<()> {
        self.conn.execute(
            "UPDATE reminders SET completed_at = ?2 WHERE guid = ?1",
            params![guid, at],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_in_order_and_keeps_only_the_last_word() {
        let mut lib = Library::in_memory().unwrap();
        let a = lib.outbox_push("reminders", "r1", "done", "true").unwrap();
        lib.outbox_push("reminders", "r2", "done", "true").unwrap();
        // Unticked before it was sent: the tick is replaced, not sent and then undone.
        lib.outbox_push("reminders", "r1", "done", "false").unwrap();
        let p = lib.outbox_pending("reminders").unwrap();
        assert_eq!(
            p.iter()
                .map(|x| (x.record.as_str(), x.payload.as_str()))
                .collect::<Vec<_>>(),
            vec![("r2", "true"), ("r1", "false")]
        );
        assert!(p.iter().all(|x| x.id != a));
        // One already taken to be sent is never replaced: it may be on its way.
        let taken = lib.outbox_take("reminders").unwrap().unwrap();
        assert_eq!((taken.record.as_str(), taken.tries), ("r2", 1));
        lib.outbox_retry(taken.id, "offline", false).unwrap();
        lib.outbox_push("reminders", "r2", "done", "false").unwrap();
        assert_eq!(lib.outbox_pending("reminders").unwrap().len(), 3);
        for x in lib.outbox_pending("reminders").unwrap() {
            lib.outbox_done(x.id).unwrap();
        }
        assert!(lib.outbox_pending("reminders").unwrap().is_empty());
        assert!(lib.outbox_pending("calendar").unwrap().is_empty());
    }

    /// An amendment rewrites a change where it stands — only while it was never sent.
    #[test]
    fn a_change_is_amended_in_place_until_it_is_taken() {
        let mut lib = Library::in_memory().unwrap();
        let edit = lib.outbox_append("reminders", "r1", "edit", "{a}").unwrap();
        lib.outbox_append("reminders", "r1", "done", "true")
            .unwrap();
        assert!(lib.outbox_amend(edit, "{a,b}").unwrap());
        let p = lib.outbox_pending("reminders").unwrap();
        assert_eq!(
            p.iter().map(|x| x.payload.as_str()).collect::<Vec<_>>(),
            vec!["{a,b}", "true"],
            "still first, as made"
        );
        lib.outbox_take("reminders").unwrap();
        assert!(
            !lib.outbox_amend(edit, "{a,b,c}").unwrap(),
            "taken: may be at Apple"
        );
        assert_eq!(
            lib.outbox_waiting("reminders", "r1", "edit").unwrap()[0].payload,
            "{a,b}"
        );
    }

    /// Recorded, then the app dies before anything is sent: reopened, the change is there,
    /// in order, and goes once.
    #[test]
    fn a_change_survives_a_crash_between_record_and_send() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut lib = Library::open(dir.path()).unwrap();
            lib.outbox_append("notes", "N1", "save", "one").unwrap();
            lib.outbox_append("notes", "N2", "save", "two").unwrap();
            // Taken and on its way when the process died: still there, counted as tried.
            lib.outbox_take("notes").unwrap();
        }
        let mut lib = Library::open(dir.path()).unwrap();
        let p = lib.outbox_pending("notes").unwrap();
        assert_eq!(
            p.iter()
                .map(|x| (x.record.as_str(), x.tries))
                .collect::<Vec<_>>(),
            vec![("N1", 1), ("N2", 0)]
        );
        // Amending the one that may have gone is refused; queued behind instead.
        assert!(!lib.outbox_amend(p[0].id, "one again").unwrap());
        let first = lib.outbox_take("notes").unwrap().unwrap();
        assert_eq!((first.record.as_str(), first.tries), ("N1", 2));
        lib.outbox_done(first.id).unwrap();
        let second = lib.outbox_take("notes").unwrap().unwrap();
        assert_eq!(second.record, "N2");
        lib.outbox_done(second.id).unwrap();
        assert!(
            lib.outbox_take("notes").unwrap().is_none(),
            "each sent once"
        );
    }

    /// A refused change is kept, with its reason and content, out of the queue; sent again it
    /// goes to the back; let go of, it is gone.
    #[test]
    fn a_refused_change_is_kept_until_sent_again_or_let_go() {
        let mut lib = Library::in_memory().unwrap();
        let a = lib
            .outbox_append("notes", "N1", "save", "my words")
            .unwrap();
        lib.outbox_append("notes", "N2", "save", "other").unwrap();
        lib.outbox_refuse(a, Problem::new(Kind::Conflict, "changed in the same place"))
            .unwrap();
        assert_eq!(lib.outbox_pending("notes").unwrap().len(), 1);
        assert!(lib
            .outbox_take("notes")
            .unwrap()
            .is_some_and(|p| p.record == "N2"));
        let refused = lib.outbox_refused().unwrap();
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].change.payload, "my words");
        assert_eq!(refused[0].reason, "changed in the same place");
        assert_eq!(
            refused[0].kind,
            Some(Kind::Conflict),
            "its kind kept with its words"
        );
        assert_eq!(lib.outbox_count().unwrap(), 2, "counted as unsent");
        assert_eq!(
            lib.outbox_waiting_count().unwrap(),
            1,
            "but not as on its way: it is never sent again by itself"
        );
        // Never replaced by a push of the same kind.
        lib.outbox_push("notes", "N1", "save", "newer").unwrap();
        assert_eq!(lib.outbox_refused().unwrap().len(), 1);
        assert!(lib.outbox_resend(a).unwrap());
        let p = lib.outbox_pending("notes").unwrap();
        assert_eq!(
            p.iter().map(|x| x.payload.as_str()).collect::<Vec<_>>(),
            vec!["other", "newer", "my words"]
        );
        let again = p[2].id;
        lib.outbox_refuse(again, "still no").unwrap();
        lib.outbox_discard(again).unwrap();
        assert!(lib.outbox_refused().unwrap().is_empty());
    }

    /// A change iCloud turned down holds the later changes to the same item with it (sent ahead
    /// of it they went to a record iCloud never took), and its Try Again sends them all, in order.
    #[test]
    fn what_follows_a_refused_change_waits_with_it_and_goes_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::open(dir.path()).unwrap();
        let make = lib.outbox_append("notes", "N1", "create", "make").unwrap();
        lib.outbox_append("notes", "N1", "save", "words").unwrap();
        lib.outbox_append("notes", "N2", "save", "other").unwrap();
        lib.outbox_append("notes", "N1", "move", "folder").unwrap();
        lib.outbox_refuse(make, "no").unwrap();
        assert_eq!(lib.outbox_hold_after(make, None, "waits").unwrap(), 2);
        let waiting: Vec<_> = lib.outbox_pending("notes").unwrap();
        assert_eq!(
            waiting
                .iter()
                .map(|p| p.payload.as_str())
                .collect::<Vec<_>>(),
            vec!["other"],
            "only another item's change goes on"
        );
        assert!(lib.outbox_resend(make).unwrap());
        assert!(lib.outbox_refused().unwrap().is_empty());
        let after: Vec<_> = lib.outbox_pending("notes").unwrap();
        assert_eq!(
            after.iter().map(|p| p.payload.as_str()).collect::<Vec<_>>(),
            vec!["other", "make", "words", "folder"]
        );

        // One that was held, tried again, takes the one it waited for along, first.
        let make = lib.outbox_pending("notes").unwrap()[1].id;
        lib.outbox_refuse(make, "no").unwrap();
        let why = || Problem::new(Kind::Held, "waits");
        assert_eq!(lib.outbox_hold_after(make, Some("save"), why()).unwrap(), 1);
        let held = lib.outbox_refused().unwrap()[1].change.id;
        assert!(lib.outbox_resend(held).unwrap());
        let after: Vec<_> = lib.outbox_pending("notes").unwrap();
        assert_eq!(
            after.iter().map(|p| p.payload.as_str()).collect::<Vec<_>>(),
            vec!["other", "folder", "make", "words"]
        );
    }

    /// The queue against a plain model of it, under thousands of random runs of everything
    /// the app does to it — with the process dying at random between steps — after Dropbox's
    /// way of testing its sync engine. Each run comes from a seed; a failure names the seed
    /// and the steps, so it can be run again exactly.
    #[test]
    fn the_queue_keeps_its_promises_under_random_use_and_crashes() {
        /// What the queue should hold: (id, service, record, kind, payload, tries, refused).
        type Row = (
            i64,
            &'static str,
            &'static str,
            &'static str,
            String,
            i64,
            bool,
        );

        struct Rng(u64);
        impl Rng {
            fn below(&mut self, n: usize) -> usize {
                // xorshift64*: enough to spread the steps, and the same every time per seed.
                self.0 ^= self.0 >> 12;
                self.0 ^= self.0 << 25;
                self.0 ^= self.0 >> 27;
                (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n
            }
            fn pick<T: Copy>(&mut self, of: &[T]) -> T {
                of[self.below(of.len())]
            }
        }

        const SERVICES: [&str; 2] = ["notes", "reminders"];
        const RECORDS: [&str; 3] = ["A", "B", "C"];
        const KINDS: [&str; 2] = ["save", "done"];

        let runs: u64 = std::env::var("OUTBOX_RUNS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(300);
        for seed in 1..=runs {
            let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let dir = tempfile::tempdir().unwrap();
            let mut lib = Library::open(dir.path()).unwrap();
            let mut model: Vec<Row> = Vec::new();
            let mut log: Vec<String> = Vec::new();
            let mut words = 0;
            for _ in 0..60 {
                let service = rng.pick(&SERVICES);
                let (record, kind) = (rng.pick(&RECORDS), rng.pick(&KINDS));
                words += 1;
                let payload = format!("w{words}");
                let any = |model: &Vec<Row>, rng: &mut Rng| -> Option<i64> {
                    (!model.is_empty()).then(|| model[rng.below(model.len())].0)
                };
                let step = rng.below(11);
                log.push(format!("{step} {service} {record} {kind} {payload}"));
                match step {
                    0 => {
                        let id = lib.outbox_push(service, record, kind, &payload).unwrap();
                        model.retain(|r| {
                            !(r.1 == service && r.2 == record && r.3 == kind && r.5 == 0 && !r.6)
                        });
                        model.push((id, service, record, kind, payload, 0, false));
                    }
                    1 => {
                        let id = lib.outbox_append(service, record, kind, &payload).unwrap();
                        model.push((id, service, record, kind, payload, 0, false));
                    }
                    2 => {
                        if let Some(id) = any(&model, &mut rng) {
                            let r = model.iter_mut().find(|r| r.0 == id).unwrap();
                            let can = r.5 == 0 && !r.6;
                            assert_eq!(
                                lib.outbox_amend(id, &payload).unwrap(),
                                can,
                                "seed {seed}: {log:?}"
                            );
                            if can {
                                r.4 = payload;
                            }
                        }
                    }
                    3 => {
                        let taken = lib.outbox_take(service).unwrap();
                        let next = model.iter_mut().find(|r| r.1 == service && !r.6);
                        match (taken, next) {
                            (None, None) => {}
                            (Some(t), Some(r)) => {
                                r.5 += 1;
                                assert_eq!(
                                    (t.id, t.payload.as_str(), t.tries),
                                    (r.0, r.4.as_str(), r.5),
                                    "seed {seed}: oldest waiting goes first: {log:?}"
                                );
                            }
                            (t, r) => panic!("seed {seed}: took {t:?}, expected {r:?}: {log:?}"),
                        }
                    }
                    4 => {
                        // Sent and taken by Apple: only ever something that was taken.
                        if let Some(r) = model.iter().find(|r| r.1 == service && r.5 > 0 && !r.6) {
                            let id = r.0;
                            lib.outbox_done(id).unwrap();
                            model.retain(|r| r.0 != id);
                        }
                    }
                    5 => {
                        if let Some(r) =
                            model.iter_mut().find(|r| r.1 == service && r.5 > 0 && !r.6)
                        {
                            r.6 = true;
                            lib.outbox_refuse(r.0, "turned down").unwrap();
                        }
                    }
                    6 => {
                        if let Some(id) = any(&model, &mut rng) {
                            let was = model.iter().position(|r| r.0 == id).unwrap();
                            let refused = model[was].6;
                            let sent = lib.outbox_resend(id).unwrap();
                            assert_eq!(sent, refused, "seed {seed}: {log:?}");
                            if sent {
                                // New ids at the back, in their own order: it and the refused
                                // changes to its record queued after it; each as it was.
                                let (svc, rec) = (model[was].1, model[was].2);
                                let held = |r: &Row| r.1 == svc && r.2 == rec && r.6 && r.0 >= id;
                                let mut moving: Vec<Row> =
                                    model.iter().filter(|r| held(r)).cloned().collect();
                                moving.sort_by_key(|r| r.0);
                                model.retain(|r| !held(r));
                                let now = lib.outbox_pending(svc).unwrap();
                                let fresh = &now[now.len() - moving.len()..];
                                for (mut row, p) in moving.into_iter().zip(fresh) {
                                    row.0 = p.id;
                                    (row.5, row.6) = (0, false);
                                    model.push(row);
                                }
                            }
                        }
                    }
                    7 => {
                        if let Some(id) = any(&model, &mut rng) {
                            let refused = model.iter().any(|r| r.0 == id && r.6);
                            lib.outbox_discard(id).unwrap();
                            if refused {
                                model.retain(|r| r.0 != id);
                            }
                        }
                    }
                    8 => {
                        if let Some(id) = any(&model, &mut rng) {
                            let can = model.iter().any(|r| r.0 == id && r.5 == 0 && !r.6);
                            assert_eq!(
                                lib.outbox_withdraw(id).unwrap(),
                                can,
                                "seed {seed}: {log:?}"
                            );
                            if can {
                                model.retain(|r| r.0 != id);
                            }
                        }
                    }
                    9 => {
                        if let Some(r) =
                            model.iter_mut().find(|r| r.1 == service && r.5 > 0 && !r.6)
                        {
                            r.5 = 0;
                            lib.outbox_untry(r.0).unwrap();
                        }
                    }
                    _ => {
                        // The process dies here and starts again: only what is on disk is left.
                        drop(lib);
                        lib = Library::open(dir.path()).unwrap();
                    }
                }
                // After every step, the queue is exactly the model: nothing lost, nothing
                // doubled, order kept, refused kept apart with their words.
                for s in SERVICES {
                    let got: Vec<_> = lib
                        .outbox_pending(s)
                        .unwrap()
                        .into_iter()
                        .map(|p| (p.id, p.record, p.kind, p.payload, p.tries))
                        .collect();
                    let want: Vec<_> = model
                        .iter()
                        .filter(|r| r.1 == s && !r.6)
                        .map(|r| (r.0, r.2.to_string(), r.3.to_string(), r.4.clone(), r.5))
                        .collect();
                    assert_eq!(got, want, "seed {seed}: waiting for {s}: {log:?}");
                }
                let refused: Vec<_> = lib
                    .outbox_refused()
                    .unwrap()
                    .into_iter()
                    .map(|r| (r.change.id, r.change.payload))
                    .collect();
                let want: Vec<_> = model
                    .iter()
                    .filter(|r| r.6)
                    .map(|r| (r.0, r.4.clone()))
                    .collect();
                assert_eq!(refused, want, "seed {seed}: refused: {log:?}");
                assert_eq!(
                    lib.outbox_count().unwrap(),
                    model.len(),
                    "seed {seed}: {log:?}"
                );
            }
        }
    }
}
