//! The `quince://` scheme's addresses: which picture a request names, decoded.

/// The contact a `quince://` request asks for the photo of.
///
/// WebKitGTK reads `quince://photo/<id>` with "photo" as the host, while Tauri's own helper
/// builds `quince://localhost/photo%2F<id>` — the whole path escaped, slash and all. The path
/// is decoded before it is read: matched undecoded, no request ever found its photo, and every
/// contact showed initials with nothing to say why.
pub(crate) fn photo_guid(host: Option<&str>, path: &str) -> Option<String> {
    let path = percent_decode(path.trim_start_matches('/'));
    let guid = if host == Some("photo") {
        path
    } else {
        path.strip_prefix("photo/")?.to_string()
    };
    (!guid.is_empty()).then_some(guid)
}

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::notes::note_part;

    /// No `quince://` request reaches a file outside the folders its kind is kept in.
    #[test]
    fn the_scheme_reads_nothing_outside_its_folders() {
        for path in [
            "/pic/..%2F..%2Fcookies.json/original",
            "/pic/../original",
            "/pic/a%2Fb/original",
            "/pic//original",
            "/pic/%2e%2e/fit512",
        ] {
            assert_eq!(crate::photos::requested(path), None, "{path}");
            assert_eq!(crate::photos::requested_fit(path), None, "{path}");
        }
        assert_eq!(crate::photos::requested_upload("/up/..%2Fx"), None);
        let dir = std::path::Path::new("/data");
        let guid = super::photo_guid(Some("photo"), "/..%2F..%2Fetc%2Fpasswd").unwrap();
        let at = crate::commands::contacts::photo_path(dir, &guid, "../../sig/..");
        assert_eq!(at.parent(), Some(dir.join("faces").as_path()));
        let (id, _) =
            crate::commands::notes::note_part("/note/..%2F..%2Fcookies.json/file").unwrap();
        let safe = crate::media_file_id(&id);
        assert_eq!(safe, "______cookies_json");
    }

    /// The address bar of the interface is not a path: a contact id arrives encoded.
    #[test]
    fn a_percent_encoded_id_comes_back_as_itself() {
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        // What convertFileSrc("photo/<id>", "quince") builds, and what WebKitGTK reads.
        let id = "9C2B1E7A-0F4D-4E25-8A61-3C1D2E4F5A6B";
        assert_eq!(
            photo_guid(Some("localhost"), &format!("/photo%2F{id}")).as_deref(),
            Some(id)
        );
        assert_eq!(
            photo_guid(Some("localhost"), &format!("/photo/{id}")).as_deref(),
            Some(id)
        );
        assert_eq!(
            photo_guid(Some("photo"), &format!("/{id}")).as_deref(),
            Some(id)
        );
        assert_eq!(photo_guid(Some("localhost"), "/other%2Fx"), None);
        assert_eq!(photo_guid(Some("localhost"), "/photo%2F"), None);
        // A note's attachments, as convertFileSrc("note/<id>/preview", "quince") builds them.
        assert!(
            matches!(note_part("/note%2FABC-1%2Fpreview"), Some((ref id, quince_icloud::note_media::Part::Preview)) if id == "ABC-1")
        );
        assert!(matches!(
            note_part("/note%2FABC-1%2Ffile"),
            Some((_, quince_icloud::note_media::Part::File))
        ));
        assert!(note_part("/note%2FABC-1%2Fother").is_none());
        // The list's small picture is its own route, never one that could fetch.
        assert!(note_part("/note%2FABC-1%2Fthumb").is_none());
        assert_eq!(
            crate::commands::notes::note_thumb_part("/note%2FABC-1%2Fthumb").as_deref(),
            Some("ABC-1")
        );
        assert_eq!(
            crate::commands::notes::note_thumb_part("/note%2FABC-1%2Finline"),
            None
        );
        assert_eq!(
            crate::commands::notes::note_thumb_part("/note%2Fa%2Fb%2Fthumb"),
            None
        );
        // Made only from a picture already kept: the one the note draws first, and nothing
        // when none is.
        let dir = std::env::temp_dir().join(format!("skykeep-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(crate::commands::notes::note_thumb_source(&dir, "P-1"), None);
        std::fs::write(dir.join("P-1-preview"), b"x").unwrap();
        std::fs::write(dir.join("P-1-inline"), b"x").unwrap();
        assert_eq!(
            crate::commands::notes::note_thumb_source(&dir, "P-1"),
            Some(dir.join("P-1-inline"))
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(percent_decode("plain-uuid"), "plain-uuid");
        assert_eq!(percent_decode("%zz"), "%zz", "malformed stays as it was");
    }
}
