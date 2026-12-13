//! Times as connections see them: ISO 8601 with the offset always written, never a bare local
//! time, which a program in another zone (or a model) reads hours out. Days without a time
//! (an all-day event, a reminder due on a day) are plain dates.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;

/// `at` (unix seconds) on this computer's clock, with its offset: `2026-12-12T09:00:00+05:30`.
#[must_use]
pub fn instant(at: i64) -> String {
    instant_in(at, &TimeZone::system())
}

/// [`instant`] in `zone`.
#[must_use]
pub fn instant_in(at: i64, zone: &TimeZone) -> String {
    Timestamp::from_second(at).map_or_else(
        |_| at.to_string(),
        |t| {
            t.to_zoned(zone.clone())
                .strftime("%Y-%m-%dT%H:%M:%S%:z")
                .to_string()
        },
    )
}

/// The day `at` falls on in `zone`, as `2026-12-12`.
#[must_use]
pub fn day_in(at: i64, zone: &TimeZone) -> String {
    Timestamp::from_second(at).map_or_else(
        |_| at.to_string(),
        |t| t.to_zoned(zone.clone()).date().to_string(),
    )
}

/// An instant a connection gave: RFC 3339 with an offset (`…+05:30`, `…Z`), or with a zone
/// named (`…[Europe/Berlin]`). A time with neither is refused: whose 9 AM it means can't be
/// known.
pub fn parse_instant(s: &str, field: &str) -> Result<i64, String> {
    let s = s.trim();
    if let Ok(t) = s.parse::<Timestamp>() {
        return Ok(t.as_second());
    }
    if let Ok(z) = s.parse::<jiff::Zoned>() {
        return Ok(z.timestamp().as_second());
    }
    Err(format!(
        "{field} \"{s}\" needs a date and time with an offset, like 2026-12-15T09:00:00+05:30 \
         or 2026-12-15T03:30:00Z, or a plain date like 2026-12-15 for a whole day."
    ))
}

/// A plain date (`2026-12-15`), if that is what `s` is: a date alone. jiff, as Temporal does,
/// reads a date out of a whole date and time too, offset and all, which made a reminder due
/// at 9:00 (`2026-12-15T09:00:00+05:30`) one due all day.
#[must_use]
pub fn parse_day(s: &str) -> Option<Date> {
    let s = s.trim();
    if !s.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return None;
    }
    s.parse::<Date>().ok()
}

/// Midnight starting `day` in `zone`, as unix seconds.
pub fn midnight(day: Date, zone: &TimeZone) -> Result<i64, String> {
    day.to_zoned(zone.clone())
        .map(|z| z.timestamp().as_second())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instants_carry_their_offset_and_bare_times_are_refused() {
        let kolkata = TimeZone::get("Asia/Kolkata").unwrap();
        assert_eq!(instant_in(0, &kolkata), "1970-01-01T05:30:00+05:30");
        assert_eq!(instant_in(0, &TimeZone::UTC), "1970-01-01T00:00:00+00:00");
        assert_eq!(day_in(0, &kolkata), "1970-01-01");
        assert_eq!(parse_instant("1970-01-01T05:30:00+05:30", "start"), Ok(0));
        assert_eq!(parse_instant("1970-01-01T00:00:00Z", "start"), Ok(0));
        assert_eq!(
            parse_instant("1970-01-01T01:00:00[Europe/Berlin]", "start"),
            Ok(0)
        );
        let bare = parse_instant("2026-12-15T09:00:00", "start").unwrap_err();
        assert!(bare.contains("offset"), "{bare}");
        assert_eq!(
            parse_day("2026-12-15"),
            Some(jiff::civil::date(2026, 12, 15))
        );
        assert_eq!(parse_day("2026-12-15T09:00:00Z"), None);
        assert_eq!(
            parse_day("2026-12-15T09:00:00+05:30"),
            None,
            "a time is not a day"
        );
        assert_eq!(parse_day("2026-12-15T09:00:00"), None);
        assert_eq!(
            midnight(jiff::civil::date(1970, 1, 2), &TimeZone::UTC),
            Ok(86_400)
        );
    }
}
