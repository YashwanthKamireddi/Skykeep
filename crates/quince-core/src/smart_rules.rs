//! A custom smart list's rules as Reminders' own editor sets them, and Apple's `FilterData`
//! JSON they are kept in.
//!
//! The shapes are Apple's, read from smart lists made in Reminders on an iPhone (14 Nov 2026,
//! on this project's test account) and from the samples viticci/remctl collected from
//! Reminders on a Mac:
//!
//! ```json
//! {"operation":"and","flagged":true,"priorities":["high"],
//!  "hashtags":{"hashtags":{"include":["work"],"exclude":[],"operation":"or"}},
//!  "date":{"relativeRange":{"direction":"inNext","magnitude":"3","includePastDue":true,"units":"day"}},
//!  "time":{"morning":""},
//!  "lists":{"include":["FED5023E-668F-4670-89CB-2B7765A41F53"],"exclude":[]}}
//! ```
//!
//! Tags are also `{"any":""}` or `{"untagged":""}`; a date is `{"any":""}`, `{"noDate":""}`,
//! `{"today":includePastDue}`, `{"onDate"|"beforeDate"|"afterDate":"DD-MM-YYYY"}` or
//! `{"dateRange":["DD-MM-YYYY","DD-MM-YYYY"]}`; a list is named by its id without `List/`.
//!
//! A rule this editor does not set (a place, `location`) or a value it cannot read is kept
//! exactly as it was: [`SmartRules::kept`] names it, and [`SmartRules::to_apple`] writes the
//! original back untouched, so editing a list made on a phone never loses part of it.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// The keys this editor reads and writes; any other is kept as it was.
const MANAGED: [&str; 7] = [
    "operation",
    "flagged",
    "priorities",
    "hashtags",
    "date",
    "time",
    "lists",
];

/// The priorities Apple names in a filter, highest first.
pub const PRIORITIES: [&str; 4] = ["high", "medium", "low", "none"];
/// The parts of a day a Time rule names, as Reminders lists them.
pub const TIMES: [&str; 6] = ["any", "morning", "afternoon", "evening", "night", "noTime"];
/// The units of a relative date, as Reminders offers them.
pub const UNITS: [&str; 5] = ["hour", "day", "week", "month", "year"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SmartRules {
    /// Every rule must hold ("All"), or any one ("Any").
    pub match_all: bool,
    pub tags: Option<TagRule>,
    pub date: Option<DateRule>,
    /// One of [`TIMES`].
    pub time: Option<String>,
    pub flagged: bool,
    /// Some of [`PRIORITIES`].
    pub priorities: Vec<String>,
    pub lists: Option<ListRule>,
    /// Rules kept exactly as they were, by key: set on another device in a way this editor
    /// does not offer (a place) or does not read.
    #[serde(default)]
    pub kept: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TagRule {
    /// Any tag at all.
    pub any: bool,
    /// No tag at all.
    pub untagged: bool,
    /// Tag names, without `#`, as written.
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    /// Every included tag ("All Selected"), or any one.
    pub match_all: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "kind"
)]
pub enum DateRule {
    Any,
    NoDate,
    Today {
        past_due: bool,
    },
    /// Days are `YYYY-MM-DD`.
    On {
        day: String,
    },
    Before {
        day: String,
    },
    After {
        day: String,
    },
    Between {
        from: String,
        to: String,
    },
    /// In the next `count` units (one of [`UNITS`]).
    Next {
        count: u32,
        unit: String,
        past_due: bool,
    },
    /// In the past `count` units.
    Past {
        count: u32,
        unit: String,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ListRule {
    /// List record names (`List/<UUID>`).
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

/// Why rules can't be kept: said to the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulesRefused(pub &'static str);

fn flag(v: &Value) -> bool {
    v.as_str() == Some("") || v.as_bool() == Some(true)
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    match v {
        None => Some(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|x| x.as_str().map(ToString::to_string))
            .collect(),
        Some(_) => None,
    }
}

/// `DD-MM-YYYY` (Apple's) to `YYYY-MM-DD`; either order is read.
fn day_in(v: &Value) -> Option<String> {
    let text = v.as_str()?.trim();
    let parts: Vec<&str> = text.split(['-', '/']).collect();
    let [a, b, c] = parts.as_slice() else {
        return None;
    };
    let (y, m, d) = if a.len() == 4 { (a, b, c) } else { (c, b, a) };
    let date = jiff::civil::Date::new(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?).ok()?;
    Some(date.to_string())
}

/// `YYYY-MM-DD` to Apple's `DD-MM-YYYY`.
fn day_out(day: &str) -> Result<String, RulesRefused> {
    let date: jiff::civil::Date = day
        .trim()
        .parse()
        .map_err(|_| RulesRefused("That date isn't one Reminders can use."))?;
    Ok(format!(
        "{:02}-{:02}-{:04}",
        date.day(),
        date.month(),
        date.year()
    ))
}

fn unit_in(v: Option<&Value>) -> Option<String> {
    let unit = v?.as_str()?.trim().to_ascii_lowercase();
    let unit = unit.strip_suffix('s').unwrap_or(&unit).to_string();
    UNITS.contains(&unit.as_str()).then_some(unit)
}

/// A count Apple writes as text ("3") or, elsewhere, a number.
fn count_in(v: Option<&Value>) -> Option<u32> {
    let v = v?;
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .or_else(|| v.as_str()?.trim().parse().ok())
        .filter(|n| *n > 0)
}

fn tags_in(v: &Value) -> Option<TagRule> {
    let o = v.as_object()?;
    if o.len() == 1 && o.get("any").is_some_and(flag) {
        return Some(TagRule {
            any: true,
            ..TagRule::default()
        });
    }
    if o.len() == 1 && o.get("untagged").is_some_and(flag) {
        return Some(TagRule {
            untagged: true,
            ..TagRule::default()
        });
    }
    let inner = o.get("hashtags")?.as_object()?;
    if o.len() != 1 {
        return None;
    }
    let match_all = match inner.get("operation").and_then(Value::as_str) {
        None | Some("and") => true,
        Some("or") => false,
        Some(_) => return None,
    };
    Some(TagRule {
        include: strings(inner.get("include"))?,
        exclude: strings(inner.get("exclude"))?,
        match_all,
        ..TagRule::default()
    })
}

fn date_in(v: &Value) -> Option<DateRule> {
    let o = v.as_object()?;
    if o.len() != 1 {
        return None;
    }
    let (k, v) = o.iter().next()?;
    Some(match k.as_str() {
        "any" if flag(v) => DateRule::Any,
        "noDate" if flag(v) => DateRule::NoDate,
        "today" => DateRule::Today {
            past_due: v.as_bool()?,
        },
        "onDate" => DateRule::On { day: day_in(v)? },
        "beforeDate" => DateRule::Before { day: day_in(v)? },
        "afterDate" => DateRule::After { day: day_in(v)? },
        "dateRange" => match v.as_array()?.as_slice() {
            [from, to] => DateRule::Between {
                from: day_in(from)?,
                to: day_in(to)?,
            },
            _ => return None,
        },
        "relativeRange" => {
            let r = v.as_object()?;
            let count = count_in(r.get("magnitude"))?;
            let unit = unit_in(r.get("units"))?;
            let past_due = r
                .get("includePastDue")
                .is_some_and(|p| p.as_bool() == Some(true));
            match r.get("direction")?.as_str()? {
                "inNext" => DateRule::Next {
                    count,
                    unit,
                    past_due,
                },
                "inPast" if !past_due => DateRule::Past { count, unit },
                _ => return None,
            }
        }
        _ => return None,
    })
}

fn time_in(v: &Value) -> Option<String> {
    let o = v.as_object()?;
    let (k, v) = o.iter().next()?;
    (o.len() == 1 && flag(v) && TIMES.contains(&k.as_str())).then(|| k.clone())
}

/// A list's id as Apple names it inside a filter (no `List/`, upper case) and back.
fn list_in(id: &str) -> String {
    if id.contains('/') {
        id.to_string()
    } else {
        format!("List/{}", id.to_ascii_uppercase())
    }
}
fn list_out(record: &str) -> String {
    record
        .strip_prefix("List/")
        .unwrap_or(record)
        .to_ascii_uppercase()
}

fn lists_in(v: &Value) -> Option<ListRule> {
    let o = v.as_object()?;
    if o.keys()
        .any(|k| !["include", "exclude", "operation"].contains(&k.as_str()))
    {
        return None;
    }
    let ids = |k: &str| strings(o.get(k)).map(|v| v.iter().map(|s| list_in(s)).collect());
    Some(ListRule {
        include: ids("include")?,
        exclude: ids("exclude")?,
    })
}

impl SmartRules {
    /// The rules in Apple's `FilterData`, as the editor shows them. Never fails: a rule not
    /// read is named in `kept` and written back untouched.
    #[must_use]
    pub fn from_apple(filter: Option<&str>) -> Self {
        let mut out = SmartRules {
            match_all: true,
            ..SmartRules::default()
        };
        let Some(Ok(Value::Object(map))) = filter.map(serde_json::from_str::<Value>) else {
            return out;
        };
        for (key, value) in &map {
            let read = match key.as_str() {
                "operation" => match value.as_str() {
                    Some(word @ ("and" | "or")) => {
                        out.match_all = word == "and";
                        Some(())
                    }
                    _ => None,
                },
                "flagged" => value.as_bool().map(|b| out.flagged = b),
                "priorities" => strings(Some(value))
                    .filter(|p| p.iter().all(|p| PRIORITIES.contains(&p.as_str())))
                    .map(|p| out.priorities = p),
                // Apple keeps the tag rule with nothing chosen in it: it holds nothing back.
                "hashtags" => tags_in(value).map(|t| {
                    let empty =
                        !t.any && !t.untagged && t.include.is_empty() && t.exclude.is_empty();
                    out.tags = (!empty).then_some(t);
                }),
                "date" => date_in(value).map(|d| out.date = Some(d)),
                "time" => time_in(value).map(|t| out.time = Some(t)),
                "lists" => lists_in(value).map(|l| {
                    let empty = l.include.is_empty() && l.exclude.is_empty();
                    out.lists = (!empty).then_some(l);
                }),
                // Not a rule: Apple's own bookkeeping, kept without a word.
                "minimumSupportedVersion" | "version" => continue,
                _ => None,
            };
            if read.is_none() {
                out.kept.push(key.clone());
            }
        }
        out.kept.sort();
        out
    }

    /// Apple's `FilterData` for these rules, laid over `original` (the list's filter as it
    /// was): every key named in `kept`, or not managed here, stays exactly as it was.
    pub fn to_apple(&self, original: Option<&str>) -> Result<String, RulesRefused> {
        let mut map: Map<String, Value> = original
            .and_then(|o| serde_json::from_str::<Value>(o).ok())
            .and_then(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .unwrap_or_default();
        let keep: Vec<String> = self
            .kept
            .iter()
            .filter(|k| map.contains_key(k.as_str()))
            .cloned()
            .collect();
        let kept = |k: &str| keep.iter().any(|x| x == k);
        let mut rules = 0usize;
        for key in MANAGED {
            if !kept(key) {
                map.remove(key);
            }
        }
        rules += map.keys().filter(|k| !k.contains("ersion")).count();
        let mut put = |map: &mut Map<String, Value>, key: &str, value: Value| {
            if !kept(key) {
                map.insert(key.to_string(), value);
                rules += 1;
            }
        };
        if self.flagged {
            put(&mut map, "flagged", json!(true));
        }
        if !self.priorities.is_empty() {
            if self
                .priorities
                .iter()
                .any(|p| !PRIORITIES.contains(&p.as_str()))
            {
                return Err(RulesRefused("That priority isn't one Reminders has."));
            }
            // In Apple's order, each once.
            let ordered: Vec<&str> = PRIORITIES
                .iter()
                .copied()
                .filter(|p| self.priorities.iter().any(|x| x == p))
                .collect();
            put(&mut map, "priorities", json!(ordered));
        }
        if let Some(t) = &self.tags {
            let clean = |names: &[String]| -> Vec<String> {
                let mut out: Vec<String> = Vec::new();
                for n in names {
                    let n = n.trim().trim_start_matches('#').trim();
                    if !n.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(n)) {
                        out.push(n.to_string());
                    }
                }
                out
            };
            let value = if t.any {
                json!({ "any": "" })
            } else if t.untagged {
                json!({ "untagged": "" })
            } else {
                let (include, exclude) = (clean(&t.include), clean(&t.exclude));
                if include.is_empty() && exclude.is_empty() {
                    return Err(RulesRefused("Choose at least one tag."));
                }
                json!({ "hashtags": {
                    "include": include,
                    "exclude": exclude,
                    "operation": if t.match_all { "and" } else { "or" },
                } })
            };
            put(&mut map, "hashtags", value);
        }
        if let Some(d) = &self.date {
            let value = match d {
                DateRule::Any => json!({ "any": "" }),
                DateRule::NoDate => json!({ "noDate": "" }),
                DateRule::Today { past_due } => json!({ "today": past_due }),
                DateRule::On { day } => json!({ "onDate": day_out(day)? }),
                DateRule::Before { day } => json!({ "beforeDate": day_out(day)? }),
                DateRule::After { day } => json!({ "afterDate": day_out(day)? }),
                DateRule::Between { from, to } => {
                    let (a, b) = (day_out(from)?, day_out(to)?);
                    let (fa, fb): (jiff::civil::Date, jiff::civil::Date) = (
                        from.trim()
                            .parse()
                            .map_err(|_| RulesRefused("That date isn't one Reminders can use."))?,
                        to.trim()
                            .parse()
                            .map_err(|_| RulesRefused("That date isn't one Reminders can use."))?,
                    );
                    if fb < fa {
                        return Err(RulesRefused("The range ends before it starts."));
                    }
                    json!({ "dateRange": [a, b] })
                }
                DateRule::Next {
                    count,
                    unit,
                    past_due,
                } => relative("inNext", *count, unit, *past_due)?,
                DateRule::Past { count, unit } => relative("inPast", *count, unit, false)?,
            };
            put(&mut map, "date", value);
        }
        if let Some(t) = &self.time {
            if !TIMES.contains(&t.as_str()) {
                return Err(RulesRefused("That time of day isn't one Reminders has."));
            }
            put(&mut map, "time", json!({ t.as_str(): "" }));
        }
        if let Some(l) = &self.lists {
            if !l.include.is_empty() || !l.exclude.is_empty() {
                let ids = |v: &[String]| -> Vec<String> { v.iter().map(|x| list_out(x)).collect() };
                let mut value = json!({ "include": ids(&l.include), "exclude": ids(&l.exclude) });
                // A reminder is in one list: more than one included means any of them.
                if l.include.len() > 1 {
                    value["operation"] = json!("or");
                }
                put(&mut map, "lists", value);
            }
        }
        if rules == 0 {
            return Err(RulesRefused("Turn on at least one filter."));
        }
        // Apple writes the match on every list it makes now, one rule or several.
        if !kept("operation") {
            map.insert(
                "operation".into(),
                json!(if self.match_all { "and" } else { "or" }),
            );
        }
        Ok(Value::Object(map).to_string())
    }
}

fn relative(
    direction: &str,
    count: u32,
    unit: &str,
    past_due: bool,
) -> Result<Value, RulesRefused> {
    if count == 0 || count > 9999 {
        return Err(RulesRefused("Choose a number from 1 to 9999."));
    }
    if !UNITS.contains(&unit) {
        return Err(RulesRefused("That unit isn't one Reminders has."));
    }
    let mut r = json!({ "direction": direction, "magnitude": count.to_string(), "units": unit });
    if past_due {
        r["includePastDue"] = json!(true);
    }
    Ok(json!({ "relativeRange": r }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(s: &str) -> Value {
        serde_json::from_str(s).unwrap()
    }

    /// The list made in Reminders on an iPhone (14 Nov 2026), read and written back unchanged
    /// in meaning; its empty tag rule, which holds nothing back, is not kept.
    #[test]
    fn a_phone_made_list_round_trips() {
        let phone = r#"{"flagged":true,"time":{"any":""},"lists":{"include":["FED5023E-668F-4670-89CB-2B7765A41F53"],"exclude":[]},"operation":"and","priorities":["high"],"hashtags":{"hashtags":{"exclude":[],"include":[],"operation":"and"}},"date":{"any":""}}"#;
        let rules = SmartRules::from_apple(Some(phone));
        assert!(rules.kept.is_empty(), "{:?}", rules.kept);
        assert!(rules.match_all && rules.flagged);
        assert_eq!(rules.priorities, ["high"]);
        assert_eq!(rules.time.as_deref(), Some("any"));
        assert_eq!(rules.date, Some(DateRule::Any));
        assert_eq!(rules.tags, None);
        assert_eq!(
            rules.lists.as_ref().unwrap().include,
            ["List/FED5023E-668F-4670-89CB-2B7765A41F53"]
        );
        let out = parsed(&rules.to_apple(Some(phone)).unwrap());
        assert_eq!(
            out,
            json!({"flagged":true,"time":{"any":""},"operation":"and","priorities":["high"],"date":{"any":""},
                   "lists":{"include":["FED5023E-668F-4670-89CB-2B7765A41F53"],"exclude":[]}})
        );
    }

    /// Every form Reminders on a Mac writes (remctl's samples), read and written back as it was.
    #[test]
    fn apples_forms_are_written_as_apple_writes_them() {
        for sample in [
            r#"{"operation":"or","hashtags":{"hashtags":{"operation":"or","include":["remctl","codex"],"exclude":[]}}}"#,
            r#"{"operation":"and","hashtags":{"any":""}}"#,
            r#"{"operation":"and","hashtags":{"untagged":""}}"#,
            r#"{"operation":"and","date":{"afterDate":"15-05-2026"}}"#,
            r#"{"operation":"and","date":{"dateRange":["15-05-2026","16-05-2026"]}}"#,
            r#"{"operation":"and","date":{"relativeRange":{"direction":"inNext","magnitude":"1","includePastDue":true,"units":"hour"}}}"#,
            r#"{"operation":"and","date":{"relativeRange":{"direction":"inPast","magnitude":"2","units":"week"}}}"#,
            r#"{"operation":"and","date":{"today":false}}"#,
            r#"{"operation":"and","time":{"afternoon":""}}"#,
            r#"{"operation":"and","time":{"noTime":""}}"#,
            r#"{"operation":"and","lists":{"operation":"or","include":["AB","CD"],"exclude":[]}}"#,
            r#"{"operation":"or","date":{"today":false},"lists":{"include":["46EBCB36-C7CB-4983-937A-A5137895473F"],"exclude":[]}}"#,
            r#"{"operation":"and","priorities":["medium","none"]}"#,
        ] {
            let rules = SmartRules::from_apple(Some(sample));
            assert!(rules.kept.is_empty(), "{sample}: {:?}", rules.kept);
            assert_eq!(
                parsed(&rules.to_apple(None).unwrap()),
                parsed(sample),
                "{sample}"
            );
        }
    }

    /// A place set on the phone is not offered here: editing the rest keeps it exactly.
    #[test]
    fn a_rule_not_offered_here_is_kept_as_it_was() {
        let phone = r#"{"operation":"and","location":{"location":{"title":"Home","latitude":41.9,"radius":100,"longitude":12.5,"proximity":"enter"}},"time":{"sometime":""}}"#;
        let mut rules = SmartRules::from_apple(Some(phone));
        assert_eq!(rules.kept, ["location", "time"]);
        rules.flagged = true;
        rules.match_all = false;
        let out = parsed(&rules.to_apple(Some(phone)).unwrap());
        assert_eq!(out["location"], parsed(phone)["location"]);
        assert_eq!(out["time"], json!({"sometime": ""}));
        assert_eq!(out["flagged"], json!(true));
        assert_eq!(out["operation"], json!("or"));
        // The kept rule alone is still a rule: nothing else need be on.
        rules.flagged = false;
        assert!(rules.to_apple(Some(phone)).is_ok());
    }

    #[test]
    fn rules_made_here_are_apples_shapes() {
        let rules = SmartRules {
            match_all: true,
            tags: Some(TagRule {
                include: vec!["#Work".into(), "work".into(), "Home".into()],
                exclude: vec!["later".into()],
                match_all: false,
                ..TagRule::default()
            }),
            date: Some(DateRule::On {
                day: "2026-12-31".into(),
            }),
            priorities: vec!["low".into(), "high".into()],
            lists: Some(ListRule {
                include: vec!["List/fed5".into()],
                exclude: vec![],
            }),
            ..SmartRules::default()
        };
        assert_eq!(
            parsed(&rules.to_apple(None).unwrap()),
            json!({"operation":"and","priorities":["high","low"],
                   "hashtags":{"hashtags":{"include":["Work","Home"],"exclude":["later"],"operation":"or"}},
                   "date":{"onDate":"31-12-2026"},
                   "lists":{"include":["FED5"],"exclude":[]}})
        );
    }

    /// The editor's words for a rule, as the window sends them.
    #[test]
    fn rules_read_as_the_window_writes_them() {
        let rules: SmartRules = serde_json::from_str(
            r#"{"matchAll":false,"tags":null,"date":{"kind":"next","count":2,"unit":"day","pastDue":true},
                "time":"evening","flagged":true,"priorities":[],"lists":null,"kept":[]}"#,
        )
        .unwrap();
        assert_eq!(
            rules.date,
            Some(DateRule::Next {
                count: 2,
                unit: "day".into(),
                past_due: true
            })
        );
    }

    #[test]
    fn rules_that_hold_nothing_are_refused() {
        assert!(SmartRules::default().to_apple(None).is_err());
        let no_tags = SmartRules {
            tags: Some(TagRule::default()),
            ..SmartRules::default()
        };
        assert!(no_tags.to_apple(None).is_err());
        let backwards = SmartRules {
            date: Some(DateRule::Between {
                from: "2026-12-31".into(),
                to: "2026-12-01".into(),
            }),
            ..SmartRules::default()
        };
        assert!(backwards.to_apple(None).is_err());
    }
}
