//! Birthdays and public holidays in the phone's Calendar, worked out by the desktop's own code
//! (`quince_icloud::occasions`): neither is an iCloud calendar.

use crate::{failed, runtime, Account, EngineError};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use quince_icloud::occasions;
use std::path::Path;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// Someone in the phone's Contacts with a birthday.
#[derive(uniffi::Record)]
pub struct Born {
    pub id: String,
    pub name: String,
    /// As the phone keeps it: `YYYY-MM-DD`, or `--MM-DD` without a year.
    pub birthday: String,
}

/// A day something falls on: a birthday (the person's id and name) or a holiday.
#[derive(uniffi::Record)]
pub struct Occasion {
    pub id: String,
    pub name: String,
    /// `YYYY-MM-DD`.
    pub day: String,
}

/// How long a copy of the holiday feed is used before Apple is asked again, as on the desktop.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// After Apple was asked and gave none, how long until it is asked again: paging through months
/// offline, or in a region with no feed, doesn't wait on the network at each.
const ASK_AGAIN: Duration = Duration::from_secs(10 * 60);
/// The longest a month waits for the feed: it is drawn without holidays rather than held up.
const MOST_WAIT: Duration = Duration::from_secs(10);

/// The holidays of one region and language, as last read.
struct Feed {
    name: String,
    holidays: Vec<occasions::Holiday>,
    asked: Option<Instant>,
}

static FEED: Mutex<Option<Feed>> = Mutex::const_new(None);

fn date(day: &str) -> Result<Date, EngineError> {
    day.parse().map_err(failed)
}

/// The feed for `region` in `lang`, from the copy in `dir`; from Apple when that is missing or a
/// week old. Out of reach, the copy there is, or none.
async fn read_feed(slot: &mut Option<Feed>, dir: &Path, region: &str, lang: &str) {
    let name = format!("{region}_{lang}");
    let path = dir.join(format!("holidays-{name}.ics"));
    if slot.as_ref().is_none_or(|f| f.name != name) {
        let holidays = std::fs::read_to_string(&path)
            .map(|text| occasions::parse_feed(&text).1)
            .unwrap_or_default();
        *slot = Some(Feed {
            name,
            holidays,
            asked: None,
        });
    }
    let Some(feed) = slot.as_mut() else { return };
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < KEPT));
    if fresh || feed.asked.is_some_and(|at| at.elapsed() < ASK_AGAIN) {
        return;
    }
    feed.asked = Some(Instant::now());
    // Its own client, as on the desktop: the feed is public, so the session never goes with it.
    let Ok(http) = quince_auth::apple_only().timeout(MOST_WAIT).build() else {
        return;
    };
    if let Ok(text) = occasions::fetch_feed(&http, region, lang).await {
        std::fs::write(&path, &text).ok();
        feed.holidays = occasions::parse_feed(&text).1;
    }
}

#[uniffi::export]
impl Account {
    /// The birthdays of `people` from day `from` to `to` (`YYYY-MM-DD`, both included).
    pub fn birthdays_between(
        &self,
        people: Vec<Born>,
        from: String,
        to: String,
    ) -> Result<Vec<Occasion>, EngineError> {
        let (from, to) = (date(&from)?, date(&to)?);
        Ok(people
            .iter()
            .flat_map(|p| {
                let raw = occasions::birthday_from_phone(&p.birthday);
                occasions::birthday_days(&raw, from, to)
                    .into_iter()
                    .map(|day| Occasion {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        day: day.to_string(),
                    })
            })
            .collect())
    }

    /// The public holidays from day `from` to `to` (`YYYY-MM-DD`, both included), from Apple's
    /// feed for `locale` (`en_IN`: India's, in English). Empty for a region with no feed.
    pub fn holidays_between(
        &self,
        locale: String,
        from: String,
        to: String,
    ) -> Result<Vec<Occasion>, EngineError> {
        let zone = TimeZone::system();
        let start = |day: Date| {
            day.to_zoned(zone.clone())
                .map(|z| z.timestamp().as_second())
                .map_err(failed)
        };
        let first = start(date(&from)?)?;
        let after = start(date(&to)?.tomorrow().map_err(failed)?)?;
        let Some((region, lang)) = occasions::feed_for(&locale) else {
            return Ok(Vec::new());
        };
        let found = runtime().block_on(async {
            let mut slot = FEED.lock().await;
            read_feed(&mut slot, &self.dir, &region, &lang).await;
            slot.as_ref()
                .map(|f| occasions::holidays(&f.holidays, first, after))
                .unwrap_or_default()
        });
        Ok(found
            .into_iter()
            .filter_map(|e| {
                let day = jiff::Timestamp::from_second(e.starts_at)
                    .ok()?
                    .to_zoned(zone.clone())
                    .date()
                    .to_string();
                Some(Occasion {
                    id: e.guid,
                    name: e.title,
                    day,
                })
            })
            .collect())
    }
}
