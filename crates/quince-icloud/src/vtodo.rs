//! A task's iCalendar text (`VTODO`): what a list of a CalDAV account holds, read into a
//! reminder, and changed as little as a change needs.
//!
//! As with an event (`ical_edit`), a change is made to the text the server sent, a line at a
//! time, and only the fields the person changed are written: a client's own `X-` lines, an
//! alarm, a start date, categories — everything Skykeep has no field for — stays as it was.

use crate::calendar_feeds::{
    self, key_of, parse_date, parse_datetime, property, unescape, when_of, Clock, Property, When,
};
use crate::ical_edit::{
    self, at_second, bump, date_text, escape, param_value, utc_text, Node, Part,
};
use crate::{zones, Error, Result};
use jiff::civil::Date;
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

const CANT_STEP: &str =
    "This reminder repeats in a way Skykeep can’t follow, so it can’t be ticked here.";

/// Whether the calendars' repeat engine reads all of a rule. It leaves aside a part it doesn't
/// know, which shows an event on a wrong day; here the wrong day would be written to the server.
fn steppable(rule: &str) -> bool {
    let mut parts = std::collections::HashMap::new();
    for part in rule.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        let Some((k, v)) = part.split_once('=') else {
            return false;
        };
        parts.insert(k.trim().to_ascii_uppercase(), v.trim().to_ascii_uppercase());
    }
    let has = |k: &str| parts.contains_key(k);
    let freq = parts.get("FREQ").map(String::as_str).unwrap_or_default();
    let numbers = |v: &str, most: i32| {
        v.split(',').all(|n| {
            n.trim()
                .parse::<i32>()
                .is_ok_and(|n| n != 0 && n.abs() <= most)
        })
    };
    parts.iter().all(|(k, v)| match k.as_str() {
        // Any other frequency, a bad interval or a bad day, the engine turns down itself.
        "FREQ" | "INTERVAL" | "WKST" => true,
        "COUNT" => v.parse::<i64>().is_ok_and(|n| n > 0),
        "UNTIL" => parse_datetime(v).is_some() || v.len() == 8 && parse_date(v).is_some(),
        // "The second Tuesday" is of a month or a year.
        "BYDAY" => {
            matches!(freq, "MONTHLY" | "YEARLY") || !v.contains(|c: char| c.is_ascii_digit())
        }
        "BYMONTHDAY" => numbers(v, 31) && (freq == "MONTHLY" || freq == "YEARLY" && has("BYMONTH")),
        "BYMONTH" => numbers(v, 12) && !v.contains('-'),
        "BYSETPOS" => numbers(v, 366),
        _ => false,
    })
}

/// A later occurrence of a repeating task.
struct Later {
    /// How many days on from the task as it stands: every occurrence is at the same clock time.
    days: i64,
    /// How many occurrences of its rule come before it.
    before: i64,
    due_at: i64,
}

fn days_on(d: Date, days: i64) -> Option<Date> {
    d.checked_add(jiff::Span::new().try_days(days).ok()?).ok()
}

/// Every occurrence after the one a task stands at, in order, by its whole rule: `BYDAY` and the
/// other parts, `COUNT`, `UNTIL` and the dates left out. Counted from `DTSTART`, as RFC 5545 has
/// it, or from the due date where there is no start. None for a task with no rule or no date;
/// refused for a rule that can't be followed exactly.
fn later(v: &Part, clock: &Clock) -> Result<Vec<Later>> {
    let refused = || Error::Refused(CANT_STEP.into());
    let rules = v.props("RRULE");
    let (Some(rule), start, due) = (rules.first(), v.prop("DTSTART"), v.prop("DUE")) else {
        return Ok(Vec::new());
    };
    let Some(due) = due else {
        // Nothing it shows says which occurrence a tick was for.
        return if start.is_some() {
            Err(refused())
        } else {
            Ok(Vec::new())
        };
    };
    let due = when_of(&due, clock).ok_or_else(refused)?;
    let mut first = start.or_else(|| v.prop("DUE")).ok_or_else(refused)?;
    first.name = "DTSTART".into();
    if rules.len() > 1 || v.prop("RDATE").is_some() || !steppable(&rule.value) {
        return Err(refused());
    }
    let day_of = |w: &When| match w {
        When::Day(d) => *d,
        When::At(dt, _) => dt.date(),
    };
    let start = when_of(&first, clock).ok_or_else(refused)?;
    let mut rule = rule.clone();
    if matches!(start, When::Day(_)) {
        // A day has no clock: an end written as a moment is the day it names.
        rule.value = rule
            .value
            .split(';')
            .map(|part| match part.split_once('=') {
                Some((k, u)) if k.trim().eq_ignore_ascii_case("UNTIL") => {
                    format!("{k}={}", u.trim().get(..8).unwrap_or(u))
                }
                _ => part.to_string(),
            })
            .collect::<Vec<_>>()
            .join(";");
    }
    let count = part_of(&rule.value, "COUNT").and_then(|n| n.parse::<i64>().ok());
    let mut props = vec![first, rule];
    props.extend(v.props("EXDATE"));
    let item = calendar_feeds::item_of(&props, clock)
        .filter(|i| i.rule.is_some())
        .ok_or_else(refused)?;
    let from = day_of(&start);
    Ok(calendar_feeds::starts(&item, i64::MAX)
        .iter()
        .filter(|w| day_of(w) > from)
        // The task as it stands is the first of the count, on its rule's days or not.
        .zip(1..)
        .filter(|(w, before)| {
            count.is_none_or(|c| *before < c) && !item.except.iter().any(|x| key_of(x) == key_of(w))
        })
        .filter_map(|(w, before)| {
            let days = i64::from((day_of(w) - from).get_days());
            let due = match &due {
                When::Day(d) => When::Day(days_on(*d, days)?),
                When::At(dt, tz) => {
                    When::At(days_on(dt.date(), days)?.to_datetime(dt.time()), tz.clone())
                }
            };
            Some(Later {
                days,
                before,
                due_at: instant(&due)?,
            })
        })
        .collect())
}

/// The value of one part of a rule.
fn part_of<'a>(rule: &'a str, name: &str) -> Option<&'a str> {
    rule.split(';')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim())
}

/// `name`'s line given a new value, its parameters as written.
fn revalue(v: &mut Part, name: &str, new: impl Fn(&str) -> Option<String>) -> Result<()> {
    let line = v.nodes.iter_mut().find_map(|n| match n {
        Node::Line(l) => property(l).filter(|p| p.name == name).map(|p| (l, p)),
        Node::Part(_) => None,
    });
    let Some((line, p)) = line else {
        return Ok(());
    };
    let value = new(&p.value).ok_or_else(|| Error::Refused(CANT_STEP.into()))?;
    line.truncate(line.len() - p.value.len());
    line.push_str(&value);
    Ok(())
}

/// Whether a file's task repeats, by any rule at all.
#[must_use]
pub fn repeats(ics: &str) -> bool {
    ical_edit::read(ics).is_some_and(|cal| master(&cal).is_some_and(|v| v.prop("RRULE").is_some()))
}

/// Where a tick at `at` leaves a repeating task that shows `due`: its next due date, or `None`
/// when that was the last. `due` may be ahead of the file, by ticks or an edit not sent yet.
pub fn next_due(ics: &str, due: Option<Due>, at: i64, here: &TimeZone) -> Result<Option<i64>> {
    let read = |ics: &str| -> Result<(Option<i64>, Vec<Later>)> {
        let cal = ical_edit::read(ics).ok_or_else(unreadable)?;
        let zones = zones::Defined::read(ics);
        let clock = Clock {
            here,
            zones: &zones,
        };
        let v = master(&cal).ok_or_else(no_task)?;
        let now = v.prop("DUE").and_then(|p| instant(&when_of(&p, &clock)?));
        Ok((now, later(v, &clock)?))
    };
    let (now, mut all) = read(ics)?;
    let shown = due.map(|d| d.at);
    if shown != now && !all.iter().any(|l| Some(l.due_at) == shown) {
        let moved = TaskChange {
            due: Some(due),
            ..Default::default()
        };
        all = read(&change(ics, &moved, at, here)?)?.1;
    }
    let after = shown.map_or(at, |d| d.max(at));
    Ok(all.into_iter().map(|l| l.due_at).find(|d| *d > after))
}

/// A repeating task's file, ticked at `at`: moved on to its first occurrence after that, the
/// start with the due date and each in the zone and form it was written in; done, when there is
/// no later one.
pub fn tick(ics: &str, at: i64, now: i64, here: &TimeZone) -> Result<String> {
    let mut cal = ical_edit::read(ics).ok_or_else(unreadable)?;
    let zones = zones::Defined::read(ics);
    let clock = Clock {
        here,
        zones: &zones,
    };
    let v = master_mut(&mut cal).ok_or_else(no_task)?;
    match later(v, &clock)?.into_iter().find(|l| l.due_at > at) {
        Some(next) => {
            for name in ["DTSTART", "DUE"] {
                revalue(v, name, |value| {
                    let value = value.trim();
                    let day = days_on(parse_date(value)?, next.days)?;
                    Some(format!("{}{}", date_text(day), &value[8..]))
                })?;
            }
            // Counted from the start, which has moved: what is left of the count.
            revalue(v, "RRULE", |rule| {
                let left = |part: &str| match part.split_once('=') {
                    Some((k, n)) if k.trim().eq_ignore_ascii_case("COUNT") => Some(format!(
                        "{k}={}",
                        n.trim().parse::<i64>().ok()? - next.before
                    )),
                    _ => Some(part.to_string()),
                };
                Some(
                    rule.split(';')
                        .map(left)
                        .collect::<Option<Vec<_>>>()?
                        .join(";"),
                )
            })?;
            set_completed(v, None)?;
        }
        None => set_completed(v, Some(at))?,
    }
    bump(v, now)?;
    let mut out = String::new();
    cal.write(&mut out);
    Ok(out)
}

fn unreadable() -> Error {
    Error::Protocol("the server's copy of this task can't be read".into())
}

fn no_task() -> Error {
    Error::Protocol("the server's copy holds no task".into())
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

fn set_due(v: &mut Part, due: Option<Due>, clock: &Clock) -> Result<()> {
    let Some(d) = due else {
        v.remove("DUE");
        return Ok(());
    };
    // A time stays in the zone it was written in: made UTC, a repeat moved an hour with the
    // clocks.
    let zone = v.prop("DUE").filter(|_| !d.all_day).and_then(|p| {
        let tzid = p.param("TZID")?;
        Some((
            format!(";TZID={}", param_value(tzid)),
            clock.zones.zone(tzid)?.tz,
        ))
    });
    let (params, value) = match zone {
        Some((params, tz)) => {
            let local = at_second(d.at)?.to_zoned(tz);
            (params, local.strftime("%Y%m%dT%H%M%S").to_string())
        }
        None => due_value(d)?,
    };
    v.set("DUE", format!("DUE{params}:{value}"));
    // A task has a due date or a length, never both.
    v.remove("DURATION");
    // A start must be the same kind of value as the due date and not after it (RFC 5545
    // §3.8.2.3): where it is not, it is made the due date, as Apple's Reminders writes it.
    if let Some(start) = v.prop("DTSTART") {
        let fits = when_of(&start, clock).is_some_and(|w| {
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

fn apply(v: &mut Part, c: &TaskChange, clock: &Clock) -> Result<()> {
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
        set_due(v, due, clock)?;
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
    let mut cal = ical_edit::read(ics).ok_or_else(unreadable)?;
    let zones = zones::Defined::read(ics);
    let clock = Clock {
        here,
        zones: &zones,
    };
    let v = master_mut(&mut cal).ok_or_else(no_task)?;
    apply(v, c, &clock)?;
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
    let zones = zones::Defined::default();
    let clock = Clock {
        here,
        zones: &zones,
    };
    apply(&mut v, c, &clock)?;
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

    fn repeating(lines: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:r\r\n{lines}END:VTODO\r\nEND:VCALENDAR\r\n")
    }

    fn second(at: &str) -> i64 {
        at.parse::<jiff::Timestamp>().unwrap().as_second()
    }

    /// Ticked again and again, a repeating task goes to each date its whole rule gives, start
    /// and due date together, in the zone and form they were written in, and is done after the
    /// last. What was read as its frequency alone put it on the wrong day, in UTC, for ever.
    #[test]
    fn a_ticked_repeat_follows_its_whole_rule_and_ends() {
        // Monday and Wednesday at nine in Berlin, over the clock change of 27 Oct 2030.
        let mut ics = repeating(
            "DTSTART;TZID=Europe/Berlin:20301023T080000\r\nDUE;TZID=Europe/Berlin:20301023T090000\r\nRRULE:FREQ=WEEKLY;COUNT=4;BYDAY=MO,WE\r\n",
        );
        for (at, day, left) in [
            ("2030-10-23T10:00:00Z", "20301028", 3),
            ("2030-10-28T10:00:00Z", "20301030", 2),
            // Missed for a while: on to the next after today, the ones between counted.
            ("2030-10-30T10:00:00Z", "20301104", 1),
        ] {
            let due = read(&ics, &utc()).unwrap().due_at;
            let next = next_due(
                &ics,
                due.map(|at| Due { at, all_day: false }),
                second(at),
                &utc(),
            );
            ics = tick(&ics, second(at), second(at), &utc()).unwrap();
            assert_eq!(next.unwrap(), read(&ics, &utc()).unwrap().due_at);
            for line in [
                format!("DTSTART;TZID=Europe/Berlin:{day}T080000\r\n"),
                format!("DUE;TZID=Europe/Berlin:{day}T090000\r\n"),
                format!("RRULE:FREQ=WEEKLY;COUNT={left};BYDAY=MO,WE\r\n"),
            ] {
                assert!(ics.contains(&line), "{line}{ics}");
            }
        }
        let at = second("2030-11-04T10:00:00Z");
        let done = tick(&ics, at, at, &utc()).unwrap();
        assert_eq!(read(&done, &utc()).unwrap().completed_at, Some(at));
        assert!(done.contains("DUE;TZID=Europe/Berlin:20301104T090000"));

        // The last Friday, as days, to an end written as a moment; the 27 December left out.
        let ics = repeating(
            "DUE;VALUE=DATE:20301129\r\nRRULE:FREQ=MONTHLY;BYDAY=-1FR;UNTIL=20310131T000000Z\r\nEXDATE;VALUE=DATE:20301227\r\n",
        );
        let at = second("2030-11-29T10:00:00Z");
        let ics = tick(&ics, at, at, &utc()).unwrap();
        assert!(ics.contains("DUE;VALUE=DATE:20310131\r\n"), "{ics}");
        let at = second("2031-01-31T10:00:00Z");
        assert!(tick(&ics, at, at, &utc())
            .unwrap()
            .contains("STATUS:COMPLETED"));
    }

    /// Two ticks made offline: the second is counted from where the first left it, not from
    /// the file the server still has.
    #[test]
    fn a_second_tick_before_the_first_is_sent_goes_on_from_it() {
        let ics =
            repeating("DUE:20301202T090000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20301209\r\n");
        let mut due = Some(second("2030-12-02T09:00:00Z"));
        for next in [
            Some("2030-12-04T09:00:00Z"),
            Some("2030-12-09T09:00:00Z"),
            None,
        ] {
            let shown = due.map(|at| Due { at, all_day: false });
            due = next_due(&ics, shown, 0, &utc()).unwrap();
            assert_eq!(due, next.map(second));
        }
    }

    #[test]
    fn a_rule_that_cant_be_followed_is_refused_not_guessed_at() {
        for rule in [
            "FREQ=HOURLY",
            "FREQ=YEARLY;BYWEEKNO=20",
            "FREQ=YEARLY;BYMONTHDAY=1",
            "FREQ=DAILY;BYMONTHDAY=1,15",
            "FREQ=DAILY;BYHOUR=9,17",
            "FREQ=DAILY;UNTIL=soon",
        ] {
            let ics = repeating(&format!("DUE:20301202T090000Z\r\nRRULE:{rule}\r\n"));
            assert!(repeats(&ics));
            assert!(
                matches!(tick(&ics, 0, 0, &utc()), Err(Error::Refused(_))),
                "{rule}"
            );
        }
    }

    #[test]
    fn a_new_due_time_stays_in_the_zone_it_was_written_in() {
        let c = TaskChange {
            due: Some(Some(Due {
                at: second("2030-12-06T11:00:00Z"),
                all_day: false,
            })),
            ..Default::default()
        };
        let out = change(NEXTCLOUD, &c, 1_922_000_000, &utc()).unwrap();
        assert!(
            out.contains("DUE;TZID=Europe/Berlin:20301206T120000\r\n"),
            "{out}"
        );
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
