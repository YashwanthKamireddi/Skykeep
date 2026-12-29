//! iCloud Drive and Photos as a connected program meets them: each way either could give more
//! than it should.

use super::*;
use crate::files::MOST;
use quince_core::drive::{DriveItem, DriveShare, ShareDirection, ROOT};
use quince_core::photos::{Album, Kind as PhotoKind, Photo};

fn item(id: &str, name: &str, extension: Option<&str>, size: i64) -> DriveItem {
    DriveItem {
        drivewsid: id.into(),
        parent_id: None,
        name: name.into(),
        extension: extension.map(Into::into),
        kind: if extension.is_none() && size < 0 {
            "FOLDER".into()
        } else {
            "FILE".into()
        },
        size: (size >= 0).then_some(size),
        child_count: None,
        created_at: None,
        modified_at: Some(NOW + size),
        etag: Some("v1".into()),
        share: None,
    }
}

const TEXT: &str = "Rent,900\nTea\u{202E},4\n";

/// A Drive with a folder of files, one shared by someone else, and what a deleted folder left.
pub(super) async fn drive(broker: &Arc<Broker<TestHost>>) {
    let mut theirs = item("FILE::z::theirs", "Plan", Some("txt"), 5);
    theirs.share = Some(DriveShare {
        direction: Some(ShareDirection::ToMe),
        owner: Some("Asha".into()),
        ..DriveShare::default()
    });
    let mut l = broker.host().library().lock().await;
    l.put_drive_children(
        ROOT,
        &[
            item("FOLDER::z::work", "Work", None, -1),
            item("FOLDER::z::old", "Old", None, -1),
            theirs,
        ],
    )
    .unwrap();
    l.put_drive_children(
        "FOLDER::z::work",
        &[
            item("FILE::z::csv", "Budget", Some("csv"), 20),
            item("FILE::z::pdf", "Budget", Some("pdf"), 21),
            item("FILE::z::docx", "Budget", Some("docx"), 22),
            item("FILE::z::env", "secrets", Some("env"), 23),
            item("FILE::z::fake", "Photo", Some("txt"), 24),
            item("FILE::z::big", "Log", Some("log"), 1_000_001),
            item("FILE::z::liar", "Small", Some("txt"), 10),
            item("FILE::z::long", "Diary", Some("md"), 40_000),
        ],
    )
    .unwrap();
    l.put_drive_children(
        "FOLDER::z::old",
        &[item("FILE::z::gone", "Budget old", Some("txt"), 9)],
    )
    .unwrap();
    let theirs = l.drive_item("FILE::z::theirs").unwrap().unwrap();
    // Old deleted elsewhere: only its own row goes; what it held stays behind in the library.
    l.put_drive_children(ROOT, &[item("FOLDER::z::work", "Work", None, -1), theirs])
        .unwrap();
    assert!(l.drive_item("FILE::z::gone").unwrap().is_some());
    let mut told = broker.host().told.lock().unwrap();
    for (id, bytes) in [
        ("FILE::z::csv", TEXT.as_bytes().to_vec()),
        ("FILE::z::fake", b"\x89PNG\r\n\x1a\n\0\0".to_vec()),
        ("FILE::z::liar", vec![b'a'; 2_000_000]),
        ("FILE::z::long", "é".repeat(20_000).into_bytes()),
        ("FILE::z::gone", b"deleted".to_vec()),
        ("FILE::z::env", b"KEY=1".to_vec()),
    ] {
        told.files.insert(id.into(), bytes);
    }
}

fn fetched(broker: &Arc<Broker<TestHost>>) -> Vec<String> {
    broker.host().told.lock().unwrap().fetched.clone()
}

fn ids(answer: &Value, of: &str) -> Vec<String> {
    answer[of]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

/// Off, neither service gives anything, whatever else the app may use; and each is its own.
#[tokio::test]
async fn off_gives_nothing_of_drive_or_photos() {
    let all = [
        ("notes", Level::Full),
        ("reminders", Level::Full),
        ("calendar", Level::Full),
        ("contacts", Level::Read),
    ];
    let tools = [
        ("drive_search", json!({})),
        ("drive_read", json!({ "id": "FILE::z::csv" })),
        ("photos_search", json!({})),
    ];
    for on in [None, Some("drive"), Some("photos")] {
        let mut access = all.to_vec();
        access.extend(on.map(|s| (s, Level::Read)));
        let (broker, key) = broker_with(&access, Duration::from_secs(1)).await;
        drive(&broker).await;
        let s = session(&broker, &key).await;
        for (tool, args) in &tools {
            let answer = call(&broker, &s, tool, args.clone()).await;
            if on.is_some_and(|s| tool.starts_with(s)) {
                answer.unwrap();
            } else {
                assert_eq!(
                    answer.unwrap_err().code,
                    "not_allowed",
                    "{tool} with {on:?}"
                );
            }
        }
        if on != Some("drive") {
            assert!(fetched(&broker).is_empty(), "nothing fetched either");
        }
    }
}

/// Drive is found by name, folder, kind and date, says whose each item is, and never holds what
/// a deleted folder left behind.
#[tokio::test]
async fn drive_search_finds_what_is_in_drive_and_nothing_deleted() {
    let (broker, key) = broker_with(&[("drive", Level::Read)], Duration::from_secs(1)).await;
    drive(&broker).await;
    let s = session(&broker, &key).await;
    let find = |args: Value| call(&broker, &s, "drive_search", args);

    let named = find(json!({ "query": "budget.csv" })).await.unwrap();
    assert_eq!(ids(&named, "files"), ["FILE::z::csv"]);
    let one = &named["files"][0];
    assert_eq!(
        (&one["name"], &one["path"]),
        (&json!("Budget.csv"), &json!("Work"))
    );
    assert_eq!(one["fromOthers"], false);
    let budgets = find(json!({ "query": "budget" })).await.unwrap();
    assert_eq!(
        ids(&budgets, "files"),
        ["FILE::z::docx", "FILE::z::pdf", "FILE::z::csv"],
        "newest first, the deleted folder's left out"
    );
    let recent = find(json!({ "limit": 2 })).await.unwrap();
    assert_eq!(ids(&recent, "files"), ["FILE::z::big", "FILE::z::long"]);
    assert_eq!(recent["truncated"], true);
    let all = find(json!({ "limit": 50 })).await.unwrap();
    assert_eq!(
        ids(&all, "files").len(),
        9,
        "every file but the deleted one"
    );
    assert_eq!(all["truncated"], false);
    let inside = find(json!({ "folder": "FOLDER::z::work", "kind": "pdf" }))
        .await
        .unwrap();
    assert_eq!(ids(&inside, "files"), ["FILE::z::pdf"]);
    let theirs = find(json!({ "query": "plan" })).await.unwrap();
    assert_eq!(theirs["files"][0]["fromOthers"], true);
    assert_eq!(theirs["files"][0]["owner"], "Asha");
    let gone = find(json!({ "folder": "FOLDER::z::old" }))
        .await
        .unwrap_err();
    assert_eq!(gone.code, "not_found");
}

/// Only text is read, only by id, and nothing is fetched for a file that is refused.
#[tokio::test]
async fn a_file_that_is_not_text_is_refused_unfetched() {
    let (broker, key) = broker_with(&[("drive", Level::Read)], Duration::from_secs(1)).await;
    drive(&broker).await;
    let s = session(&broker, &key).await;
    for (id, code) in [
        ("FILE::z::pdf", "not_text"),
        ("FILE::z::docx", "not_text"),
        ("FILE::z::env", "not_text"),
        ("FOLDER::z::work", "not_text"),
        ("FILE::z::theirs", "shared_file"),
        ("FILE::z::big", "too_large"),
        ("FILE::z::gone", "not_found"),
        ("Work/Budget.csv", "not_found"),
        ("../../../etc/passwd", "not_found"),
        ("/etc/passwd", "not_found"),
    ] {
        let refused = call(&broker, &s, "drive_read", json!({ "id": id }))
            .await
            .unwrap_err();
        assert_eq!(refused.code, code, "{id}");
        assert!(!refused.next_step.is_empty());
    }
    assert!(fetched(&broker).is_empty(), "{:?}", fetched(&broker));

    // Named as text, and not: known only once its bytes are here.
    let fake = call(&broker, &s, "drive_read", json!({ "id": "FILE::z::fake" }))
        .await
        .unwrap_err();
    assert_eq!(fake.code, "not_text");
}

/// A file larger than its listing said is refused too, and no more of it asked for than shows it.
#[tokio::test]
async fn a_file_larger_than_it_said_is_refused() {
    let (broker, key) = broker_with(&[("drive", Level::Read)], Duration::from_secs(1)).await;
    drive(&broker).await;
    let s = session(&broker, &key).await;
    let refused = call(&broker, &s, "drive_read", json!({ "id": "FILE::z::liar" }))
        .await
        .unwrap_err();
    assert_eq!(refused.code, "too_large");
    assert!(crate::files::text_of(&vec![b'a'; MOST as usize]).is_ok());
}

/// A file's text comes in pages from one fetch, its hidden characters taken out, never said to
/// be only the person's; and once read, a change asks first and says why.
#[tokio::test]
async fn a_text_file_is_read_as_text_someone_else_may_have_written() {
    let (broker, key) = broker_with(
        &[("drive", Level::Read), ("reminders", Level::Add)],
        Duration::from_millis(50),
    )
    .await;
    drive(&broker).await;
    let s = session(&broker, &key).await;
    let mut offset = json!(0);
    let mut text = String::new();
    while !offset.is_null() {
        let page = call(
            &broker,
            &s,
            "drive_read",
            json!({ "id": "FILE::z::long", "offset": offset }),
        )
        .await
        .unwrap();
        text.push_str(page["text"].as_str().unwrap());
        offset = page["nextOffset"].clone();
    }
    assert_eq!(text, "é".repeat(20_000));
    assert_eq!(fetched(&broker), ["FILE::z::long"], "fetched once");

    let csv = call(&broker, &s, "drive_read", json!({ "id": "FILE::z::csv" }))
        .await
        .unwrap();
    assert_eq!(csv["text"], "Rent,900\nTea,4\n");
    assert!(csv["fromOthers"].is_null());
    let add = json!({ "list": "L1", "reminders": [{ "title": "Eggs" }] });
    let _ = call(&broker, &s, "reminders_create", add).await;
    let why = asked(&broker)[0].others.clone().unwrap();
    assert_eq!(why.from, crate::words::Source::File);
}

/// Access taken back while a file is on its way: its text is not handed over.
#[tokio::test]
async fn a_file_on_its_way_when_access_is_taken_back_is_not_given() {
    let (broker, key) = broker_with(&[("drive", Level::Read)], Duration::from_secs(1)).await;
    drive(&broker).await;
    let s = session(&broker, &key).await;
    let hold = Arc::new(tokio::sync::Notify::new());
    broker.host().told.lock().unwrap().hold = Some(Arc::clone(&hold));
    let reading = {
        let (broker, s) = (Arc::clone(&broker), Arc::clone(&s));
        tokio::spawn(async move {
            call(&broker, &s, "drive_read", json!({ "id": "FILE::z::csv" })).await
        })
    };
    while fetched(&broker).is_empty() {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let id = client_id(&broker).await;
    broker
        .host()
        .library()
        .lock()
        .await
        .connection_set_level(&id, "drive", Level::Off)
        .unwrap();
    hold.notify_one();
    assert_eq!(reading.await.unwrap().unwrap_err().code, "not_allowed");
}

pub(super) fn photo(id: &str, n: i64) -> Photo {
    Photo {
        id: id.into(),
        master: format!("M{id}"),
        taken_at: NOW - n * 3600,
        added_at: Some(NOW),
        kind: match n % 4 {
            0 => PhotoKind::Video,
            1 => PhotoKind::Live,
            _ => PhotoKind::Image,
        },
        width: 4032,
        height: 3024,
        duration: (n % 4 == 0).then_some(3.2),
        filename: Some(format!("IMG_{n:04}.HEIC")),
        size: Some(1000),
        uti: Some("public.heic".into()),
        favorite: n % 2 == 0,
        hidden: false,
        deleted: false,
        deleted_at: None,
        expunge_at: None,
        title: Some("Lake".into()),
        caption: Some("Cabin weekend".into()),
        rating: 0,
        keywords: vec!["summer".into()],
        latitude: Some(12.345_678),
        longitude: Some(98.765_432),
        rendered: 0,
        subtype: if n % 4 == 2 { 3 } else { 0 },
        burst: None,
        burst_pick: false,
        burst_count: 0,
        live_size: None,
        change_tag: None,
    }
}

/// Hidden photos and Recently Deleted change no answer at all, under any filter: every answer
/// is the same, to the letter, with them in the library and without; and where a photo was
/// taken is in none.
#[tokio::test]
async fn hidden_and_recently_deleted_photos_change_no_answer() {
    let mut answers = Vec::new();
    for with in [false, true] {
        let (broker, key) = broker_with(&[("photos", Level::Read)], Duration::from_secs(1)).await;
        {
            let mut l = broker.host().library().lock().await;
            let mut photos: Vec<Photo> = (0..8).map(|n| photo(&format!("P{n}"), n)).collect();
            if with {
                for n in 0..8 {
                    for (what, hidden, deleted) in
                        [("H", true, false), ("D", false, true), ("HD", true, true)]
                    {
                        let mut p = photo(&format!("{what}{n}"), n);
                        (p.hidden, p.deleted) = (hidden, deleted);
                        p.title = Some(format!("Lake {what}"));
                        photos.push(p);
                    }
                }
            }
            l.put_photos(&photos).unwrap();
            let album = |id: &str, name: &str| Album {
                id: id.into(),
                name: name.into(),
                position: 0,
                change_tag: None,
                folder: false,
                parent: None,
                sort: None,
                sort_ascending: true,
            };
            l.replace_albums(&[album("A1", "Trips"), album("A2", "Private")])
                .unwrap();
            let mut items = vec![];
            for p in &photos {
                items.push(("A1".to_string(), p.id.clone(), 0));
                if p.hidden || p.deleted {
                    items.push(("A2".to_string(), p.id.clone(), 0));
                }
            }
            l.put_album_items(&items).unwrap();
        }
        let s = session(&broker, &key).await;
        let mut said = Vec::new();
        for args in [
            json!({}),
            json!({ "limit": 8 }),
            json!({ "limit": 3 }),
            json!({ "query": "lake", "limit": 8 }),
            json!({ "query": "lake H" }),
            json!({ "query": "IMG_0002" }),
            json!({ "query": "hidden" }),
            json!({ "favorites": true, "limit": 4 }),
            json!({ "kind": "photo", "limit": 6 }),
            json!({ "kind": "video", "limit": 2 }),
            json!({ "kind": "screenshot", "limit": 2 }),
            json!({ "kind": "live", "limit": 2 }),
            json!({ "album": "trips", "limit": 8 }),
            json!({ "album": "Private" }),
            json!({ "album": "A2", "query": "lake" }),
            json!({ "album": "Hidden" }),
            json!({ "album": "Recently Deleted" }),
            json!({ "from": "2000-01-01", "to": "2100-01-01", "limit": 8 }),
            json!({ "from": "2000-01-01", "favorites": true, "kind": "photo", "album": "Trips", "query": "summer" }),
        ] {
            said.push(match call(&broker, &s, "photos_search", args).await {
                Ok(v) => v.to_string(),
                Err(e) => format!("{} {} {}", e.code, e.message, e.next_step),
            });
        }
        assert!(!said
            .iter()
            .any(|a| a.contains("12.34") || a.contains("98.76")));
        // Activity, and the status an app can ask for, say no more.
        let lines = broker
            .host()
            .library()
            .lock()
            .await
            .activities(None, None, 50)
            .unwrap();
        said.extend(
            lines
                .iter()
                .map(|l| format!("{} {} {}", l.sentence, l.count, l.items)),
        );
        answers.push(said);
    }
    assert!(answers[0][1].contains("P0") && answers[0][1].contains("\"truncated\":false"));
    assert!(
        answers[0][13].contains("\"photos\":[]"),
        "{}",
        answers[0][13]
    );
    for (without, with) in answers[0].iter().zip(&answers[1]) {
        assert_eq!(without, with);
    }
    assert_eq!(answers[0].len(), answers[1].len());
}
