//! Calendars subscribed to by address.

use crate::state::{state_dir, Data, UiResult, SYNCED};
use crate::{guard, refresh};
use quince_core::calendar::Event;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{Emitter, Manager, State};
use tokio::sync::Mutex;

/* ---- calendars subscribed to by address ----------------------------------------------- */

use quince_icloud::calendar_feeds::{self as feeds, Subscription};

/// Calendars subscribed to by address, each with its file as last read. Kept in
/// `subscriptions.json` beside the library, each file in `subscriptions/<id>.ics`.
pub(crate) struct Feeds {
    pub(crate) subs: Mutex<Vec<(Subscription, Option<feeds::Feed>)>>,
}

/// Apple's calendar colours, for a subscription whose file names none (icloud.com's order).
const FEED_COLOURS: [&str; 7] = [
    "#ff9500", "#34aadc", "#65db39", "#cc73e1", "#ffcc00", "#a2845e", "#ff2d55",
];

fn feeds_dir(app: &tauri::AppHandle) -> PathBuf {
    state_dir(app).join("subscriptions")
}

/// The file a subscription's copy is kept in: `<id>.ics` in `dir`, for an id of the form this
/// app gives (12 lowercase hex characters) and no other. An id that came from the window could
/// be absolute or hold `../`, and joined as it is would name a file anywhere on the computer.
fn feed_file(dir: &std::path::Path, id: &str) -> Option<PathBuf> {
    let ours = id.len() == 12 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    ours.then(|| dir.join(format!("{id}.ics")))
}

fn save_subscriptions(
    app: &tauri::AppHandle,
    subs: &[(Subscription, Option<feeds::Feed>)],
) -> UiResult<()> {
    let list: Vec<&Subscription> = subs.iter().map(|(s, _)| s).collect();
    let text = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    let path = state_dir(app).join("subscriptions.json");
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// The `https://` form of a plain `http://` feed address, to be tried first; `None` for one
/// already secure.
fn secure_feed_url(url: &str) -> Option<String> {
    let mut u = reqwest::Url::parse(url).ok()?;
    if u.scheme() != "http" {
        return None;
    }
    // A port written for http is http's; the secure one is the scheme's own.
    if u.port().is_some() {
        u.set_port(None).ok()?;
    }
    u.set_scheme("https").ok()?;
    Some(u.to_string())
}

/// Fetch one subscription's file with the client that reaches its host and nothing else.
async fn fetch_subscription(url: &str) -> UiResult<(String, feeds::Feed)> {
    let host = feeds::host_of(url).ok_or("That address has no server in it.")?;
    let http = quince_auth::listed_only(&[host])
        .user_agent(concat!("Skykeep/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let text = feeds::fetch(&http, url).await.map_err(|e| e.to_string())?;
    let here = jiff::tz::TimeZone::system();
    // A file its reader did not expect (anyone's, from anywhere) is this subscription's
    // problem, said beside it, never the end of the refresher every subscription shares.
    let read = guard::now("reading a subscribed calendar", || {
        feeds::parse(&text, &here)
    });
    let feed = read
        .ok_or("Skykeep couldn’t read this calendar’s file. It tries again at the next refresh.")?
        .map_err(|e| e.to_string())?;
    Ok((text, feed))
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// The subscriptions kept in the data folder, read into memory: at launch, and again whenever
/// the files there change hands (an account signing in claims its own and sets another's
/// aside; Remove copy deletes them), so the list shown and fetched is always the account's.
pub(crate) async fn load_subscriptions(app: &tauri::AppHandle) {
    let here = jiff::tz::TimeZone::system();
    let kept: Vec<Subscription> =
        std::fs::read_to_string(state_dir(app).join("subscriptions.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
    {
        let state = app.state::<Feeds>();
        let mut subs = state.subs.lock().await;
        *subs = kept
            .into_iter()
            .map(|s| {
                let feed = feed_file(&feeds_dir(app), &s.id)
                    .and_then(|f| std::fs::read_to_string(f).ok())
                    .and_then(|t| {
                        // Read at every launch: a copy that panics its reader is left unread
                        // (fetched again when due), never the whole list gone for good.
                        guard::now("reading a kept subscribed calendar", || {
                            feeds::parse(&t, &here).ok()
                        })
                        .flatten()
                    });
                (s, feed)
            })
            .collect();
    }
    // The subscribed calendars are the calendar's alone to read again.
    app.emit(
        SYNCED,
        refresh::status_changed(&app.state::<Data>().0, &["calendar"]).await,
    )
    .ok();
}

/// Read the subscriptions kept on disk, then fetch each when it is due — never before the
/// person has subscribed to something, so a new install reaches no host but Apple's.
pub(crate) fn spawn_subscriptions(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        load_subscriptions(&app).await;
        loop {
            let due: Vec<Subscription> = app
                .state::<Feeds>()
                .subs
                .lock()
                .await
                .iter()
                .filter(|(s, _)| s.due(now_unix()))
                .map(|(s, _)| s.clone())
                .collect();
            for s in due {
                let refreshed = refresh_subscription(&app, &s.id);
                let _ = guard::turn("refreshing a subscribed calendar", refreshed).await;
            }
            tokio::time::sleep(Duration::from_secs(5 * 60)).await;
        }
    });
}

/// Fetch one subscription again, keeping the copy it had when the fetch does not land.
async fn refresh_subscription(app: &tauri::AppHandle, id: &str) -> UiResult<Subscription> {
    let state = app.state::<Feeds>();
    let url = {
        let subs = state.subs.lock().await;
        subs.iter()
            .find(|(s, _)| s.id == id)
            .map(|(s, _)| s.url.clone())
            .ok_or("That subscription is no longer here.")?
    };
    let fetched = fetch_subscription(&url).await;
    let mut subs = state.subs.lock().await;
    let Some(entry) = subs.iter_mut().find(|(s, _)| s.id == id) else {
        return Err("That subscription is no longer here.".into());
    };
    let outcome = match fetched {
        Ok((text, feed)) => {
            // Named by the id kept here, which is the app's own form, never the one asked with.
            if let Some(file) = feed_file(&feeds_dir(app), &entry.0.id) {
                std::fs::create_dir_all(feeds_dir(app)).ok();
                std::fs::write(file, text).ok();
            }
            entry.0.fetched_at = Some(now_unix());
            entry.0.problem = None;
            entry.1 = Some(feed);
            Ok(entry.0.clone())
        }
        Err(e) => {
            // Tried, so not tried again until the interval comes round; the old copy stays.
            entry.0.fetched_at = Some(now_unix());
            entry.0.problem = Some(e.clone());
            Err(e)
        }
    };
    save_subscriptions(app, &subs)?;
    drop(subs);
    app.emit(
        SYNCED,
        refresh::status_changed(&app.state::<Data>().0, &["calendar"]).await,
    )
    .ok();
    outcome
}

/// The subscriptions, as the Calendar sidebar lists them.
#[tauri::command]
pub(crate) async fn calendar_subscriptions(feeds: State<'_, Feeds>) -> UiResult<Vec<Subscription>> {
    Ok(feeds
        .subs
        .lock()
        .await
        .iter()
        .map(|(s, _)| s.clone())
        .collect())
}

/// New Calendar Subscription: the address fetched once, here and now, so a wrong one is said
/// at once; its name and colour from the file when it gives them.
#[tauri::command]
pub(crate) async fn calendar_subscribe(
    url: String,
    app: tauri::AppHandle,
    feeds_state: State<'_, Feeds>,
) -> UiResult<Subscription> {
    let url = feeds::normalise_url(&url).map_err(|e| e.to_string())?;
    // A public calendar is out on the internet; an address on this computer or the local
    // network is refused here, said plainly (the client refuses it besides, and a name that
    // leads there: quince_auth::listed_only).
    if let Ok(ip) = url
        .host_str()
        .unwrap_or_default()
        .trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
    {
        if !quince_auth::is_public_ip(ip) {
            return Err(
                "That address is on this computer or your local network, not a public calendar."
                    .into(),
            );
        }
    }
    let url = url.to_string();
    // Over https where the server offers it: a plain http feed can be changed on its way by
    // anyone on the network, events and their links with it.
    let secure = secure_feed_url(&url);
    if feeds_state
        .subs
        .lock()
        .await
        .iter()
        .any(|(s, _)| s.url == url || secure.as_ref() == Some(&s.url))
    {
        return Err("You’re already subscribed to that calendar.".into());
    }
    let secured = match &secure {
        Some(s) => fetch_subscription(s).await.ok().map(|got| (s.clone(), got)),
        None => None,
    };
    let (url, (text, feed)) = match secured {
        Some(got) => got,
        None => {
            let got = fetch_subscription(&url).await?;
            (url, got)
        }
    };
    let mut subs = feeds_state.subs.lock().await;
    let taken: Vec<String> = subs.iter().map(|(s, _)| s.colour.clone()).collect();
    let colour = feed.colour.clone().unwrap_or_else(|| {
        FEED_COLOURS
            .iter()
            .find(|c| !taken.iter().any(|t| t == *c))
            .unwrap_or(&FEED_COLOURS[subs.len() % FEED_COLOURS.len()])
            .to_string()
    });
    let sub = Subscription {
        id: uuid::Uuid::new_v4().simple().to_string()[..12].to_string(),
        title: feed
            .name
            .clone()
            .or_else(|| feeds::host_of(&url))
            .unwrap_or_else(|| "Subscription".into()),
        url,
        colour,
        // As often as the publisher asks, at least hourly; daily when it does not say.
        refresh_minutes: feed.refresh_minutes.map_or(24 * 60, |m| m.max(60)),
        fetched_at: Some(now_unix()),
        problem: None,
    };
    std::fs::create_dir_all(feeds_dir(&app)).map_err(|e| e.to_string())?;
    std::fs::write(feeds_dir(&app).join(format!("{}.ics", sub.id)), text)
        .map_err(|e| e.to_string())?;
    subs.push((sub.clone(), Some(feed)));
    save_subscriptions(&app, &subs)?;
    Ok(sub)
}

/// Rename, recolour or change how often a subscription is fetched.
#[tauri::command]
pub(crate) async fn calendar_subscription_update(
    id: String,
    title: Option<String>,
    colour: Option<String>,
    refresh_minutes: Option<u32>,
    app: tauri::AppHandle,
    feeds_state: State<'_, Feeds>,
) -> UiResult<()> {
    let mut subs = feeds_state.subs.lock().await;
    let (s, _) = subs
        .iter_mut()
        .find(|(s, _)| s.id == id)
        .ok_or("That subscription is no longer here.")?;
    if let Some(t) = title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
    {
        s.title = t;
    }
    if let Some(c) = colour.filter(|c| c.len() == 7 && c.starts_with('#')) {
        s.colour = c.to_ascii_lowercase();
    }
    if let Some(m) = refresh_minutes {
        s.refresh_minutes = m;
    }
    save_subscriptions(&app, &subs)
}

/// Unsubscribe: the calendar and its copy leave this computer; nothing was ever the account's.
#[tauri::command]
pub(crate) async fn calendar_unsubscribe(
    id: String,
    app: tauri::AppHandle,
    feeds_state: State<'_, Feeds>,
) -> UiResult<()> {
    let mut subs = feeds_state.subs.lock().await;
    forget_subscription(&mut subs, &feeds_dir(&app), &id)?;
    save_subscriptions(&app, &subs)
}

/// One subscription taken out of `subs` and its copy deleted from `dir`. Found first, and its
/// file named by the id kept here rather than the one asked with: an id that names no
/// subscription deletes nothing.
fn forget_subscription(
    subs: &mut Vec<(Subscription, Option<feeds::Feed>)>,
    dir: &std::path::Path,
    id: &str,
) -> UiResult<()> {
    let at = subs
        .iter()
        .position(|(s, _)| s.id == id)
        .ok_or("That subscription is no longer here.")?;
    let (sub, _) = subs.remove(at);
    if let Some(file) = feed_file(dir, &sub.id) {
        std::fs::remove_file(file).ok();
    }
    Ok(())
}

/// Fetch a subscription now, as Refresh Calendars does.
#[tauri::command]
pub(crate) async fn calendar_subscription_refresh(
    id: String,
    app: tauri::AppHandle,
) -> UiResult<Subscription> {
    refresh_subscription(&app, &id).await
}

/// Every subscription's events in `[from, to)`.
pub(crate) async fn subscribed_events(feeds_state: &Feeds, from: i64, to: i64) -> Vec<Event> {
    feeds_state
        .subs
        .lock()
        .await
        .iter()
        .filter_map(|(s, f)| {
            f.as_ref()
                .map(|f| feeds::events(f, &s.calendar_guid(), from, to))
        })
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    /// A plain http feed is tried over https first; a secure one is left as it is.
    #[test]
    fn a_plain_feed_is_tried_secure_first() {
        use super::secure_feed_url;
        assert_eq!(
            secure_feed_url("http://calendar.example.org/team.ics?k=1").as_deref(),
            Some("https://calendar.example.org/team.ics?k=1")
        );
        assert_eq!(
            secure_feed_url("http://calendar.example.org:8080/a.ics").as_deref(),
            Some("https://calendar.example.org/a.ics")
        );
        assert_eq!(secure_feed_url("https://calendar.example.org/a.ics"), None);
    }

    /// Unsubscribing deletes only the subscription's own copy: an id from the window that is
    /// absolute, climbs out with `../` or names no subscription deletes nothing.
    #[test]
    fn unsubscribing_deletes_only_its_own_copy() {
        use super::feed_file;
        use super::forget_subscription;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("subscriptions");
        std::fs::create_dir_all(&dir).unwrap();
        let outside = root.path().join("keep.ics");
        std::fs::write(&outside, "x").unwrap();
        let sub = |id: &str| quince_icloud::calendar_feeds::Subscription {
            id: id.into(),
            url: "https://example.com/a.ics".into(),
            title: "A".into(),
            colour: "#ff9500".into(),
            refresh_minutes: 60,
            fetched_at: None,
            problem: None,
        };
        let id = "0123456789ab";
        std::fs::write(dir.join(format!("{id}.ics")), "x").unwrap();
        let mut subs = vec![(sub(id), None)];
        for hostile in ["../keep", "/tmp/keep", outside.to_str().unwrap(), ""] {
            assert!(forget_subscription(&mut subs, &dir, hostile).is_err());
            assert_eq!(subs.len(), 1);
        }
        assert!(outside.exists());
        forget_subscription(&mut subs, &dir, id).unwrap();
        assert!(subs.is_empty());
        assert!(!dir.join(format!("{id}.ics")).exists());
        assert!(outside.exists());
        // Only the app's own form names a file at all, even one kept in the list.
        assert_eq!(feed_file(&dir, id), Some(dir.join(format!("{id}.ics"))));
        for bad in [
            "../keep12345",
            "/etc/passwd",
            "0123456789AB",
            "0123456789a",
            "..",
            "",
        ] {
            assert_eq!(feed_file(&dir, bad), None, "{bad:?}");
        }
        let mut stored = vec![(sub("../keep"), None)];
        forget_subscription(&mut stored, &dir, "../keep").unwrap();
        assert!(outside.exists());
    }
}
