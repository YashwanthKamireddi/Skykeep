//! Syncing every app: by hand, and on the timer.

use crate::commands::auth::{again_if_renewed, keep_signed_in};
use crate::commands::contacts::warm_contact_photos;
use crate::state::{Auth, Data, UiResult, SYNCED};
use crate::{alerts, data_access, refresh};
use quince_auth::Client;
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, State};
use tokio::sync::Mutex;

/// How often the library refreshes itself.
///
/// Short enough that a reminder ticked on the phone is here before it is missed, long
/// enough to stay far away from anything Apple would call hammering. Nobody ever has to
/// press refresh; the control exists for impatience, not for correctness.
const AUTO_SYNC: Duration = Duration::from_secs(5 * 60);

/// How often the timer reads the whole calendar as well; its watch catches changes in between.
const CALENDAR_SAFETY_NET: Duration = Duration::from_secs(60 * 60);

/// Refresh every service at once.
///
/// Never fails as a whole: the result says what each service did, so one endpoint being
/// down leaves the rest current instead of taking the refresh with it.
#[tauri::command]
pub(crate) async fn sync_all(
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
    asked: Option<bool>,
) -> UiResult<refresh::Refresh> {
    let client = Arc::clone(&auth.client);
    keep_signed_in(&app, &client).await;
    // The person pressed Sync Now: Advanced Data Protection's approval is asked for with it.
    // A pass the window starts by itself (opening, coming back) asks Apple nothing about it.
    if asked == Some(true) {
        data_access::check(&app, &client, data_access::Ask::Person).await;
    }
    let mut result = refresh::all(&client, &data.0).await;
    again_if_renewed(&app, &client, &data.0, &mut result, asked == Some(true)).await;
    data_access::after_pass(&app, &client).await;
    alerts::changed();
    warm_contact_photos(app.clone());
    // Screens read the library, not the network, so they only need to be told to look again —
    // and were, service by service, as each one landed with something new.
    app.emit(SYNCED, told(&result)).ok();
    Ok(result)
}

/// Refresh only the services named — one app's "update now" — and report on those.
///
/// The event carries the whole library's freshness, not this partial report: every open
/// screen and the account's status read the event as the complete picture, and a report of
/// one service would have made the others look never synced.
#[tauri::command]
pub(crate) async fn sync_some(
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
    services: Vec<String>,
    asked: Option<bool>,
) -> UiResult<refresh::Refresh> {
    let client = Arc::clone(&auth.client);
    keep_signed_in(&app, &client).await;
    if asked == Some(true) {
        data_access::check(&app, &client, data_access::Ask::Person).await;
    }
    let names: Vec<&str> = services.iter().map(String::as_str).collect();
    let mut result = refresh::some(&client, &data.0, &names).await;
    again_if_renewed(&app, &client, &data.0, &mut result, asked == Some(true)).await;
    data_access::after_pass(&app, &client).await;
    alerts::changed();
    if names.contains(&"contacts") {
        warm_contact_photos(app.clone());
    }
    // What changed was told to the screens as each service landed; this brings the freshness.
    let mut status = refresh::status(&data.0).await;
    status.changed = Some(Vec::new());
    app.emit(SYNCED, status).ok();
    Ok(result)
}

/// What the library already knows about its own freshness, with nothing fetched.
#[tauri::command]
pub(crate) async fn sync_status(data: State<'_, Data>) -> UiResult<refresh::Refresh> {
    Ok(refresh::status(&data.0).await)
}

/// Keep the library current on its own.
///
/// A pass that fails changes nothing about the schedule — the next one simply tries again.
pub(crate) fn spawn_auto_sync(app: tauri::AppHandle, client: Arc<Mutex<Client>>) {
    tauri::async_runtime::spawn(async move {
        // When the timer last read the calendar whole: once an hour is the safety net under its
        // watch (and the window moving on with the date), not every five minutes.
        let mut calendar_read: Option<std::time::Instant> = None;
        loop {
            tokio::time::sleep(AUTO_SYNC).await;
            let signed_in = { client.lock().await.session().webservices.is_some() };
            if !signed_in {
                continue;
            }
            keep_signed_in(&app, &client).await;
            let data = app.state::<Data>();
            let calendar = calendar_read.is_none_or(|at| at.elapsed() >= CALENDAR_SAFETY_NET);
            let asked_at = std::time::Instant::now();
            let mut result = refresh::routine(&client, &data.0, calendar).await;
            again_if_renewed(&app, &client, &data.0, &mut result, false).await;
            if calendar {
                calendar_read = calendar_read_after(&result, asked_at, calendar_read);
            }
            data_access::after_pass(&app, &client).await;
            alerts::changed();
            warm_contact_photos(app.clone());
            app.emit(SYNCED, told(&result)).ok();
        }
    });
}

/// When the timer's whole read of the calendar counts as done, after a pass that asked for it
/// at `asked_at`: then, unless the calendar failed, which leaves it due at the next tick. Its
/// watch never reads the calendar for a failure (its first answer only seeds what it compares
/// against), so a read lost to a network not up yet, marked done all the same, left Calendar
/// saying it was offline for the hour until the next safety net while every other app synced.
fn calendar_read_after(
    result: &refresh::Refresh,
    asked_at: std::time::Instant,
    before: Option<std::time::Instant>,
) -> Option<std::time::Instant> {
    let failed = result
        .services
        .iter()
        .any(|r| r.service == "calendar" && r.outcome == refresh::Outcome::Failed);
    if failed {
        before
    } else {
        Some(asked_at)
    }
}

/// A finished pass as the screens are told it at the end: its report and freshness, with
/// nothing more to read again — each service that stored something said so as it landed.
pub(crate) fn told(result: &refresh::Refresh) -> refresh::Refresh {
    refresh::Refresh {
        changed: Some(Vec::new()),
        items: None,
        ..result.clone()
    }
}

#[cfg(test)]
mod tests {

    /// The timer's whole read of the calendar counts as done only when it did not fail: one
    /// lost to a network not up yet is asked again at the next tick, not an hour later.
    #[test]
    fn a_failed_calendar_read_is_due_again_at_the_next_tick() {
        use std::time::{Duration, Instant};
        let pass = |outcome| crate::refresh::Refresh {
            services: vec![crate::refresh::ServiceReport {
                outcome,
                ..quince_sync::pass::unavailable("calendar")
            }],
            as_of: None,
            took_ms: 0,
            changed: None,
            items: None,
            generation: 0,
        };
        let asked = Instant::now();
        let long_ago = asked.checked_sub(Duration::from_secs(2 * 60 * 60));
        let failed = pass(crate::refresh::Outcome::Failed);
        assert_eq!(super::calendar_read_after(&failed, asked, None), None);
        assert_eq!(
            super::calendar_read_after(&failed, asked, long_ago),
            long_ago,
            "still due"
        );
        let read = pass(crate::refresh::Outcome::Ok);
        assert_eq!(super::calendar_read_after(&read, asked, None), Some(asked));
        // Unavailable or waiting on an approval is not a failure to try again for.
        let paused = pass(crate::refresh::Outcome::Paused);
        assert_eq!(
            super::calendar_read_after(&paused, asked, long_ago),
            Some(asked)
        );
    }
}
