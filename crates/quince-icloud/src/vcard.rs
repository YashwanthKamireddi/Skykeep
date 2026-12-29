//! A contact's vCard text (CardDAV): what an address book of another account holds, read into
//! a card as Contacts shows it, and changed as little as a change needs.
//!
//! As with an event or a task, a change is made to the text the server sent, a line at a time,
//! and only what the person changed is written: a photo, related names, a client's own `X-`
//! lines and everything else Skykeep has no field for stay as they were.

use crate::calendar_feeds::{property, unfold};
use crate::{Error, Result};
use quince_core::contacts::{Contact, ContactDetails, ContactMethod, PostalAddress};

/// One line of a card: its group (`item1` in `item1.TEL`), name, parameters and raw value.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Line {
    group: Option<String>,
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Line {
    fn read(raw: &str) -> Option<Self> {
        let p = property(raw)?;
        let (group, name) = match p.name.split_once('.') {
            Some((g, n)) => (Some(g.to_string()), n.to_string()),
            None => (None, p.name.clone()),
        };
        Some(Self {
            group,
            name,
            params: p.params,
            value: p.value,
        })
    }

    /// Every `TYPE` it carries, upper case, however it was written (`TYPE=HOME,VOICE`,
    /// `TYPE=HOME;TYPE=VOICE`, or the bare `HOME` of vCard 2.1).
    fn types(&self) -> Vec<String> {
        self.params
            .iter()
            .filter(|(k, _)| k == "TYPE" || !k.contains('='))
            .flat_map(|(k, v)| {
                let text = if k == "TYPE" { v.as_str() } else { k.as_str() };
                text.split(',').map(|t| t.trim().to_ascii_uppercase())
            })
            .filter(|t| !t.is_empty())
            .collect()
    }
}

/// A card read: the contact (its guid left for the caller), the rest of its name and work,
/// and its postal addresses part by part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub uid: Option<String>,
    pub contact: Contact,
    pub details: ContactDetails,
    pub addresses: Vec<PostalAddress>,
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
}

/// A structured value's parts (`N`, `ADR`, `ORG`), split on the semicolons that are not
/// escaped, each unescaped.
fn parts(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                current.push(c);
                if let Some(n) = chars.next() {
                    current.push(n);
                }
            }
            ';' => out.push(unescape(&std::mem::take(&mut current))),
            _ => current.push(c),
        }
    }
    out.push(unescape(&current));
    out
}

fn some(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// Apple's own label for a custom one (`_$!<Mobile>!$_`), as its labels are kept here.
fn apple_label(raw: &str) -> String {
    let t = raw.trim();
    t.strip_prefix("_$!<")
        .and_then(|r| r.strip_suffix(">!$_"))
        .map_or_else(|| t.to_string(), |inner| inner.to_ascii_uppercase())
}

/// The labels a card's groups carry in `X-ABLabel` lines, as (group, raw label).
fn group_labels(lines: &[Line]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter(|l| l.name == "X-ABLABEL")
        .filter_map(|l| Some((l.group.clone()?, unescape(&l.value))))
        .collect()
}

/// A line's label: its group's own, else the one its types make.
fn label_for(l: &Line, kind: &str, labels: &[(String, String)]) -> Option<String> {
    l.group
        .as_ref()
        .and_then(|g| labels.iter().find(|(x, _)| x.eq_ignore_ascii_case(g)))
        .map(|(_, label)| apple_label(label))
        .or_else(|| label_of(kind, &l.types()))
}

/// A number, email or link as a card shows it.
fn method_value(l: &Line) -> String {
    unescape(&l.value)
        .trim()
        .trim_start_matches("tel:")
        .trim_start_matches("mailto:")
        .to_string()
}

fn address_of(l: &Line, label: Option<String>) -> PostalAddress {
    let p = parts(&l.value);
    let at = |i: usize| p.get(i).and_then(|s| some(s));
    // P.O. box and extended address go before the street, on lines of their own.
    let street: Vec<String> = [at(0), at(1), at(2)].into_iter().flatten().collect();
    PostalAddress {
        label,
        street: (!street.is_empty()).then(|| street.join("\n")),
        sub_locality: None,
        city: at(3),
        sub_administrative_area: None,
        state: at(4),
        postal_code: at(5),
        country: at(6),
        country_code: None,
    }
}

/// An address as an `ADR` value.
fn address_value(a: &PostalAddress) -> String {
    let p = |v: &Option<String>| v.as_deref().map(escape).unwrap_or_default();
    format!(
        ";;{};{};{};{};{}",
        p(&a.street),
        p(&a.city),
        p(&a.state),
        p(&a.postal_code),
        p(&a.country)
    )
}

/// The label a line's types make, as Contacts names labels (`MOBILE`, `HOME FAX`, …).
fn label_of(kind: &str, types: &[String]) -> Option<String> {
    let has = |t: &str| types.iter().any(|x| x == t);
    let label = match kind {
        "phone" if has("FAX") && has("HOME") => "HOME FAX",
        "phone" if has("FAX") && has("WORK") => "WORK FAX",
        "phone" if has("IPHONE") => "IPHONE",
        "phone" if has("CELL") => "MOBILE",
        "phone" if has("MAIN") => "MAIN",
        "phone" if has("PAGER") => "PAGER",
        _ if has("HOME") => "HOME",
        _ if has("WORK") => "WORK",
        _ if has("SCHOOL") => "SCHOOL",
        _ if has("OTHER") => "OTHER",
        _ => return None,
    };
    Some(label.to_string())
}

/// How a label is written: as `TYPE`s where vCard has them, else as the line's group's
/// `X-ABLabel`, as Apple's Contacts writes a label of its own.
fn types_for(kind: &str, label: Option<&str>) -> std::result::Result<Vec<&'static str>, String> {
    let Some(label) = label.map(str::trim).filter(|l| !l.is_empty()) else {
        return Ok(Vec::new());
    };
    Ok(match (kind, label.to_ascii_uppercase().as_str()) {
        ("phone", "MOBILE") => vec!["CELL"],
        ("phone", "IPHONE") => vec!["IPHONE", "CELL"],
        ("phone", "MAIN") => vec!["MAIN"],
        ("phone", "PAGER") => vec!["PAGER"],
        ("phone", "HOME FAX") => vec!["HOME", "FAX"],
        ("phone", "WORK FAX") => vec!["WORK", "FAX"],
        (_, "HOME") => vec!["HOME"],
        (_, "WORK") => vec!["WORK"],
        (_, "OTHER") => vec!["OTHER"],
        _ => return Err(label.to_string()),
    })
}

/// The property each kind of method is written as.
const KINDS: [(&str, &str); 3] = [("phone", "TEL"), ("email", "EMAIL"), ("url", "URL")];

fn birthday_of(line: &Line) -> Option<String> {
    let v = line.value.trim();
    let v = v.split(['T', 't']).next().unwrap_or(v);
    let digits: String = v.chars().filter(char::is_ascii_digit).collect();
    let (year, rest) = if let Some(no_year) = v.strip_prefix("--") {
        let d: String = no_year.chars().filter(char::is_ascii_digit).collect();
        (1604, d)
    } else if digits.len() == 8 {
        let y: i32 = digits[..4].parse().ok()?;
        // Apple's own mark for a birthday with no year.
        (y, digits[4..].to_string())
    } else {
        return None;
    };
    if rest.len() != 4 {
        return None;
    }
    let (m, d): (u8, u8) = (rest[..2].parse().ok()?, rest[2..].parse().ok()?);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| format!("{year:04}-{m:02}-{d:02}"))
}

/// Read a card. `None` when the text holds no card.
#[must_use]
pub fn read(text: &str) -> Option<Read> {
    let lines = card_lines(text)?;
    let labels = group_labels(&lines);
    let get = |name: &str| lines.iter().find(|l| l.name == name);
    let text_of = |name: &str| get(name).and_then(|l| some(&unescape(&l.value)));
    let mut contact = Contact {
        guid: String::new(),
        first_name: None,
        middle_name: None,
        photo_url: None,
        photo_signature: None,
        photo_crop: None,
        last_name: None,
        company: None,
        is_company: false,
        birthday: None,
        notes: text_of("NOTE"),
        etag: None,
        methods: Vec::new(),
    };
    let mut details = ContactDetails::default();
    if let Some(n) = get("N") {
        let p = parts(&n.value);
        let at = |i: usize| p.get(i).and_then(|s| some(s));
        contact.last_name = at(0);
        contact.first_name = at(1);
        contact.middle_name = at(2);
        details.prefix = at(3);
        details.suffix = at(4);
    }
    if let Some(org) = get("ORG") {
        let p = parts(&org.value);
        contact.company = p.first().and_then(|s| some(s));
        details.department = p.get(1).and_then(|s| some(s));
    }
    // A card with no name of its own: its formatted name, where it isn't the company's.
    let unnamed = contact.first_name.is_none() && contact.last_name.is_none();
    if unnamed {
        if let Some(full) = text_of("FN").filter(|f| Some(f) != contact.company.as_ref()) {
            contact.first_name = Some(full);
        }
    }
    contact.is_company = get("X-ABSHOWAS")
        .is_some_and(|l| l.value.trim().eq_ignore_ascii_case("COMPANY"))
        || get("KIND").is_some_and(|l| l.value.trim().eq_ignore_ascii_case("org"));
    contact.birthday = get("BDAY").and_then(birthday_of);
    details.nickname = text_of("NICKNAME");
    details.job_title = text_of("TITLE");
    details.phonetic_first_name = text_of("X-PHONETIC-FIRST-NAME");
    details.phonetic_last_name = text_of("X-PHONETIC-LAST-NAME");
    details.phonetic_company = text_of("X-PHONETIC-ORG");
    for (kind, name) in KINDS {
        for l in lines.iter().filter(|l| l.name == name) {
            let value = method_value(l);
            if value.is_empty() {
                continue;
            }
            contact.methods.push(ContactMethod {
                kind: kind.to_string(),
                label: label_for(l, kind, &labels),
                value,
            });
        }
    }
    let mut addresses = Vec::new();
    for l in lines.iter().filter(|l| l.name == "ADR") {
        let a = address_of(l, label_for(l, "address", &labels));
        if !a.is_empty() {
            addresses.push(a);
        }
    }
    contact
        .methods
        .extend(addresses.iter().map(|a| ContactMethod {
            kind: "address".into(),
            label: a.label.clone(),
            value: a.formatted(),
        }));
    Some(Read {
        uid: text_of("UID"),
        contact,
        details,
        addresses,
    })
}

/// The `UID` of a card.
#[must_use]
pub fn uid_of(text: &str) -> Option<String> {
    read(text)?.uid
}

/// A card's own lines, unfolded; `None` when there is no card.
fn card_lines(text: &str) -> Option<Vec<Line>> {
    let raw = unfold(text);
    let begin = raw
        .iter()
        .position(|l| l.trim().eq_ignore_ascii_case("BEGIN:VCARD"))?;
    let end = raw
        .iter()
        .rposition(|l| l.trim().eq_ignore_ascii_case("END:VCARD"))?;
    (begin < end).then(|| {
        raw[begin + 1..end]
            .iter()
            .filter_map(|l| Line::read(l))
            .collect()
    })
}

/// A card's text, as lines that can be changed one at a time and written back.
struct Doc {
    /// Every line between `BEGIN:VCARD` and `END:VCARD`, as written (unfolded).
    lines: Vec<String>,
}

fn name_of(raw: &str) -> (Option<String>, String) {
    Line::read(raw).map_or((None, String::new()), |l| (l.group, l.name))
}

impl Doc {
    fn read(text: &str) -> Result<Self> {
        let raw = unfold(text);
        let unreadable = || Error::Protocol("the server's copy of this card can't be read".into());
        let begin = raw
            .iter()
            .position(|l| l.trim().eq_ignore_ascii_case("BEGIN:VCARD"))
            .ok_or_else(unreadable)?;
        let end = raw
            .iter()
            .rposition(|l| l.trim().eq_ignore_ascii_case("END:VCARD"))
            .ok_or_else(unreadable)?;
        if begin >= end {
            return Err(unreadable());
        }
        Ok(Self {
            lines: raw[begin + 1..end].to_vec(),
        })
    }

    fn version(&self) -> String {
        self.lines
            .iter()
            .find_map(|l| {
                Line::read(l)
                    .filter(|x| x.name == "VERSION")
                    .map(|x| x.value.trim().to_string())
            })
            .unwrap_or_else(|| "3.0".into())
    }

    /// `name` is exactly `line`, where the first of it was; `None` takes it out.
    fn set(&mut self, name: &str, line: Option<String>) {
        let at = self.lines.iter().position(|l| name_of(l).1 == name);
        self.lines.retain(|l| name_of(l).1 != name);
        if let Some(line) = line {
            let at = at.unwrap_or(self.lines.len()).min(self.lines.len());
            self.lines.insert(at, line);
        }
    }

    /// Every line of `name` out, with the label lines of the groups they were in. Answers where
    /// the first of them was, and the lines.
    fn take_out(&mut self, name: &str) -> (usize, Vec<String>) {
        let groups: Vec<String> = self
            .lines
            .iter()
            .filter_map(|l| {
                let (g, n) = name_of(l);
                (n == name).then_some(g).flatten()
            })
            .collect();
        let at = self
            .lines
            .iter()
            .position(|l| name_of(l).1 == name)
            .unwrap_or(self.lines.len());
        let (out, left): (Vec<String>, Vec<String>) =
            std::mem::take(&mut self.lines).into_iter().partition(|l| {
                let (g, n) = name_of(l);
                n == name
                    || n == "X-ABLABEL"
                        && g.is_some_and(|g| groups.iter().any(|x| x.eq_ignore_ascii_case(&g)))
            });
        self.lines = left;
        (at.min(self.lines.len()), out)
    }

    /// A group name no line uses yet, nor one of `taken`.
    fn free_group(&self, from: &mut usize, taken: &[String]) -> String {
        loop {
            *from += 1;
            let g = format!("item{from}");
            if taken.iter().any(|x| x.eq_ignore_ascii_case(&g)) {
                continue;
            }
            if !self
                .lines
                .iter()
                .any(|l| name_of(l).0.is_some_and(|x| x.eq_ignore_ascii_case(&g)))
            {
                return g;
            }
        }
    }

    /// The entries of `name` the card holds, as [`Doc::put_labelled`] takes them.
    fn held(&self, kind: &str, name: &str) -> Vec<Entry> {
        let lines: Vec<Line> = self.lines.iter().filter_map(|l| Line::read(l)).collect();
        let labels = group_labels(&lines);
        lines
            .iter()
            .filter(|l| l.name == name)
            .map(|l| (label_for(l, kind, &labels), escape(&method_value(l))))
            .collect()
    }

    /// Every line of `name` replaced with these (label, value)s, where the first of them was. An
    /// entry the card already holds keeps its own line and label line as written: made again from
    /// its label, it lost every `TYPE` Skykeep has no label for.
    fn put_labelled(&mut self, kind: &str, name: &str, entries: &[(Option<String>, String)]) {
        let (mut at, out) = self.take_out(name);
        let labels = group_labels(&out.iter().filter_map(|l| Line::read(l)).collect::<Vec<_>>());
        let mut held = Vec::new();
        let mut label_lines = Vec::new();
        for raw in out {
            match Line::read(&raw) {
                Some(l) if l.name == name => {
                    let label = label_for(&l, kind, &labels);
                    let value = if kind == "address" {
                        address_value(&address_of(&l, None))
                    } else {
                        escape(&method_value(&l))
                    };
                    held.push((label, value, l.group, raw));
                }
                l => label_lines.push((l.and_then(|l| l.group), raw)),
            }
        }
        // Kept lines are found first, so a new entry never takes the group of one of them.
        let kept: Vec<Option<Vec<String>>> = entries
            .iter()
            .map(|(label, value)| {
                let label = label.as_deref().and_then(some);
                let i = held
                    .iter()
                    .position(|(l, v, ..)| *l == label && v == value)?;
                let (_, _, group, raw) = held.remove(i);
                let mut lines = vec![raw];
                label_lines.retain(|(g, l)| {
                    let mine =
                        matches!((g, &group), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
                    if mine {
                        lines.push(l.clone());
                    }
                    !mine
                });
                Some(lines)
            })
            .collect();
        let taken: Vec<String> = kept
            .iter()
            .flatten()
            .filter_map(|lines| name_of(&lines[0]).0)
            .collect();
        let mut next = 0;
        for ((label, value), kept) in entries.iter().zip(kept) {
            if let Some(lines) = kept {
                for line in lines {
                    self.lines.insert(at, line);
                    at += 1;
                }
                continue;
            }
            let new = match types_for(kind, label.as_deref()) {
                Ok(types) if types.is_empty() => vec![format!("{name}:{value}")],
                Ok(types) => vec![format!("{name};TYPE={}:{value}", types.join(","))],
                Err(custom) => {
                    let g = self.free_group(&mut next, &taken);
                    // One of Apple's own labels is written back in Apple's form, or its devices
                    // show the bare word.
                    let written = labels
                        .iter()
                        .find(|(_, raw)| apple_label(raw) == custom)
                        .map_or(custom.as_str(), |(_, raw)| raw);
                    vec![
                        format!("{g}.{name}:{value}"),
                        format!("{g}.X-ABLabel:{}", escape(written)),
                    ]
                }
            };
            for line in new {
                self.lines.insert(at, line);
                at += 1;
            }
        }
    }

    fn text(&self) -> String {
        let mut out = String::new();
        fold("BEGIN:VCARD", &mut out);
        for l in &self.lines {
            fold(l, &mut out);
        }
        fold("END:VCARD", &mut out);
        out
    }
}

/// A line written out at no more than 75 octets, a character never cut in two.
fn fold(line: &str, out: &mut String) {
    let mut used = 0;
    for c in line.chars() {
        if used + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used += c.len_utf8();
    }
    out.push_str("\r\n");
}

/// What a save sets: the card as the form left it, and as it opened (`None` for a new card).
/// Only what differs from `base` is written.
#[derive(Debug, Clone, Copy)]
pub struct CardChange<'a> {
    pub contact: &'a Contact,
    pub base: Option<&'a Contact>,
    pub details: Option<&'a ContactDetails>,
    pub base_details: Option<&'a ContactDetails>,
}

/// A number, email or link as a card holds it: its label, and its value escaped.
type Entry = (Option<String>, String);

fn entries_of(c: &Contact, kind: &str) -> Vec<Entry> {
    methods_of(c, kind)
        .into_iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(l, v)| (l.as_deref().and_then(some), escape(v.trim())))
        .collect()
}

fn methods_of<'a>(c: &'a Contact, kind: &str) -> Vec<(&'a Option<String>, &'a String)> {
    c.methods
        .iter()
        .filter(|m| m.kind == kind)
        .map(|m| (&m.label, &m.value))
        .collect()
}

/// The card's own entries of a kind with the form's change (`base` to `mine`) laid over them:
/// what it took out goes, what it put in is added, an edited one in the old one's place, and
/// one added on another device since the form was opened stays.
fn laid_over(held: Vec<Entry>, base: &[Entry], mine: Vec<Entry>) -> Vec<Entry> {
    let mut added = mine;
    let mut removed: Vec<&Entry> = Vec::new();
    for b in base {
        match added.iter().position(|m| m == b) {
            Some(i) => {
                added.remove(i);
            }
            None => removed.push(b),
        }
    }
    added.retain(|m| !held.contains(m));
    let mut added = added.into_iter();
    let mut out = Vec::new();
    for h in held {
        match removed.iter().position(|r| **r == h) {
            Some(i) => {
                removed.remove(i);
                out.extend(added.next());
            }
            None => out.push(h),
        }
    }
    out.extend(added);
    out
}

fn birthday_line(birthday: &str, version: &str) -> Option<String> {
    let (y, rest) = birthday.split_once('-')?;
    let (m, d) = rest.split_once('-')?;
    if y == "1604" {
        Some(if version.starts_with('4') {
            format!("BDAY:--{m}{d}")
        } else {
            // Apple's own form for a birthday with no year, which its clients read back.
            format!("BDAY;X-APPLE-OMIT-YEAR=1604:1604-{m}-{d}")
        })
    } else {
        Some(format!("BDAY:{y}-{m}-{d}"))
    }
}

fn apply(doc: &mut Doc, c: &CardChange<'_>) {
    let me = c.contact;
    let was = c.base;
    let differs = |f: fn(&Contact) -> &Option<String>| was.is_none_or(|b| f(b) != f(me));
    let d_now = c.details.cloned().unwrap_or_default();
    let d_was = c.base_details.cloned().unwrap_or_default();
    let d_differs = |f: fn(&ContactDetails) -> &Option<String>| {
        c.details.is_some() && (c.base_details.is_none() || f(&d_was) != f(&d_now))
    };
    let text = |v: &Option<String>| v.as_deref().map(escape).unwrap_or_default();
    let name_moved = differs(|x| &x.first_name)
        || differs(|x| &x.last_name)
        || differs(|x| &x.middle_name)
        || d_differs(|d| &d.prefix)
        || d_differs(|d| &d.suffix);
    // What the card is shown as, with what another device changed in it.
    let mut shown = me.clone();
    if name_moved {
        // Each part the form changed, and the others as the card holds them now: another device
        // may have changed one since the form was opened.
        let held = doc
            .lines
            .iter()
            .find_map(|l| Line::read(l).filter(|x| x.name == "N"))
            .map(|n| parts(&n.value))
            .unwrap_or_default();
        // A card with only its full name written: the form's names came from that.
        let bare = [0, 1]
            .iter()
            .all(|&i| held.get(i).and_then(|h| some(h)).is_none());
        let part = |i: usize, changed: bool, mine: &Option<String>| {
            if changed || (bare && i < 3) {
                mine.clone()
            } else {
                held.get(i).and_then(|h| some(h))
            }
        };
        shown.last_name = part(0, differs(|x| &x.last_name), &me.last_name);
        shown.first_name = part(1, differs(|x| &x.first_name), &me.first_name);
        shown.middle_name = part(2, differs(|x| &x.middle_name), &me.middle_name);
        let prefix = part(3, d_differs(|d| &d.prefix), &d_now.prefix);
        let suffix = part(4, d_differs(|d| &d.suffix), &d_now.suffix);
        doc.set(
            "N",
            Some(format!(
                "N:{};{};{};{};{}",
                text(&shown.last_name),
                text(&shown.first_name),
                text(&shown.middle_name),
                text(&prefix),
                text(&suffix)
            )),
        );
    }
    let company_moved = differs(|x| &x.company) || d_differs(|d| &d.department);
    if company_moved {
        let department = if c.details.is_some() {
            text(&d_now.department)
        } else {
            doc.lines
                .iter()
                .find_map(|l| Line::read(l).filter(|x| x.name == "ORG"))
                .and_then(|o| parts(&o.value).get(1).map(|s| escape(s)))
                .unwrap_or_default()
        };
        let org = match (me.company.as_deref(), department.is_empty()) {
            (None, true) => None,
            (company, true) => Some(format!("ORG:{}", escape(company.unwrap_or_default()))),
            (company, false) => Some(format!(
                "ORG:{};{department}",
                escape(company.unwrap_or_default())
            )),
        };
        doc.set("ORG", org);
    }
    if name_moved || company_moved || was.is_none_or(|b| b.is_company != me.is_company) {
        // Every card has a formatted name (RFC 6350): what Contacts shows it as.
        doc.set("FN", Some(format!("FN:{}", escape(&shown.display_name()))));
    }
    if was.is_none_or(|b| b.is_company != me.is_company) {
        doc.set(
            "X-ABSHOWAS",
            me.is_company.then(|| "X-ABShowAs:COMPANY".to_string()),
        );
    }
    if differs(|x| &x.notes) {
        doc.set(
            "NOTE",
            me.notes
                .as_ref()
                .filter(|n| !n.trim().is_empty())
                .map(|n| format!("NOTE:{}", escape(n))),
        );
    }
    if differs(|x| &x.birthday) {
        let version = doc.version();
        doc.set(
            "BDAY",
            me.birthday
                .as_deref()
                .and_then(|b| birthday_line(b, &version)),
        );
    }
    let one = |doc: &mut Doc, name: &str, f: fn(&ContactDetails) -> &Option<String>| {
        if d_differs(f) {
            doc.set(
                name,
                f(&d_now).as_ref().map(|v| format!("{name}:{}", escape(v))),
            );
        }
    };
    one(doc, "NICKNAME", |d| &d.nickname);
    one(doc, "TITLE", |d| &d.job_title);
    one(doc, "X-PHONETIC-FIRST-NAME", |d| &d.phonetic_first_name);
    one(doc, "X-PHONETIC-LAST-NAME", |d| &d.phonetic_last_name);
    one(doc, "X-PHONETIC-ORG", |d| &d.phonetic_company);
    for (kind, name) in KINDS {
        let mine = methods_of(me, kind);
        if was.is_some_and(|b| methods_of(b, kind) == mine) {
            continue;
        }
        let base = was.map(|b| entries_of(b, kind)).unwrap_or_default();
        let entries = laid_over(doc.held(kind, name), &base, entries_of(me, kind));
        doc.put_labelled(kind, name, &entries);
    }
}

fn stamp(doc: &mut Doc, now: i64) -> Result<()> {
    let at = jiff::Timestamp::from_second(now)
        .map_err(|_| Error::Refused("That date is out of range.".into()))?;
    let text = at
        .to_zoned(jiff::tz::TimeZone::UTC)
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string();
    doc.set("REV", Some(format!("REV:{text}")));
    Ok(())
}

/// A card's text, changed as `c` asks.
pub fn change(text: &str, c: &CardChange<'_>, now: i64) -> Result<String> {
    let mut doc = Doc::read(text)?;
    apply(&mut doc, c);
    stamp(&mut doc, now)?;
    Ok(doc.text())
}

/// A new card's whole text.
pub fn new_card(uid: &str, c: &CardChange<'_>, now: i64) -> Result<String> {
    let mut doc = Doc {
        lines: vec![
            "VERSION:3.0".into(),
            "PRODID:-//Skykeep//Contacts//EN".into(),
            format!("UID:{uid}"),
        ],
    };
    let fresh = CardChange {
        base: None,
        base_details: None,
        ..*c
    };
    apply(&mut doc, &fresh);
    // Every card has a name (RFC 6350), however little was typed.
    if !doc.lines.iter().any(|l| name_of(l).1 == "N") {
        doc.set("N", Some("N:;;;;".into()));
    }
    stamp(&mut doc, now)?;
    Ok(doc.text())
}

/// A card's postal addresses, all of them, as these.
pub fn set_addresses(text: &str, addresses: &[PostalAddress], now: i64) -> Result<String> {
    let mut doc = Doc::read(text)?;
    let entries: Vec<(Option<String>, String)> = addresses
        .iter()
        .map(|a| (a.label.clone(), address_value(a)))
        .collect();
    doc.put_labelled("address", "ADR", &entries);
    stamp(&mut doc, now)?;
    Ok(doc.text())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Apple's Contacts writes a card to a CardDAV server: groups for its own labels, a
    /// photo, a related name, the year left out of a birthday.
    const APPLE: &str = "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:-//Apple Inc.//macOS 15.0//EN\r\nN:Rivera;Alex;J.;Dr.;\r\nFN:Dr. Alex J. Rivera\r\nORG:Acme\\, Inc.;Research\r\nTITLE:Chemist\r\nEMAIL;type=INTERNET;type=HOME;type=pref:alex@example.org\r\nTEL;type=CELL;type=VOICE;type=pref:+1 555 0100\r\nitem1.TEL:+1 555 0199\r\nitem1.X-ABLabel:Boat\r\nitem2.ADR;type=HOME;type=pref:;;1 Main St\\nApt 2;Springfield;IL;62701;USA\r\nitem2.X-ABADR:us\r\nBDAY;X-APPLE-OMIT-YEAR=1604:1604-03-17\r\nNOTE:Met at the lab\\, 2024\r\nitem3.X-ABRELATEDNAMES:Sam\r\nitem3.X-ABLabel:_$!<Spouse>!$_\r\nPHOTO;ENCODING=b;TYPE=JPEG:/9j/4AAQSkZJRg==\r\nUID:ABC-123\r\nEND:VCARD\r\n";

    #[test]
    fn an_apple_card_is_read_as_contacts_shows_it() {
        let r = read(APPLE).unwrap();
        let c = &r.contact;
        assert_eq!(r.uid.as_deref(), Some("ABC-123"));
        assert_eq!(c.first_name.as_deref(), Some("Alex"));
        assert_eq!(c.middle_name.as_deref(), Some("J."));
        assert_eq!(c.last_name.as_deref(), Some("Rivera"));
        assert_eq!(r.details.prefix.as_deref(), Some("Dr."));
        assert_eq!(c.company.as_deref(), Some("Acme, Inc."));
        assert_eq!(r.details.department.as_deref(), Some("Research"));
        assert_eq!(r.details.job_title.as_deref(), Some("Chemist"));
        assert_eq!(c.birthday.as_deref(), Some("1604-03-17"));
        assert_eq!(c.notes.as_deref(), Some("Met at the lab, 2024"));
        let phones: Vec<(Option<&str>, &str)> = c
            .methods
            .iter()
            .filter(|m| m.kind == "phone")
            .map(|m| (m.label.as_deref(), m.value.as_str()))
            .collect();
        assert_eq!(
            phones,
            [
                (Some("MOBILE"), "+1 555 0100"),
                (Some("Boat"), "+1 555 0199")
            ]
        );
        assert!(c
            .methods
            .iter()
            .any(|m| m.kind == "email" && m.label.as_deref() == Some("HOME")));
        assert_eq!(r.addresses.len(), 1);
        let a = &r.addresses[0];
        assert_eq!(a.label.as_deref(), Some("HOME"));
        assert_eq!(a.street.as_deref(), Some("1 Main St\nApt 2"));
        assert_eq!(a.city.as_deref(), Some("Springfield"));
        assert_eq!(a.postal_code.as_deref(), Some("62701"));
    }

    /// A phone number changed: only the phone lines are written; the photo, the related name
    /// and its label, the address and its own lines stay.
    #[test]
    fn a_change_writes_only_what_changed() {
        let before = read(APPLE).unwrap();
        let mut mine = before.contact.clone();
        for m in mine
            .methods
            .iter_mut()
            .filter(|m| m.kind == "phone" && m.label.as_deref() == Some("MOBILE"))
        {
            m.value = "+1 555 0111".into();
        }
        let c = CardChange {
            contact: &mine,
            base: Some(&before.contact),
            details: Some(&before.details),
            base_details: Some(&before.details),
        };
        let out = change(APPLE, &c, 1_900_000_000).unwrap();
        for kept in [
            "PHOTO;ENCODING=b;TYPE=JPEG:/9j/4AAQSkZJRg==",
            "item3.X-ABRELATEDNAMES:Sam",
            "item3.X-ABLabel:_$!<Spouse>!$_",
            "item2.X-ABADR:us",
            "N:Rivera;Alex;J.;Dr.;",
            "FN:Dr. Alex J. Rivera",
            "BDAY;X-APPLE-OMIT-YEAR=1604:1604-03-17",
            "EMAIL;type=INTERNET;type=HOME;type=pref:alex@example.org",
        ] {
            assert!(out.contains(kept), "{kept} kept:\n{out}");
        }
        assert!(out.contains("TEL;TYPE=CELL:+1 555 0111"), "{out}");
        assert!(!out.contains("0100"));
        // The custom label went with its number, under a group no other line uses.
        let after = read(&out).unwrap();
        let phones: Vec<_> = after
            .contact
            .methods
            .iter()
            .filter(|m| m.kind == "phone")
            .collect();
        assert_eq!(phones.len(), 2);
        assert_eq!(phones[1].label.as_deref(), Some("Boat"));
        assert_eq!(
            after
                .contact
                .methods
                .iter()
                .filter(|m| m.kind == "address")
                .count(),
            1
        );
        assert!(out.contains("REV:"));
    }

    /// One number and one link changed: the others keep their lines as written, with the types
    /// Skykeep has no label for and Apple's own labels, and the changed link keeps Apple's label.
    #[test]
    fn an_unchanged_number_or_link_keeps_its_own_line() {
        let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Lee;Kim;;;\r\nFN:Kim Lee\r\nTEL;TYPE=CELL,VOICE;PREF=1:tel:+15550100\r\nTEL;TYPE=WORK,TEXT:+1 555 0101\r\nitem1.URL;type=pref:https://a.example\r\nitem1.X-ABLabel:_$!<HomePage>!$_\r\nitem2.URL:https://b.example\r\nitem2.X-ABLabel:_$!<HomePage>!$_\r\nUID:kim\r\nEND:VCARD\r\n";
        let before = read(card).unwrap();
        let mut mine = before.contact.clone();
        for m in &mut mine.methods {
            match m.value.as_str() {
                "+1 555 0101" => m.value = "+1 555 0111".into(),
                "https://b.example" => m.value = "https://c.example".into(),
                _ => {}
            }
        }
        let c = CardChange {
            contact: &mine,
            base: Some(&before.contact),
            details: None,
            base_details: None,
        };
        let out = change(card, &c, 1_900_000_000).unwrap();
        for kept in [
            "TEL;TYPE=CELL,VOICE;PREF=1:tel:+15550100\r\n",
            "TEL;TYPE=WORK:+1 555 0111\r\n",
            "item1.URL;type=pref:https://a.example\r\nitem1.X-ABLabel:_$!<HomePage>!$_\r\n",
            "item2.URL:https://c.example\r\nitem2.X-ABLabel:_$!<HomePage>!$_\r\n",
        ] {
            assert!(out.contains(kept), "{kept}\n{out}");
        }
        assert_eq!(read(&out).unwrap().contact.methods, mine.methods);
    }

    #[test]
    fn a_name_and_company_change_rewrites_n_org_and_fn_keeping_the_prefix() {
        let before = read(APPLE).unwrap();
        let mine = Contact {
            first_name: Some("Alexandra".into()),
            company: Some("Acme; Labs".into()),
            ..before.contact.clone()
        };
        let c = CardChange {
            contact: &mine,
            base: Some(&before.contact),
            details: None,
            base_details: None,
        };
        let out = change(APPLE, &c, 1_900_000_000).unwrap();
        assert!(out.contains("N:Rivera;Alexandra;J.;Dr.;"), "{out}");
        assert!(out.contains("ORG:Acme\\; Labs;Research"), "{out}");
        let after = read(&out).unwrap();
        assert_eq!(after.contact.company.as_deref(), Some("Acme; Labs"));
        assert_eq!(after.details.department.as_deref(), Some("Research"));
        assert_eq!(after.details.prefix.as_deref(), Some("Dr."));
    }

    /// Saved from a form opened before another device's change arrived: that change stays.
    #[test]
    fn what_another_device_changed_meanwhile_stays() {
        let opened = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:1\r\nN:Rao;Asha;;;\r\nFN:Asha Rao\r\nTEL;TYPE=CELL:111\r\nTEL;TYPE=HOME:222\r\nEND:VCARD\r\n";
        let now = "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:1\r\nN:Rao;Aasha;;;\r\nFN:Aasha Rao\r\nTEL;TYPE=CELL:111\r\nTEL;TYPE=HOME:222\r\nTEL;TYPE=WORK:333\r\nEND:VCARD\r\n";
        let base = read(opened).unwrap().contact;
        let mut mine = base.clone();
        mine.last_name = Some("Menon".into());
        mine.methods[1].value = "223".into();
        let c = CardChange {
            contact: &mine,
            base: Some(&base),
            details: None,
            base_details: None,
        };
        let after = read(&change(now, &c, 0).unwrap()).unwrap().contact;
        assert_eq!(after.first_name.as_deref(), Some("Aasha"));
        assert_eq!(after.last_name.as_deref(), Some("Menon"));
        let numbers: Vec<_> = after.methods.iter().map(|m| m.value.as_str()).collect();
        assert_eq!(numbers, ["111", "223", "333"]);
    }

    #[test]
    fn a_new_card_reads_back_as_made() {
        let contact = Contact {
            guid: String::new(),
            first_name: Some("Kim".into()),
            middle_name: None,
            photo_url: None,
            photo_signature: None,
            photo_crop: None,
            last_name: Some("Lee".into()),
            company: None,
            is_company: false,
            birthday: Some("1990-05-17".into()),
            notes: Some("Two lines\nof notes".into()),
            etag: None,
            methods: vec![
                ContactMethod {
                    kind: "phone".into(),
                    label: Some("MOBILE".into()),
                    value: "+44 20 7946 0000".into(),
                },
                ContactMethod {
                    kind: "email".into(),
                    label: Some("Gym, Tuesdays".into()),
                    value: "kim@example.org".into(),
                },
            ],
        };
        let c = CardChange {
            contact: &contact,
            base: None,
            details: None,
            base_details: None,
        };
        let text = new_card("NEW-1", &c, 1_900_000_000).unwrap();
        assert!(text.starts_with("BEGIN:VCARD\r\nVERSION:3.0\r\n"));
        let r = read(&text).unwrap();
        assert_eq!(r.uid.as_deref(), Some("NEW-1"));
        assert_eq!(r.contact.first_name.as_deref(), Some("Kim"));
        assert_eq!(r.contact.birthday.as_deref(), Some("1990-05-17"));
        assert_eq!(r.contact.notes.as_deref(), Some("Two lines\nof notes"));
        assert_eq!(r.contact.methods.len(), 2);
        assert_eq!(r.contact.methods[1].label.as_deref(), Some("Gym, Tuesdays"));
        assert!(text.contains("FN:Kim Lee"));
    }

    #[test]
    fn addresses_are_written_whole_leaving_the_rest() {
        let before = read(APPLE).unwrap();
        let mut a = before.addresses.clone();
        a[0].city = Some("Chicago".into());
        a.push(PostalAddress {
            label: Some("WORK".into()),
            street: Some("9 Lab Rd".into()),
            ..Default::default()
        });
        let out = set_addresses(APPLE, &a, 1_900_000_000).unwrap();
        let after = read(&out).unwrap();
        assert_eq!(after.addresses.len(), 2);
        assert_eq!(after.addresses[0].city.as_deref(), Some("Chicago"));
        assert_eq!(after.addresses[1].label.as_deref(), Some("WORK"));
        assert!(out.contains("PHOTO;ENCODING=b"));
    }

    #[test]
    fn nonsense_is_none_or_an_error_never_a_panic() {
        assert!(read("hello").is_none());
        assert!(read("END:VCARD\r\nBEGIN:VCARD\r\n").is_none());
        assert!(change(
            "BEGIN:VCALENDAR\r\nEND:VCALENDAR",
            &CardChange {
                contact: &read(APPLE).unwrap().contact,
                base: None,
                details: None,
                base_details: None,
            },
            0
        )
        .is_err());
        assert_eq!(
            birthday_of(&Line::read("BDAY:--0230").unwrap()).as_deref(),
            Some("1604-02-30")
        );
        assert_eq!(birthday_of(&Line::read("BDAY:19901301").unwrap()), None);
    }
}
