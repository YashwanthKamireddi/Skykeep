//! Reminders' changes sent against a pretend Apple.

use super::*;
use crate::queue::drain;
use quince_core::reminders::ReminderList;
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;
use wiremock::matchers::{body_string_contains, method, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn library_with_list() -> Library {
    let mut lib = Library::in_memory().unwrap();
    lib.put_reminder_lists(&[ReminderList {
        guid: "List/A".into(),
        title: "Errands".into(),
        colour: None,
        ctag: None,
        sort_order: 0,
        enabled: true,
        emblem: None,
        ..Default::default()
    }])
    .unwrap();
    lib
}

fn reminder(guid: &str, parent: Option<&str>) -> Reminder {
    Reminder {
        guid: guid.into(),
        list_guid: "List/A".into(),
        title: guid.into(),
        parent_guid: parent.map(Into::into),
        etag: Some("t1".into()),
        ..Default::default()
    }
}

/// A pretend Apple that takes every create and answers every other write with `writes`: a
/// 500 while it fails, a 200 once it does not. `made` is whether it holds the reminder already.
async fn apple(writes: u16, made: bool) -> MockServer {
    let server = MockServer::start().await;
    let lookup = if made {
        ResponseTemplate::new(200).set_body_json(json!({ "records": [{
            "recordName": "x", "recordType": "Reminder", "recordChangeTag": "t2", "fields": {}
        }] }))
    } else {
        ResponseTemplate::new(404)
    };
    Mock::given(method("POST"))
        .and(path_regex(r".*/records/lookup$"))
        .respond_with(lookup)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r".*/records/modify$"))
        .and(body_string_contains(r#""operationType":"create""#))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({ "records": [{ "recordName": "x", "recordChangeTag": "t2" }] }),
            ),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r".*/records/modify$"))
        .respond_with(
            ResponseTemplate::new(writes).set_body_json(
                json!({ "records": [{ "recordName": "x", "recordChangeTag": "t2" }] }),
            ),
        )
        .mount(&server)
        .await;
    server
}

async fn send_all(lib: &LibraryLock, server: &MockServer) -> crate::queue::Outcome {
    let http = reqwest::Client::new();
    let root = server.uri();
    drain(lib, REMINDERS, &AsyncMutex::new(()), |p| {
        send(lib, &http, &root, vec![], p)
    })
    .await
    .outcome
}

/// The type of each record made, in the order sent.
async fn made(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with("/records/modify"))
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .flat_map(|b| b["operations"].as_array().cloned().unwrap_or_default())
        .filter(|o| o["operationType"] == "create")
        .map(|o| o["record"]["recordType"].as_str().unwrap_or("").to_string())
        .collect()
}

/// What was asked of each record: `create`, `update` (writes) in the order sent.
async fn writes(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with("/records/modify"))
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .flat_map(|b| {
            b["operations"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|o| o["operationType"].as_str().unwrap_or("").to_string())
        })
        .collect()
}

/// A new reminder's date and flag go in a second write after the create, then the alarm its
/// time rings by. Apple failing that one kept the change queued, and sent again it made nothing
/// twice: the date reached Apple. Before, the change came off the queue as sent and the date
/// was gone for good (#240).
#[tokio::test]
async fn a_new_reminders_date_waits_until_apple_takes_it() {
    let mut l = library_with_list();
    record_reminder_create(
        &mut l,
        &Create {
            list_guid: "List/A".into(),
            title: "Buy milk".into(),
            due_at: Some(1_800_000_000),
            all_day: Some(false),
            flagged: Some(true),
            notes: None,
            priority: None,
        },
    )
    .unwrap();
    let lib = LibraryLock::new(l, None);

    let failing = apple(500, false).await;
    assert!(!send_all(&lib, &failing).await.is_clear());
    assert_eq!(
        lib.lock().await.outbox_pending(REMINDERS).unwrap().len(),
        1,
        "the date not taken keeps the change queued"
    );

    // Apple's 500 asked again twice in place (cloudkit's post_json), then the change kept.
    assert_eq!(
        writes(&failing).await,
        ["create", "update", "update", "update"]
    );

    // Sent again, to an Apple that holds the reminder now: only the date and flag go.
    let free = apple(200, true).await;
    assert!(send_all(&lib, &free).await.is_clear());
    assert!(lib
        .lock()
        .await
        .outbox_pending(REMINDERS)
        .unwrap()
        .is_empty());
    // Made once, never twice; and its time brought its alarm, as on the phone, which a new
    // reminder once went without, so it rang on no device.
    assert_eq!(made(&free).await, ["Alarm", "AlarmTrigger"]);
    let sent = free.received_requests().await.unwrap();
    let date = sent
        .iter()
        .filter(|r| r.url.path().ends_with("/records/modify"))
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .find(|b| !b["operations"][0]["record"]["fields"]["DueDate"].is_null())
        .expect("the date was sent again");
    let fields = &date["operations"][0]["record"]["fields"];
    assert_eq!(fields["DueDate"]["value"], 1_800_000_000_000_i64);
    assert_eq!(fields["Flagged"]["value"], 1);
}

/// A subtask Apple did not take — moved with its parent, or deleted with it — kept the change
/// queued instead of leaving it in the old list or behind as an orphan (#240).
#[tokio::test]
async fn a_subtask_left_behind_keeps_the_change_queued() {
    let mut l = library_with_list();
    l.put_reminder_lists(&[
        ReminderList {
            guid: "List/A".into(),
            title: "Errands".into(),
            enabled: true,
            ..Default::default()
        },
        ReminderList {
            guid: "List/B".into(),
            title: "Home".into(),
            enabled: true,
            ..Default::default()
        },
    ])
    .unwrap();
    l.put_reminders(&[
        reminder("Reminder/P", None),
        reminder("Reminder/C", Some("Reminder/P")),
    ])
    .unwrap();
    let parent = l.reminder("Reminder/P").unwrap().unwrap();
    record_reminder_edit(
        &mut l,
        &parent,
        &ReminderEdit {
            list_guid: Some("List/B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let lib = LibraryLock::new(l, None);

    // Apple takes the parent’s move and fails its subtask’s.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path_regex(r".*/records/lookup$"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r".*/records/modify$"))
        .and(body_string_contains("Reminder/C"))
        .respond_with(ResponseTemplate::new(500))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r".*/records/modify$"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({ "records": [{ "recordName": "x", "recordChangeTag": "t2" }] }),
            ),
        )
        .mount(&server)
        .await;
    assert!(!send_all(&lib, &server).await.is_clear());
    assert_eq!(
        lib.lock().await.outbox_pending(REMINDERS).unwrap().len(),
        1,
        "move"
    );

    // Deleted, the same: the parent goes, its subtask does not, the change waits.
    let lib = {
        let mut l = library_with_list();
        l.put_reminders(&[
            reminder("Reminder/P", None),
            reminder("Reminder/C", Some("Reminder/P")),
        ])
        .unwrap();
        let parent = l.reminder("Reminder/P").unwrap().unwrap();
        record_reminder_delete(&mut l, &parent).unwrap();
        LibraryLock::new(l, None)
    };
    assert!(!send_all(&lib, &server).await.is_clear());
    assert_eq!(
        lib.lock().await.outbox_pending(REMINDERS).unwrap().len(),
        1,
        "delete"
    );
    assert!(writes(&server).await.iter().all(|w| w == "update"));
}

/// Clear deletes the list's completed reminders older than the choice, each as a delete made
/// here — gone at once, one queued delete each, a completed subtask going inside its parent's —
/// and leaves what is still to do and what was ticked off more recently.
#[test]
fn clear_takes_only_the_completed_older_than_the_choice() {
    let mut l = library_with_list();
    let done = |guid: &str, at: Option<i64>, parent: Option<&str>| Reminder {
        completed_at: at,
        ..reminder(guid, parent)
    };
    l.put_reminders(&[
        done("Reminder/Old", Some(1_000), None),
        done("Reminder/OldChild", Some(1_000), Some("Reminder/Old")),
        done("Reminder/Recent", Some(5_000), None),
        done("Reminder/Open", None, None),
    ])
    .unwrap();
    let left = |l: &Library| -> Vec<String> {
        let mut g: Vec<String> = l
            .reminders_in("List/A", true)
            .unwrap()
            .into_iter()
            .map(|r| r.guid)
            .collect();
        g.sort();
        g
    };

    assert_eq!(
        record_clear_completed(&mut l, "List/A", Some(2_000)).unwrap(),
        2
    );
    assert_eq!(left(&l), ["Reminder/Open", "Reminder/Recent"]);
    let queued: Vec<(String, String)> = l
        .outbox_pending(REMINDERS)
        .unwrap()
        .into_iter()
        .map(|p| (p.record, p.kind))
        .collect();
    assert_eq!(queued, [("Reminder/Old".to_string(), "delete".to_string())]);

    assert_eq!(record_clear_completed(&mut l, "List/A", None).unwrap(), 1);
    assert_eq!(left(&l), ["Reminder/Open"]);
}

/// Clear leaves what is still to do under a completed reminder: the open subtask becomes a
/// reminder of its own, here and in what is queued ahead of its parent's delete.
#[test]
fn clear_keeps_a_subtask_still_to_do() {
    let mut l = library_with_list();
    let done = |guid: &str, parent: Option<&str>| Reminder {
        completed_at: Some(1_000),
        ..reminder(guid, parent)
    };
    l.put_reminders(&[
        done("Reminder/P", None),
        done("Reminder/Done", Some("Reminder/P")),
        reminder("Reminder/Open", Some("Reminder/P")),
    ])
    .unwrap();

    assert_eq!(record_clear_completed(&mut l, "List/A", None).unwrap(), 2);
    let open = l.reminder("Reminder/Open").unwrap().expect("still to do");
    assert_eq!(open.parent_guid, None);
    let queued = l.outbox_pending(REMINDERS).unwrap();
    let kinds: Vec<(&str, &str)> = queued
        .iter()
        .map(|p| (p.record.as_str(), p.kind.as_str()))
        .collect();
    assert_eq!(kinds, [("Reminder/Open", "edit"), ("Reminder/P", "delete")]);
    let edit: Edit = serde_json::from_str(&queued[0].payload).unwrap();
    assert_eq!(edit.parent_guid, Some(None));
    let delete: Delete = serde_json::from_str(&queued[1].payload).unwrap();
    let with_it: Vec<&str> = delete.children.iter().map(|c| c.guid.as_str()).collect();
    assert_eq!(with_it, ["Reminder/Done"]);
}

/// A subtask moved to another list on its own leaves its parent, so deleting the old parent
/// leaves it alone; one whose parent moves goes along still under it.
#[test]
fn a_subtask_moved_on_its_own_leaves_its_parent() {
    let mut l = library_with_list();
    l.put_reminder_lists(&["List/A", "List/B"].map(|guid| ReminderList {
        guid: guid.into(),
        title: guid.into(),
        enabled: true,
        ..Default::default()
    }))
    .unwrap();
    l.put_reminders(&[
        reminder("Reminder/P", None),
        reminder("Reminder/Alone", Some("Reminder/P")),
        reminder("Reminder/With", Some("Reminder/P")),
    ])
    .unwrap();
    let to_b = ReminderEdit {
        list_guid: Some("List/B".into()),
        ..Default::default()
    };
    let alone = l.reminder("Reminder/Alone").unwrap().unwrap();
    record_reminder_edit(&mut l, &alone, &to_b).unwrap();
    assert_eq!(
        l.reminder("Reminder/Alone").unwrap().unwrap().parent_guid,
        None
    );
    let sent: Edit =
        serde_json::from_str(&l.outbox_pending(REMINDERS).unwrap()[0].payload).unwrap();
    assert_eq!(sent.parent_guid, Some(None), "at Apple too");

    let parent = l.reminder("Reminder/P").unwrap().unwrap();
    record_reminder_edit(&mut l, &parent, &to_b).unwrap();
    let with = l.reminder("Reminder/With").unwrap().unwrap();
    assert_eq!(with.list_guid, "List/B");
    assert_eq!(with.parent_guid.as_deref(), Some("Reminder/P"));

    let parent = l.reminder("Reminder/P").unwrap().unwrap();
    record_reminder_delete(&mut l, &parent).unwrap();
    assert!(l.reminder("Reminder/Alone").unwrap().is_some());
    assert!(l.reminder("Reminder/With").unwrap().is_none());
}

/// Sort By chosen here orders the list at once, holds over a pass from Apple that still has
/// the old order, and reaches Apple as the list's own `SortingStyle` with its token raised, so
/// the phone sorts the list the same way. Only the last of several quick choices is sent.
#[tokio::test]
async fn a_lists_sort_shows_at_once_survives_a_pass_and_reaches_apple() {
    let mut l = library_with_list();
    let titled = |guid: &str, title: &str| Reminder {
        title: title.into(),
        ..reminder(guid, None)
    };
    l.put_reminders(&[titled("Reminder/B", "Bravo"), titled("Reminder/A", "Alpha")])
        .unwrap();
    let order = |l: &Library| -> Vec<String> {
        l.reminders_in("List/A", false)
            .unwrap()
            .into_iter()
            .map(|r| r.title)
            .collect()
    };

    record_list_sort(&mut l, "List/A", "title_asc").unwrap();
    record_list_sort(&mut l, "List/A", "title_desc").unwrap();
    assert_eq!(order(&l), ["Bravo", "Alpha"], "shown at once");

    // A pass from Apple that has not had the change yet: the choice is laid back over it.
    l.put_reminder_lists(&[ReminderList {
        guid: "List/A".into(),
        title: "Errands".into(),
        enabled: true,
        sorting: Some("manual".into()),
        ..Default::default()
    }])
    .unwrap();
    replay(&mut l).unwrap();
    assert_eq!(order(&l), ["Bravo", "Alpha"], "kept over a pass");

    let lib = LibraryLock::new(l, None);
    let server = apple(200, true).await;
    assert!(send_all(&lib, &server).await.is_clear());
    let sent: Vec<Value> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with("/records/modify"))
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .collect();
    assert_eq!(sent.len(), 1, "one write: the last choice");
    let record = &sent[0]["operations"][0]["record"];
    assert_eq!(record["recordName"], "List/A");
    assert_eq!(record["fields"]["SortingStyle"]["value"], "title_desc");
    let tokens: Value = serde_json::from_str(
        record["fields"]["ResolutionTokenMap"]["value"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(tokens["map"]["sortingStyle"]["counter"], 1);
}

/// Undo a delete not sent yet: the reminder and its subtask are back at once, and the delete
/// is taken off the queue, so Apple never hears of it.
#[test]
fn undo_before_the_delete_is_sent_takes_it_back() {
    let mut l = library_with_list();
    l.put_reminders(&[
        reminder("Reminder/P", None),
        reminder("Reminder/C", Some("Reminder/P")),
    ])
    .unwrap();
    let parent = l.reminder("Reminder/P").unwrap().unwrap();
    let gone = record_reminder_delete_kept(&mut l, &parent).unwrap();
    assert!(l.reminder("Reminder/C").unwrap().is_none(), "gone at once");

    record_reminder_restore(&mut l, &gone).unwrap();
    assert!(l.reminder("Reminder/P").unwrap().is_some(), "back at once");
    assert_eq!(
        l.reminder("Reminder/C")
            .unwrap()
            .unwrap()
            .parent_guid
            .as_deref(),
        Some("Reminder/P"),
        "with its subtask, still under it"
    );
    assert!(
        l.outbox_pending(REMINDERS).unwrap().is_empty(),
        "nothing left to send"
    );
}

/// Undo a delete Apple has already had: a restore is queued, holds the reminder in its list
/// over a pass that still has it deleted, and marks Apple's record not deleted again — the
/// reminder and its subtask both.
#[tokio::test]
async fn undo_after_the_delete_is_sent_brings_it_back_at_apple() {
    let mut l = library_with_list();
    l.put_reminders(&[
        reminder("Reminder/P", None),
        reminder("Reminder/C", Some("Reminder/P")),
    ])
    .unwrap();
    let parent = l.reminder("Reminder/P").unwrap().unwrap();
    let gone = record_reminder_delete_kept(&mut l, &parent).unwrap();
    let lib = LibraryLock::new(l, None);
    let deleting = apple(200, true).await;
    assert!(
        send_all(&lib, &deleting).await.is_clear(),
        "the delete sent"
    );

    record_reminder_restore(&mut *lib.lock().await, &gone).unwrap();
    {
        let mut l = lib.lock().await;
        // A pass from Apple, which has it deleted still.
        l.forget_reminders(&["Reminder/P".into(), "Reminder/C".into()], &[])
            .unwrap();
        replay(&mut l).unwrap();
        assert!(
            l.reminder("Reminder/P").unwrap().is_some(),
            "kept over a pass"
        );
        assert!(l.reminder("Reminder/C").unwrap().is_some());
    }

    let restoring = apple(200, true).await;
    assert!(send_all(&lib, &restoring).await.is_clear());
    let sent: Vec<Value> = restoring
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with("/records/modify"))
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .collect();
    let named: Vec<&str> = sent
        .iter()
        .map(|b| b["operations"][0]["record"]["recordName"].as_str().unwrap())
        .collect();
    assert_eq!(named, ["Reminder/P", "Reminder/C"]);
    assert!(sent
        .iter()
        .all(|b| b["operations"][0]["record"]["fields"]["Deleted"]["value"] == 0));
}

/// A smart list made here shows at once, holds over a whole pass from Apple that hasn't had it
/// yet, and reaches Apple as the record a phone makes: `SmartList`, custom, its filter as base64
/// JSON, and tokens for exactly the fields a phone stamps. Deleted, it goes at once too.
#[tokio::test]
async fn a_smart_list_made_here_shows_at_once_and_reaches_apple_as_a_phone_makes_it() {
    let mut l = library_with_list();
    let save = SmartListSave {
        title: "Skykeep test urgent".into(),
        filter: r#"{"operation":"and","flagged":true}"#.into(),
        colour: Some("red".into()),
        emblem: None,
    };
    let guid = record_smart_list_save(&mut l, None, &save).unwrap();
    assert!(guid.starts_with("SmartList/"));
    let shown = |l: &Library| -> Vec<(String, Option<String>, Option<String>)> {
        l.reminder_smart_lists()
            .unwrap()
            .into_iter()
            .map(|s| (s.kind, s.title, s.colour))
            .collect()
    };
    let made = vec![(
        "custom".to_string(),
        Some("Skykeep test urgent".to_string()),
        Some("#FF3B30".to_string()),
    )];
    assert_eq!(shown(&l), made, "shown at once");

    // A whole pass from Apple without it: laid back over the pass.
    l.put_reminder_details(&quince_core::reminders::ReminderDetailsPass {
        whole: true,
        ..Default::default()
    })
    .unwrap();
    replay(&mut l).unwrap();
    assert_eq!(shown(&l), made, "kept over a pass");

    let lib = LibraryLock::new(l, None);
    let server = apple(200, false).await;
    assert!(send_all(&lib, &server).await.is_clear());
    let sent: Vec<Value> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with("/records/modify"))
        .filter_map(|r| serde_json::from_slice::<Value>(&r.body).ok())
        .collect();
    assert_eq!(sent.len(), 1);
    let op = &sent[0]["operations"][0];
    assert_eq!(op["operationType"], "create");
    let record = &op["record"];
    assert_eq!(record["recordName"], guid.as_str());
    assert_eq!(record["recordType"], "SmartList");
    let f = &record["fields"];
    assert_eq!(
        f["SmartListType"]["value"],
        "com.apple.reminders.smartlist.custom"
    );
    assert_eq!(f["Name"]["isEncrypted"], true);
    assert_eq!(f["FilterData"]["type"], "ENCRYPTED_BYTES");
    use base64::Engine;
    let filter = base64::engine::general_purpose::STANDARD
        .decode(f["FilterData"]["value"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&filter).unwrap(),
        json!({"operation":"and","flagged":true})
    );
    assert_eq!(f["IsLinkedToAccount"]["value"], 1);
    assert_eq!(f["Deleted"]["value"], 0);
    assert_eq!(f["MinimumSupportedAppVersion"]["value"], 20_220_430);
    let tokens: Value =
        serde_json::from_str(f["ResolutionTokenMap"]["value"].as_str().unwrap()).unwrap();
    let mut keys: Vec<&str> = tokens["map"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "color",
            "filterData",
            "minimumSupportedVersion",
            "name",
            "parentAccount",
            "showingLargeAttachments",
            "smartListType"
        ]
    );

    let mut l = lib.lock().await;
    record_smart_list_delete(&mut l, &guid).unwrap();
    assert!(shown(&l).is_empty(), "gone at once");
    replay(&mut l).unwrap();
    assert!(shown(&l).is_empty(), "and stays gone over a pass");
}
