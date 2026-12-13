//! A task's iCalendar text (`VTODO`): what a list of a CalDAV account holds, read into a
//! reminder, and changed as little as a change needs.
//!
//! As with an event (`ical_edit`), a change is made to the text the server sent, a line at a
//! time, and only the fields the person changed are written: a client's own `X-` lines, an
//! alarm, a start date, categories — everything Skykeep has no field for — stays as it was.

use crate::calendar_feeds::{parse_datetime, property, unescape, when_of, Clock, Property, When};
use crate::ical_edit::{self, at_second, bump, date_text, escape, utc_text, Node, Part};
use crate::{zones, Error, Result};
use jiff::tz::TimeZone;

/// Skykeep's flag on a task. The standard has no flag, so it is kept on a line of Skykeep's
/// own, which every other client leaves as it found it.
const FLAG: &str = "X-SKYKEEP-FLAGGED";

/// A task as a reminder shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Task {
    pub uid: String,
    pub title: String,
    pub notes: Option<String>,
    /// Unix seconds. A day (`all_day`) is that day's midnight in UTC, as Reminders keeps one.
    pub due_at: Option<i64>,
    pub all_day: bool,
    /// The zone the due time was written in, where it names one.
    pub timezone: Option<String>,
    pub completed_at: Option<i64>,
    /// Apple's scale: 0 none, 1 high, 5 medium, 9 low.
    pub priority: i64,
    pub flagged: bool,
    /// The `UID` of the task this one is a subtask of.
    pub parent_uid: Option<String>,
    /// Apple's frequency (0 daily, 1 weekly, 2 monthly, 3 yearly) and interval.
    pub repeat: Option<(i64, i64)>,
}

/// A due date as a change sets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Due {
    /// Unix seconds; for a day, that day's midnight in UTC.
    pub at: i64,
    pub all_day: bool,
}

/// What a change sets. `None` leaves a field as the text has it; `Some(None)` clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskChange {
    pub title: Option<String>,
    pub notes: Option<Option<String>>,
    pub due: Option<Option<Due>>,
    /// Ticked at that moment, or not ticked.
    pub completed: Option<Option<i64>>,
    pub priority: Option<i64>,
    pub flagged: Option<bool>,
    /// Under the task with this `UID`, or at the top level.
    pub parent_uid: Option<Option<String>>,
}

fn instant(w: &When) -> Option<i64> {
    match w {
        When::Day(d) => d
            .to_zoned(TimeZone::UTC)
            .ok()
            .map(|z| z.timestamp().as_second()),
        When::At(dt, tz) => dt
            .to_zoned(tz.clone())
            .ok()
            .map(|z| z.timestamp().as_second()),
    }
}

fn utc_moment(p: &Property) -> Option<i64> {
    let (dt, _) = parse_datetime(&p.value)?;
    dt.to_zoned(TimeZone::UTC)
        .ok()
        .map(|z| z.timestamp().as_second())
}

/// RFC 5545's 1–9 on Apple's three steps: 1–4 high, 5 medium, 6–9 low.
fn priority_of(raw: &str) -> i64 {
    match raw.trim().parse::<i64>().unwrap_or(0) {
        1..=4 => 1,
        5 => 5,
        6..=9 => 9,
        _ => 0,
    }
}

fn repeat_of(p: &Property) -> Option<(i64, i64)> {
    let mut freq = None;
    let mut interval = 1;
    for part in p.value.split(';') {
        let (k, v) = part.split_once('=')?;
        match k.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = match v.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Some(0),
                    "WEEKLY" => Some(1),
                    "MONTHLY" => Some(2),
                    "YEARLY" => Some(3),
                    _ => None,
                };
            }
            "INTERVAL" => interval = v.trim().parse::<i64>().ok().filter(|n| *n > 0)?,
            _ => {}
        }
    }
    freq.map(|f| (f, interval))
}

/// A `RELATED-TO` that names a parent: `RELTYPE=PARENT`, or no `RELTYPE` at all (RFC 5545's
/// default).
fn is_parent_link(p: &Property) -> bool {
    p.name == "RELATED-TO"
        && p.param("RELTYPE")
            .is_none_or(|t| t.eq_ignore_ascii_case("PARENT"))
}

/// The task a file holds: its first `VTODO` that is not one changed occurrence of it.
fn master(cal: &Part) -> Option<&Part> {
    cal.nodes.iter().find_map(|n| match n {
        Node::Part(p) if p.name == "VTODO" && p.prop("RECURRENCE-ID").is_none() => Some(p),
        _ => None,
    })
}

fn master_mut(cal: &mut Part) -> Option<&mut Part> {
    cal.nodes.iter_mut().find_map(|n| match n {
        Node::Part(p) if p.name == "VTODO" && p.prop("RECURRENCE-ID").is_none() => Some(p),
        _ => None,
    })
}

/// Read a task's file. `None` when it holds no task that can be read. Floating times are read
/// on `here`'s clock.
#[must_use]
pub fn read(ics: &str, here: &TimeZone) -> Option<Task> {
    let cal = ical_edit::read(ics)?;
    let v = master(&cal)?;
    let zones = zones::Defined::read(ics);
    let clock = Clock {
        here,
        zones: &zones,
    };
    let uid = v.prop("UID")?.value.trim().to_string();
    if uid.is_empty() {
        return None;
    }
    let text = |name: &str| {
        v.prop(name)
            .map(|p| unescape(p.value.trim()))
            .filter(|t| !t.trim().is_empty())
    };
    let (due_at, all_day, timezone) =
        match v.prop("DUE").and_then(|p| Some((when_of(&p, &clock)?, p))) {
            Some((w, p)) => {
                let day = matches!(w, When::Day(_));
                let zone = if day {
                    None
                } else {
                    p.param("TZID")
                        .and_then(|tzid| zones.zone(tzid))
                        .and_then(|z| z.name.or_else(|| z.tz.iana_name().map(ToString::to_string)))
                };
                (instant(&w), day, zone)
            }
            None => (None, false, None),
        };
    let status = v
        .prop("STATUS")
        .map(|p| p.value.trim().to_ascii_uppercase())
        .unwrap_or_default();
    let done = status == "COMPLETED" || status == "CANCELLED" || v.prop("COMPLETED").is_some();
    let completed_at = done.then(|| {
        ["COMPLETED", "LAST-MODIFIED", "DTSTAMP"]
            .iter()
            .find_map(|name| v.prop(name).as_ref().and_then(utc_moment))
            .unwrap_or(0)
    });
    Some(Task {
        uid,
        title: text("SUMMARY").unwrap_or_default(),
        notes: text("DESCRIPTION"),
        due_at,
        all_day: all_day && due_at.is_some(),
        timezone,
        completed_at,
        priority: v.prop("PRIORITY").map_or(0, |p| priority_of(&p.value)),
        flagged: v
            .prop(FLAG)
            .is_some_and(|p| p.value.trim().eq_ignore_ascii_case("TRUE")),
        parent_uid: v
            .props("RELATED-TO")
            .into_iter()
            .find(is_parent_link)
            .map(|p| p.value.trim().to_string())
            .filter(|u| !u.is_empty()),
        repeat: v.prop("RRULE").as_ref().and_then(repeat_of),
    })
}

/// The `UID` of the task a file holds.
#[must_use]
pub fn uid_of(ics: &str) -> Option<String> {
    let cal = ical_edit::read(ics)?;
    let uid = master(&cal)?.prop("UID")?.value.trim().to_string();
    (!uid.is_empty()).then_some(uid)
}

fn due_value(d: Due) -> Result<(String, String)> {
    let at = at_second(d.at)?;
    Ok(if d.all_day {
        (
            ";VALUE=DATE".to_string(),
            date_text(at.to_zoned(TimeZone::UTC).date()),
        )
    } else {
        (String::new(), utc_text(at))
    })
}

fn set_due(v: &mut Part, due: Option<Due>, here: &TimeZone) -> Result<()> {
    let Some(d) = due else {
        v.remove("DUE");
        return Ok(());
    };
    let (params, value) = due_value(d)?;
    v.set("DUE", format!("DUE{params}:{value}"));
    // A task has a due date or a length, never both.
    v.remove("DURATION");
    // A start must be the same kind of value as the due date and not after it (RFC 5545
    // §3.8.2.3): where it is not, it is made the due date, as Apple's Reminders writes it.
    if let Some(start) = v.prop("DTSTART") {
        let zones = zones::Defined::default();
        let clock = Clock {
            here,
            zones: &zones,
        };
        let fits = when_of(&start, &clock).is_some_and(|w| {
            matches!(w, When::Day(_)) == d.all_day && instant(&w).is_some_and(|s| s <= d.at)
        });
        if !fits {
            v.set("DTSTART", format!("DTSTART{params}:{value}"));
        }
    }
    Ok(())
}

fn set_completed(v: &mut Part, completed: Option<i64>) -> Result<()> {
    match completed {
        Some(at) => {
            v.set("STATUS", "STATUS:COMPLETED".into());
            v.set(
                "COMPLETED",
                format!("COMPLETED:{}", utc_text(at_second(at)?)),
            );
            v.set("PERCENT-COMPLETE", "PERCENT-COMPLETE:100".into());
        }
        None => {
            v.set("STATUS", "STATUS:NEEDS-ACTION".into());
            v.remove("COMPLETED");
            v.remove("PERCENT-COMPLETE");
        }
    }
    Ok(())
}

fn set_parent(v: &mut Part, parent: Option<&str>) {
    v.nodes.retain(|n| match n {
        Node::Line(l) => !property(l).is_some_and(|p| is_parent_link(&p)),
        Node::Part(_) => true,
    });
    if let Some(uid) = parent {
        v.add(format!("RELATED-TO;RELTYPE=PARENT:{uid}"));
    }
}

fn apply(v: &mut Part, c: &TaskChange, here: &TimeZone) -> Result<()> {
    if let Some(title) = &c.title {
        v.set("SUMMARY", format!("SUMMARY:{}", escape(title.trim())));
    }
    if let Some(notes) = &c.notes {
        match notes.as_deref().filter(|n| !n.trim().is_empty()) {
            Some(n) => v.set("DESCRIPTION", format!("DESCRIPTION:{}", escape(n))),
            None => v.remove("DESCRIPTION"),
        }
    }
    if let Some(due) = c.due {
        set_due(v, due, here)?;
    }
    if let Some(completed) = c.completed {
        set_completed(v, completed)?;
    }
    if let Some(p) = c.priority {
        match p {
            1..=9 => v.set("PRIORITY", format!("PRIORITY:{p}")),
            _ => v.remove("PRIORITY"),
        }
    }
    if let Some(flagged) = c.flagged {
        if flagged {
            v.set(FLAG, format!("{FLAG}:TRUE"));
        } else {
            v.remove(FLAG);
        }
    }
    if let Some(parent) = &c.parent_uid {
        set_parent(v, parent.as_deref());
    }
    Ok(())
}

/// A task's file, changed as `c` asks.
pub fn change(ics: &str, c: &TaskChange, now: i64, here: &TimeZone) -> Result<String> {
    let mut cal = ical_edit::read(ics)
        .ok_or_else(|| Error::Protocol("the server's copy of this task can't be read".into()))?;
    let v = master_mut(&mut cal)
        .ok_or_else(|| Error::Protocol("the server's copy holds no task".into()))?;
    apply(v, c, here)?;
    bump(v, now)?;
    let mut out = String::new();
    cal.write(&mut out);
    Ok(out)
}

/// A new task's whole file, as `c` sets it.
pub fn new_task(uid: &str, c: &TaskChange, now: i64, here: &TimeZone) -> Result<String> {
    let mut v = Part::new("VTODO");
    v.add(format!("UID:{uid}"));
    let stamp = utc_text(at_second(now)?);
    v.add(format!("DTSTAMP:{stamp}"));
    v.add(format!("CREATED:{stamp}"));
    v.add(format!("LAST-MODIFIED:{stamp}"));
    v.add("SUMMARY:".into());
    v.add("STATUS:NEEDS-ACTION".into());
    apply(&mut v, c, here)?;
    let mut cal = Part::new("VCALENDAR");
    cal.add("VERSION:2.0".into());
    cal.add("PRODID:-//Skykeep//Reminders//EN".into());
    cal.nodes.push(Node::Part(v));
    let mut out = String::new();
    cal.write(&mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc() -> TimeZone {
        TimeZone::UTC
    }

    /// As Nextcloud Tasks writes one: a start, a due time in a named zone, a subtask link, an
    /// alarm, categories and its own sort order.
    const NEXTCLOUD: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Nextcloud Tasks v0.16.1\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VTODO\r\nUID:a1b2-c3\r\nCREATED:20301201T100000Z\r\nLAST-MODIFIED:20301201T100000Z\r\nDTSTAMP:20301201T100000Z\r\nSUMMARY:Buy milk\\, eggs\r\nDESCRIPTION:Two litres\\nsemi-skimmed\r\nDTSTART;TZID=Europe/Berlin:20301205T080000\r\nDUE;TZID=Europe/Berlin:20301205T090000\r\nPRIORITY:2\r\nSTATUS:NEEDS-ACTION\r\nRELATED-TO;RELTYPE=PARENT:parent-uid\r\nCATEGORIES:Shopping\r\nX-APPLE-SORT-ORDER:12\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";

    #[test]
    fn a_nextcloud_task_is_read_as_a_reminder() {
        let t = read(NEXTCLOUD, &utc()).unwrap();
        assert_eq!(t.uid, "a1b2-c3");
        assert_eq!(t.title, "Buy milk, eggs");
        assert_eq!(t.notes.as_deref(), Some("Two litres\nsemi-skimmed"));
        // 09:00 in Berlin in December is 08:00 UTC.
        assert_eq!(t.due_at, Some(1_922_688_000));
        assert!(!t.all_day);
        assert_eq!(t.timezone.as_deref(), Some("Europe/Berlin"));
        assert_eq!(t.priority, 1, "2 is high on the standard's scale");
        assert_eq!(t.parent_uid.as_deref(), Some("parent-uid"));
        assert_eq!(t.completed_at, None);
        assert!(!t.flagged);
    }

    #[test]
    fn a_day_a_tick_and_a_repeat_are_read() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:x\r\nSUMMARY:Rent\r\nDUE;VALUE=DATE:20301201\r\nRRULE:FREQ=MONTHLY;INTERVAL=1\r\nSTATUS:COMPLETED\r\nCOMPLETED:20301130T120000Z\r\nPRIORITY:7\r\nX-SKYKEEP-FLAGGED:TRUE\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
        let t = read(ics, &utc()).unwrap();
        assert!(t.all_day);
        assert_eq!(t.due_at, Some(1_922_313_600), "the day's midnight in UTC");
        assert_eq!(t.completed_at, Some(1_922_270_400));
        assert_eq!(t.repeat, Some((2, 1)));
        assert_eq!(t.priority, 9);
        assert!(t.flagged);
    }

    #[test]
    fn a_file_without_a_task_is_none_not_a_panic() {
        assert!(read(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:e\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            &utc()
        )
        .is_none());
        assert!(read("nonsense", &utc()).is_none());
        assert!(read(
            "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nSUMMARY:no uid\r\nEND:VTODO\r\nEND:VCALENDAR\r\n",
            &utc()
        )
        .is_none());
    }

    /// Only what was changed is written: the alarm, the categories, the client's own lines
    /// and the zone stay as the server had them.
    #[test]
    fn a_change_keeps_everything_skykeep_has_no_field_for() {
        let c = TaskChange {
            title: Some("Buy oat milk".into()),
            completed: Some(Some(1_922_000_000)),
            ..Default::default()
        };
        let out = change(NEXTCLOUD, &c, 1_922_000_000, &utc()).unwrap();
        for kept in [
            "CATEGORIES:Shopping",
            "X-APPLE-SORT-ORDER:12",
            "TRIGGER:-PT15M",
            "BEGIN:VTIMEZONE",
            "DUE;TZID=Europe/Berlin:20301205T090000",
            "RELATED-TO;RELTYPE=PARENT:parent-uid",
            "DESCRIPTION:Two litres\\nsemi-skimmed",
        ] {
            assert!(out.contains(kept), "{kept} kept: {out}");
        }
        assert!(out.contains("SUMMARY:Buy oat milk"));
        assert!(out.contains("STATUS:COMPLETED"));
        assert!(out.contains("COMPLETED:20301127T085320Z"), "{out}");
        assert!(!out.contains("STATUS:NEEDS-ACTION"));
        let t = read(&out, &utc()).unwrap();
        assert_eq!(t.completed_at, Some(1_922_000_000));
        // Untick: the completion goes.
        let back = change(
            &out,
            &TaskChange {
                completed: Some(None),
                ..Default::default()
            },
            1_922_000_100,
            &utc(),
        )
        .unwrap();
        let t = read(&back, &utc()).unwrap();
        assert_eq!(t.completed_at, None);
        assert!(!back.contains("PERCENT-COMPLETE"));
    }

    #[test]
    fn a_new_due_date_moves_a_start_that_would_fall_after_it() {
        let c = TaskChange {
            due: Some(Some(Due {
                at: 1_922_313_600,
                all_day: true,
            })),
            ..Default::default()
        };
        let out = change(NEXTCLOUD, &c, 1_922_000_000, &utc()).unwrap();
        assert!(out.contains("DUE;VALUE=DATE:20301201"), "{out}");
        assert!(
            out.contains("DTSTART;VALUE=DATE:20301201"),
            "a day's start is a day: {out}"
        );
        let t = read(&out, &utc()).unwrap();
        assert!(t.all_day);
        assert_eq!(t.due_at, Some(1_922_313_600));
        let cleared = change(
            &out,
            &TaskChange {
                due: Some(None),
                ..Default::default()
            },
            1_922_000_000,
            &utc(),
        )
        .unwrap();
        assert_eq!(read(&cleared, &utc()).unwrap().due_at, None);
    }

    #[test]
    fn a_subtask_link_is_set_and_cleared_leaving_other_links() {
        let ics = NEXTCLOUD.replace(
            "CATEGORIES:Shopping\r\n",
            "CATEGORIES:Shopping\r\nRELATED-TO;RELTYPE=SIBLING:other\r\n",
        );
        let out = change(
            &ics,
            &TaskChange {
                parent_uid: Some(None),
                ..Default::default()
            },
            1_922_000_000,
            &utc(),
        )
        .unwrap();
        assert!(!out.contains("RELTYPE=PARENT"));
        assert!(out.contains("RELATED-TO;RELTYPE=SIBLING:other"));
        let out = change(
            &out,
            &TaskChange {
                parent_uid: Some(Some("p2".into())),
                ..Default::default()
            },
            1_922_000_000,
            &utc(),
        )
        .unwrap();
        assert_eq!(
            read(&out, &utc()).unwrap().parent_uid.as_deref(),
            Some("p2")
        );
    }

    #[test]
    fn a_new_task_reads_back_as_made() {
        let c = TaskChange {
            title: Some("Call the plumber; today".into()),
            due: Some(Some(Due {
                at: 1_922_688_000,
                all_day: false,
            })),
            flagged: Some(true),
            priority: Some(5),
            ..Default::default()
        };
        let ics = new_task("NEW-1", &c, 1_922_000_000, &utc()).unwrap();
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert_eq!(uid_of(&ics).as_deref(), Some("NEW-1"));
        let t = read(&ics, &utc()).unwrap();
        assert_eq!(t.title, "Call the plumber; today");
        assert_eq!(t.due_at, Some(1_922_688_000));
        assert!(t.flagged);
        assert_eq!(t.priority, 5);
        assert_eq!(t.completed_at, None);
    }
}
