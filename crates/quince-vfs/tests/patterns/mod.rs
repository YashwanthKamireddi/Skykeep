//! How programs save a document, call by call, as each one's own source code or its maker's
//! documentation says it does: the saves the Drive folder must keep as one file at Apple, its id
//! and version history kept, with nothing of the program's own scratch reaching iCloud. Replayed
//! by the Linux folder's test (saves.rs, through FUSE) and the Windows folder's (cloud_windows.rs,
//! through the Cloud Files API), each with the platform's own file system calls, so every save
//! arrives exactly as it would from the program itself.
//!
//! Where each sequence comes from (read 12 Dec 2026):
//! - Obsidian 1.15.1, app.js `FileSystemAdapter.write`: `fs.promises.writeFile(path, text)`, the
//!   note opened "w" (made, or cut to nothing) and written in place, again as it is typed in.
//! - VS Code, src/vs/platform/files/node/diskFileSystemProvider.ts: opened "w" on Linux; on
//!   Windows opened "r+" and cut to nothing (ftruncate), so the file itself stays.
//! - gedit and GNOME Text Editor, GLib's g_file_replace (gio/glocalfileoutputstream.c): written
//!   to `.goutputstream-XXXXXX`, flushed to disk, renamed over the file.
//! - Kate, KTextEditor (src/swapfile/kateswapfile.cpp, src/buffer/katetextbuffer.cpp): unsaved
//!   edits kept in `.<name>.kate-swp` beside the file; the file written in place; the swap file
//!   removed once saved.
//! - KeePassXC, src/core/Database.cpp `performSave`: by default (Safely save database files)
//!   QSaveFile, `<name>.XXXXXX` renamed over the file; with that setting off, the file deleted
//!   and a temporary file from the system's temporary folder moved in (copied where that folder
//!   is on another disk, as /tmp is).
//! - KeePass 2, KeePassLib/Serialization/FileTransactionEx.cs `CommitWriteTransaction`: written
//!   to `<name>.tmp`, the file deleted, `<name>.tmp` renamed to it; on Windows, with
//!   Transactional NTFS, moved in over the file from %TEMP% instead (KeePass_TxF_*.tmp).
//! - Vim, `:help 'backupcopy'` (default "auto": by renaming where it can) and `'writebackup'`:
//!   its `4913` probe made and deleted, the file renamed to `<name>~`, written anew and flushed,
//!   the backup deleted; `.<name>.swp` beside it while it is open.
//! - Emacs, the manual's Backup Copies (`backup-by-copying` nil) and Auto Save: the first save of
//!   a visit renames the file to `<name>~` and writes it anew, the backup kept; later saves write
//!   in place; `#<name>#` auto-saves and the `.#<name>` lock beside it.
//! - LibreOffice, sfx2/source/doc/docfile.cxx (TempFileNextToLocalFile, `osl::File::replace`):
//!   written to `lu…tmp` in the document's folder and renamed over it; `.~lock.<name>#` beside it
//!   while it is open.
//! - JetBrains IDEs, intellij-community SafeFileOutputStream: the file copied to `<name>~`,
//!   written in place and flushed, the copy deleted.
//! - Microsoft Word, Microsoft Support "Description of how Word creates temporary files": written
//!   to `~WRDnnnn.tmp`, the document renamed to `~WRLnnnn.tmp` (kept until it is closed), the new
//!   one renamed to its name; the owner file `~$` + its name beside it while it is open.
//! - Microsoft Excel, Microsoft Support "Description of the way that Excel saves files": written
//!   to a temporary file with a random 8-character name and no extension, the original deleted,
//!   the temporary file renamed to it; the owner file `~$` + its name while it is open.
//! - .NET's File.Replace, as .NET programs save: ReplaceFileW, with or without a backup. Windows.

#![allow(dead_code)] // Each platform's test replays the sessions its system has.

pub mod apple;

use std::path::Path;
use std::time::Duration;

/// One call a program makes, or its own pause between two.
#[derive(Clone, Debug)]
pub enum Step {
    /// Read whole, as a program opening the document does.
    Read(String),
    /// Written whole, in one of the ways programs write (`How`).
    Write(String, Vec<u8>, How),
    /// Renamed, over whatever has the new name: rename(2) on Linux, MoveFileExW with
    /// MOVEFILE_REPLACE_EXISTING on Windows.
    Rename(String, String),
    /// Deleted.
    Delete(String),
    /// Copied, the copy made or cut to nothing first (Java's Files.copy, CopyFileExW).
    Copy(String, String),
    /// Moved in from the system's temporary folder, outside the Drive folder: a rename where both
    /// are on one disk (Windows), a copy where they are not (/tmp on Linux), as Qt's QFile::rename
    /// falls back to.
    MoveIn(Vec<u8>, String),
    /// ReplaceFileW(replaced, replacement, backup), as .NET's File.Replace calls it. Windows only.
    ReplaceFile {
        replaced: String,
        replacement: String,
        backup: Option<String>,
    },
    /// The program's own pause.
    Pause(Duration),
}

/// How a program writes a file whole.
#[derive(Clone, Copy, Debug)]
pub enum How {
    /// open(O_WRONLY | O_CREAT | O_TRUNC), write, close: Node's fs.writeFile, C's fopen "w";
    /// CREATE_ALWAYS on Windows.
    Truncate,
    /// The same, flushed to the disk (fsync) before it is closed.
    TruncateSynced,
    /// Opened as it is ("r+"), cut to nothing (ftruncate), written: VS Code on Windows.
    OpenThenCut,
    /// Made where nothing is (O_CREAT | O_EXCL), written, flushed, closed: a temporary file.
    Fresh,
}

/// A program's whole time with one document: opening it, saving it, closing it.
pub struct Session {
    /// The program, as people know it.
    pub app: &'static str,
    /// The document.
    pub doc: &'static str,
    pub open: Vec<Step>,
    /// Each save's calls, in order.
    pub saves: Vec<Vec<Step>>,
    /// The document's contents once each save is done.
    pub saved: Vec<Vec<u8>>,
    pub close: Vec<Step>,
    /// Files it leaves beside the document on purpose, on this computer only.
    pub kept_here: Vec<String>,
}

impl Session {
    fn new(app: &'static str, doc: &'static str) -> Session {
        Session {
            app,
            doc,
            open: vec![Step::Read(doc.into())],
            saves: Vec::new(),
            saved: Vec::new(),
            close: Vec::new(),
            kept_here: Vec::new(),
        }
    }

    /// A save `steps` makes of `bytes`.
    fn save(&mut self, bytes: Vec<u8>, steps: Vec<Step>) {
        self.saved.push(bytes);
        self.saves.push(steps);
    }

    /// The bytes of save `n` (from 1): each save different, and of a different length, so what
    /// Apple ends with says which save it is.
    fn body(&self, n: usize) -> Vec<u8> {
        format!("{} save {n}\n{}", self.app, "typed ".repeat(n)).into_bytes()
    }
}

/// A session's maker: the session saving that many times.
pub type Maker = fn(usize) -> Session;

/// Every session there is, by name, so another process can be told which one to replay.
pub const SESSIONS: &[(&str, Maker)] = &[
    ("obsidian", obsidian),
    ("vscode", vscode),
    ("gedit", gedit),
    ("kate", kate),
    ("keepassxc", keepassxc),
    ("keepassxc-unsafe", keepassxc_unsafe),
    ("keepass2", keepass2),
    ("keepass2-txf", keepass2_txf),
    ("vim", vim),
    ("emacs", emacs),
    ("libreoffice", libreoffice),
    ("jetbrains", jetbrains),
    ("word", word),
    ("excel", excel),
    ("dotnet-replace", dotnet_replace),
    ("dotnet-replace-backup", dotnet_replace_backup),
];

/// The session called `name`, saving `saves` times.
pub fn session(name: &str, saves: usize) -> Session {
    let (_, make) = SESSIONS
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("no session {name}"));
    make(saves)
}

/// Obsidian: the note written in place, every save.
pub fn obsidian(saves: usize) -> Session {
    let mut s = Session::new("Obsidian", "Daily note.md");
    for n in 1..=saves {
        let b = s.body(n);
        s.save(b.clone(), vec![Step::Write(s.doc.into(), b, How::Truncate)]);
    }
    s
}

/// VS Code: written in place ("w" on Linux, "r+" and cut on Windows).
pub fn vscode(saves: usize) -> Session {
    let mut s = Session::new("VS Code", "README.md");
    let how = if cfg!(windows) {
        How::OpenThenCut
    } else {
        How::Truncate
    };
    for n in 1..=saves {
        let b = s.body(n);
        s.save(b.clone(), vec![Step::Write(s.doc.into(), b, how)]);
    }
    s
}

/// gedit / GNOME Text Editor: GLib's temporary file renamed over the file.
pub fn gedit(saves: usize) -> Session {
    let mut s = Session::new("gedit", "todo.txt");
    for n in 1..=saves {
        let b = s.body(n);
        let tmp = format!(".goutputstream-{n:06X}");
        s.save(
            b.clone(),
            vec![
                Step::Write(tmp.clone(), b, How::Fresh),
                Step::Rename(tmp, s.doc.into()),
            ],
        );
    }
    s
}

/// Kate: its swap file beside the document while edits are unsaved, the document written in
/// place, the swap file removed once it is saved (and made again by the next edit).
pub fn kate(saves: usize) -> Session {
    let mut s = Session::new("Kate", "plan.txt");
    let swap = String::from(".plan.txt.kate-swp");
    s.open.push(Step::Write(
        swap.clone(),
        b"Kate Swap File 2.0".to_vec(),
        How::Truncate,
    ));
    for n in 1..=saves {
        let b = s.body(n);
        let mut steps = vec![
            Step::Write(s.doc.into(), b.clone(), How::Truncate),
            Step::Delete(swap.clone()),
        ];
        if n < saves {
            steps.push(Step::Write(
                swap.clone(),
                b"Kate Swap File 2.0".to_vec(),
                How::Truncate,
            ));
        }
        s.save(b, steps);
    }
    s
}

/// KeePassXC with Safely save database files on (its default): QSaveFile.
pub fn keepassxc(saves: usize) -> Session {
    let mut s = Session::new("KeePassXC", "Passwords.kdbx");
    for n in 1..=saves {
        let b = s.body(n);
        let tmp = format!("Passwords.kdbx.Kx{n:04}");
        s.save(
            b.clone(),
            vec![
                Step::Write(tmp.clone(), b, How::Fresh),
                Step::Rename(tmp, s.doc.into()),
            ],
        );
    }
    s
}

/// KeePassXC with Safely save database files off (what it suggests for cloud folders): the
/// file deleted, its temporary file moved in.
pub fn keepassxc_unsafe(saves: usize) -> Session {
    let mut s = Session::new("KeePassXC (Safely save off)", "Passwords.kdbx");
    for n in 1..=saves {
        let b = s.body(n);
        s.save(
            b.clone(),
            vec![Step::Delete(s.doc.into()), Step::MoveIn(b, s.doc.into())],
        );
    }
    s
}

/// KeePass 2 without Transactional NTFS (Linux under Mono; Windows drives without it): written
/// to `<name>.tmp`, the file deleted, the temporary file renamed to it.
pub fn keepass2(saves: usize) -> Session {
    let mut s = Session::new("KeePass 2", "Passwords.kdbx");
    let tmp = String::from("Passwords.kdbx.tmp");
    for n in 1..=saves {
        let b = s.body(n);
        s.save(
            b.clone(),
            vec![
                Step::Write(tmp.clone(), b, How::Fresh),
                Step::Delete(s.doc.into()),
                Step::Rename(tmp.clone(), s.doc.into()),
            ],
        );
    }
    s
}

/// KeePass 2 on Windows with Transactional NTFS: its file moved in over the database from
/// %TEMP% (the transaction itself is not made here; the move it commits is).
pub fn keepass2_txf(saves: usize) -> Session {
    let mut s = Session::new("KeePass 2 (TxF)", "Passwords.kdbx");
    for n in 1..=saves {
        let b = s.body(n);
        s.save(b.clone(), vec![Step::MoveIn(b, s.doc.into())]);
    }
    s
}

/// Vim with its defaults.
pub fn vim(saves: usize) -> Session {
    let mut s = Session::new("Vim", "notes.txt");
    let (swap, backup) = (String::from(".notes.txt.swp"), String::from("notes.txt~"));
    s.open.push(Step::Write(
        swap.clone(),
        b"b0VIM 9.1".to_vec(),
        How::Truncate,
    ));
    for n in 1..=saves {
        let b = s.body(n);
        s.save(
            b.clone(),
            vec![
                Step::Write(String::from("4913"), Vec::new(), How::Fresh),
                Step::Delete(String::from("4913")),
                Step::Rename(s.doc.into(), backup.clone()),
                Step::Write(s.doc.into(), b, How::TruncateSynced),
                Step::Delete(backup.clone()),
            ],
        );
    }
    s.close.push(Step::Delete(swap));
    s
}

/// Emacs with its defaults.
pub fn emacs(saves: usize) -> Session {
    let mut s = Session::new("Emacs", "journal.org");
    let (lock, auto, backup) = (
        String::from(".#journal.org"),
        String::from("#journal.org#"),
        String::from("journal.org~"),
    );
    s.open.push(Step::Write(
        lock.clone(),
        b"me@laptop.4242".to_vec(),
        How::Truncate,
    ));
    for n in 1..=saves {
        let b = s.body(n);
        let mut steps = vec![Step::Write(auto.clone(), b.clone(), How::Truncate)];
        if n == 1 {
            steps.push(Step::Rename(s.doc.into(), backup.clone()));
        }
        steps.push(Step::Write(s.doc.into(), b.clone(), How::TruncateSynced));
        steps.push(Step::Delete(auto.clone()));
        s.save(b, steps);
    }
    s.close.push(Step::Delete(lock));
    if saves > 0 {
        s.kept_here.push(backup);
    }
    s
}

/// LibreOffice.
pub fn libreoffice(saves: usize) -> Session {
    let mut s = Session::new("LibreOffice", "Report.odt");
    let lock = String::from(".~lock.Report.odt#");
    s.open.push(Step::Write(
        lock.clone(),
        b"me,laptop,me,12.12.2026 12:00,file:///me;".to_vec(),
        How::Truncate,
    ));
    for n in 1..=saves {
        let b = s.body(n);
        let tmp = format!("lu4242{n:04}x.tmp");
        s.save(
            b.clone(),
            vec![
                Step::Write(tmp.clone(), b, How::Fresh),
                Step::Rename(tmp, s.doc.into()),
            ],
        );
    }
    s.close.push(Step::Delete(lock));
    s
}

/// IntelliJ IDEA, PyCharm and the other JetBrains IDEs, with safe write.
pub fn jetbrains(saves: usize) -> Session {
    let mut s = Session::new("JetBrains IDEs", "Main.kt");
    let backup = String::from("Main.kt~");
    for n in 1..=saves {
        let b = s.body(n);
        s.save(
            b.clone(),
            vec![
                Step::Copy(s.doc.into(), backup.clone()),
                Step::Write(s.doc.into(), b, How::TruncateSynced),
                Step::Delete(backup.clone()),
            ],
        );
    }
    s
}

/// Microsoft Word.
pub fn word(saves: usize) -> Session {
    let mut s = Session::new("Microsoft Word", "Report.docx");
    let owner = String::from("~$port.docx");
    s.open
        .push(Step::Write(owner.clone(), b"me".to_vec(), How::Truncate));
    for n in 1..=saves {
        let b = s.body(n);
        let (wrd, wrl) = (format!("~WRD{n:04}.tmp"), format!("~WRL{n:04}.tmp"));
        s.save(
            b.clone(),
            vec![
                Step::Write(wrd.clone(), b, How::Fresh),
                Step::Rename(s.doc.into(), wrl.clone()),
                Step::Rename(wrd, s.doc.into()),
            ],
        );
        s.close.push(Step::Delete(wrl));
    }
    s.close.push(Step::Delete(owner));
    s
}

/// Microsoft Excel.
pub fn excel(saves: usize) -> Session {
    let mut s = Session::new("Microsoft Excel", "Budget.xlsx");
    let owner = String::from("~$Budget.xlsx");
    s.open
        .push(Step::Write(owner.clone(), b"me".to_vec(), How::Truncate));
    for n in 1..=saves {
        let b = s.body(n);
        let tmp = format!("CEDD{:04X}", 0x4100 + n);
        s.save(
            b.clone(),
            vec![
                Step::Write(tmp.clone(), b, How::Fresh),
                Step::Delete(s.doc.into()),
                Step::Rename(tmp, s.doc.into()),
            ],
        );
    }
    s.close.push(Step::Delete(owner));
    s
}

/// A .NET program saving with File.Replace, no backup.
pub fn dotnet_replace(saves: usize) -> Session {
    let mut s = Session::new(".NET File.Replace", "settings.json");
    for n in 1..=saves {
        let b = s.body(n);
        let new = String::from("settings.json.new");
        s.save(
            b.clone(),
            vec![
                Step::Write(new.clone(), b, How::Fresh),
                Step::ReplaceFile {
                    replaced: s.doc.into(),
                    replacement: new,
                    backup: None,
                },
            ],
        );
    }
    s
}

/// A .NET program saving with File.Replace and a backup beside it: the old file becomes the
/// backup, a file of its own.
pub fn dotnet_replace_backup(saves: usize) -> Session {
    let mut s = dotnet_replace(saves);
    s.app = ".NET File.Replace with a backup";
    for steps in &mut s.saves {
        for step in steps.iter_mut() {
            if let Step::ReplaceFile { backup, .. } = step {
                *backup = Some(String::from("settings.json.bak"));
            }
        }
    }
    s
}

/// The sessions a platform's file system has.
pub fn here() -> Vec<&'static str> {
    SESSIONS
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| {
            cfg!(windows)
                || !matches!(
                    *n,
                    "keepass2-txf" | "dotnet-replace" | "dotnet-replace-backup"
                )
        })
        .collect()
}

/// Each step made in `dir`, as the program makes it. A step the file system refuses panics,
/// naming it: the program's save would have failed there.
pub fn replay(dir: &Path, steps: &[Step]) {
    for step in steps {
        if let Err(e) = make(dir, step) {
            panic!("{step:?} in {}: {e}", dir.display());
        }
    }
}

fn make(dir: &Path, step: &Step) -> std::io::Result<()> {
    use std::io::Write;
    match step {
        Step::Read(name) => std::fs::read(dir.join(name)).map(drop),
        Step::Write(name, bytes, how) => {
            let mut options = std::fs::OpenOptions::new();
            match how {
                How::Truncate | How::TruncateSynced => {
                    options.write(true).create(true).truncate(true);
                }
                How::OpenThenCut => {
                    options.read(true).write(true);
                }
                How::Fresh => {
                    options.write(true).create_new(true);
                }
            }
            let mut file = options.open(dir.join(name))?;
            if matches!(how, How::OpenThenCut) {
                file.set_len(0)?;
            }
            file.write_all(bytes)?;
            if matches!(how, How::TruncateSynced | How::Fresh) {
                file.sync_all()?;
            }
            Ok(())
        }
        Step::Rename(from, to) => std::fs::rename(dir.join(from), dir.join(to)),
        Step::Delete(name) => std::fs::remove_file(dir.join(name)),
        Step::Copy(from, to) => std::fs::copy(dir.join(from), dir.join(to)).map(drop),
        Step::MoveIn(bytes, to) => {
            let outside =
                std::env::temp_dir().join(format!("skykeep-moved-in-{}-{to}", std::process::id()));
            std::fs::write(&outside, bytes)?;
            match std::fs::rename(&outside, dir.join(to)) {
                Ok(()) => Ok(()),
                // Another disk: copied, then the temporary file let go of.
                Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                    std::fs::copy(&outside, dir.join(to))?;
                    std::fs::remove_file(&outside)
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&outside);
                    Err(e)
                }
            }
        }
        Step::ReplaceFile {
            replaced,
            replacement,
            backup,
        } => replace_file(
            &dir.join(replaced),
            &dir.join(replacement),
            backup.as_ref().map(|b| dir.join(b)).as_deref(),
        ),
        Step::Pause(d) => {
            std::thread::sleep(*d);
            Ok(())
        }
    }
}

#[cfg(windows)]
fn replace_file(replaced: &Path, replacement: &Path, backup: Option<&Path>) -> std::io::Result<()> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACE_FILE_FLAGS};
    let (a, b) = (
        HSTRING::from(replaced.as_os_str()),
        HSTRING::from(replacement.as_os_str()),
    );
    // SAFETY: path strings alive for the call; no exclusions, nothing reserved.
    let done = unsafe {
        match backup {
            Some(c) => ReplaceFileW(
                &a,
                &b,
                &HSTRING::from(c.as_os_str()),
                REPLACE_FILE_FLAGS(0),
                None,
                None,
            ),
            None => ReplaceFileW(&a, &b, PCWSTR::null(), REPLACE_FILE_FLAGS(0), None, None),
        }
    };
    done.map_err(|e| std::io::Error::from_raw_os_error(e.code().0 & 0xFFFF))
}

#[cfg(not(windows))]
fn replace_file(_: &Path, _: &Path, _: Option<&Path>) -> std::io::Result<()> {
    Err(std::io::Error::other("ReplaceFileW is Windows' own"))
}
