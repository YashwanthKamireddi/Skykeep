//! Changing and deleting what is already there, and searching across services: each way one
//! could lose something, reach other people, or cross a level.

use super::*;
use crate::words::{Fact, Field};
use quince_core::calendar::{Calendar, Event};
use quince_core::reminders::Reminder;

const DAY: i64 = 86_400;

fn event(guid: &str, title: &str, day: i64) -> Event {
    Event {
        guid: guid.into(),
        calendar_guid: "C1".into(),
        title: title.into(),
        starts_at: NOW + day * DAY,
        ends_at: NOW + day * DAY + 3_600,
        timezone: Some("Asia/Kolkata".into()),
        etag: Some("v1".into()),
        ..Default::default()
    }
}

/// [`library`] with, besides: a daily repeating reminder, one with a subtask, a dentist event,
/// three days of a standup, a lunch with guests, one not known to have any, and a match in a
/// calendar that can only be read. Every place the person's alone.
async fn busy(access: &[(&str, Level)]) -> (Arc<Broker<TestHost>>, Arc<Session>) {
    let (broker, key) = broker_with(access, ANSWERED).await;
    sharing(&broker, ALONE, &[]).await;
    {
        let mut l = broker.host().library().lock().await;
        let reminder = |guid: &str, title: &str| Reminder {
            guid: guid.into(),
            list_guid: "L1".into(),
            title: title.into(),
            ..Default::default()
        };
        l.put_reminders(&[
            Reminder {
                due_at: Some(NOW + DAY),
                recur_frequency: Some(0),
                recur_interval: Some(1),
                ..reminder("DAILY", "Water plants")
            },
            reminder("PARTY", "Plan party"),
            Reminder {
                parent_guid: Some("PARTY".into()),
                ..reminder("CAKE", "Order cake")
            },
        ])
        .unwrap();
        let mut calendars = l.calendars().unwrap();
        calendars.push(Calendar {
            guid: "FEED".into(),
            title: "Football".into(),
            enabled: true,
            writable: false,
            ..Default::default()
        });
        l.put_calendars(&calendars).unwrap();
        l.put_events(&[
            event("DENTIST", "Dentist", 1),
            event("S__1", "Standup", 1),
            event("S__2", "Standup", 2),
            event("S__3", "Standup", 3),
            event("LUNCH", "Lunch with Asha", 2),
            event("G__1", "Book club", 1),
            event("G__2", "Book club", 8),
            event("NEW", "Not read yet", 4),
            Event {
                calendar_guid: "FEED".into(),
                ..event("MATCH", "Cup final", 5)
            },
        ])
        .unwrap();
        let said = |guid: &str, has: bool| (guid.to_string(), has);
        l.set_event_guests(&[
            said("DENTIST", false),
            said("S__1", false),
            said("S__2", false),
            said("S__3", false),
            said("LUNCH", true),
            said("G__1", false),
            said("G__2", true),
            said("MATCH", false),
        ])
        .unwrap();
    }
    let s = session(&broker, &key).await;
    (broker, s)
}

async fn trusting(broker: &Arc<Broker<TestHost>>) {
    let options = Options {
        ask_changes: Some(false),
        ask_after_others: Some(false),
        ..Options::default()
    };
    set_options(broker, options).await;
}

async fn sent(broker: &Arc<Broker<TestHost>>, service: &str) {
    let mut l = broker.host().library().lock().await;
    let p = l.outbox_take(service).unwrap().unwrap();
    l.outbox_done(p.id).unwrap();
}

/// Read and Add changes and deletes nothing, in either service.
#[tokio::test]
async fn a_level_below_full_changes_and_deletes_nothing() {
    let (broker, s) = busy(&[("reminders", Level::Add), ("calendar", Level::Add)]).await;
    trusting(&broker).await;
    for (tool, args) in [
        (
            "reminders_update",
            json!({ "reminders": [{ "id": "R1", "title": "Oat milk" }] }),
        ),
        ("reminders_delete", json!({ "ids": ["R1"] })),
        (
            "calendar_update_event",
            json!({ "id": "DENTIST", "title": "Doctor" }),
        ),
        ("calendar_delete_event", json!({ "id": "DENTIST" })),
    ] {
        let err = call(&broker, &s, tool, args).await.unwrap_err();
        assert_eq!(err.code, "not_allowed", "{tool}");
    }
    assert!(asked(&broker).is_empty());
    let l = broker.host().library().lock().await;
    assert_eq!(pending(&l, "reminders") + pending(&l, "calendar"), 0);
}

/// A new due date is sent alone: the repeat is left as it is, here and in what goes to Apple.
/// Taking the date away, which would end the repeat, is refused.
#[tokio::test]
async fn a_new_due_date_keeps_the_repeat() {
    let (broker, s) = busy(&[("reminders", Level::Full)]).await;
    trusting(&broker).await;
    let change = |v: Value| json!({ "reminders": [v] });
    let args = change(json!({ "id": "DAILY", "due": "2026-12-20T09:00:00+05:30" }));
    call(&broker, &s, "reminders_update", args).await.unwrap();
    {
        let l = broker.host().library().lock().await;
        let r = l.reminder("DAILY").unwrap().unwrap();
        assert_eq!((r.recur_frequency, r.recur_interval), (Some(0), Some(1)));
        assert_eq!(r.due_at, Some(1_797_737_400));
        let p = l.outbox_pending("reminders").unwrap();
        let sent: Value = serde_json::from_str(&p[0].payload).unwrap();
        assert_eq!(
            sent,
            json!({ "due_at": 1_797_737_400, "all_day": false, "from_list": "L1" })
        );
    }
    let args = change(json!({ "id": "DAILY", "clear": ["due"] }));
    let err = call(&broker, &s, "reminders_update", args)
        .await
        .unwrap_err();
    assert_eq!(err.code, "repeats");
}

/// A delete asks however much the connection is trusted, says which subtasks go, and Undo
/// brings all of it back, before it is sent and after.
#[tokio::test]
async fn a_delete_always_asks_and_undo_brings_it_back() {
    for after_sending in [false, true] {
        let (broker, s) = busy(&[("reminders", Level::Full)]).await;
        trusting(&broker).await;
        answer_next(&broker, true, false);
        let gone = call(
            &broker,
            &s,
            "reminders_delete",
            // The subtask named beside its own reminder goes with it, once.
            json!({ "ids": ["CAKE", "PARTY"] }),
        )
        .await
        .unwrap();
        let card = asked(&broker)[0].clone();
        assert!(card.destructive);
        assert_eq!(
            (card.default_button, card.items.len()),
            ("deny", 1),
            "{card:?}"
        );
        assert_eq!(card.items[0].full.as_deref(), Some("Order cake"));
        {
            let l = broker.host().library().lock().await;
            assert!(l.reminder("PARTY").unwrap().is_none());
            assert!(l.reminder("CAKE").unwrap().is_none());
        }
        if after_sending {
            sent(&broker, "reminders").await;
        }
        broker
            .undo(gone["activity"].as_i64().unwrap())
            .await
            .unwrap();
        let l = broker.host().library().lock().await;
        assert!(l.reminder("PARTY").unwrap().is_some());
        let cake = l.reminder("CAKE").unwrap().unwrap();
        assert_eq!(cake.parent_guid.as_deref(), Some("PARTY"));
        let left: Vec<String> = l
            .outbox_pending("reminders")
            .unwrap()
            .into_iter()
            .map(|p| p.kind)
            .collect();
        let want: &[&str] = if after_sending { &["restore"] } else { &[] };
        assert_eq!(left, want);
    }
}

/// One day of a repeating event is never changed or deleted without saying which days are
/// meant, and what is said is what is done and sent.
#[tokio::test]
async fn a_repeating_event_needs_its_scope() {
    let (broker, s) = busy(&[("calendar", Level::Full)]).await;
    trusting(&broker).await;
    for (tool, args) in [
        (
            "calendar_update_event",
            json!({ "id": "S__2", "title": "Sync" }),
        ),
        ("calendar_delete_event", json!({ "id": "S__2" })),
    ] {
        let err = call(&broker, &s, tool, args).await.unwrap_err();
        assert_eq!(err.code, "scope_needed", "{tool}");
        assert!(err.next_step.contains("future"), "{}", err.next_step);
    }
    assert_eq!(
        pending(&*broker.host().library().lock().await, "calendar"),
        0
    );

    let _yes = allow_everything(&broker);
    let left = |l: &Library| -> Vec<bool> {
        ["S__1", "S__2", "S__3"]
            .iter()
            .map(|g| l.event(g).unwrap().is_some())
            .collect()
    };
    for (scope, stay) in [
        ("this", [true, false, true]),
        ("future", [true, false, false]),
        ("all", [false, false, false]),
    ] {
        let gone = call(
            &broker,
            &s,
            "calendar_delete_event",
            json!({ "id": "S__2", "scope": scope }),
        )
        .await
        .unwrap();
        {
            let l = broker.host().library().lock().await;
            assert_eq!(left(&l), stay, "{scope}");
            let p = l.outbox_pending("calendar").unwrap();
            let sent: Value = serde_json::from_str(&p[0].payload).unwrap();
            assert_eq!(sent["scope"], scope);
            assert_eq!(sent["alone"], true, "sent only while nobody is invited");
        }
        // Not sent yet, every day it took comes back.
        broker
            .undo(gone["activity"].as_i64().unwrap())
            .await
            .unwrap();
        let l = broker.host().library().lock().await;
        assert_eq!(left(&l), [true, true, true], "{scope} undone");
        assert_eq!(pending(&l, "calendar"), 0);
    }
}

/// An event with guests, one whose guests aren't known, a series with guests on any of its
/// days, and an event in a calendar that is only read: never changed, never asked about.
#[tokio::test]
async fn an_event_that_reaches_others_is_never_touched() {
    let (broker, s) = busy(&[("calendar", Level::Full)]).await;
    trusting(&broker).await;
    for (id, why) in [
        ("LUNCH", "has_guests"),
        ("G__1", "has_guests"),
        ("NEW", "guests_unknown"),
        ("MATCH", "read_only"),
    ] {
        let update = json!({ "id": id, "scope": "this", "title": "Moved" });
        let err = call(&broker, &s, "calendar_update_event", update)
            .await
            .unwrap_err();
        assert_eq!(err.code, why, "{id}");
        let delete = json!({ "id": id, "scope": "all" });
        let err = call(&broker, &s, "calendar_delete_event", delete)
            .await
            .unwrap_err();
        assert_eq!(err.code, why, "{id}");
    }
    assert!(asked(&broker).is_empty());
    let l = broker.host().library().lock().await;
    assert_eq!(pending(&l, "calendar"), 0);
}

/// Guests added while the person was deciding: the change they allowed is not made.
#[tokio::test]
async fn guests_added_while_it_waited_stop_the_change() {
    let (broker, s) = busy(&[("calendar", Level::Full)]).await;
    let waiting = {
        let (b, s) = (Arc::clone(&broker), Arc::clone(&s));
        let args = json!({ "id": "DENTIST", "start": "2026-12-20T09:00:00+05:30" });
        tokio::spawn(async move { call(&b, &s, "calendar_update_event", args).await })
    };
    let card = until_asked(&broker, 1).await;
    // The card says from what to what, and only the card: never one click in a notification.
    let Some(About::Changes { changes }) = &card.items[0].about else {
        panic!("{card:?}");
    };
    assert_eq!(changes[0].field, Field::When);
    assert_eq!(
        (&changes[0].from, &changes[0].to),
        (
            &Fact::Span {
                start: NOW + DAY,
                end: NOW + DAY + 3_600,
                all_day: false
            },
            &Fact::Span {
                start: 1_797_737_400,
                end: 1_797_741_000,
                all_day: false
            }
        ),
        "a start alone moves it and keeps its length"
    );
    assert_eq!(card.notification_actions, ["review"]);
    broker
        .host()
        .library()
        .lock()
        .await
        .set_event_guests(&[("DENTIST".into(), true)])
        .unwrap();
    broker.decide(card.id, true, false).await.unwrap();
    assert_eq!(waiting.await.unwrap().unwrap_err().code, "has_guests");
    let l = broker.host().library().lock().await;
    assert_eq!(pending(&l, "calendar"), 0);
}

/// Undo of an update puts back only what is still as the update wrote it: what the person
/// changed since stays, and it says so.
#[tokio::test]
async fn undo_of_an_update_leaves_a_later_edit() {
    for after_sending in [false, true] {
        let (broker, s) = busy(&[("reminders", Level::Full)]).await;
        trusting(&broker).await;
        let made = call(
            &broker,
            &s,
            "reminders_update",
            json!({ "reminders": [{ "id": "R1", "title": "Oat milk", "flagged": true, "priority": "high" }] }),
        )
        .await
        .unwrap();
        if after_sending {
            sent(&broker, "reminders").await;
        }
        {
            let mut l = broker.host().library().lock().await;
            let r = l.reminder("R1").unwrap().unwrap();
            assert_eq!((r.flagged, r.priority), (true, 1));
            let edit = quince_icloud::reminders::ReminderEdit {
                title: Some("Oat milk, two".into()),
                ..Default::default()
            };
            quince_sync::reminders::record_reminder_edit(&mut l, &r, &edit).unwrap();
        }
        let said = broker
            .undo(made["activity"].as_i64().unwrap())
            .await
            .unwrap();
        assert!(said.starts_with("Partly undone"), "{said}");
        let l = broker.host().library().lock().await;
        let r = l.reminder("R1").unwrap().unwrap();
        assert_eq!(
            (r.title.as_str(), r.flagged, r.priority),
            ("Oat milk, two", false, 0)
        );
    }
}

/// An event's update is undone as it was before it is sent, and by the opposite change after;
/// a deleted event, once sent, can't be brought back, and it says so.
#[tokio::test]
async fn undo_of_an_event_is_honest() {
    let (broker, s) = busy(&[("calendar", Level::Full)]).await;
    trusting(&broker).await;
    let _yes = allow_everything(&broker);
    let change = json!({ "id": "DENTIST", "title": "Doctor", "location": "Room 4" });
    let made = call(&broker, &s, "calendar_update_event", change.clone())
        .await
        .unwrap();
    broker
        .undo(made["activity"].as_i64().unwrap())
        .await
        .unwrap();
    {
        let l = broker.host().library().lock().await;
        let e = l.event("DENTIST").unwrap().unwrap();
        assert_eq!((e.title.as_str(), e.location), ("Dentist", None));
        assert_eq!(pending(&l, "calendar"), 0);
    }
    // The person changes something else before it is sent: their save carries the whole event,
    // so the update is changed back behind it, not only taken out from under it.
    let made = call(&broker, &s, "calendar_update_event", change.clone())
        .await
        .unwrap();
    {
        let mut l = broker.host().library().lock().await;
        let base = l.event("DENTIST").unwrap().unwrap();
        let save = quince_sync::calendar::EventSave {
            event: Event {
                notes: Some("Bring forms".into()),
                ..base.clone()
            },
            base: Some(base),
            create: false,
            alerts: None,
            repeat_changed: false,
            repeat: None,
            scope: None,
            free: None,
            alone: false,
        };
        quince_sync::calendar::record_event_save(&mut l, save).unwrap();
    }
    broker
        .undo(made["activity"].as_i64().unwrap())
        .await
        .unwrap();
    {
        let l = broker.host().library().lock().await;
        let e = l.event("DENTIST").unwrap().unwrap();
        assert_eq!(
            (e.title.as_str(), e.notes.as_deref()),
            ("Dentist", Some("Bring forms"))
        );
        let last = l.outbox_pending("calendar").unwrap().pop().unwrap();
        let last: Value = serde_json::from_str(&last.payload).unwrap();
        assert_eq!(last["event"]["title"], "Dentist", "the last word sent");
    }
    for _ in 0..3 {
        sent(&broker, "calendar").await;
    }
    let made = call(&broker, &s, "calendar_update_event", change)
        .await
        .unwrap();
    sent(&broker, "calendar").await;
    broker
        .undo(made["activity"].as_i64().unwrap())
        .await
        .unwrap();
    {
        let l = broker.host().library().lock().await;
        assert_eq!(l.event("DENTIST").unwrap().unwrap().title, "Dentist");
        assert_eq!(pending(&l, "calendar"), 1, "the opposite change");
    }
    sent(&broker, "calendar").await;
    let gone = call(
        &broker,
        &s,
        "calendar_delete_event",
        json!({ "id": "DENTIST" }),
    )
    .await
    .unwrap();
    assert!(gone["message"]
        .as_str()
        .unwrap()
        .contains("can't be undone"));
    sent(&broker, "calendar").await;
    let line = gone["activity"].as_i64().unwrap();
    assert_eq!(broker.undo(line).await.unwrap_err().code, "cannot_undo");
    let l = broker.host().library().lock().await;
    let line = l.activity(line).unwrap().unwrap();
    assert!(!line.changes.iter().any(crate::writes::undoable));
}

/// One search looks only in the services this connection may read, never names or counts
/// another, never shows a locked note, a hidden or deleted photo or a file of a deleted folder,
/// and marks what others wrote, which makes changes ask.
#[tokio::test]
async fn search_never_leaks_a_service_that_is_off() {
    let (broker, s) = busy(&[]).await;
    let find = |q: &str| json!({ "query": q });
    let err = call(&broker, &s, "search", find("milk")).await.unwrap_err();
    assert_eq!(err.code, "not_allowed");

    let id = client_id(&broker).await;
    let level = |service: &'static str, level: Level| {
        let (broker, id) = (Arc::clone(&broker), id.clone());
        async move {
            let mut l = broker.host().library().lock().await;
            l.connection_set_level(&id, service, level).unwrap();
        }
    };
    level("notes", Level::Read).await;
    // "Asha" is in a note someone shares and in an event; "milk" in notes and a reminder.
    let found = call(&broker, &s, "search", find("asha")).await.unwrap();
    assert_eq!(found["searched"], json!(["notes"]));
    let hits = found["hits"].as_array().unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(
        (&hits[0]["service"], &hits[0]["fromOthers"]),
        (&json!("notes"), &json!(true))
    );
    let said = found.to_string();
    assert!(
        !said.contains("calendar") && !said.contains("Lunch"),
        "{said}"
    );
    let found = call(&broker, &s, "search", find("shopping")).await.unwrap();
    assert!(!found.to_string().contains("secrets"), "locked: {found}");

    level("reminders", Level::Full).await;
    let found = call(&broker, &s, "search", find("milk")).await.unwrap();
    assert_eq!(found["searched"], json!(["notes", "reminders"]));
    let lines = broker
        .host()
        .library()
        .lock()
        .await
        .activities(None, None, 10)
        .unwrap();
    assert!(lines
        .iter()
        .any(|a| a.service == "reminders" && a.sentence == "read 1 reminder"));
    assert!(lines.iter().all(|a| a.service != "calendar"));

    // Drive and Photos, off: not a word of either, though both hold what is looked for.
    super::drive_and_photos::drive(&broker).await;
    {
        let photo = super::drive_and_photos::photo;
        let mut hidden = photo("HIDDEN", 1);
        (hidden.hidden, hidden.title) = (true, Some("Budget receipt".into()));
        let mut deleted = photo("DELETED", 2);
        (deleted.deleted, deleted.title) = (true, Some("Budget draft".into()));
        let mut kept = photo("KEPT", 3);
        kept.title = Some("Budget board".into());
        let mut l = broker.host().library().lock().await;
        l.put_photos(&[hidden, deleted, kept]).unwrap();
    }
    let ids = |found: &Value| -> Vec<String> {
        let hits = found["hits"].as_array().unwrap().iter();
        hits.map(|h| h["id"].as_str().unwrap().to_string())
            .collect()
    };
    let found = call(&broker, &s, "search", find("budget")).await.unwrap();
    assert_eq!(
        found,
        json!({ "hits": [], "searched": ["notes", "reminders"], "truncated": false })
    );
    level("photos", Level::Read).await;
    let one = json!({ "query": "budget", "limit": 1 });
    let found = call(&broker, &s, "search", one).await.unwrap();
    assert_eq!(ids(&found), ["KEPT"]);
    assert_eq!(found["truncated"], false, "nor that there are others");
    assert_eq!(found["searched"], json!(["notes", "reminders", "photos"]));
    // No word in it: nothing is found, never the latest photos and files.
    level("drive", Level::Read).await;
    let found = call(&broker, &s, "search", find("?")).await.unwrap();
    assert_eq!(ids(&found), Vec::<String>::new());
    let found = call(&broker, &s, "search", find("budget")).await.unwrap();
    assert_eq!(
        ids(&found),
        ["FILE::z::docx", "FILE::z::pdf", "FILE::z::csv", "KEPT"],
        "the deleted folder's left out"
    );
    let found = call(&broker, &s, "search", find("plan")).await.unwrap();
    let hits = found["hits"].as_array().unwrap();
    let theirs = hits.iter().find(|h| h["service"] == "drive").unwrap();
    assert_eq!(
        (&theirs["fromOthers"], &theirs["owner"]),
        (&json!(true), &json!("Asha"))
    );

    // What Asha wrote was read: a change the connection is trusted with asks first.
    let trusted = Options {
        ask_changes: Some(false),
        ..Options::default()
    };
    set_options(&broker, trusted).await;
    answer_next(&broker, false, false);
    let args = json!({ "reminders": [{ "id": "R1", "flagged": true }] });
    let err = call(&broker, &s, "reminders_update", args)
        .await
        .unwrap_err();
    assert_eq!(err.code, "denied");
    assert!(asked(&broker)[0].why.as_deref().unwrap().contains("Asha"));
}
