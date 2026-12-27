//! One search across the library, as the desktop's Search has it (`quince_core::search`, the
//! same full-text index and ranking): notes, reminders, Drive files and photos, the best few of
//! each, grouped by app. Contacts and events live in Android's own providers on the phone, so
//! the app searches those itself.

use crate::{failed, Account, EngineError};

/// Where the typed words fall in a line: UTF-16 offsets, as Kotlin counts a string.
#[derive(uniffi::Record, Debug, Clone, PartialEq)]
pub struct SMark {
    pub start: u32,
    pub end: u32,
}

/// One thing found: what it is called, one line more, and where the words fall in each.
#[derive(uniffi::Record, Debug, Clone)]
pub struct SHit {
    /// A note's or reminder's guid, a file's or folder's id, a photo's id.
    pub id: String,
    /// What holds it, to open it there: a reminder's list, a file's folder.
    pub within: Option<String>,
    pub title: String,
    pub title_marks: Vec<SMark>,
    /// Where in a note's text the words are, a reminder's notes, a file's kind.
    pub detail: Option<String>,
    pub detail_marks: Vec<SMark>,
    /// Unix seconds: due, modified or taken.
    pub when: Option<i64>,
    pub all_day: bool,
    /// A locked note: no text of it is shown.
    pub locked: bool,
}

/// One app's part of what was found.
#[derive(uniffi::Record, Debug, Clone)]
pub struct SGroup {
    /// `notes`, `reminders`, `drivews` or `photos` (the desktop's app keys).
    pub app: String,
    /// How many it found in all.
    pub count: u32,
    pub hits: Vec<SHit>,
}

fn marks(m: &[[u32; 2]]) -> Vec<SMark> {
    m.iter()
        .map(|[start, end]| SMark {
            start: *start,
            end: *end,
        })
        .collect()
}

fn group(g: quince_core::search::Group) -> SGroup {
    SGroup {
        app: g.app.to_string(),
        count: u32::try_from(g.count).unwrap_or(u32::MAX),
        hits: g
            .hits
            .into_iter()
            .map(|h| SHit {
                title_marks: marks(&h.title_marks),
                detail_marks: marks(&h.detail_marks),
                id: h.id,
                within: h.within,
                title: h.title,
                detail: h.detail,
                when: h.when,
                all_day: h.all_day,
                locked: h.locked,
            })
            .collect(),
    }
}

/// What `query` finds in `library`, app by app: at most `each` of an app, or with `only` that
/// app alone from its `skip`th on (Show All).
fn search_in(
    library: &quince_core::Library,
    query: &str,
    each: u32,
    only: Option<&str>,
    skip: u32,
) -> quince_core::Result<Vec<SGroup>> {
    let each = usize::try_from(each).unwrap_or(usize::MAX).clamp(1, 500);
    let skip = usize::try_from(skip).unwrap_or(0);
    Ok(library
        .search(query, each, only, skip)?
        .into_iter()
        .map(group)
        .collect())
}

#[uniffi::export]
impl Account {
    /// One search across the library: notes, reminders, Drive and photos, each app's best
    /// `each` first and how many it found in all; only the apps that found something. `only`
    /// (an app key) asks for that app alone, from its `skip`th on. Offline, from the phone, and
    /// read beside a sync pass rather than behind it (`LibraryLock::read`).
    pub fn search(
        &self,
        query: String,
        each: u32,
        only: Option<String>,
        skip: u32,
    ) -> Result<Vec<SGroup>, EngineError> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let (lock, _) = self.library()?;
        lock.blocking_read(|l| search_in(l, &query, each, only.as_deref(), skip))
            .map_err(failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quince_core::notes::{Note, NoteFolder};

    fn note(guid: &str, title: &str, body: &str) -> Note {
        Note {
            guid: guid.into(),
            folder_guid: Some("F".into()),
            title: title.into(),
            snippet: None,
            body: Some(body.into()),
            locked: false,
            editable: true,
            pinned: false,
            created_at: Some(1),
            modified_at: Some(2),
            etag: None,
            runs: None,
            shared_by: None,
        }
    }

    fn library() -> quince_core::Library {
        let mut l = quince_core::Library::in_memory().unwrap();
        l.put_note_folders(&[NoteFolder {
            guid: "F".into(),
            title: "Notes".into(),
            sort_order: 0,
            parent_guid: None,
            shared_by: None,
        }])
        .unwrap();
        l.put_notes(&[
            note("a", "Trip to Lisbon", "pack the charger"),
            note("b", "Groceries", "lemons for the trip"),
            note("c", "Taxes", "nothing here"),
        ])
        .unwrap();
        l
    }

    /// The desktop's search, as the phone is given it: grouped by app, every word found, the
    /// title that begins with what was typed first, and where the words fall in UTF-16.
    #[test]
    fn finds_by_every_word_grouped_with_marks() {
        let l = library();
        let found = search_in(&l, "trip", 3, None, 0).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].app, "notes");
        assert_eq!(found[0].count, 2);
        let ids: Vec<_> = found[0].hits.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(found[0].hits[0].title_marks, [SMark { start: 0, end: 4 }]);
        assert!(search_in(&l, "trip taxes", 3, None, 0).unwrap().is_empty());
    }

    /// Show All: one app alone, the rest of its hits from where the first few ended.
    #[test]
    fn one_app_pages_from_skip() {
        let l = library();
        let rest = search_in(&l, "trip", 1, Some("notes"), 1).unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].hits.len(), 1);
        assert_eq!(rest[0].hits[0].id, "b");
        assert!(search_in(&l, "trip", 3, Some("nowhere"), 0)
            .unwrap()
            .is_empty());
    }
}
