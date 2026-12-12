# Saving files in the iCloud Drive folder

Skykeep shows iCloud Drive as a folder: mounted in your file manager on Linux, and in File
Explorer on Windows. This page says what happens when a program saves a file there, which
programs' saves are tested, and how.

## What a save does

- **It goes into the same iCloud file.** The file is written over in place, so it keeps its
  identity in iCloud: its shares, the apps on your other devices that follow it, and iCloud's
  version history. A save is never uploaded as a new file with the old one sent to Recently
  Deleted, and never put beside the file as a copy of itself.
- **The last save is the one iCloud has.** Saves made a moment apart, and saves made while the
  one before is still uploading, end with iCloud holding the last of them.
- **A program's own files stay on this computer.** Lock, swap, owner and temporary files never
  go to iCloud: Microsoft Office's `~$…` owner files and `~WRL…tmp` copies, LibreOffice's
  `.~lock.…#`, Vim's `.….swp`, Emacs's `#…#` and `.#…`, Kate's `.….kate-swp`, GLib's
  `.goutputstream-…`, backups ending in `~`, and files ending in `.tmp`, `.part` or
  `.crdownload`.
- **A real conflict keeps both.** If another device saved the file after this computer gave it
  to the program, iCloud refuses the write over its newer version. The other device's file stays
  as it was saved, and this computer's save goes beside it as one file named
  `Name (conflicted copy 2026-12-12 14.05).ext`. Only that refusal makes a conflicted copy:
  Skykeep never decides a conflict from a folder listing, which can be a few seconds behind
  iCloud. A change from another device counts as seen once the program has read it from the
  folder. On Linux, a program that goes on saving the version it had, without opening the other
  device's, saves into that same conflicted copy.
- **A delete waits for the save it may be part of.** Some programs save by deleting the file and
  putting the new one in its place (Excel, KeePass 2). A file deleted in the folder goes to
  iCloud's Recently Deleted two seconds later, unless a new file takes its name first. That new
  file is then the save, and it goes into the same iCloud file.

## The programs tested

Each program's save is replayed call by call, in the order its own source code or its maker's
documentation says it makes them.

| Program | How it saves | Tested on |
|---|---|---|
| Obsidian | Writes the note over in place | Linux, Windows |
| VS Code | Writes the file over in place | Linux, Windows |
| gedit, GNOME Text Editor | Writes `.goutputstream-…`, then renames it over the file | Linux |
| Kate | Keeps `.name.kate-swp` while edits are unsaved, then writes the file in place | Linux |
| KeePassXC | Writes `name.XXXXXX`, then renames it over the file | Linux, Windows |
| KeePassXC, with "Safely save database files" off | Deletes the file, then moves a new one in from the system's temporary folder | Linux, Windows |
| KeePass 2 | Writes `name.tmp`, deletes the file, then renames `name.tmp` to it | Linux, Windows |
| KeePass 2, with Transactional NTFS | Moves a new file in over the file from `%TEMP%` | Windows |
| Vim | Renames the file to `name~`, writes a new one, then deletes `name~` | Linux |
| Emacs | Renames the file to `name~` on the first save and keeps it, then writes in place | Linux |
| LibreOffice | Writes `lu….tmp` in the same folder, then renames it over the file | Linux, Windows |
| JetBrains IDEs | Copies the file to `name~`, writes the file in place, then deletes the copy | Linux, Windows |
| Microsoft Word | Writes `~WRD….tmp`, renames the document to `~WRL….tmp`, then renames the new one in | Linux (Wine), Windows |
| Microsoft Excel | Writes a temporary file with no extension, deletes the workbook, then renames the temporary file | Linux (Wine), Windows |
| .NET programs | `File.Replace`, with and without a backup file | Windows |

The exact calls, and where each sequence comes from, are in
[`crates/quince-vfs/tests/patterns/mod.rs`](../crates/quince-vfs/tests/patterns/mod.rs).

## How it is tested

The tests replay each program's session against a stand-in for iCloud
([`patterns/apple.rs`](../crates/quince-vfs/tests/patterns/apple.rs)). It keeps every file's id,
version and bytes, and it refuses a write over a version that is no longer the file's, as iCloud
does. Its writes can take seconds, and its folder listing can lag behind them.

- **Linux:** [`crates/quince-vfs/tests/saves.rs`](../crates/quince-vfs/tests/saves.rs) mounts the
  folder through FUSE and makes each program's system calls in it. Each program opens the
  document, keeps it open past the point a lock file would be uploaded, saves three times 700 ms
  apart while each write to iCloud takes 1.5 s, and closes it. Obsidian is also replayed saving
  20 times, 700 ms apart, with each write taking 2.5 s and the listing 3 s behind. A new
  document saved again during its first upload is replayed too.
- **Windows:**
  [`crates/quince-vfs/tests/cloud_windows.rs`](../crates/quince-vfs/tests/cloud_windows.rs)
  registers a real cloud folder through the Cloud Files API, the system OneDrive uses. Another
  process makes each program's calls, as programs reach the folder. The saves are also replayed
  after Skykeep restarts, with the document's bytes already on the computer.

After every session, the tests check:

- iCloud has the document once, under its original id, with the last save's bytes;
- iCloud was asked only to write that file over, never to upload, rename or delete anything;
- iCloud never refused a write, so no save was taken for someone else's change;
- the folder on the computer lists what iCloud has, plus only the files the program keeps beside
  the document on purpose (Emacs's backup).

For LibreOffice, Word and KeePass 2 (and Obsidian on Linux), another device also saves the
document after the program opened it, and that save reaches this computer before the program
saves. The tests check that there is exactly one conflicted copy, holding the program's save, and
that the other device's file was never written over, renamed or deleted. On Linux, Obsidian then
saves twice more, and both saves must go into that same copy.

The Linux tests run in the Rust job of [CI](../.github/workflows/ci.yml) and in the
[full gate](../.github/workflows/gate.yml), on Ubuntu with FUSE. The Windows tests run in the
`explorer` job of the [Windows build](../.github/workflows/windows.yml), which every release
runs. To run them yourself:

```sh
cargo test -p quince-vfs --test saves                                # Linux, needs /dev/fuse
cargo test -p quince-vfs --test cloud_windows -- --test-threads=1    # Windows
```

## Limits

- A file deleted and then made again under the same name within two seconds is taken as a save
  of that file.
- If Skykeep stops in the two seconds after a delete (on Linux, only if it is stopped without
  warning), the delete is not made, and the file is still in iCloud.
- On Windows, a file saved while Skykeep isn't running goes to iCloud when Skykeep starts. A
  program that writes the file in place saves into the same iCloud file. A program that saves by
  putting a new file in its place (renamed or moved over it) leaves nothing on the disk that says
  which iCloud file it replaced. If iCloud has a file with that name, both are kept.
- On Windows, a program that writes a file over in place (as Obsidian and VS Code do) after
  another device's save of it has reached this computer, without opening it again first, saves
  over that device's version. Windows fetches the file's bytes for the program's own write, and
  Skykeep can't tell that from the program reading it. Programs that put a new file in its
  place, rename it away or delete it first (Word, Excel, LibreOffice, KeePass) keep both.
- On Windows, two cases are not yet covered by these tests: a program saving again under the
  original name after a conflicted copy was made, without reading the file first; and a second
  `File.Replace` save onto the same backup file.
