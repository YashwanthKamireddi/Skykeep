//! Calendar's changes: recorded and laid (the desktop), queued (the phone), and sent against a
//! pretend Apple. Moved here from the desktop's outbox with the code they test.

use super::*;
use crate::queue::drain;
use tokio::sync::Mutex;

fn calendars(lib: &mut Library) {
    use quince_core::calendar::Calendar;
    let c = |g: &str| Calendar {
        guid: g.into(),
        title: g.into(),
        enabled: true,
        writable: true,
        ..Default::default()
    };
    lib.put_calendars(&[c("work"), c("home")]).unwrap();
}

fn event(guid: &str, title: &str, starts_at: i64) -> Event {
    Event {
        guid: guid.into(),
        calendar_guid: "work".into(),
        title: title.into(),
        starts_at,
        ends_at: starts_at + 3600,
        etag: Some("apple".into()),
        ..Default::default()
    }
}

fn kinds(lib: &Library, service: &str) -> Vec<(String, String)> {
    lib.outbox_pending(service)
        .unwrap()
        .into_iter()
        .map(|p| (p.record, p.kind))
        .collect()
}

/// Show As set here is sent with the save, kept when a later save in the same queue leaves it
/// alone, and is what the event shows as until Apple has it.
#[test]
fn show_as_rides_the_save_until_apple_has_it() {
    let mut lib = Library::in_memory().unwrap();
    calendars(&mut lib);
    lib.put_events(&[event("E", "Dentist", 1_000_000)]).unwrap();
    assert_eq!(waiting_free(&lib, "E").unwrap(), None, "nothing waiting");
    let save = |title: &str, free: Option<bool>| EventSave {
        event: event("E", title, 1_000_000),
        base: Some(event("E", "Dentist", 1_000_000)),
        create: false,
        alerts: None,
        repeat_changed: false,
        repeat: None,
        scope: None,
        free,
        alone: false,
    };
    record_event_save(&mut lib, save("Dentist", Some(true))).unwrap();
    assert_eq!(waiting_free(&lib, "E").unwrap(), Some(true));
    record_event_save(&mut lib, save("Dentist, 10:00", None)).unwrap();
    let p = lib.outbox_pending(CALENDAR).unwrap();
    assert_eq!(p.len(), 1, "one save");
    let s: EventSave = serde_json::from_str(&p[0].payload).unwrap();
    assert_eq!(
        s.free,
        Some(true),
        "a later save that left it alone keeps it"
    );
    // A change queued before Show As existed reads as leaving it alone.
    let mut old = serde_json::to_value(&s).unwrap();
    old.as_object_mut().unwrap().remove("free");
    assert_eq!(serde_json::from_value::<EventSave>(old).unwrap().free, None);
}

/// Calendar: a new event shows at once under the id it will have; edits before it is sent
/// stay one create, from nothing; an edit on its way is followed, from what it sends; a
/// pass from before is laid over; deletes take the days they were asked to.
#[test]
fn event_changes_show_at_once_coalesce_and_survive_a_pass() {
    let mut lib = Library::in_memory().unwrap();
    calendars(&mut lib);
    let save = |event: Event, base: Option<Event>, create: bool| EventSave {
        event,
        base,
        create,
        alerts: None,
        repeat_changed: false,
        repeat: None,
        scope: None,
        free: None,
        alone: false,
    };
    let mut fresh = event("NEW", "Lunch", 2_000_000);
    fresh.etag = None;
    record_event_save(&mut lib, save(fresh.clone(), None, true)).unwrap();
    assert_eq!(
        lib.event("NEW").unwrap().unwrap().title,
        "Lunch",
        "shown at once"
    );
    let mut renamed = fresh.clone();
    renamed.title = "Lunch with Asha".into();
    record_event_save(
        &mut lib,
        EventSave {
            alerts: Some(vec![15]),
            ..save(renamed, None, false)
        },
    )
    .unwrap();
    let p = lib.outbox_pending(CALENDAR).unwrap();
    assert_eq!(p.len(), 1, "one create");
    let s: EventSave = serde_json::from_str(&p[0].payload).unwrap();
    assert!(s.create && s.base.is_none());
    assert_eq!(
        (s.event.title.as_str(), s.alerts),
        ("Lunch with Asha", Some(vec![15]))
    );

    // On its way: the next edit follows, made from what it sends.
    lib.outbox_take(CALENDAR).unwrap();
    let mut later = s.event.clone();
    later.location = Some("Cafe".into());
    record_event_save(&mut lib, save(later, None, false)).unwrap();
    let p = lib.outbox_pending(CALENDAR).unwrap();
    let s2: EventSave = serde_json::from_str(&p[1].payload).unwrap();
    assert!(!s2.create);
    assert_eq!(s2.base.unwrap().title, "Lunch with Asha");

    // A repeating series, and deletes of its days.
    let series: Vec<Event> = (0..4)
        .map(|i| event(&format!("S__{i}"), "Standup", 3_000_000 + i * 86_400))
        .collect();
    lib.put_events(&series).unwrap();
    lib.put_events(&[event("E", "Dentist", 1_000_000)]).unwrap();
    record_event_delete(&mut lib, &series[2], Some(Scope::Future)).unwrap();
    let left = |lib: &Library| -> Vec<String> {
        let mut v: Vec<String> = lib
            .events_starting_between(0, i64::MAX / 2)
            .unwrap()
            .into_iter()
            .map(|(g, _)| g)
            .collect();
        v.sort();
        v
    };
    assert_eq!(
        left(&lib),
        vec!["E", "NEW", "S__0", "S__1"],
        "this day and those after"
    );
    let mut moved = lib.event("E").unwrap().unwrap();
    moved.calendar_guid = "home".into();
    let base = lib.event("E").unwrap();
    record_event_save(&mut lib, save(moved, base, false)).unwrap();
    assert_eq!(
        lib.event("E").unwrap().unwrap().etag.as_deref(),
        Some("apple"),
        "Apple's tag kept"
    );

    // A pass from before all of it.
    let mut stale = series.clone();
    stale.push(event("E", "Dentist", 1_000_000));
    lib.put_events(&stale).unwrap();
    lib.forget_events(&["NEW".into()]).unwrap();
    replay(&mut lib, CALENDAR).unwrap();
    assert_eq!(left(&lib), vec!["E", "NEW", "S__0", "S__1"]);
    let new = lib.event("NEW").unwrap().unwrap();
    assert_eq!(
        (new.title.as_str(), new.location.as_deref()),
        ("Lunch with Asha", Some("Cafe"))
    );
    assert_eq!(lib.event("E").unwrap().unwrap().calendar_guid, "home");
    assert_eq!(
        kinds(&lib, CALENDAR)
            .into_iter()
            .map(|(_, k)| k)
            .collect::<Vec<_>>(),
        vec!["save", "save", "delete", "save"],
        "in the order made"
    );
}

/// A pretend Apple that holds one event: a save sent with its current tag is taken, one sent
/// with any other is answered "changed since" (412), as Apple's calendar does.
mod apple_calendar {
    use super::*;
    use std::sync::{Arc, Mutex as StdMutex};
    use wiremock::matchers::{method, path_regex};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    fn apple_json(e: &Event, etag: &str) -> serde_json::Value {
        serde_json::json!({
            "guid": e.guid, "pGuid": e.calendar_guid, "title": e.title,
            "location": e.location, "tz": "Asia/Kolkata",
            "startDate": [20260914, 2026, 9, 14, 9, 30, 570],
            "endDate": [20260914, 2026, 9, 14, 10, 30, 630],
            "etag": etag
        })
    }

    /// Apple's copy and its tag number; each save taken makes a new tag.
    #[derive(Clone)]
    struct Held(Arc<StdMutex<(Event, u32)>>);

    impl Held {
        fn tag(&self) -> String {
            format!("v{}", self.0.lock().unwrap().1)
        }
        fn event(&self) -> Event {
            self.0.lock().unwrap().0.clone()
        }
    }

    struct Detail(Held);
    impl Respond for Detail {
        fn respond(&self, _: &Request) -> ResponseTemplate {
            let body = serde_json::json!({ "Event": [apple_json(&self.0.event(), &self.0.tag())] });
            ResponseTemplate::new(200).set_body_json(body)
        }
    }

    struct Save(Held);
    impl Respond for Save {
        fn respond(&self, r: &Request) -> ResponseTemplate {
            let body: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
            let sent = body["Event"]["etag"].as_str().map(str::to_owned);
            if sent.as_deref() != Some(self.0.tag().as_str()) {
                return ResponseTemplate::new(412);
            }
            let mut held = self.0 .0.lock().unwrap();
            held.0.title = body["Event"]["title"].as_str().unwrap_or_default().into();
            held.0.location = body["Event"]["location"].as_str().map(str::to_owned);
            held.1 += 1;
            let tag = format!("v{}", held.1);
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "Event": [apple_json(&held.0, &tag)] }))
        }
    }

    async fn apple(holds: &Event, tag: u32) -> (MockServer, Held) {
        let held = Held(Arc::new(StdMutex::new((holds.clone(), tag))));
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path_regex(r".*/ca/eventdetail/.*"))
            .respond_with(Detail(held.clone()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(r".*/ca/collectiondetail/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({ "Collection": [{ "guid": "work", "ctag": "c2" }] }),
            ))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path_regex(r".*/ca/events/.*"))
            .respond_with(Save(held.clone()))
            .mount(&server)
            .await;
        (server, held)
    }

    fn dentist() -> Event {
        Event {
            guid: "E".into(),
            calendar_guid: "work".into(),
            title: "Dentist".into(),
            location: Some("Room 1".into()),
            starts_at: 1_789_358_400,
            ends_at: 1_789_362_000,
            timezone: Some("Asia/Kolkata".into()),
            etag: Some("v1".into()),
            ..Default::default()
        }
    }

    fn edit_of(base: &Event) -> EventSave {
        let mut mine = base.clone();
        mine.title = "Dentist — bring forms".into();
        EventSave {
            event: mine,
            base: Some(base.clone()),
            create: false,
            alerts: None,
            repeat_changed: false,
            repeat: None,
            scope: None,
            free: None,
            alone: false,
        }
    }

    fn in_room_2(opened: &Event) -> Event {
        let mut phone = opened.clone();
        phone.location = Some("Room 2".into());
        phone.etag = Some("v2".into());
        phone
    }

    /// Sent as the desktop sends it: what Apple kept stored, what waits laid back over.
    async fn send_event(
        lib: &crate::library_lock::LibraryLock,
        http: &reqwest::Client,
        root: &str,
        p: Pending,
    ) -> Result<(), Error> {
        let kept = send(lib, http, root, Vec::new(), &p).await?;
        let mut l = lib.lock().await;
        l.atomically(|l| {
            quince_icloud::sync::store_events(l, kept)?;
            replay_except(l, CALENDAR, p.id)?;
            Ok::<_, Error>(())
        })
    }

    async fn send_waiting(lib: &crate::library_lock::LibraryLock, root: &str) {
        let http = reqwest::Client::new();
        let report = drain(lib, CALENDAR, &Mutex::new(()), |p| {
            send_event(lib, &http, root, p)
        })
        .await;
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        assert!(lib
            .lock()
            .await
            .outbox_pending(CALENDAR)
            .unwrap()
            .is_empty());
    }

    fn title_and_room(e: &Event) -> (&str, Option<&str>) {
        (e.title.as_str(), e.location.as_deref())
    }

    /// Edited here offline; meanwhile the iPhone moved it to another room and a pass
    /// brought that in. Both changes survive — shown at once, and at Apple once sent: the
    /// save goes against the version it was made from, Apple answers "changed", and it is
    /// merged. Sent with the library's newest tag, Apple took it whole and the room went
    /// back.
    #[tokio::test]
    async fn an_offline_edit_and_a_newer_change_elsewhere_both_survive() {
        let mut lib = Library::in_memory().unwrap();
        calendars(&mut lib);
        let opened = dentist();
        lib.put_events(std::slice::from_ref(&opened)).unwrap();
        record_event_save(&mut lib, edit_of(&opened)).unwrap();

        // The iPhone's change, brought by a pass, with what waits laid back over it.
        let phone = in_room_2(&opened);
        lib.put_events(std::slice::from_ref(&phone)).unwrap();
        replay(&mut lib, CALENDAR).unwrap();
        assert_eq!(
            title_and_room(&lib.event("E").unwrap().unwrap()),
            ("Dentist — bring forms", Some("Room 2")),
            "both shown before it is sent"
        );

        let (server, held) = apple(&phone, 2).await;
        let lib = crate::library_lock::LibraryLock::new(lib, None);
        send_waiting(&lib, &server.uri()).await;
        assert_eq!(
            title_and_room(&held.event()),
            ("Dentist — bring forms", Some("Room 2")),
            "both kept at Apple"
        );
        let posts = server
            .received_requests()
            .await
            .unwrap()
            .into_iter()
            .filter(|r| r.method == reqwest::Method::POST)
            .count();
        assert_eq!(posts, 2, "refused as stale, then merged and taken");
        let stored = lib.lock().await.event("E").unwrap().unwrap();
        assert_eq!(stored.location.as_deref(), Some("Room 2"));
        assert_eq!(
            stored.etag.as_deref(),
            Some("v3"),
            "Apple's newest tag stored"
        );
    }

    /// The form was open while a pass landed with the iPhone's change: the save is made
    /// from the event as the form opened it, not the library's newer copy, so the room
    /// the form never showed is not put back.
    #[tokio::test]
    async fn a_form_open_while_a_pass_lands_does_not_overwrite_it() {
        let mut lib = Library::in_memory().unwrap();
        calendars(&mut lib);
        let opened = dentist();
        lib.put_events(std::slice::from_ref(&opened)).unwrap();

        // The pass, while the form is open.
        let phone = in_room_2(&opened);
        lib.put_events(std::slice::from_ref(&phone)).unwrap();

        // Saved from the form: its fields as opened, the title changed.
        let stored = lib.event("E").unwrap();
        let base = save_base("E", Some(opened.clone()), stored.clone());
        assert_eq!(
            base.as_ref(),
            Some(&opened),
            "the form's base, not the library's"
        );
        assert_eq!(
            save_base("E", None, stored.clone()),
            stored,
            "none sent: the library's"
        );
        let other = Event {
            guid: "OTHER".into(),
            ..dentist()
        };
        assert_eq!(
            save_base("E", Some(other), stored.clone()),
            stored,
            "another event's base is never taken"
        );
        record_event_save(
            &mut lib,
            EventSave {
                base,
                ..edit_of(&opened)
            },
        )
        .unwrap();
        let shown = lib.event("E").unwrap().unwrap();
        assert_eq!(
            title_and_room(&shown),
            ("Dentist — bring forms", Some("Room 2")),
            "the phone's room still shown"
        );
        assert_eq!(
            shown.etag.as_deref(),
            Some("v2"),
            "the library's tag is Apple's"
        );

        let (server, held) = apple(&phone, 2).await;
        let lib = crate::library_lock::LibraryLock::new(lib, None);
        send_waiting(&lib, &server.uri()).await;
        assert_eq!(
            title_and_room(&held.event()),
            ("Dentist — bring forms", Some("Room 2"))
        );
    }

    /// A second save made while the first is on its way follows it, made from what the
    /// first sends: once the first has landed, the second still goes, merged over it.
    #[tokio::test]
    async fn a_save_behind_one_that_landed_still_goes() {
        let mut lib = Library::in_memory().unwrap();
        calendars(&mut lib);
        let opened = dentist();
        lib.put_events(std::slice::from_ref(&opened)).unwrap();
        record_event_save(&mut lib, edit_of(&opened)).unwrap();
        lib.outbox_take(CALENDAR).unwrap();
        let mut later = lib.event("E").unwrap().unwrap();
        later.location = Some("Room 9".into());
        record_event_save(
            &mut lib,
            EventSave {
                event: later,
                ..edit_of(&opened)
            },
        )
        .unwrap();
        let (server, held) = apple(&opened, 1).await;
        let lib = crate::library_lock::LibraryLock::new(lib, None);
        send_waiting(&lib, &server.uri()).await;
        assert_eq!(
            title_and_room(&held.event()),
            ("Dentist — bring forms", Some("Room 9"))
        );
    }

    /// Whether any request read a span of days (`/ca/startup`, `/ca/events` listing): a
    /// change sent from the phone never needs one.
    async fn read_a_window(server: &MockServer) -> bool {
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .any(|r| r.method == reqwest::Method::GET && !r.url.path().contains("detail"))
    }

    /// An alert, or Show As, changed while the event's earlier save still waits is part of what
    /// is sent, though the event's own row says nothing new.
    #[test]
    fn a_phone_alert_changed_while_a_save_waits_is_sent_with_it() {
        let opened = dentist();
        let mut l = Library::in_memory().unwrap();
        assert!(queue_phone_save(&mut l, edit_of(&opened)).unwrap());
        let later = EventSave {
            alerts: Some(vec![30]),
            free: Some(true),
            ..edit_of(&opened)
        };
        assert!(queue_phone_save(&mut l, later.clone()).unwrap());
        assert!(!queue_phone_save(&mut l, later).unwrap(), "said once");
        let waiting = l.outbox_pending(CALENDAR).unwrap();
        assert_eq!(waiting.len(), 1, "one save, amended");
        let sent: EventSave = serde_json::from_str(&waiting[0].payload).unwrap();
        assert_eq!((sent.alerts, sent.free), (Some(vec![30]), Some(true)));
    }

    /// H2: an event edited on the phone however far from today is sent by its id, against the
    /// version the phone had, merged with what changed elsewhere — no span of days is read, so
    /// an edit outside any span is never taken for a new event — and Apple's version comes
    /// back for the phone's row to take as its new base.
    #[tokio::test]
    async fn a_phone_edit_far_from_today_is_sent_by_id_and_comes_back() {
        let opened = dentist();
        let elsewhere = in_room_2(&opened);
        let (server, held) = apple(&elsewhere, 2).await;
        let mut l = Library::in_memory().unwrap();
        assert!(queue_phone_save(&mut l, edit_of(&opened)).unwrap());
        assert!(
            !queue_phone_save(&mut l, edit_of(&opened)).unwrap(),
            "asked again: nothing new"
        );
        let lib = crate::library_lock::LibraryLock::new(l, None);
        let http = reqwest::Client::new();
        let kept = std::sync::Mutex::new(Vec::new());
        let report = drain(&lib, CALENDAR, &Mutex::new(()), |p| {
            let (http, kept, lib, root) = (&http, &kept, &lib, server.uri());
            async move {
                let back = send(lib, http, &root, Vec::new(), &p).await?;
                kept.lock().unwrap().extend(back);
                Ok(())
            }
        })
        .await;
        assert!(
            report.refused.is_empty() && report.sent,
            "{:?}",
            report.refused
        );
        assert_eq!(
            title_and_room(&held.event()),
            ("Dentist — bring forms", Some("Room 2")),
            "both changes kept at Apple"
        );
        assert!(!read_a_window(&server).await);
        let kept = kept.into_inner().unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            kept[0].etag.as_deref(),
            Some("v3"),
            "Apple's newest, for the row"
        );
    }

    /// An invitation answered here: the inbox loses its notification and the event shows the
    /// answer at once; a second answer before it went is the one sent; at Apple it is the
    /// event saved with this account's own status changed, and the notification is taken out
    /// of Apple's inbox too. The other notification stays.
    #[tokio::test]
    async fn an_answer_is_shown_at_once_and_sent_as_icloud_sends_it() {
        use quince_icloud::calendar::{Answer, InboxItem, InboxKind};
        let server = MockServer::start().await;
        let saved = Arc::new(StdMutex::new(Vec::<(String, serde_json::Value)>::new()));
        let dismissed = Arc::new(StdMutex::new(Vec::<String>::new()));
        let mut held = apple_json(&dentist(), "v1");
        held["invitees"] = serde_json::json!(["E:org@example.com", "E:me@example.com"]);
        Mock::given(method("GET"))
            .and(path_regex(r".*/ca/eventdetail/work/E$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "Event": [held],
                "Invitee": [
                    { "guid": "E:org@example.com", "pGuid": "E", "isOrganizer": true, "isMe": false, "inviteeStatus": "ACCEPTED" },
                    { "guid": "E:me@example.com", "pGuid": "E", "isOrganizer": false, "isMe": true, "inviteeStatus": "NEEDS-ACTION" },
                ],
            })))
            .mount(&server)
            .await;
        let seen = Arc::clone(&saved);
        Mock::given(method("POST"))
            .and(path_regex(r".*/ca/events/.*"))
            .respond_with(move |r: &Request| {
                let body: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
                seen.lock().unwrap().push((r.url.path().to_string(), body));
                ResponseTemplate::new(200).set_body_json(serde_json::json!({}))
            })
            .mount(&server)
            .await;
        let gone = Arc::clone(&dismissed);
        Mock::given(method("POST"))
            .and(path_regex(r".*/ca/inboxitem/.*"))
            .respond_with(move |r: &Request| {
                let how = r
                    .url
                    .query_pairs()
                    .find(|(k, _)| k == "methodOverride")
                    .map(|(_, v)| v.to_string())
                    .unwrap_or_default();
                gone.lock().unwrap().push(format!(
                    "{} {how}",
                    r.url.path().rsplit('/').next().unwrap_or("")
                ));
                ResponseTemplate::new(200).set_body_json(serde_json::json!({}))
            })
            .mount(&server)
            .await;

        let mut l = Library::in_memory().unwrap();
        calendars(&mut l);
        l.put_events(&[dentist()]).unwrap();
        let item = |guid: &str, event: &str| InboxItem {
            guid: guid.into(),
            kind: InboxKind::Invitation,
            event_guid: event.into(),
            calendar_guid: Some("work".into()),
            title: "Dentist".into(),
            starts_at: None,
            ends_at: None,
            all_day: false,
            timezone: None,
            from: None,
            from_email: None,
            answer: None,
            at: 1,
        };
        store_inbox(&mut l, &[item("I1", "E"), item("I2", "OTHER")]).unwrap();
        let reply = |answer| EventReply {
            event: dentist(),
            answer,
            scope: None,
            inbox: vec!["I1".into()],
        };
        record_event_reply(&mut l, reply(Answer::Accepted)).unwrap();
        record_event_reply(&mut l, reply(Answer::Declined)).unwrap();
        assert_eq!(
            kinds(&l, CALENDAR),
            [("E".to_string(), "reply".to_string())],
            "one answer"
        );
        assert_eq!(waiting_answer(&l, "E").unwrap(), Some(Answer::Declined));
        let shown: Vec<String> = inbox(&l).unwrap().into_iter().map(|i| i.guid).collect();
        assert_eq!(shown, ["I2"]);

        let lib = crate::library_lock::LibraryLock::new(l, None);
        send_waiting(&lib, &server.uri()).await;
        let saved = saved.lock().unwrap().clone();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].0.ends_with("/ca/events/work/E"), "{}", saved[0].0);
        let guests = saved[0].1["Invitee"].as_array().unwrap();
        assert_eq!(
            guests[0]["inviteeStatus"], "ACCEPTED",
            "the organizer's own"
        );
        assert_eq!(guests[1]["inviteeStatus"], "DECLINED");
        assert_eq!(dismissed.lock().unwrap().clone(), ["I1 DELETE"]);
        let l = lib.lock().await;
        assert_eq!(waiting_answer(&l, "E").unwrap(), None);
    }

    /// A file taken off here is hidden at once and, sent, is the event saved as Apple holds it
    /// less that one file: the other stays attached.
    #[tokio::test]
    async fn a_file_taken_off_goes_alone() {
        let server = MockServer::start().await;
        let saved = Arc::new(StdMutex::new(Vec::<serde_json::Value>::new()));
        let mut held = apple_json(&dentist(), "v1");
        held["hasAttachments"] = serde_json::json!(true);
        held["attachments"] = serde_json::json!([
            { "id": "A1", "name": "form.pdf", "pGuid": "E", "url": "u1" },
            { "id": "A2", "name": "map.png", "pGuid": "E", "url": "u2" },
        ]);
        Mock::given(method("GET"))
            .and(path_regex(r".*/ca/eventdetail/work/E$"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "Event": [held] })),
            )
            .mount(&server)
            .await;
        let seen = Arc::clone(&saved);
        Mock::given(method("POST"))
            .and(path_regex(r".*/ca/events/work/E$"))
            .respond_with(move |r: &Request| {
                seen.lock()
                    .unwrap()
                    .push(serde_json::from_slice(&r.body).unwrap());
                ResponseTemplate::new(200).set_body_json(serde_json::json!({}))
            })
            .mount(&server)
            .await;
        let mut l = Library::in_memory().unwrap();
        calendars(&mut l);
        l.put_events(&[dentist()]).unwrap();
        record_event_detach(
            &mut l,
            &EventDetach {
                event: dentist(),
                id: "A1".into(),
                name: "form.pdf".into(),
            },
        )
        .unwrap();
        assert_eq!(waiting_detached(&l, "E").unwrap(), ["A1"]);
        let lib = crate::library_lock::LibraryLock::new(l, None);
        send_waiting(&lib, &server.uri()).await;
        let saved = saved.lock().unwrap().clone();
        assert_eq!(saved.len(), 1);
        assert_eq!(
            saved[0]["Event"]["attachments"],
            serde_json::json!([{ "id": "A2", "name": "map.png", "pGuid": "E", "url": "u2" }])
        );
        assert!(waiting_detached(&*lib.lock().await, "E")
            .unwrap()
            .is_empty());
    }

    /// H2: an event deleted on the phone however far from today is deleted at Apple — against
    /// Apple's newest version when it changed elsewhere since — never reported done unsent.
    #[tokio::test]
    async fn a_phone_delete_far_from_today_is_deleted_at_apple() {
        let server = MockServer::start().await;
        let deleted = Arc::new(StdMutex::new(Vec::<Option<String>>::new()));
        let seen = Arc::clone(&deleted);
        Mock::given(method("POST"))
            .and(path_regex(r".*/ca/events/work/E$"))
            .respond_with(move |r: &Request| {
                let body: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
                let tag = body["Event"]["etag"].as_str().map(str::to_owned);
                seen.lock().unwrap().push(tag.clone());
                if tag.as_deref() == Some("v2") {
                    ResponseTemplate::new(200).set_body_json(serde_json::json!({}))
                } else {
                    ResponseTemplate::new(412)
                }
            })
            .mount(&server)
            .await;
        let now = in_room_2(&dentist());
        Mock::given(method("GET"))
            .and(path_regex(r".*/ca/eventdetail/.*"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "Event": [apple_json(&now, "v2")] })),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path_regex(r".*/ca/collectiondetail/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({ "Collection": [{ "guid": "work", "ctag": "c2" }] }),
            ))
            .mount(&server)
            .await;
        let mut l = Library::in_memory().unwrap();
        assert!(queue_phone_delete(&mut l, &dentist(), None).unwrap());
        assert!(
            !queue_phone_delete(&mut l, &dentist(), None).unwrap(),
            "once"
        );
        let lib = crate::library_lock::LibraryLock::new(l, None);
        let http = reqwest::Client::new();
        let report = drain(&lib, CALENDAR, &Mutex::new(()), |p| {
            let (http, lib, root) = (&http, &lib, server.uri());
            async move { send(lib, http, &root, Vec::new(), &p).await.map(|_| ()) }
        })
        .await;
        assert!(
            report.refused.is_empty() && report.sent,
            "{:?}",
            report.refused
        );
        assert_eq!(
            *deleted.lock().unwrap(),
            vec![Some("v1".to_string()), Some("v2".to_string())],
            "against the phone's version, then Apple's newest"
        );
        assert!(!read_a_window(&server).await);
    }

    /// A connected app's change to an event that got guests since it was made here: asked of
    /// Apple as it is sent, and turned down with nothing written, a save and a delete alike.
    #[tokio::test]
    async fn a_connected_apps_change_never_reaches_an_event_with_guests() {
        let server = MockServer::start().await;
        let mut held = apple_json(&dentist(), "v1");
        held["invitees"] = serde_json::json!(["E:ana@example.com"]);
        let body = serde_json::json!({ "Event": [held], "Invitee": [{
            "guid": "E:ana@example.com", "pGuid": "E", "email": "ana@example.com",
            "inviteeStatus": "NEEDS-ACTION" }] });
        Mock::given(method("GET"))
            .and(path_regex(r".*/ca/eventdetail/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
        for delete in [false, true] {
            let mut l = Library::in_memory().unwrap();
            calendars(&mut l);
            l.put_events(&[dentist()]).unwrap();
            if delete {
                record_event_delete_alone(&mut l, &dentist(), None).unwrap();
            } else {
                let save = EventSave {
                    alone: true,
                    ..edit_of(&dentist())
                };
                record_event_save(&mut l, save).unwrap();
            }
            let p = l.outbox_take(CALENDAR).unwrap().unwrap();
            let lib = crate::library_lock::LibraryLock::new(l, None);
            let http = reqwest::Client::new();
            let answer = send(&lib, &http, &server.uri(), Vec::new(), &p).await;
            assert!(
                matches!(&answer, Err(Error::Refused(why)) if why == HAS_GUESTS),
                "{answer:?}"
            );
        }
        let wrote = server.received_requests().await.unwrap();
        assert!(wrote.iter().all(|r| r.method == reqwest::Method::GET));
    }
}
