//! A tool's arguments, read with errors that say which argument is wrong and what it takes.
//! Clients check arguments against the input schema, but not all of them do, and a model may
//! send anything: every value is checked here again.

use crate::protocol::ToolError;
use crate::times;
use jiff::tz::TimeZone;
use serde_json::Value;

/// The arguments of one call.
pub struct Args<'a>(pub &'a Value);

fn wrong(name: &str, takes: &str) -> ToolError {
    ToolError::new(
        "bad_argument",
        format!("{name} takes {takes}."),
        format!("Call the tool again with {name} set to {takes}."),
    )
}

impl Args<'_> {
    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|v| !v.is_null())
    }

    /// A text that must be there and not blank.
    pub fn text(&self, name: &str) -> Result<String, ToolError> {
        self.opt_text(name)?
            .ok_or_else(|| wrong(name, "some text (it is required)"))
    }

    /// A text that may be left out; blank counts as left out.
    pub fn opt_text(&self, name: &str) -> Result<Option<String>, ToolError> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            Some(_) => Err(wrong(name, "a string")),
        }
    }

    /// A whole number from `min` to `max`, if given.
    pub fn int_in(&self, name: &str, min: i64, max: i64) -> Result<Option<i64>, ToolError> {
        match self.get(name) {
            None => Ok(None),
            Some(v) => v
                .as_i64()
                .filter(|n| (min..=max).contains(n))
                .map(Some)
                .ok_or_else(|| {
                    if max == i64::MAX {
                        wrong(name, &format!("a whole number from {min}"))
                    } else {
                        wrong(name, &format!("a whole number from {min} to {max}"))
                    }
                }),
        }
    }

    /// true or false, if given.
    pub fn flag(&self, name: &str) -> Result<Option<bool>, ToolError> {
        match self.get(name) {
            None => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(wrong(name, "true or false")),
        }
    }

    /// One of `choices`, if given.
    pub fn one_of(
        &self,
        name: &str,
        choices: &[&'static str],
    ) -> Result<Option<&'static str>, ToolError> {
        let Some(given) = self.opt_text(name)? else {
            return Ok(None);
        };
        choices
            .iter()
            .find(|c| **c == given)
            .map(|c| Some(*c))
            .ok_or_else(|| wrong(name, &format!("one of {}", choices.join(", "))))
    }

    /// A moment, if given: a time with its offset, or a plain date, which is that day's start
    /// in `zone` or, for the end of a range (`end`), the start of the day after it.
    pub fn moment(&self, name: &str, zone: &TimeZone, end: bool) -> Result<Option<i64>, ToolError> {
        let Some(given) = self.opt_text(name)? else {
            return Ok(None);
        };
        let at = match times::parse_day(&given) {
            Some(day) if end => day
                .tomorrow()
                .map_err(|e| e.to_string())
                .and_then(|d| times::midnight(d, zone)),
            Some(day) => times::midnight(day, zone),
            None => times::parse_instant(&given, name),
        };
        at.map(Some).map_err(|message| {
            ToolError::new(
                "bad_argument",
                message,
                format!("Call the tool again with {name} as a date like 2026-12-15."),
            )
        })
    }

    /// A list of from `min` to `max` items, each checked by `each`.
    pub fn list<T>(
        &self,
        name: &str,
        min: usize,
        max: usize,
        each: impl Fn(&Value) -> Result<T, ToolError>,
    ) -> Result<Vec<T>, ToolError> {
        let items = self
            .get(name)
            .and_then(Value::as_array)
            .filter(|a| (min..=max).contains(&a.len()))
            .ok_or_else(|| wrong(name, &format!("a list of {min} to {max} items")))?;
        items.iter().map(each).collect()
    }

    /// Only these arguments: a change asked for under a name the tool doesn't have is said,
    /// never dropped while the rest is made.
    pub fn only(&self, names: &[&str]) -> Result<(), ToolError> {
        let unknown = self
            .0
            .as_object()
            .and_then(|map| map.keys().find(|k| !names.contains(&k.as_str())));
        match unknown {
            None => Ok(()),
            Some(name) => Err(ToolError::new(
                "bad_argument",
                format!("There is no argument called {name} here."),
                format!("Call the tool again with only: {}.", names.join(", ")),
            )),
        }
    }

    /// The client's own id for this request, used to make a retry do nothing twice.
    pub fn request_id(&self) -> Result<Option<String>, ToolError> {
        let id = self.opt_text("requestId")?;
        if id.as_ref().is_some_and(|s| s.chars().count() > 200) {
            return Err(wrong("requestId", "at most 200 characters"));
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_argument_is_checked_and_named_when_wrong() {
        let v =
            json!({ "query": "milk", "blank": " ", "limit": 30, "ids": ["a", "b"], "on": "yes" });
        let a = Args(&v);
        assert_eq!(a.text("query").unwrap(), "milk");
        assert_eq!(a.opt_text("blank").unwrap(), None);
        assert!(a.text("missing").unwrap_err().message.contains("missing"));
        let limit = a.int_in("limit", 1, 25).unwrap_err();
        assert!(limit.message.contains("1 to 25"), "{}", limit.message);
        assert!(a.flag("on").is_err());
        let ids = a
            .list("ids", 1, 50, |v| {
                v.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| wrong("ids", "strings"))
            })
            .unwrap();
        assert_eq!(ids, ["a", "b"]);
        assert!(a.list("ids", 3, 5, |_| Ok(())).is_err());
    }
}
