//! Settings' switches, the language, and what Skykeep can reach.

use crate::commands::auth::refreshed_some;
use crate::commands::calendar_feeds::Feeds;
use crate::commands::contacts::warm_contact_photos;
#[cfg(target_os = "linux")]
use crate::phone;
#[cfg(target_os = "linux")]
use crate::phone_icons;
use crate::state::{Auth, Data, UiResult, SYNCED};
use crate::tray::refresh_tray;
use crate::{alerts, dav, outbox, photos, push, refresh, updates, words};
use quince_icloud::calendar_feeds as feeds;
use serde::Serialize;
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

/// Settings' switches, as the backend obeys them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    reminder_alerts: bool,
    event_alerts: bool,
}

#[tauri::command]
pub(crate) async fn settings_get(data: State<'_, Data>) -> UiResult<Settings> {
    // Beside a sync pass, as every pure read is (see `auth_status`).
    data.0
        .read(|library| {
            Ok(Settings {
                reminder_alerts: alerts::allowed(library, alerts::REMINDER_ALERTS),
                event_alerts: alerts::allowed(library, alerts::EVENT_ALERTS),
            })
        })
        .await
        .map_err(|e| e.to_string())
}

/// Turn a kind of alert on or off. Only the switches Settings shows can be set.
#[tauri::command]
pub(crate) async fn settings_set(key: String, on: bool, data: State<'_, Data>) -> UiResult<()> {
    let state = match key.as_str() {
        "reminderAlerts" => alerts::REMINDER_ALERTS,
        "eventAlerts" => alerts::EVENT_ALERTS,
        _ => return Err(format!("There is no setting called {key}.")),
    };
    let mut library = data.0.lock().await;
    library
        .set_state(state, if on { "on" } else { "off" })
        .map_err(|e| e.to_string())
}

/// Apps Using iCloud, as Settings shows it: whether each app syncs, by its service.
#[tauri::command]
pub(crate) async fn sync_apps(
    data: State<'_, Data>,
) -> UiResult<std::collections::BTreeMap<&'static str, bool>> {
    data.0
        .read(|library| {
            Ok(quince_sync::switch::APPS
                .iter()
                .map(|service| (*service, quince_sync::switch::on(library, service)))
                .collect())
        })
        .await
        .map_err(|e| e.to_string())
}

/// Turn an app's sync on or off (quince_sync::switch). Every window hears at once, so its tile
/// and its own window say it. Turned on, it syncs straight away: its pass, what waited to be
/// sent, its watches, and for Photos what waited to go up and the pictures kept ahead.
#[tauri::command]
pub(crate) async fn sync_app_set(
    service: String,
    on: bool,
    app: tauri::AppHandle,
    auth: State<'_, Auth>,
    data: State<'_, Data>,
) -> UiResult<()> {
    let Some(service) = quince_sync::switch::APPS
        .into_iter()
        .find(|s| *s == service)
    else {
        return Err(format!("There is no app called {service}."));
    };
    quince_sync::switch::set(&mut *data.0.lock().await, service, on).map_err(|e| e.to_string())?;
    app.emit(SYNCED, refresh::status_changed(&data.0, &[]).await)
        .ok();
    if !on {
        // A Free Up run underway stops after the batch being checked: nothing more of a
        // switched-off app leaves iCloud.
        if service == "photos" || service == "drive" {
            quince_backup::free_up::stop();
        }
        return Ok(());
    }
    outbox::kick();
    push::wake();
    if service == "drive" {
        quince_vfs::retry_now();
    }
    if service == "photos" {
        photos::work(app.clone());
        photos::keep_ahead(app.clone());
        photos::prepare(app.clone());
    }
    let client = Arc::clone(&auth.client);
    tauri::async_runtime::spawn(async move {
        let data = app.state::<Data>();
        refreshed_some(&app, &client, &data.0, &[service]).await;
        alerts::changed();
        if service == "contacts" {
            warm_contact_photos(app.clone());
        }
        let mut status = refresh::status(&data.0).await;
        status.changed = Some(Vec::new());
        app.emit(SYNCED, status).ok();
    });
    Ok(())
}

/// What Skykeep can reach, for Settings: Apple's domains as the network lock holds them
/// (`quince_auth::reachable_domains`, the list the resolver checks — Apple's regional ones too
/// only for an account kept there), the host of each calendar
/// subscribed to, which only its own client can reach, and GitHub's release servers, which
/// only the updater's client can reach (`quince_auth::releases::RELEASE_HOSTS`) — listed only
/// for a copy that updates itself, since no other ever contacts them. And while the iPhone is
/// on, the App Store's lookup and Apple's image servers, for its apps' icons (phone_icons.rs).
#[derive(serde::Serialize)]
pub(crate) struct Reach {
    accounts: Vec<String>,
    apple: Vec<&'static str>,
    subscribed: Vec<String>,
    updates: Vec<&'static str>,
    iphone: Vec<&'static str>,
}

/// The hosts reached for the iPhone's apps' icons, while the iPhone is on.
fn iphone_reach() -> Vec<&'static str> {
    #[cfg(target_os = "linux")]
    if phone::phone_view().enabled {
        return phone_icons::HOSTS.to_vec();
    }
    Vec::new()
}

#[tauri::command]
pub(crate) async fn network_reach(
    app: tauri::AppHandle,
    data: State<'_, Data>,
    feeds: State<'_, Feeds>,
) -> UiResult<Reach> {
    let mut subscribed: Vec<String> = feeds
        .subs
        .lock()
        .await
        .iter()
        .filter_map(|(s, _)| feeds::host_of(&s.url))
        .collect();
    subscribed.sort();
    subscribed.dedup();
    let accounts = data
        .0
        .read(|l| Ok(dav::hosts_of(l)))
        .await
        .map_err(|e| e.to_string())?;
    Ok(Reach {
        accounts,
        apple: quince_auth::reachable_domains(),
        subscribed,
        updates: if matches!(
            updates::this_install(&app),
            updates::Install::Here | updates::Install::Download
        ) {
            quince_auth::releases::RELEASE_HOSTS.to_vec()
        } else {
            Vec::new()
        },
        iphone: iphone_reach(),
    })
}

/// The language the window speaks now (src/lib/i18n.ts), said at its start and whenever it
/// changes: kept, for the alerts and the tray to speak it too, even with no window open.
#[tauri::command]
pub(crate) async fn language_set(
    lang: String,
    app: tauri::AppHandle,
    data: State<'_, Data>,
) -> UiResult<()> {
    let Some(chosen) = words::Lang::of(&lang) else {
        return Err(format!("Skykeep doesn't speak {lang}."));
    };
    let before = words::now();
    data.0
        .lock()
        .await
        .set_state(words::LANGUAGE, &lang)
        .map_err(|e| e.to_string())?;
    words::set(chosen);
    if before != chosen {
        refresh_tray(&app).await;
    }
    Ok(())
}
