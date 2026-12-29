//! Files handed to the system: a download revealed, an attachment opened.

use crate::state::{downloads, UiResult};
use crate::timing;
use std::path::PathBuf;

/// Show a file the app saved in its folder, in the file manager, chosen: a "Saved to
/// Downloads" toast's Show in Folder. Only a file in Downloads — what the app itself saves
/// there — never any other path the page might name.
#[tauri::command]
pub(crate) async fn download_reveal(path: String, app: tauri::AppHandle) -> UiResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let downloads = downloads(&app)?;
    let downloads = std::fs::canonicalize(&downloads).map_err(|e| e.to_string())?;
    let file =
        std::fs::canonicalize(&path).map_err(|_| "That file isn’t there any more.".to_string())?;
    if !file.starts_with(&downloads) {
        return Err("Only a file in Downloads can be shown.".into());
    }
    // A file on a network share canonicalises to `\\?\UNC\server\share\…`, which the
    // shell cannot select (the opener plugin shortens `\\?\C:\…` itself, but not this), so
    // only its spelling changes for Explorer, after the containment check above.
    #[cfg(windows)]
    let file = shell_unc(&file);
    app.opener()
        .reveal_item_in_dir(&file)
        .map_err(|e| e.to_string())
}

/// `path` as the Windows shell reads it: a verbatim UNC path (`\\?\UNC\server\share\a`)
/// spelt as an ordinary one (`\\server\share\a`); any other path as it is. Only for a path
/// `std::fs::canonicalize` gave back, which has no `.` or `..` left in it.
#[cfg(windows)]
fn shell_unc(path: &std::path::Path) -> std::path::PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return path.to_path_buf();
    };
    let Prefix::VerbatimUNC(server, share) = prefix.kind() else {
        return path.to_path_buf();
    };
    let mut unc = std::ffi::OsString::from(r"\\");
    unc.push(server);
    unc.push(r"\");
    unc.push(share);
    let mut out = std::path::PathBuf::from(unc);
    out.extend(parts.filter(|part| matches!(part, Component::Normal(_))));
    out
}

#[cfg(all(test, windows))]
mod shell_unc_tests {
    use super::shell_unc;
    use std::path::{Path, PathBuf};

    /// A download on a network share is handed to Explorer as an ordinary UNC path, every
    /// folder kept; a local file and a share already spelt plainly are left alone.
    #[test]
    fn a_verbatim_unc_path_is_spelt_for_the_shell() {
        assert_eq!(
            shell_unc(Path::new(r"\\?\UNC\nas\home\Downloads\Skykeep\a b.jpg")),
            PathBuf::from(r"\\nas\home\Downloads\Skykeep\a b.jpg")
        );
        assert_eq!(
            shell_unc(Path::new(r"\\?\UNC\nas\home\a.txt"))
                .to_str()
                .unwrap(),
            r"\\nas\home\a.txt"
        );
        for kept in [
            r"\\?\C:\Users\me\Downloads\a.txt",
            r"C:\Users\me\Downloads\a.txt",
            r"\\nas\home\a.txt",
        ] {
            assert_eq!(shell_unc(Path::new(kept)), PathBuf::from(kept), "{kept}");
        }
    }
}

/// The attachment saved in `dir` by an earlier open: the one whole file there.
pub(crate) async fn saved_attachment(dir: &std::path::Path) -> Option<PathBuf> {
    let mut entries = tokio::fs::read_dir(dir).await.ok()?;
    let mut found = None;
    while let Ok(Some(entry)) = entries.next_entry().await {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if !entry.file_type().await.is_ok_and(|t| t.is_file()) || found.is_some() {
            return None;
        }
        found = Some(entry.path());
    }
    found
}

/// A saved attachment handed to the app this computer uses for it — or, if it is a program,
/// a script or a launcher, shown in its folder instead: opening it would run it, and a shared
/// note can carry one from anyone.
pub(crate) async fn hand_over_attachment(
    app: &tauri::AppHandle,
    path: &std::path::Path,
) -> UiResult<()> {
    use tauri_plugin_opener::OpenerExt;
    use tokio::io::AsyncReadExt;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // What `runs_code` reads of a file: its first bytes.
    let mut head = Vec::with_capacity(64);
    tokio::fs::File::open(path)
        .await
        .map_err(|e| e.to_string())?
        .take(64)
        .read_to_end(&mut head)
        .await
        .map_err(|e| e.to_string())?;
    timing::mark("attachment handed over");
    if runs_code(&name, &head) {
        return app
            .opener()
            .reveal_item_in_dir(path)
            .map_err(|e| e.to_string());
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
use quince_backup::names::free_path;

/// Whether opening this file would run it rather than show it: a program, a script, a
/// launcher or an installer, by its name or by what its first bytes say it is.
pub(crate) fn runs_code(name: &str, bytes: &[u8]) -> bool {
    const RUN: &[&str] = &[
        // Linux
        "desktop",
        "kdelnk",
        "sh",
        "bash",
        "zsh",
        "csh",
        "ksh",
        "fish",
        "run",
        "bin",
        "out",
        "elf",
        "so",
        "appimage",
        "flatpak",
        "flatpakref",
        "flatpakrepo",
        "snap",
        "deb",
        "rpm",
        "pkg",
        "py",
        "pyw",
        "pyc",
        "pyz",
        "pyzw",
        "pl",
        "rb",
        "php",
        "lua",
        "tcl",
        "jar",
        "jnlp",
        "class",
        // Windows
        "exe",
        "com",
        "scr",
        "pif",
        "ahk",
        "wsb",
        "xlsb",
        "msi",
        "msix",
        "msp",
        "msc",
        "appx",
        "bat",
        "cmd",
        "ps1",
        "psm1",
        "psd1",
        "vbs",
        "vbe",
        "js",
        "jse",
        "wsf",
        "wsh",
        "ws",
        "hta",
        "cpl",
        "inf",
        "reg",
        "lnk",
        "url",
        "scf",
        "chm",
        "application",
        "appref-ms",
        "gadget",
        "library-ms",
        "settingcontent-ms",
        "dll",
        "sys",
        "iso",
        "img",
        "vhd",
        "vhdx",
        "appxbundle",
        "msixbundle",
        "appinstaller",
        "search-ms",
        "searchconnector-ms",
        "diagcab",
        "rdp",
        "website",
        "wsc",
        "sct",
        "msh",
        "msh1",
        "msh2",
        "mshxml",
        "msh1xml",
        "msh2xml",
        "ps1xml",
        "ps2",
        "ps2xml",
        "psc1",
        "psc2",
        "vb",
        "grp",
        "hlp",
        "ins",
        "isp",
        "theme",
        "themepack",
        "deskthemepack",
        "cab",
        "xbap",
        "jsx",
        // Office documents that carry macros or add-ins, and OneNote's (a favourite carrier)
        "docm",
        "dotm",
        "xlsm",
        "xltm",
        "xlam",
        "xla",
        "xll",
        "pptm",
        "potm",
        "ppsm",
        "ppam",
        "sldm",
        "one",
        "onepkg",
        "onetoc2",
        "mdb",
        "mde",
        "accde",
        "ade",
        "adp",
        "mam",
        "mda",
        // Pages a browser runs from the disk, with their scripts
        "html",
        "htm",
        "xhtml",
        "xht",
        "shtml",
        "mht",
        "mhtml",
        "svg",
        "svgz",
        // macOS
        "app",
        "command",
        "tool",
        "workflow",
        "scpt",
        "terminal",
        "webloc",
        "inetloc",
        "dmg",
        "mpkg",
    ];
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    RUN.contains(&ext.as_str())
        || bytes.starts_with(b"#!")
        || bytes.starts_with(b"\x7fELF")
        || bytes.starts_with(b"MZ")
        || bytes.starts_with(b"[Desktop Entry]")
        || bytes.starts_with(&[0xCF, 0xFA, 0xED, 0xFE])
        || bytes.starts_with(&[0xCA, 0xFE, 0xBA, 0xBE])
}

#[cfg(test)]
mod tests {

    /// A long name is cut to fit every disk, counted in bytes as Linux counts them, and keeps
    /// its extension: 120 characters of it dropped ".pdf", and 120 CJK characters or emoji,
    /// with " 2" and ".part" added on the way, were over ext4's 255 bytes and failed to save.
    #[test]
    fn a_long_name_keeps_its_extension_and_fits_the_disk() {
        use crate::attachment_name;
        for given in [
            format!("{}.pdf", "a".repeat(200)),
            format!("{}.pdf", "\u{6f22}".repeat(100)),
            format!("{}.pdf", "\u{1f600}".repeat(64)),
        ] {
            let name = attachment_name(Some(&given), "A");
            assert!(name.ends_with(".pdf"), "{name}");
            assert!(name.len() <= 120, "{} bytes: {name}", name.len());
            assert!(format!("{name} 99.part").len() <= 255);
        }
        // Short names, and the parts of one that look like an extension and are not, as before.
        assert_eq!(
            attachment_name(Some("Report 2026.pdf"), "A"),
            "Report 2026.pdf"
        );
        let plain = attachment_name(Some(&format!("{}.v2 final draft", "b".repeat(150))), "A");
        assert!(plain.len() <= 120 && plain.starts_with('b'), "{plain}");
    }

    /// The number a second copy takes goes before the whole extension, as a browser puts it:
    /// "archive.tar.gz" was saved as "archive.tar 2.gz", and "v1.2 notes" as "v1 2.2 notes".
    #[test]
    fn a_second_copy_is_numbered_before_its_extension() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["archive.tar.gz", "v1.2 notes", "Report.pdf", "Makefile"] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let next = |n: &str| {
            super::free_path(dir.path(), n)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        };
        assert_eq!(next("archive.tar.gz"), "archive 2.tar.gz");
        assert_eq!(next("v1.2 notes"), "v1.2 notes 2");
        assert_eq!(next("Report.pdf"), "Report 2.pdf");
        assert_eq!(next("Makefile"), "Makefile 2");
        assert_eq!(next("new.txt"), "new.txt");
    }

    /// A shared note's attachment is saved under a plain name in its own folder, whatever its
    /// sender called it, and a program in one is shown in its folder, never run.
    #[test]
    fn a_note_attachment_cannot_escape_or_run() {
        use super::runs_code;
        use crate::attachment_name;
        for (given, want) in [
            (Some("Report.pdf"), "Report.pdf"),
            (Some("../../.bashrc"), "bashrc"),
            (Some("..\\..\\x.txt"), "x.txt"),
            (Some("C:evil.txt"), "Cevil.txt"),
            (Some(".hidden"), "hidden"),
            (Some("invoice\u{202E}fdp.exe"), "invoicefdp.exe"),
            (Some("a\nb\0c.pdf"), "abc.pdf"),
            (Some("CON.txt"), "_CON.txt"),
            (Some("com1"), "_com1"),
            (Some("trailing. . "), "trailing"),
            (Some("/"), "Attachment ABC"),
            (Some(".."), "Attachment ABC"),
            (None, "Attachment ABC"),
        ] {
            let name = attachment_name(given, "ABC");
            assert_eq!(name, want, "{given:?}");
            let dir = std::path::Path::new("/data/note-files/ABC");
            assert_eq!(dir.join(&name).parent(), Some(dir), "{given:?}");
        }
        assert!(attachment_name(Some(&"x".repeat(1000)), "A").len() <= 120);
        for runs in [
            "evil.desktop",
            "x.SH",
            "setup.exe",
            "a.pdf.jar",
            "Run.AppImage",
            "s.lnk",
            "invoice.one",
            "budget.xlsm",
            "letter.docm",
            "deck.pptm",
            "addin.xll",
            "q.search-ms",
            "q.searchConnector-ms",
            "fix.diagcab",
            "office.rdp",
            "app.appinstaller",
            "app.msix",
            "app.appx",
            "lib.library-ms",
            "go.url",
            "go.website",
            "s.settingcontent-ms",
            "page.hta",
            "page.html",
            "image.svg",
        ] {
            assert!(runs_code(runs, b"%PDF-"), "{runs}");
        }
        assert!(runs_code("notes.txt", b"#!/bin/sh\nrm -rf ~"));
        assert!(runs_code("photo.jpg", b"\x7fELF\x02\x01"));
        assert!(runs_code("Attachment 1", b"[Desktop Entry]\nExec=sh"));
        assert!(!runs_code("Report.pdf", b"%PDF-1.7"));
        assert!(!runs_code("IMG_0001.HEIC", b"\0\0\0\x18ftypheic"));
    }
}
