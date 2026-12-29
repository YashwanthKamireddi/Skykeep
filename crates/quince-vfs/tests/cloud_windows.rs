//! iCloud Drive in File Explorer, on a real Windows: a cloud folder registered under the user's
//! profile with a stand-in for Apple behind it, listed and read by another process, as Explorer
//! and every other app reach it. The sizes are the ones that broke other clients: none, one byte,
//! either side of a 4 KB block (Nextcloud #10845), and across our 4 MB pieces. A name Windows
//! can't hold must be there under its look-alike (#9524).
#![cfg(windows)]

mod patterns;

use quince_core::drive::DriveItem;
use quince_vfs::cloud::{self, Provider, Shown};
use quince_vfs::{Arriving, Fut, Landing, Remote, Store, ROOT};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn byte(i: u64) -> u8 {
    ((i * 31 + 7) % 251) as u8
}

fn file(id: &str, name: &str, ext: &str, size: i64) -> DriveItem {
    DriveItem {
        drivewsid: format!("FILE::com.apple.CloudDocs::{id}"),
        parent_id: Some(ROOT.into()),
        name: name.into(),
        extension: Some(ext.into()),
        kind: "FILE".into(),
        size: Some(size),
        child_count: None,
        created_at: Some(1_790_000_000),
        modified_at: Some(1_790_000_000),
        etag: Some("e1".into()),
        share: None,
    }
}

struct Apple(
    HashMap<String, Vec<DriveItem>>,
    Arc<std::sync::Mutex<Vec<String>>>,
);

impl Apple {
    fn said(&self, what: String) {
        self.1.lock().unwrap().push(what);
    }
}

impl Remote for Apple {
    fn mkdir(&self, parent: &DriveItem, name: &str) -> Fut<DriveItem> {
        self.said(format!("mkdir {name}"));
        let mut made = file(&format!("dir-{name}"), name, "", 0);
        made.drivewsid = format!("FOLDER::com.apple.CloudDocs::dir-{name}");
        made.kind = "FOLDER".into();
        made.extension = None;
        made.parent_id = Some(parent.drivewsid.clone());
        Box::pin(async move { Ok(made) })
    }
    fn upload(&self, folder: &DriveItem, path: &Path) -> quince_vfs::Sends<DriveItem> {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let len = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        self.said(format!("upload {name} {len}"));
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        let mut sent = file(&format!("up-{name}"), stem, ext, len);
        sent.parent_id = Some(folder.drivewsid.clone());
        quince_vfs::sends(async move { Ok(sent) })
    }
    /// New contents into the same file, as Apple's modify_file writes them (#24).
    fn replace(&self, item: &DriveItem, path: &Path) -> quince_vfs::Sends<Option<DriveItem>> {
        let len = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        self.said(format!("replace {} {len}", item.display_name()));
        let mut now = item.clone();
        now.size = Some(len);
        now.etag = Some(format!("{}+", item.etag.clone().unwrap_or_default()));
        quince_vfs::sends(async move { Ok(Some(now)) })
    }
    fn rename(&self, item: &DriveItem, name: &str) -> Fut<()> {
        self.said(format!("rename {} {name}", item.display_name()));
        Box::pin(async { Ok(()) })
    }
    fn move_to(&self, item: &DriveItem, folder: &DriveItem) -> Fut<()> {
        self.said(format!("move {} {}", item.display_name(), folder.name));
        Box::pin(async { Ok(()) })
    }
    fn delete(&self, item: &DriveItem) -> Fut<()> {
        self.said(format!("delete {}", item.display_name()));
        Box::pin(async { Ok(()) })
    }
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let items = self.0.get(folder).cloned().unwrap_or_default();
        Box::pin(async move { Ok(items) })
    }
    fn read(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
        let size = item.size.unwrap_or(0) as u64;
        let end = (offset + len).min(size);
        Box::pin(async move {
            // As a network would: the bytes arrive a moment later, on another thread.
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            Ok((offset..end).map(byte).collect())
        })
    }
}

/// The library knows the root (as after a sync); the subfolder only Apple knows, so opening it
/// lists it from Apple, as a folder never opened before does.
struct Library(Arc<std::sync::Mutex<HashMap<String, Vec<DriveItem>>>>);

impl Store for Library {
    fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
        (folder == ROOT).then(|| {
            self.0
                .lock()
                .unwrap()
                .get(folder)
                .cloned()
                .unwrap_or_default()
        })
    }
}

/// `cmd` as another process: what it lists and what it copies out are what any app gets.
fn dir(path: &Path) -> Vec<String> {
    let out = Command::new("cmd")
        .args(["/c", "dir", "/b"])
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn copy_out(from: &Path, to: &Path) {
    let status = Command::new("cmd")
        .args(["/c", "copy", "/b", "/y"])
        .arg(from)
        .arg(to)
        .status()
        .unwrap();
    assert!(status.success(), "copying {} out failed", from.display());
}

#[test]
fn explorer_lists_and_opens_icloud_drive() {
    let sizes: [i64; 7] = [0, 1, 4095, 4096, 4097, 8193, 9 * 1024 * 1024 + 123];
    let mut root: Vec<DriveItem> = sizes
        .iter()
        .map(|&n| file(&format!("f{n}"), &format!("size {n}"), "bin", n))
        .collect();
    root.push(file("odd", "a:b?", "txt", 5));
    root.push(file("keep", "keep", "bin", 50_000));
    let mut sub = DriveItem {
        drivewsid: "FOLDER::com.apple.CloudDocs::sub".into(),
        kind: "FOLDER".into(),
        name: "Trip".into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    sub.parent_id = Some(ROOT.into());
    root.push(sub.clone());
    let inner = vec![file("in", "inside", "bin", 70_000)];
    let mut gone = sub.clone();
    gone.drivewsid = "FOLDER::com.apple.CloudDocs::gone".into();
    gone.name = "Gone".into();
    root.push(gone.clone());
    let tree: HashMap<String, Vec<DriveItem>> = [
        (ROOT.to_string(), root),
        (sub.drivewsid.clone(), inner),
        (gone.drivewsid.clone(), vec![file("g", "g", "bin", 10)]),
    ]
    .into();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep test {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let log = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let library = Arc::new(std::sync::Mutex::new(tree.clone()));
    let id = cloud::sync_root_id(&format!("test{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let folder = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Apple(tree.clone(), Arc::clone(&log))),
            Arc::new(Library(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the cloud folder registers and connects");
    println!("registered {} (shell: {})", id, folder.shell);

    let listed = dir(&place);
    for n in sizes {
        assert!(
            listed.contains(&format!("size {n}.bin")),
            "size {n}.bin missing from {listed:?}"
        );
    }
    assert!(
        listed.contains(&"a：b？.txt".to_string()),
        "the odd name is missing from {listed:?}"
    );
    assert!(listed.contains(&"Trip".to_string()));

    for n in sizes {
        let copy = out.join(format!("{n}.bin"));
        copy_out(&place.join(format!("size {n}.bin")), &copy);
        let got = std::fs::read(&copy).unwrap();
        assert_eq!(got.len() as i64, n, "size {n}: wrong length");
        assert!(
            got.iter().enumerate().all(|(i, &b)| b == byte(i as u64)),
            "size {n}: wrong bytes"
        );
    }
    // A folder never listed: from Apple, then its file opens.
    assert_eq!(dir(&place.join("Trip")), ["inside.bin"]);
    let copy = out.join("inside.bin");
    copy_out(&place.join("Trip").join("inside.bin"), &copy);
    assert_eq!(std::fs::read(&copy).unwrap().len(), 70_000);

    // Changes made here, as a person makes them, reach Apple: each waited for (a save settles
    // for two seconds before it is sent).
    let until = |what: &str| {
        for _ in 0..150 {
            if log.lock().unwrap().iter().any(|l| l.starts_with(what)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        panic!(
            "never reached Apple: {what}; Apple heard {:?}",
            log.lock().unwrap()
        );
    };
    let cmd = |line: &str| {
        // Verbatim: cmd reads quotes its own way, and an argument escaped for C (\\") is not it.
        use std::os::windows::process::CommandExt;
        let ok = Command::new("cmd")
            .arg("/c")
            .raw_arg(line)
            .current_dir(&place)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{line}");
    };
    // "Free up space" on a file already here, and "Always keep on this device" on one never
    // opened: the marks Explorer's menu sets, carried out (bytes let go; every byte fetched).
    use std::os::windows::fs::MetadataExt;
    let not_all_here = |name: &str| {
        std::fs::metadata(place.join(name))
            .unwrap()
            .file_attributes()
            & 0x0040_0000
            != 0
    };
    let wait_for = |what: &str, done: &dyn Fn() -> bool| {
        for _ in 0..150 {
            if done() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        panic!("{what} never happened");
    };
    assert!(
        !not_all_here("size 8193.bin"),
        "size 8193.bin was read, so it is here"
    );
    cmd("attrib +U -P \"size 8193.bin\"");
    wait_for("freeing size 8193.bin", &|| not_all_here("size 8193.bin"));
    assert!(not_all_here("keep.bin"), "keep.bin was never opened");
    cmd("attrib +P -U keep.bin");
    wait_for("keeping keep.bin", &|| !not_all_here("keep.bin"));

    // Changes made at Apple reach a folder Explorer has listed: a new file appears, one gone
    // from Apple goes from here, one changed lets its old bytes go (never opened stale).
    {
        let mut lib = library.lock().unwrap();
        let root = lib.get_mut(ROOT).unwrap();
        root.retain(|i| i.name != "size 0");
        root.push(file("fresh", "fresh", "bin", 10));
        let changed = root.iter_mut().find(|i| i.name == "size 4097").unwrap();
        changed.etag = Some("e2".into());
        changed.size = Some(5000);
    }
    assert!(
        !not_all_here("size 4097.bin"),
        "size 4097.bin was read, so it is here"
    );
    folder.refresh(ROOT);
    let listed = dir(&place);
    assert!(
        listed.contains(&"fresh.bin".to_string()),
        "fresh.bin missing from {listed:?}"
    );
    assert!(
        !listed.contains(&"size 0.bin".to_string()),
        "size 0.bin still in {listed:?}"
    );
    assert!(
        not_all_here("size 4097.bin"),
        "the changed file kept its old bytes"
    );
    assert_eq!(
        std::fs::metadata(place.join("size 4097.bin"))
            .unwrap()
            .len(),
        5000
    );

    // Two folders deleted at Apple: one holding only what Apple has goes from here; one holding
    // a file made here and not sent yet stays, with that file, which exists nowhere else.
    assert_eq!(dir(&place.join("Gone")), ["g.bin"]);
    cmd("echo unsent> Trip\\unsent.txt");
    library
        .lock()
        .unwrap()
        .get_mut(ROOT)
        .unwrap()
        .retain(|i| i.name != "Trip" && i.name != "Gone");
    folder.refresh(ROOT);
    let listed = dir(&place);
    assert!(
        !listed.contains(&"Gone".to_string()),
        "Gone still in {listed:?}"
    );
    assert!(
        listed.contains(&"Trip".to_string()),
        "Trip was deleted with a file not sent yet in it: {listed:?}"
    );
    assert_eq!(
        std::fs::read_to_string(place.join("Trip").join("unsent.txt"))
            .unwrap()
            .trim(),
        "unsent"
    );

    cmd("echo hello> new.txt");
    until("upload new.txt");
    cmd("mkdir NewFolder && echo inside> NewFolder\\a.txt");
    until("mkdir NewFolder");
    until("upload a.txt");
    // Saved over: written into the same file at Apple (#24) — never a second file uploaded
    // beside it with the old one deleted.
    cmd("echo more>> \"size 4096.bin\"");
    until("replace size 4096.bin");
    cmd("ren \"size 1.bin\" renamed.bin");
    until("rename size 1.bin renamed.bin");
    cmd("del \"size 4095.bin\"");
    until("delete size 4095.bin");
    assert!(
        !log.lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("upload size 4096.bin") || l == "delete size 4096.bin"),
        "a save over a file is no upload and delete: {:?}",
        log.lock().unwrap()
    );
    // Nothing a person didn't do: no delete of a file that is still there.
    assert!(
        !log.lock().unwrap().iter().any(|l| l == "delete size 0.bin"),
        "{:?}",
        log.lock().unwrap()
    );
    println!("Apple heard: {:?}", log.lock().unwrap());

    drop(folder);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A 1×1 JPEG: a real picture, so a thumbnail could be drawn from it if it were fetched.
const JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x4A, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01,
    0x00, 0x01, 0x00, 0x00, 0xFF, 0xDB, 0x00, 0x43, 0x00, 0x08, 0x06, 0x06, 0x07, 0x06, 0x05, 0x08,
    0x07, 0x07, 0x07, 0x09, 0x09, 0x08, 0x0A, 0x0C, 0x14, 0x0D, 0x0C, 0x0B, 0x0B, 0x0C, 0x19, 0x12,
    0x13, 0x0F, 0x14, 0x1D, 0x1A, 0x1F, 0x1E, 0x1D, 0x1A, 0x1C, 0x1C, 0x20, 0x24, 0x2E, 0x27, 0x20,
    0x22, 0x2C, 0x23, 0x1C, 0x1C, 0x28, 0x37, 0x29, 0x2C, 0x30, 0x31, 0x34, 0x34, 0x34, 0x1F, 0x27,
    0x39, 0x3D, 0x38, 0x32, 0x3C, 0x2E, 0x33, 0x34, 0x32, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01,
    0x00, 0x01, 0x01, 0x01, 0x11, 0x00, 0xFF, 0xC4, 0x00, 0x14, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0xFF, 0xC4, 0x00, 0x14,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00, 0x54, 0xDF, 0xFF, 0xD9,
];

/// iCloud Photos as the Photos folder makes it (Library, then photos), each read whole from the
/// app's photo cache, only ever added to or deleted from.
struct Photos(
    Arc<std::sync::Mutex<Vec<String>>>,
    PathBuf,
    HashMap<String, Vec<DriveItem>>,
);

impl Remote for Photos {
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let items = self.2.get(folder).cloned().unwrap_or_default();
        Box::pin(async move { Ok(items) })
    }
    fn read(&self, _: &DriveItem, _: u64, _: u64) -> Fut<Vec<u8>> {
        Box::pin(async { Err("read through the photo cache".to_string()) })
    }
    fn arriving(&self, item: &DriveItem) -> Option<Fut<Arriving>> {
        self.0
            .lock()
            .unwrap()
            .push(format!("fetch {}", item.display_name()));
        let path = self.1.clone();
        Some(Box::pin(async move { Ok(Arriving::Whole(path)) }))
    }
    fn accepts(&self, folder: &DriveItem) -> bool {
        folder.drivewsid == "PH::library"
    }
    fn upload(&self, folder: &DriveItem, path: &Path) -> quince_vfs::Sends<DriveItem> {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        self.0.lock().unwrap().push(format!("upload {name}"));
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        let mut sent = file(&format!("up-{name}"), stem, ext, JPEG.len() as i64);
        sent.drivewsid = format!("PHOTO::up-{name}");
        sent.parent_id = Some(folder.drivewsid.clone());
        quince_vfs::sends(async move { Ok(sent) })
    }
    fn delete(&self, item: &DriveItem) -> Fut<()> {
        self.0
            .lock()
            .unwrap()
            .push(format!("delete {}", item.display_name()));
        Box::pin(async { Ok(()) })
    }
}

#[test]
fn explorer_shows_icloud_photos() {
    let photo = |id: &str, name: &str| {
        let mut p = file(id, name, "JPG", JPEG.len() as i64);
        p.drivewsid = format!("PHOTO::{id}");
        p.parent_id = Some("PH::library".into());
        p
    };
    let mut library = DriveItem {
        drivewsid: "PH::library".into(),
        kind: "FOLDER".into(),
        name: "Library".into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    library.parent_id = Some(ROOT.into());
    let tree: HashMap<String, Vec<DriveItem>> = [
        (ROOT.to_string(), vec![library.clone()]),
        (
            "PH::library".to_string(),
            vec![
                photo("a", "IMG_0001"),
                photo("b", "IMG_0002"),
                photo("c", "IMG_0003"),
            ],
        ),
    ]
    .into();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep photos test {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-photos-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let cached = out.join("cached.jpg");
    std::fs::write(&cached, JPEG).unwrap();
    let log = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let id = cloud::sync_root_id(&format!("photos{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep photos test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let folder = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Photos(Arc::clone(&log), cached, tree.clone())),
            Arc::new(Library(Arc::new(std::sync::Mutex::new(tree)))),
            rt.handle().clone(),
            out.join("sending"),
        )
        .add_only(),
    )
    .expect("the photos folder registers and connects");
    println!("registered {} (shell: {})", id, folder.shell);

    // Who may write the folder's own SyncRootManager key, where a thumbnail provider is named:
    // printed, the fact the thumbnail provider's registration is built on.
    let acl = Command::new("powershell")
        .env_remove("PSModulePath")
        .args([
            "-NoProfile",
            "-Command",
            &format!(
                r"$k = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager\{id}'; (Get-Acl $k).Access | Format-Table IdentityReference,RegistryRights,AccessControlType,IsInherited -AutoSize | Out-String -Width 220; 'HKCU twin: ' + (Test-Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager')"
            ),
        ])
        .output()
        .unwrap();
    println!(
        "sync root key access:\n{}{}",
        String::from_utf8_lossy(&acl.stdout),
        String::from_utf8_lossy(&acl.stderr)
    );

    let lib = place.join("Library");
    assert_eq!(dir(&place), ["Library"]);
    assert_eq!(dir(&lib), ["IMG_0001.JPG", "IMG_0002.JPG", "IMG_0003.JPG"]);
    let copy = out.join("one.jpg");
    copy_out(&lib.join("IMG_0001.JPG"), &copy);
    assert_eq!(std::fs::read(&copy).unwrap(), JPEG);

    // Windows' own thumbnail of a photo never opened, asked by another process as Explorer asks:
    // whether that fetches the photo is printed, the fact the thumbnail provider is built on.
    let thumb = format!(
        r#"Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
[ComImport, Guid("bcc18b79-ba16-442f-80c4-8a59c30c463b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IShellItemImageFactory {{ [PreserveSig] int GetImage(SIZE size, int flags, out IntPtr bitmap); }}
[StructLayout(LayoutKind.Sequential)] public struct SIZE {{ public int cx; public int cy; }}
public static class Thumb {{
  [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
  static extern void SHCreateItemFromParsingName(string path, IntPtr bc, [MarshalAs(UnmanagedType.LPStruct)] Guid riid, [MarshalAs(UnmanagedType.Interface)] out IShellItemImageFactory item);
  public static int Of(string path) {{ IShellItemImageFactory f; SHCreateItemFromParsingName(path, IntPtr.Zero, typeof(IShellItemImageFactory).GUID, out f); IntPtr h; return f.GetImage(new SIZE {{ cx = 96, cy = 96 }}, 8, out h); }}
}}
'@
[Thumb]::Of('{}')"#,
        lib.join("IMG_0002.JPG").display()
    );
    let before = log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("IMG_0002"))
        .count();
    let asked = Command::new("powershell")
        .args(["-NoProfile", "-Command", &thumb])
        .output()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(2));
    let fetched = log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.contains("IMG_0002"))
        .count()
        > before;
    println!(
        "thumbnail of a photo never opened: answer {:?}, fetched the photo: {fetched}",
        String::from_utf8_lossy(&asked.stdout).trim()
    );

    // Skykeep's thumbnail provider (crates/quince-thumbs), built beside this test by the
    // workflow: registered for this folder, answered over its pipe with a stand-in picture,
    // and asked as Explorer asks. The thumbnail comes back; the photo is never fetched.
    if let Some(dll) = std::env::var_os("SKYKEEP_THUMBS_DLL").map(PathBuf::from) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let clsid = format!("{:?}", quince_thumbs::CLSID);
        cloud::add_thumbnails(&id, &clsid, &dll).expect("the thumbnail provider registers");
        let asked_for = Arc::new(std::sync::Mutex::new(Vec::<(u32, String)>::new()));
        let heard = Arc::clone(&asked_for);
        let name = quince_thumbs::protocol::pipe_name(quince_thumbs::this_session().unwrap());
        rt.spawn(async move {
            let mut first = true;
            loop {
                let mut pipe = {
                    let mut security = quince_thumbs::PipeSecurity::new().unwrap();
                    // SAFETY: the security attributes live until the pipe is made.
                    unsafe {
                        tokio::net::windows::named_pipe::ServerOptions::new()
                            .first_pipe_instance(first)
                            .create_with_security_attributes_raw(&name, security.as_raw())
                    }
                    .unwrap()
                };
                first = false;
                pipe.connect().await.unwrap();
                let mut head = [0u8; 8];
                pipe.read_exact(&mut head).await.unwrap();
                let (size, units) = quince_thumbs::protocol::request_head(head).unwrap();
                let mut body = vec![0u8; units as usize * 2];
                pipe.read_exact(&mut body).await.unwrap();
                let path = String::from_utf16_lossy(&quince_thumbs::protocol::path_of(&body));
                heard.lock().unwrap().push((size, path));
                let px = [0x20u8, 0x80, 0xE0, 0xFF].repeat(64 * 48);
                let reply = quince_thumbs::protocol::reply(Some((64, 48, &px)));
                pipe.write_all(&reply).await.unwrap();
                let _ = pipe.read(&mut [0u8; 1]).await;
            }
        });
        let before = log.lock().unwrap().len();
        // The provider itself first, loaded through COM in this process: a fault of the DLL or
        // the pipe is never mistaken for one of the shell's.
        // SAFETY: COM on this thread, its objects released before the test goes on.
        unsafe {
            use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP};
            use windows::Win32::System::Com::*;
            use windows::Win32::UI::Shell::*;
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let item: IShellItem = SHCreateItemFromParsingName(
                &windows::core::HSTRING::from(lib.join("IMG_0001.JPG").as_os_str()),
                None,
            )
            .unwrap();
            let init: IInitializeWithItem =
                CoCreateInstance(&quince_thumbs::CLSID, None, CLSCTX_INPROC_SERVER).unwrap();
            init.Initialize(&item, 0).unwrap();
            let provider: IThumbnailProvider = windows::core::Interface::cast(&init).unwrap();
            let mut bitmap = HBITMAP::default();
            let mut alpha = WTSAT_UNKNOWN;
            provider
                .GetThumbnail(96, &mut bitmap, &mut alpha)
                .expect("Skykeep's provider draws a thumbnail");
            let _ = DeleteObject(bitmap.into());
        }
        assert!(
            asked_for
                .lock()
                .unwrap()
                .iter()
                .any(|(_, p)| p.ends_with("IMG_0001.JPG")),
            "the provider asked Skykeep over the pipe"
        );
        // Send to iPhone, the command Windows 11's menu shows from the MSIX package: the same
        // DLL, its title, state and icon answered at once.
        let menu = format!(
            r"HKCU\Software\Classes\CLSID\{{{:?}}}",
            quince_thumbs::SEND_TO_IPHONE_CLSID
        );
        assert!(Command::new("reg")
            .args([
                "add",
                &format!(r"{menu}\InprocServer32"),
                "/ve",
                "/d",
                &dll.display().to_string(),
                "/f"
            ])
            .status()
            .unwrap()
            .success());
        // SAFETY: COM on this thread, as above; each string freed once read.
        unsafe {
            use windows::Win32::System::Com::*;
            use windows::Win32::UI::Shell::*;
            let command: IExplorerCommand = CoCreateInstance(
                &quince_thumbs::SEND_TO_IPHONE_CLSID,
                None,
                CLSCTX_INPROC_SERVER,
            )
            .unwrap();
            let title = command.GetTitle(None).unwrap();
            assert_eq!(title.to_string().unwrap(), "Send to iPhone");
            CoTaskMemFree(Some(title.0 as *const _));
            let icon = command.GetIcon(None).unwrap();
            assert!(icon.to_string().unwrap().ends_with(r"\skykeep.exe,0"));
            CoTaskMemFree(Some(icon.0 as *const _));
            assert_eq!(command.GetState(None, false).unwrap(), ECS_ENABLED.0 as u32);
        }
        let _ = Command::new("reg").args(["delete", &menu, "/f"]).status();
        // The provider's own trace, on for this ask only: where the shell's way stops, if it does.
        let trace = PathBuf::from(std::env::var("USERPROFILE").unwrap())
            .join(r"AppData\LocalLow\Skykeep thumbnails trace");
        std::fs::create_dir_all(&trace).unwrap();
        let asked = Command::new("powershell")
            .env_remove("PSModulePath")
            .args([
                "-NoProfile",
                "-Command",
                &thumb.replace("IMG_0002", "IMG_0003"),
            ])
            .output()
            .unwrap();
        let answer = String::from_utf8_lossy(&asked.stdout).trim().to_string();
        println!(
            "provider trace:\n{}",
            std::fs::read_to_string(trace.join("trace.txt")).unwrap_or_default()
        );
        let _ = std::fs::remove_dir_all(&trace);
        // Where the shell ran the provider: in the asking process, or isolated in another.
        let hosts = Command::new("tasklist")
            .args(["/m", "quince_thumbs.dll", "/fo", "csv"])
            .output()
            .unwrap();
        println!(
            "processes with the provider loaded:\n{}",
            String::from_utf8_lossy(&hosts.stdout)
        );
        println!(
            "thumbnail through Skykeep's provider: answer {answer:?}, asked {:?} {}",
            asked_for.lock().unwrap(),
            String::from_utf8_lossy(&asked.stderr)
        );
        assert_eq!(answer, "0", "Explorer drew Skykeep's thumbnail");
        let asked_for = asked_for.lock().unwrap();
        assert!(
            asked_for.iter().any(|(_, p)| p.ends_with("IMG_0003.JPG")),
            "the provider asked Skykeep for that photo"
        );
        assert!(
            !log.lock().unwrap()[before..]
                .iter()
                .any(|l| l.contains("IMG_0003")),
            "a thumbnail never downloads the photo"
        );
    }

    let until = |what: &str| {
        for _ in 0..150 {
            if log.lock().unwrap().iter().any(|l| l.starts_with(what)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        panic!(
            "never reached Apple: {what}; Apple heard {:?}",
            log.lock().unwrap()
        );
    };
    let cmd = |line: &str| {
        use std::os::windows::process::CommandExt;
        Command::new("cmd")
            .arg("/c")
            .raw_arg(line)
            .current_dir(&lib)
            .status()
            .unwrap()
            .success()
    };
    // A photo saved over (an editor writing into it): sent once as a new photo, and the one
    // under it back to iCloud's own bytes.
    assert!(cmd("echo edited>> IMG_0001.JPG"));
    until("upload IMG_0001.JPG");
    let mut back = false;
    for _ in 0..150 {
        if std::fs::metadata(lib.join("IMG_0001.JPG"))
            .map(|m| m.len())
            .ok()
            == Some(JPEG.len() as u64)
        {
            back = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(back, "the original never went back to iCloud's copy");
    copy_out(&lib.join("IMG_0001.JPG"), &copy);
    assert_eq!(std::fs::read(&copy).unwrap(), JPEG, "the original's bytes");
    std::thread::sleep(std::time::Duration::from_secs(4));
    let sends = log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with("upload IMG_0001.JPG"))
        .count();
    assert_eq!(sends, 1, "one save, one new photo");

    std::fs::write(out.join("new.jpg"), JPEG).unwrap();
    assert!(cmd(&format!(
        "copy /b /y \"{}\" new.jpg",
        out.join("new.jpg").display()
    )));
    until("upload new.jpg");
    // A photo has no name of its own: the rename is declined and nothing reaches Apple.
    assert!(!cmd("ren IMG_0003.JPG renamed.JPG"), "a photo was renamed");
    assert!(lib.join("IMG_0003.JPG").exists());
    assert!(cmd("del IMG_0003.JPG"));
    until("delete IMG_0003.JPG");
    assert!(!log.lock().unwrap().iter().any(|l| l.starts_with("rename")));
    println!("Apple heard: {:?}", log.lock().unwrap());

    drop(folder);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// Skykeep quit and started again (#44, #45): the folder, registered and listed by the first
/// run, is taken up again by the second, and a folder never opened before opens — the case
/// File Explorer answered "The cloud operation is invalid" when the second run could not
/// connect.
#[test]
fn a_restart_takes_the_folder_back_up() {
    let mut sub = DriveItem {
        drivewsid: "FOLDER::com.apple.CloudDocs::later".into(),
        kind: "FOLDER".into(),
        name: "Later".into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    sub.parent_id = Some(ROOT.into());
    let root = vec![file("a", "first", "bin", 10), sub.clone()];
    let inner: Vec<DriveItem> = (0..600)
        .map(|n| {
            let mut f = file(&format!("in{n}"), &format!("inside {n}"), "bin", 10);
            f.parent_id = Some(sub.drivewsid.clone());
            f
        })
        .collect();
    let tree: HashMap<String, Vec<DriveItem>> = [
        (ROOT.to_string(), root.clone()),
        (sub.drivewsid.clone(), inner),
    ]
    .into();
    let library = Arc::new(std::sync::Mutex::new(HashMap::from([(
        ROOT.to_string(),
        root,
    )])));
    let log = Arc::new(std::sync::Mutex::new(Vec::new()));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep restart {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-restart-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("restart{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep restart test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let provider = || {
        Provider::new(
            Arc::new(Apple(tree.clone(), Arc::clone(&log))),
            Arc::new(Library(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        )
    };
    let first =
        cloud::start(&place, &shown, provider()).expect("the first run takes the folder up");
    assert!(dir(&place).contains(&"first.bin".to_string()));
    drop(first);
    assert!(
        !cloud::left_over(&place),
        "closed, it is still the account's folder"
    );
    let second = cloud::start(&place, &shown, provider()).expect("the next run takes it up again");
    let listed = dir(&place.join("Later"));
    assert_eq!(
        listed.len(),
        600,
        "a folder never opened opens after a restart, whole: {} of 600",
        listed.len()
    );
    drop(second);
    cloud::unregister(&place, &id);
    std::fs::write(place.join("kept.txt"), b"mine").unwrap();
    assert!(
        cloud::left_over(&place),
        "signed out, what is in it is no account's"
    );
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A folder already here under a name Apple's root also has (another client's, or a run that
/// ended part way) is left as it is, and the root still opens whole; and a listing Apple fails
/// once is asked for again on the next open, never marked whole with nothing in it (#44).
#[test]
fn a_clash_or_a_failed_listing_never_breaks_a_folder() {
    struct Flaky(Apple, std::sync::atomic::AtomicUsize);
    impl Remote for Flaky {
        fn mkdir(&self, p: &DriveItem, n: &str) -> Fut<DriveItem> {
            self.0.mkdir(p, n)
        }
        fn upload(&self, f: &DriveItem, p: &Path) -> quince_vfs::Sends<DriveItem> {
            self.0.upload(f, p)
        }
        fn replace(&self, i: &DriveItem, p: &Path) -> quince_vfs::Sends<Option<DriveItem>> {
            self.0.replace(i, p)
        }
        fn rename(&self, i: &DriveItem, n: &str) -> Fut<()> {
            self.0.rename(i, n)
        }
        fn move_to(&self, i: &DriveItem, f: &DriveItem) -> Fut<()> {
            self.0.move_to(i, f)
        }
        fn delete(&self, i: &DriveItem) -> Fut<()> {
            self.0.delete(i)
        }
        fn read(&self, i: &DriveItem, o: u64, l: u64) -> Fut<Vec<u8>> {
            self.0.read(i, o, l)
        }
        fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
            use std::sync::atomic::Ordering::SeqCst;
            if folder != ROOT && self.1.load(SeqCst) > 0 {
                self.1.fetch_sub(1, SeqCst);
                return Box::pin(async { Err("Apple did not answer".to_string()) });
            }
            self.0.list(folder)
        }
    }
    /// What `cmd /c dir` lists, and Windows' error text if it refused.
    fn listed(path: &Path) -> (Vec<String>, String) {
        let out = Command::new("cmd")
            .args(["/c", "dir", "/b"])
            .arg(path)
            .output()
            .unwrap();
        (
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::to_string)
                .collect(),
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        )
    }
    let mut sub = DriveItem {
        drivewsid: "FOLDER::com.apple.CloudDocs::vault".into(),
        kind: "FOLDER".into(),
        name: "Vault".into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    sub.parent_id = Some(ROOT.into());
    let other = DriveItem {
        drivewsid: "FOLDER::com.apple.CloudDocs::notes".into(),
        name: "Notes".into(),
        ..sub.clone()
    };
    let root = vec![file("a", "first", "bin", 10), sub.clone(), other.clone()];
    let inner: Vec<DriveItem> = (0..3)
        .map(|n| {
            let mut f = file(&format!("v{n}"), &format!("note {n}"), "md", 10);
            f.parent_id = Some(other.drivewsid.clone());
            f
        })
        .collect();
    let tree: HashMap<String, Vec<DriveItem>> = [
        (ROOT.to_string(), root.clone()),
        (other.drivewsid.clone(), inner),
    ]
    .into();
    let library = Arc::new(std::sync::Mutex::new(HashMap::from([(
        ROOT.to_string(),
        root,
    )])));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep clash {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-clash-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    // A plain folder of the same name, with a file of the person's in it.
    std::fs::create_dir_all(place.join("Vault")).unwrap();
    std::fs::write(place.join("Vault").join("mine.md"), b"mine").unwrap();
    let id = cloud::sync_root_id(&format!("clash{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep clash test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Flaky(
                Apple(tree, Arc::new(std::sync::Mutex::new(Vec::new()))),
                std::sync::atomic::AtomicUsize::new(1),
            )),
            Arc::new(Library(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the folder comes up");
    let (names, said) = listed(&place);
    assert!(said.is_empty(), "the root opens despite the clash: {said}");
    for name in ["first.bin", "Vault", "Notes"] {
        assert!(
            names.contains(&name.to_string()),
            "{name} listed: {names:?}"
        );
    }
    assert!(
        listed(&place.join("Vault"))
            .0
            .contains(&"mine.md".to_string()),
        "the person's own folder is left as it was"
    );
    // Apple fails the first listing: that open fails, the next one lists it whole.
    let first = listed(&place.join("Notes"));
    let (names, said) = listed(&place.join("Notes"));
    assert!(
        said.is_empty() && names.len() == 3,
        "a folder whose first listing failed opens whole next time: {names:?} {said:?} (first: {first:?})"
    );
    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A folder renamed in Explorer still gets what Apple adds to it, as does a folder inside it;
/// and one made since under its old name is never filled with its items or emptied of its own.
#[test]
fn a_renamed_folder_still_gets_changes_and_its_old_name_is_left_alone() {
    struct Known(Arc<std::sync::Mutex<HashMap<String, Vec<DriveItem>>>>);
    impl Store for Known {
        fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
            Some(
                self.0
                    .lock()
                    .unwrap()
                    .get(folder)
                    .cloned()
                    .unwrap_or_default(),
            )
        }
    }
    let sub = |id: &str, name: &str, parent: &str| DriveItem {
        drivewsid: format!("FOLDER::com.apple.CloudDocs::{id}"),
        parent_id: Some(parent.into()),
        kind: "FOLDER".into(),
        name: name.into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    let within = |id: &str, folder: &DriveItem| DriveItem {
        parent_id: Some(folder.drivewsid.clone()),
        ..file(id, id, "txt", 10)
    };
    let work = sub("work", "Work", ROOT);
    let deep = sub("deep", "Deep", &work.drivewsid);
    let tree: HashMap<String, Vec<DriveItem>> = [
        (ROOT.to_string(), vec![work.clone()]),
        (
            work.drivewsid.clone(),
            vec![within("one", &work), deep.clone()],
        ),
        (deep.drivewsid.clone(), vec![within("two", &deep)]),
    ]
    .into();
    let library = Arc::new(std::sync::Mutex::new(tree.clone()));
    let log = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep renamed {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-renamed-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("renamed{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep renamed test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Apple(tree, Arc::clone(&log))),
            Arc::new(Known(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the folder comes up");
    assert!(dir(&place).contains(&"Work".to_string()));
    assert!(dir(&place.join("Work")).contains(&"one.txt".to_string()));
    assert!(dir(&place.join("Work").join("Deep")).contains(&"two.txt".to_string()));

    // Saved a moment before its folder is renamed, so still to go when its path is gone.
    std::fs::write(place.join("Work").join("draft.txt"), b"draft").unwrap();
    let status = Command::new("cmd")
        .args(["/c", "ren"])
        .arg(place.join("Work"))
        .arg("Office")
        .status()
        .unwrap();
    assert!(status.success());
    // Windows tells of the rename a moment after it is done.
    std::thread::sleep(std::time::Duration::from_secs(2));
    // Another folder under the old name, with a file of the person's.
    std::fs::create_dir(place.join("Work")).unwrap();
    std::fs::write(place.join("Work").join("mine.txt"), b"mine").unwrap();
    {
        let mut l = library.lock().unwrap();
        l.get_mut(&work.drivewsid)
            .unwrap()
            .push(within("three", &work));
        l.get_mut(&deep.drivewsid)
            .unwrap()
            .push(within("four", &deep));
    }
    up.refresh(&work.drivewsid);
    up.refresh(&deep.drivewsid);
    let office = dir(&place.join("Office"));
    assert!(office.contains(&"three.txt".to_string()), "{office:?}");
    let inside = dir(&place.join("Office").join("Deep"));
    assert!(inside.contains(&"four.txt".to_string()), "{inside:?}");
    assert_eq!(dir(&place.join("Work")), ["mine.txt"]);
    let sent = || {
        let log = log.lock().unwrap();
        log.iter().any(|l| l.starts_with("upload draft.txt "))
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(40);
    while !sent() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    assert!(sent(), "{:?}", log.lock().unwrap());
    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A folder of files moved in whole, one of which Apple can't take at first: every file reaches
/// Apple, that one too. The first failure ended the send, and the rest waited for a restart.
#[test]
fn a_folder_moved_in_is_sent_whole_past_a_failure() {
    struct Once(Apple, std::sync::atomic::AtomicBool);
    impl Remote for Once {
        fn mkdir(&self, p: &DriveItem, n: &str) -> Fut<DriveItem> {
            self.0.mkdir(p, n)
        }
        fn upload(&self, f: &DriveItem, p: &Path) -> quince_vfs::Sends<DriveItem> {
            let failing = p.file_name().is_some_and(|n| n == "b.txt")
                && !self.1.swap(true, std::sync::atomic::Ordering::SeqCst);
            if failing {
                return quince_vfs::sends(async { Err("Apple did not answer".to_string()) });
            }
            self.0.upload(f, p)
        }
        fn replace(&self, i: &DriveItem, p: &Path) -> quince_vfs::Sends<Option<DriveItem>> {
            self.0.replace(i, p)
        }
        fn rename(&self, i: &DriveItem, n: &str) -> Fut<()> {
            self.0.rename(i, n)
        }
        fn move_to(&self, i: &DriveItem, f: &DriveItem) -> Fut<()> {
            self.0.move_to(i, f)
        }
        fn delete(&self, i: &DriveItem) -> Fut<()> {
            self.0.delete(i)
        }
        fn list(&self, f: &str) -> Fut<Vec<DriveItem>> {
            self.0.list(f)
        }
        fn read(&self, i: &DriveItem, o: u64, l: u64) -> Fut<Vec<u8>> {
            self.0.read(i, o, l)
        }
    }
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep moved in {}", std::process::id()));
    let from = base.join(format!("Skykeep moved from {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-moved-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&from).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        std::fs::write(from.join(name), name).unwrap();
    }
    let log = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let tree: HashMap<String, Vec<DriveItem>> = HashMap::from([(ROOT.to_string(), Vec::new())]);
    let id = cloud::sync_root_id(&format!("moved{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep moved test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Once(
                Apple(tree.clone(), Arc::clone(&log)),
                std::sync::atomic::AtomicBool::new(false),
            )),
            Arc::new(Library(Arc::new(std::sync::Mutex::new(tree)))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the folder comes up");
    let _ = dir(&place);
    std::fs::rename(&from, place.join("Trip")).unwrap();
    let sent = |name: &str| {
        let log = log.lock().unwrap();
        log.iter()
            .filter(|l| l.starts_with(&format!("upload {name} ")))
            .count()
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(90);
    let names = ["a.txt", "b.txt", "c.txt", "d.txt"];
    while names.iter().any(|n| sent(n) == 0) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let counts: Vec<usize> = names.iter().map(|n| sent(n)).collect();
    assert_eq!(counts, [1, 1, 1, 1], "{:?}", log.lock().unwrap());
    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A folder opened in an earlier run is still brought up to date after a restart: Windows never
/// asks for a folder it already has whole, so one known only from this run's opens was left
/// stale for good — a note changed on the Mac never reached it.
#[test]
fn a_folder_opened_before_a_restart_stays_up_to_date() {
    struct Known(Arc<std::sync::Mutex<HashMap<String, Vec<DriveItem>>>>);
    impl Store for Known {
        fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
            self.0.lock().unwrap().get(folder).cloned()
        }
    }
    let mut sub = DriveItem {
        drivewsid: "FOLDER::com.apple.CloudDocs::vault".into(),
        kind: "FOLDER".into(),
        name: "Vault".into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    sub.parent_id = Some(ROOT.into());
    let note = |n: &str| {
        let mut f = file(n, n, "md", 10);
        f.parent_id = Some(sub.drivewsid.clone());
        f
    };
    let root = vec![sub.clone()];
    let library = Arc::new(std::sync::Mutex::new(HashMap::from([
        (ROOT.to_string(), root.clone()),
        (sub.drivewsid.clone(), vec![note("one")]),
    ])));
    let tree: HashMap<String, Vec<DriveItem>> = library.lock().unwrap().clone();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep fresh {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-fresh-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("fresh{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep fresh test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let provider = || {
        Provider::new(
            Arc::new(Apple(
                tree.clone(),
                Arc::new(std::sync::Mutex::new(Vec::new())),
            )),
            Arc::new(Known(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        )
    };
    let first = cloud::start(&place, &shown, provider()).expect("up");
    assert_eq!(dir(&place.join("Vault")), vec!["one.md".to_string()]);
    drop(first);
    let second = cloud::start(&place, &shown, provider()).expect("up again");
    // Changed at Apple after the restart: a second note in the folder opened before it.
    library
        .lock()
        .unwrap()
        .insert(sub.drivewsid.clone(), vec![note("one"), note("two")]);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut seen = Vec::new();
    while std::time::Instant::now() < end {
        second.refresh(&sub.drivewsid);
        seen = dir(&place.join("Vault"));
        if seen.contains(&"two.md".to_string()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(
        seen.contains(&"two.md".to_string()),
        "a folder opened before the restart shows Apple's change: {seen:?}"
    );
    drop(second);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// All of iCloud Drive kept on this PC (#799): every file in every folder is brought down with
/// nobody opening it, one added on another device after that too; one given back by hand
/// ("Free up space") stays given back; and turned off, a new file waits to be opened again.
#[test]
fn all_of_icloud_drive_is_kept_on_this_pc() {
    use std::os::windows::fs::MetadataExt;
    let folder = |id: &str, name: &str, parent: &str| DriveItem {
        drivewsid: format!("FOLDER::com.apple.CloudDocs::{id}"),
        parent_id: Some(parent.into()),
        kind: "FOLDER".into(),
        name: name.into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    let within = |id: &str, size: i64, parent: &DriveItem| DriveItem {
        parent_id: Some(parent.drivewsid.clone()),
        ..file(id, id, "bin", size)
    };
    // Folders no program ever opens: one with a file and a folder in it, and an empty one.
    let trips = folder("trips", "Trips", ROOT);
    let old = folder("old", "Old", &trips.drivewsid);
    let tree: HashMap<String, Vec<DriveItem>> = [
        (
            ROOT.to_string(),
            vec![
                file("film", "film", "bin", 9_000_000),
                trips.clone(),
                folder("empty", "Empty", ROOT),
            ],
        ),
        (
            trips.drivewsid.clone(),
            vec![within("map", 5000, &trips), old.clone()],
        ),
        (old.drivewsid.clone(), vec![within("ticket", 6000, &old)]),
    ]
    .into();
    let library = Arc::new(std::sync::Mutex::new(tree.clone()));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep keep {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-keep-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("keep{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep keep test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Apple(tree, Arc::new(std::sync::Mutex::new(Vec::new())))),
            Arc::new(Library(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("up");
    // Its attributes alone: read, a file would come down for that.
    let here = |name: &str| {
        std::fs::symlink_metadata(place.join(name))
            .is_ok_and(|m| m.file_attributes() & 0x0040_0000 == 0)
    };
    let wait_for = |what: &str, done: &dyn Fn() -> bool| {
        for _ in 0..150 {
            if done() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        panic!("{what} never happened: {:?}", up.progress());
    };

    up.keep_all(true);
    wait_for("keeping it all", &|| {
        let p = up.progress();
        !p.listing && p.files == 3 && p.done_files == 3
    });
    assert!(here("film.bin") && here("Trips\\map.bin") && here("Trips\\Old\\ticket.bin"));
    assert_eq!(up.progress().done_bytes, 9_011_000);
    // Opened by another program after that, each folder shows what is in it, once.
    let shows = |folder: &Path| {
        let mut names = dir(folder);
        names.sort();
        names
    };
    assert_eq!(shows(&place), ["Empty", "Trips", "film.bin"]);
    assert_eq!(shows(&place.join("Trips")), ["Old", "map.bin"]);
    assert_eq!(shows(&place.join("Trips\\Old")), ["ticket.bin"]);
    assert!(shows(&place.join("Empty")).is_empty());
    let film = std::fs::read(place.join("film.bin")).unwrap();
    assert!(film.iter().zip(0..).all(|(&b, i)| b == byte(i)));

    let add = |name: &str| {
        library
            .lock()
            .unwrap()
            .get_mut(ROOT)
            .unwrap()
            .push(file(name, name, "bin", 700));
        up.refresh(ROOT);
        up.settle();
    };
    add("later");
    wait_for("keeping a file added later", &|| here("later.bin"));

    assert!(Command::new("cmd")
        .args(["/c", "attrib +U -P film.bin"])
        .current_dir(&place)
        .status()
        .unwrap()
        .success());
    wait_for("freeing film.bin", &|| !here("film.bin"));
    up.settle();
    wait_for("leaving film.bin out", &|| {
        let p = up.progress();
        !p.listing && p.files == 3
    });
    assert!(!here("film.bin"), "given back by hand, it stays so");

    up.keep_all(false);
    add("last");
    wait_for("last.bin being listed", &|| place.join("last.bin").exists());
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert!(!here("last.bin"), "it waits to be opened again");
    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// An empty folder opens in File Explorer, empty (QQueng, #44: every empty folder, in iCloud
/// Drive and in iCloud Photos, failed with "The cloud operation is invalid").
#[test]
fn an_empty_folder_opens() {
    struct Known(HashMap<String, Vec<DriveItem>>);
    impl Store for Known {
        fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
            self.0.get(folder).cloned()
        }
    }
    let mut empty = DriveItem {
        drivewsid: "FOLDER::com.apple.CloudDocs::empty".into(),
        kind: "FOLDER".into(),
        name: "Empty".into(),
        extension: None,
        size: None,
        child_count: Some(0),
        ..file("x", "x", "x", 0)
    };
    empty.parent_id = Some(ROOT.into());
    let tree: HashMap<String, Vec<DriveItem>> = [
        (
            ROOT.to_string(),
            vec![file("a", "first", "bin", 10), empty.clone()],
        ),
        (empty.drivewsid.clone(), Vec::new()),
    ]
    .into();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep empty {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-empty-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("empty{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep empty test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Apple(
                tree.clone(),
                Arc::new(std::sync::Mutex::new(Vec::new())),
            )),
            Arc::new(Known(tree)),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("up");
    let out_cmd = Command::new("cmd")
        .args(["/c", "dir", "/b"])
        .arg(place.join("Empty"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out_cmd.stderr).trim().to_string();
    let listed = String::from_utf8_lossy(&out_cmd.stdout).trim().to_string();
    println!("REPORT empty folder: listed [{listed}] said [{said}]");
    // An empty folder: `dir /b` says "File Not Found" for no entries, never a cloud error.
    assert!(
        !said.to_lowercase().contains("cloud"),
        "an empty folder opens without a cloud error: {said}"
    );
    // And Windows holds it whole: opened again, it is not asked for again (no hang).
    let again = Command::new("cmd")
        .args(["/c", "dir", "/b"])
        .arg(place.join("Empty"))
        .output()
        .unwrap();
    println!(
        "REPORT opened again: said [{}]",
        String::from_utf8_lossy(&again.stderr).trim()
    );
    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A file deeper than Windows' old 260-character limit is sent to iCloud and then marked in
/// sync like any other. Our own calls into Windows (CreateFileW and the rest) refused such a
/// path without the `\\?\` prefix: the file went to iCloud but stayed "Sync pending" for good
/// (an Obsidian vault's plugin folders are that deep).
#[test]
fn a_file_deeper_than_260_characters_is_kept_in_sync() {
    let root = vec![file("a", "first", "bin", 10)];
    let tree: HashMap<String, Vec<DriveItem>> = [(ROOT.to_string(), root.clone())].into();
    let library = Arc::new(std::sync::Mutex::new(HashMap::from([(
        ROOT.to_string(),
        root,
    )])));
    let log = Arc::new(std::sync::Mutex::new(Vec::new()));
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep deep {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-deep-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("deep{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep deep test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Apple(tree, Arc::clone(&log))),
            Arc::new(Library(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("up");
    // Five folders of 60 characters each: well past 260 with the file's own name.
    let mut deep = place.clone();
    for n in 0..5 {
        deep = deep.join(format!("{n}-{}", "x".repeat(58)));
    }
    std::fs::create_dir_all(&deep).unwrap();
    let file = deep.join("deep note.md");
    std::fs::write(&file, b"far down").unwrap();
    assert!(file.as_os_str().len() > 300, "{}", file.as_os_str().len());
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut kept = None;
    while std::time::Instant::now() < end {
        kept = cloud::identity_of(&file);
        if kept.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let said = log.lock().unwrap().clone();
    assert!(
        said.iter().any(|s| s.starts_with("upload deep note.md")),
        "sent to iCloud: {said:?}"
    );
    assert!(
        kept.is_some(),
        "and marked in sync, its identity kept on it: {said:?}"
    );
    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A Drive folder put where Windows keeps no cloud folder is refused by name, not with the
/// registration's error: on this PC's NTFS drive it is taken, on a network share it is not.
#[test]
fn a_folder_off_a_local_ntfs_drive_is_refused_plainly() {
    assert_eq!(
        cloud::volume_refusal(&std::env::temp_dir()),
        None,
        "this PC's own drive"
    );
    // The runner's own C: reached as a share: what a mapped network drive is.
    let share = Path::new(r"\\localhost\C$\Windows");
    let why = cloud::volume_refusal(share).expect("a network share is refused");
    assert!(
        why.contains("network drive") && why.contains(r"\\localhost\C$\Windows"),
        "{why}"
    );
}

/// Each folder's items, by the folder's id.
type Folders = HashMap<String, Vec<DriveItem>>;

/// Apple as it is: what was sent shows in the next listing, a replacement is a new version,
/// and an upload takes long enough for the app to save again meanwhile.
struct Live(
    std::sync::Mutex<HashMap<String, Vec<DriveItem>>>,
    Arc<std::sync::Mutex<Vec<String>>>,
    /// How far behind its writes the listing is, as Apple's can be (#593): `None`, at once.
    Option<std::time::Duration>,
    /// Each state the folders were in, and when: what a listing behind its writes shows.
    std::sync::Mutex<Vec<(std::time::Instant, Folders)>>,
);
impl Live {
    fn new(log: Arc<std::sync::Mutex<Vec<String>>>, behind: Option<std::time::Duration>) -> Self {
        let empty: HashMap<String, Vec<DriveItem>> = [(ROOT.to_string(), Vec::new())].into();
        Live(
            std::sync::Mutex::new(empty.clone()),
            log,
            behind,
            std::sync::Mutex::new(vec![(std::time::Instant::now(), empty)]),
        )
    }
    /// The folders as they now are, kept for a listing behind them.
    fn remember(&self) {
        let now = self.0.lock().unwrap().clone();
        self.3
            .lock()
            .unwrap()
            .push((std::time::Instant::now(), now));
    }
}
impl Remote for Live {
    fn mkdir(&self, _: &DriveItem, _: &str) -> Fut<DriveItem> {
        Box::pin(async { Err("no folders here".to_string()) })
    }
    fn upload(&self, folder: &DriveItem, path: &Path) -> quince_vfs::Sends<DriveItem> {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let len = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        self.1.lock().unwrap().push(format!("upload {name} {len}"));
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        let mut sent = file(&format!("up-{name}"), stem, ext, len);
        sent.parent_id = Some(folder.drivewsid.clone());
        self.0
            .lock()
            .unwrap()
            .entry(folder.drivewsid.clone())
            .or_default()
            .push(sent.clone());
        self.remember();
        quince_vfs::sends(async move {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            Ok(sent)
        })
    }
    fn replace(&self, item: &DriveItem, path: &Path) -> quince_vfs::Sends<Option<DriveItem>> {
        let len = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        self.1
            .lock()
            .unwrap()
            .push(format!("replace {} {len}", item.display_name()));
        let mut now = item.clone();
        now.size = Some(len);
        now.etag = Some(format!("{}+", item.etag.clone().unwrap_or_default()));
        // As Apple does: written over only at the version it holds, refused at any other.
        let held = self
            .0
            .lock()
            .unwrap()
            .values()
            .flatten()
            .find(|i| i.drivewsid == item.drivewsid)
            .map(|i| i.etag.clone());
        if held != Some(item.etag.clone()) {
            self.1
                .lock()
                .unwrap()
                .push(format!("refused {}", item.display_name()));
            return quince_vfs::sends(async { Ok(None) });
        }
        for items in self.0.lock().unwrap().values_mut() {
            for i in items.iter_mut().filter(|i| i.drivewsid == now.drivewsid) {
                *i = now.clone();
            }
        }
        self.remember();
        // As long as a real one takes: a save lands while it goes.
        quince_vfs::sends(async move {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            Ok(Some(now))
        })
    }
    fn rename(&self, _: &DriveItem, _: &str) -> Fut<()> {
        Box::pin(async { Ok(()) })
    }
    fn move_to(&self, _: &DriveItem, _: &DriveItem) -> Fut<()> {
        Box::pin(async { Ok(()) })
    }
    fn delete(&self, _: &DriveItem) -> Fut<()> {
        Box::pin(async { Ok(()) })
    }
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let items = match self.2 {
            None => self.0.lock().unwrap().get(folder).cloned(),
            // The newest state at least `behind` old (none yet: the folders as they began).
            Some(behind) => {
                let history = self.3.lock().unwrap();
                history
                    .iter()
                    .rev()
                    .find(|(at, _)| at.elapsed() >= behind)
                    .or(history.first())
                    .and_then(|(_, folders)| folders.get(folder).cloned())
            }
        }
        .unwrap_or_default();
        Box::pin(async move { Ok(items) })
    }
    fn read(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
        let end = (offset + len).min(item.size.unwrap_or(0) as u64);
        Box::pin(async move { Ok((offset..end).map(byte).collect()) })
    }
}
struct Known(HashMap<String, Vec<DriveItem>>);
impl Store for Known {
    fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
        self.0.get(folder).cloned()
    }
}

/// A file saved again while its last save was still going to Apple goes over that version, which
/// is ours: never beside it as a conflicted copy. Obsidian saves a note every few seconds while
/// it is typed in, and each save that landed during an upload made a new "(conflicted copy …)"
/// beside it (#169): the second send named the version before the first as the one it replaced.
#[test]
fn a_save_during_an_upload_makes_no_conflicted_copy() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep saves {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-saves-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let log = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let apple = Arc::new(Live::new(Arc::clone(&log), None));
    let id = cloud::sync_root_id(&format!("saves{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep saves",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let folder = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::clone(&apple) as Arc<dyn Remote>,
            Arc::new(Known([(ROOT.to_string(), Vec::new())].into())),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the cloud folder registers and connects");
    let heard = |what: &str| log.lock().unwrap().iter().any(|l| l.starts_with(what));
    let wait = |what: &str| {
        for _ in 0..150 {
            if heard(what) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        panic!(
            "never reached Apple: {what}; Apple heard {:?}",
            log.lock().unwrap()
        );
    };

    let note = place.join("note.md");
    std::fs::write(&note, "a").unwrap();
    // Saved again while the first save is on its way (the upload takes three seconds).
    wait("upload note.md");
    std::thread::sleep(std::time::Duration::from_millis(500));
    std::fs::write(&note, "abc").unwrap();
    wait("replace note.md 3");
    // And once more while that replacement is on its way: sent once it settles, not held the 25
    // seconds a send Apple could not take waits (it was, when the watcher did not report it
    // again: Windows run 45992730521).
    std::fs::write(&note, "abcdef").unwrap();
    let typed = std::time::Instant::now();
    wait("replace note.md 6");
    assert!(
        typed.elapsed() < std::time::Duration::from_secs(15),
        "a save made during a send reached Apple only after {:?}",
        typed.elapsed()
    );
    std::thread::sleep(std::time::Duration::from_secs(3));

    let said = log.lock().unwrap().clone();
    println!("Apple heard: {said:?}");
    assert!(
        !said.iter().any(|l| l.contains("conflicted copy")),
        "a save during an upload made a conflicted copy: {said:?}"
    );
    let here = dir(&place);
    assert_eq!(here, ["note.md"], "only the note, no copies beside it");
    let at_apple = apple
        .0
        .lock()
        .unwrap()
        .get(ROOT)
        .cloned()
        .unwrap_or_default();
    assert_eq!(at_apple.len(), 1, "one file at Apple: {at_apple:?}");
    assert_eq!(at_apple[0].size, Some(6), "Apple has the latest save");

    drop(folder);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A note saved every 700 ms while it is typed in through an atomic-write helper (#593; tools and
/// plugins writing into a vault do this, Obsidian itself writes in place): every save written to
/// `note.md.tmp.<pid>.<hex>` and renamed over the note, as uploads take seconds. Each save is a
/// new file replacing the old one, never written in place; the scratch file is never a file of
/// its own at Apple, and no save is taken for a change made on another device.
#[test]
fn atomic_saves_every_moment_make_no_conflicted_copy() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep atomic {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-atomic-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let log = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    // Apple's listing three seconds behind its writes, as a busy account's can be (#593).
    let apple = Arc::new(Live::new(
        Arc::clone(&log),
        Some(std::time::Duration::from_secs(3)),
    ));
    let id = cloud::sync_root_id(&format!("atomic{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep atomic",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let folder = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::clone(&apple) as Arc<dyn Remote>,
            Arc::new(Known([(ROOT.to_string(), Vec::new())].into())),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the cloud folder registers and connects");
    let at_apple = || {
        apple
            .0
            .lock()
            .unwrap()
            .get(ROOT)
            .cloned()
            .unwrap_or_default()
    };

    let note = place.join("note.md");
    std::fs::write(&note, "x".repeat(10)).unwrap();
    for _ in 0..150 {
        if log
            .lock()
            .unwrap()
            .iter()
            .any(|l| l.starts_with("upload note.md"))
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // Twenty-five saves, each one byte longer, so Apple's size says which save it holds.
    let saves = 25;
    for n in 1..=saves {
        let scratch = place.join(format!(
            "note.md.tmp.{}.{:06x}",
            std::process::id(),
            n * 7919
        ));
        std::fs::write(&scratch, "x".repeat(10 + n)).unwrap();
        std::fs::rename(&scratch, &note).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
    let last = (10 + saves) as i64;
    let typed = std::time::Instant::now();
    while typed.elapsed() < std::time::Duration::from_secs(40)
        && !at_apple().iter().any(|i| i.size == Some(last))
    {
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    std::thread::sleep(std::time::Duration::from_secs(3));

    let said = log.lock().unwrap().clone();
    println!("Apple heard: {said:?}");
    assert!(
        !said.iter().any(|l| l.contains("conflicted copy")),
        "an editor's saves made a conflicted copy: {said:?}"
    );
    assert!(
        !said.iter().any(|l| l.contains(".tmp.")),
        "an editor's scratch file went to Apple: {said:?}"
    );
    assert_eq!(
        dir(&place),
        ["note.md"],
        "only the note, no copies beside it"
    );
    let held = at_apple();
    assert_eq!(held.len(), 1, "one file at Apple: {held:?}");
    assert_eq!(held[0].size, Some(last), "Apple has the last save");

    drop(folder);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// A file landing as a slow download writes it: a piece every two seconds for 80 seconds, then
/// moved into place, as the app's photo cache downloads a long video on a slow line.
struct Slow {
    part: PathBuf,
    kept: PathBuf,
    total: u64,
    have: std::sync::atomic::AtomicU64,
    done: std::sync::atomic::AtomicBool,
    more: tokio::sync::Notify,
}

impl Landing for Slow {
    fn total(&self) -> u64 {
        self.total
    }
    fn wait_for(
        &self,
        upto: u64,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<u64>> + Send + '_>> {
        use std::sync::atomic::Ordering;
        Box::pin(async move {
            loop {
                let wake = self.more.notified();
                let have = self.have.load(Ordering::SeqCst);
                if self.done.load(Ordering::SeqCst) || (upto < self.total && have >= upto) {
                    return Some(have);
                }
                let _ = tokio::time::timeout(std::time::Duration::from_secs(1), wake).await;
            }
        })
    }
    fn path(&self) -> PathBuf {
        if self.done.load(std::sync::atomic::Ordering::SeqCst) {
            self.kept.clone()
        } else {
            self.part.clone()
        }
    }
}

/// Apple for a photo kept by the app, its download taking longer than a minute.
struct SlowPhotos(
    HashMap<String, Vec<DriveItem>>,
    Vec<u8>,
    PathBuf,
    std::sync::Mutex<Option<Arc<Slow>>>,
);

impl Remote for SlowPhotos {
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let items = self.0.get(folder).cloned().unwrap_or_default();
        Box::pin(async move { Ok(items) })
    }
    fn read(&self, _: &DriveItem, _: u64, _: u64) -> Fut<Vec<u8>> {
        Box::pin(async { Err("read through the photo cache".to_string()) })
    }
    fn arriving(&self, _: &DriveItem) -> Option<Fut<Arriving>> {
        let mut started = self.3.lock().unwrap();
        let slow = started
            .get_or_insert_with(|| {
                let slow = Arc::new(Slow {
                    part: self.2.join("film.part"),
                    kept: self.2.join("film.mov"),
                    total: self.1.len() as u64,
                    have: 0.into(),
                    done: false.into(),
                    more: tokio::sync::Notify::new(),
                });
                std::fs::write(&slow.part, b"").unwrap();
                let (s, bytes) = (Arc::clone(&slow), self.1.clone());
                tokio::spawn(async move {
                    use std::io::Write;
                    use std::sync::atomic::Ordering;
                    let mut out = std::fs::OpenOptions::new()
                        .append(true)
                        .open(&s.part)
                        .unwrap();
                    // Pieces that are not whole 4 KB blocks, as a network delivers them.
                    for piece in bytes.chunks(bytes.len().div_ceil(40)) {
                        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                        out.write_all(piece).unwrap();
                        out.flush().unwrap();
                        s.have.fetch_add(piece.len() as u64, Ordering::SeqCst);
                        s.more.notify_waiters();
                    }
                    drop(out);
                    std::fs::rename(&s.part, &s.kept).unwrap();
                    s.done.store(true, Ordering::SeqCst);
                    s.more.notify_waiters();
                });
                slow
            })
            .clone();
        Some(Box::pin(async move { Ok(Arriving::Landing(slow)) }))
    }
}

/// Windows fails a file request it hears nothing about for 60 seconds, and only a transfer
/// counts. A video fetched whole into the photo cache before its first byte was sent took
/// longer than that on a slow line and never opened: its bytes now go to Windows as they land.
#[test]
fn a_photo_downloading_for_over_a_minute_still_opens() {
    let bytes: Vec<u8> = (0..300_000u64).map(byte).collect();
    let tree: HashMap<String, Vec<DriveItem>> = [(
        ROOT.to_string(),
        vec![file("slow", "IMG_0001", "MOV", bytes.len() as i64)],
    )]
    .into();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep slow {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-slow-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("slow{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep slow test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(SlowPhotos(
                tree.clone(),
                bytes.clone(),
                out.clone(),
                std::sync::Mutex::new(None),
            )),
            Arc::new(Library(Arc::new(std::sync::Mutex::new(tree)))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the cloud folder registers and connects");

    let copy = out.join("copied.mov");
    let started = std::time::Instant::now();
    let ok = Command::new("cmd")
        .args(["/c", "copy", "/b", "/y"])
        .arg(place.join("IMG_0001.MOV"))
        .arg(&copy)
        .status()
        .unwrap()
        .success();
    let took = started.elapsed();
    println!("opened after {took:?}");
    assert!(ok, "the video never opened: Windows gave up waiting on it");
    assert!(
        took.as_secs() >= 70,
        "its download really took over a minute"
    );
    assert_eq!(std::fs::read(&copy).unwrap(), bytes, "and arrived whole");

    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// Apple whose first listing of a folder is held until the test lets it go: the moment a folder
/// is being listed, made to last.
struct Held {
    tree: HashMap<String, Vec<DriveItem>>,
    /// Set once the first listing has been asked for.
    asked: Arc<std::sync::atomic::AtomicBool>,
    /// Lets the first listing go.
    go: Arc<tokio::sync::Notify>,
    /// Set once the first listing has been answered.
    answered: Arc<std::sync::atomic::AtomicBool>,
}

impl Remote for Held {
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        use std::sync::atomic::Ordering;
        let items = self.tree.get(folder).cloned().unwrap_or_default();
        let first = !self.asked.swap(true, Ordering::SeqCst);
        let (go, answered) = (Arc::clone(&self.go), Arc::clone(&self.answered));
        Box::pin(async move {
            if first {
                go.notified().await;
                answered.store(true, Ordering::SeqCst);
            }
            Ok(items)
        })
    }
    fn read(&self, _: &DriveItem, _: u64, _: u64) -> Fut<Vec<u8>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// A folder being listed when Skykeep stops (quit, or restarted for an update) opens whole the
/// next time. Windows takes such a listing back, and it was marked whole all the same with what
/// had arrived: the folder was never asked for again and showed some of its files for good.
#[test]
fn a_listing_taken_back_part_way_is_listed_again() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut sub = DriveItem {
        drivewsid: "FOLDER::com.apple.CloudDocs::held".into(),
        kind: "FOLDER".into(),
        name: "Held".into(),
        extension: None,
        size: None,
        ..file("x", "x", "x", 0)
    };
    sub.parent_id = Some(ROOT.into());
    let root = vec![sub.clone()];
    let inner: Vec<DriveItem> = (0..600)
        .map(|n| {
            let mut f = file(&format!("held{n}"), &format!("held {n}"), "bin", 10);
            f.parent_id = Some(sub.drivewsid.clone());
            f
        })
        .collect();
    let tree: HashMap<String, Vec<DriveItem>> = [
        (ROOT.to_string(), root.clone()),
        (sub.drivewsid.clone(), inner),
    ]
    .into();
    let library = Arc::new(std::sync::Mutex::new(HashMap::from([(
        ROOT.to_string(),
        root,
    )])));
    let (asked, answered) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let go = Arc::new(tokio::sync::Notify::new());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep held {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-held-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("held{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep held test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let provider = || {
        Provider::new(
            Arc::new(Held {
                tree: tree.clone(),
                asked: Arc::clone(&asked),
                go: Arc::clone(&go),
                answered: Arc::clone(&answered),
            }),
            Arc::new(Library(Arc::clone(&library))),
            rt.handle().clone(),
            out.join("sending"),
        )
    };
    let first = cloud::start(&place, &shown, provider()).expect("the folder registers");
    assert!(dir(&place).contains(&"Held".to_string()));

    // Listed by another program, and Skykeep stopping while Apple's answer is on its way.
    let mut lister = Command::new("cmd")
        .args(["/c", "dir", "/b"])
        .arg(place.join("Held"))
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..300 {
        if asked.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(
        asked.load(Ordering::SeqCst),
        "the folder's listing was asked for"
    );
    drop(first);
    // Apple answers after all: what is sent for the listing now goes nowhere.
    go.notify_one();
    for _ in 0..300 {
        if answered.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = lister.wait();
    // The listing's own work after its answer: placeholders, and the folder marked or not.
    std::thread::sleep(std::time::Duration::from_secs(2));

    let second = cloud::start(&place, &shown, provider()).expect("the next run takes it up");
    let listed = dir(&place.join("Held"));
    assert_eq!(
        listed.len(),
        600,
        "the folder opens whole after the listing was taken back: {} of 600",
        listed.len()
    );
    drop(second);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// Apple on a slow line: every read takes as long as its bytes would at 20 KB a second.
struct SlowLine(HashMap<String, Vec<DriveItem>>);

impl Remote for SlowLine {
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let items = self.0.get(folder).cloned().unwrap_or_default();
        Box::pin(async move { Ok(items) })
    }
    fn read(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
        let size = u64::try_from(item.size.unwrap_or(0)).unwrap();
        let end = offset.saturating_add(len).min(size);
        Box::pin(async move {
            let ms = (end - offset) * 1000 / (20 * 1024);
            tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
            Ok((offset..end).map(byte).collect())
        })
    }
}

/// A file in iCloud Drive opens on a slow line. Windows fails a request that receives nothing
/// for a minute, and the file was read from Apple in fixed 4 MB pieces: at 20 KB a second one
/// piece took longer than that, and the file never opened. Pieces now follow the line.
#[test]
fn a_file_opens_on_a_slow_line() {
    // One and a half megabytes: one piece of 77 seconds before, a few seconds each now.
    let size = 1536 * 1024u64;
    let tree: HashMap<String, Vec<DriveItem>> = [(
        ROOT.to_string(),
        vec![file("slowline", "slow line", "bin", size as i64)],
    )]
    .into();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep slow line {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-slowline-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("slowline{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep slow line test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(SlowLine(tree.clone())),
            Arc::new(Library(Arc::new(std::sync::Mutex::new(tree)))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the cloud folder registers and connects");

    let copy = out.join("copied.bin");
    let started = std::time::Instant::now();
    let ok = Command::new("cmd")
        .args(["/c", "copy", "/b", "/y"])
        .arg(place.join("slow line.bin"))
        .arg(&copy)
        .status()
        .unwrap()
        .success();
    println!("opened after {:?}", started.elapsed());
    assert!(
        ok,
        "the file never opened: Windows gave up waiting on a piece"
    );
    let got = std::fs::read(&copy).unwrap();
    assert_eq!(got.len() as u64, size);
    assert!(
        got.iter().enumerate().all(|(i, &b)| b == byte(i as u64)),
        "and every byte is the file's"
    );

    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// Room made on a low disk: a downloaded file is given back to iCloud and stays listed (and
/// opens again whole); one kept on the device by choice, and one open in a program, are left.
#[test]
fn room_is_made_from_files_not_kept_or_open() {
    let bytes: Vec<u8> = (0..300_000u64).map(byte).collect();
    let tree: HashMap<String, Vec<DriveItem>> = [(
        ROOT.to_string(),
        vec![
            file("roomfree", "free", "bin", bytes.len() as i64),
            file("roomkept", "kept", "bin", bytes.len() as i64),
            file("roomopen", "open", "bin", bytes.len() as i64),
        ],
    )]
    .into();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let place = base.join(format!("Skykeep room {}", std::process::id()));
    let out = std::env::temp_dir().join(format!("skykeep-room-out-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let id = cloud::sync_root_id(&format!("room{}", std::process::id())).unwrap();
    let shown = Shown {
        id: &id,
        name: "Skykeep room test",
        icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
    };
    let up = cloud::start(
        &place,
        &shown,
        Provider::new(
            Arc::new(Apple(
                tree.clone(),
                Arc::new(std::sync::Mutex::new(Vec::new())),
            )),
            Arc::new(Library(Arc::new(std::sync::Mutex::new(tree)))),
            rt.handle().clone(),
            out.join("sending"),
        ),
    )
    .expect("the cloud folder registers and connects");

    use std::os::windows::fs::MetadataExt;
    let here = |p: &Path| std::fs::metadata(p).unwrap().file_attributes() & 0x0040_0000 == 0;
    let (free, kept, open) = (
        place.join("free.bin"),
        place.join("kept.bin"),
        place.join("open.bin"),
    );
    // Listed and read by another program, as a person's would be: Windows asks nothing of a
    // folder's own provider for its own reads (this test is the provider).
    let names = dir(&place);
    let read_out = |f: &Path, to: &str| -> Vec<u8> {
        let copy = out.join(to);
        assert!(Command::new("cmd")
            .args(["/c", "copy", "/b", "/y"])
            .arg(f)
            .arg(&copy)
            .status()
            .unwrap()
            .success());
        std::fs::read(&copy).unwrap()
    };
    for (f, to) in [(&free, "a"), (&kept, "b"), (&open, "c")] {
        assert!(
            names.iter().any(|n| f.ends_with(n)),
            "{} listed: {names:?}",
            f.display()
        );
        assert_eq!(read_out(f, to), bytes, "{} downloads whole", f.display());
        assert!(here(f));
    }
    // Kept on this device by choice ("Always keep on this device").
    assert!(Command::new("cmd")
        .args(["/c", "attrib", "+P"])
        .arg(&kept)
        .status()
        .unwrap()
        .success());
    // Wait for every file to be marked in sync again after the reads.
    std::thread::sleep(std::time::Duration::from_secs(2));
    let held = std::fs::File::open(&open).unwrap();

    let given = quince_vfs::room::make_room_sparing(
        std::slice::from_ref(&place),
        0,
        u64::MAX,
        std::time::Duration::ZERO,
    );
    drop(held);
    assert!(!here(&free), "the downloaded file was given back");
    assert!(here(&kept), "the file kept on this device stayed");
    assert!(here(&open), "the file open in a program stayed");
    assert_eq!(given, bytes.len() as u64);
    assert!(
        dir(&place).contains(&"free.bin".to_string()),
        "still listed"
    );
    assert_eq!(read_out(&free, "again"), bytes, "and opens again whole");

    drop(up);
    cloud::unregister(&place, &id);
    let _ = std::fs::remove_dir_all(&place);
    let _ = std::fs::remove_dir_all(&out);
}

/// Apple for the saves below (#265), as it is: what is sent, renamed or deleted shows in the
/// next listing, a write over a version that is no longer the file's is refused (Apple's
/// OP_LOCK_FAILURE), and every call that changes something is written down; a refused write
/// changes nothing, so it is written down apart. It starts with one file, Report.docx.
struct Drive {
    files: std::sync::Mutex<Vec<DriveItem>>,
    log: std::sync::Mutex<Vec<String>>,
    /// Writes Apple refused, the file being at another version: nothing written (#593).
    refused: std::sync::Mutex<Vec<String>>,
    /// How long an upload or a replacement takes, in milliseconds: long enough, when set, for
    /// the app to write again while one is on its way.
    slow: std::sync::atomic::AtomicU64,
    /// How long a listing takes to come back, in milliseconds: it shows the folder as it was
    /// when asked, as Apple's does arriving over the network (#711).
    lag: std::sync::atomic::AtomicU64,
}

impl Drive {
    fn slow(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.slow.load(std::sync::atomic::Ordering::SeqCst))
    }

    fn said(&self, what: String) {
        self.log.lock().unwrap().push(what);
    }
}

impl Remote for Drive {
    fn mkdir(&self, _: &DriveItem, _: &str) -> Fut<DriveItem> {
        Box::pin(async { Err("no folders here".to_string()) })
    }
    fn upload(&self, folder: &DriveItem, path: &Path) -> quince_vfs::Sends<DriveItem> {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let len = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        self.said(format!("upload {name} {len}"));
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        let mut sent = file(&format!("up-{name}"), stem, ext, len);
        sent.parent_id = Some(folder.drivewsid.clone());
        self.files.lock().unwrap().push(sent.clone());
        let slow = self.slow();
        quince_vfs::sends(async move {
            tokio::time::sleep(slow).await;
            Ok(sent)
        })
    }
    fn replace(&self, item: &DriveItem, path: &Path) -> quince_vfs::Sends<Option<DriveItem>> {
        let len = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(0);
        let slow = self.slow();
        let mut files = self.files.lock().unwrap();
        let now = match files.iter_mut().find(|f| f.drivewsid == item.drivewsid) {
            Some(f) if f.etag == item.etag => {
                f.size = Some(len);
                f.etag = Some(format!("{}+", f.etag.clone().unwrap_or_default()));
                Some(f.clone())
            }
            _ => None,
        };
        let line = format!("replace {} {len}", item.display_name());
        if now.is_some() {
            self.said(line);
        } else {
            self.refused.lock().unwrap().push(line);
        }
        quince_vfs::sends(async move {
            tokio::time::sleep(slow).await;
            Ok(now)
        })
    }
    fn rename(&self, item: &DriveItem, name: &str) -> Fut<()> {
        self.said(format!("rename {} {name}", item.display_name()));
        for f in self
            .files
            .lock()
            .unwrap()
            .iter_mut()
            .filter(|f| f.drivewsid == item.drivewsid)
        {
            let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
            f.name = stem.into();
            f.extension = Some(ext.into());
            f.etag = Some(format!("{}+", f.etag.clone().unwrap_or_default()));
        }
        Box::pin(async { Ok(()) })
    }
    fn move_to(&self, item: &DriveItem, folder: &DriveItem) -> Fut<()> {
        self.said(format!("move {} {}", item.display_name(), folder.name));
        Box::pin(async { Ok(()) })
    }
    fn delete(&self, item: &DriveItem) -> Fut<()> {
        self.said(format!("delete {}", item.display_name()));
        self.files
            .lock()
            .unwrap()
            .retain(|f| f.drivewsid != item.drivewsid);
        Box::pin(async { Ok(()) })
    }
    fn list(&self, folder: &str) -> Fut<Vec<DriveItem>> {
        let items = if folder == ROOT {
            self.files.lock().unwrap().clone()
        } else {
            Vec::new()
        };
        let lag =
            std::time::Duration::from_millis(self.lag.load(std::sync::atomic::Ordering::SeqCst));
        Box::pin(async move {
            tokio::time::sleep(lag).await;
            Ok(items)
        })
    }
    fn read(&self, item: &DriveItem, offset: u64, len: u64) -> Fut<Vec<u8>> {
        let end = (offset + len).min(item.size.unwrap_or(0) as u64);
        Box::pin(async move { Ok((offset..end).map(byte).collect()) })
    }
}

/// The library as Apple is.
struct Mirror(Arc<Drive>);

impl Store for Mirror {
    fn children(&self, folder: &str) -> Option<Vec<DriveItem>> {
        (folder == ROOT).then(|| self.0.files.lock().unwrap().clone())
    }
}

/// A Drive folder holding Apple's Report.docx, listed and opened once here (as the app saving
/// it has it), with `Drive` behind it. Taken down when dropped.
struct Saves {
    folder: Option<cloud::CloudFolder>,
    place: PathBuf,
    out: PathBuf,
    id: String,
    apple: Arc<Drive>,
    _rt: tokio::runtime::Runtime,
}

const REPORT: &str = "FILE::com.apple.CloudDocs::rep";

impl Saves {
    fn start(tag: &str) -> Saves {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
        let place = base.join(format!("Skykeep {tag} {}", std::process::id()));
        let out = std::env::temp_dir().join(format!("skykeep-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let apple = Arc::new(Drive {
            files: std::sync::Mutex::new(vec![file("rep", "Report", "docx", 5)]),
            log: std::sync::Mutex::default(),
            refused: std::sync::Mutex::default(),
            slow: std::sync::atomic::AtomicU64::new(0),
            lag: std::sync::atomic::AtomicU64::new(0),
        });
        let id = cloud::sync_root_id(&format!("{tag}{}", std::process::id())).unwrap();
        let shown = Shown {
            id: &id,
            name: "Skykeep saves",
            icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
        };
        let folder = cloud::start(
            &place,
            &shown,
            Provider::new(
                Arc::clone(&apple) as Arc<dyn Remote>,
                Arc::new(Mirror(Arc::clone(&apple))),
                rt.handle().clone(),
                out.join("sending"),
            ),
        )
        .expect("the cloud folder registers and connects");
        assert_eq!(dir(&place), ["Report.docx"]);
        copy_out(&place.join("Report.docx"), &out.join("opened.docx"));
        assert_eq!(std::fs::read(out.join("opened.docx")).unwrap().len(), 5);
        // Every mark Windows sets after the read settled before the save.
        std::thread::sleep(std::time::Duration::from_secs(3));
        Saves {
            folder: Some(folder),
            place,
            out,
            id,
            apple,
            _rt: rt,
        }
    }

    /// `line` run by cmd in the folder, as another program saving there.
    fn cmd(&self, line: &str) {
        use std::os::windows::process::CommandExt;
        let ok = Command::new("cmd")
            .arg("/c")
            .raw_arg(line)
            .current_dir(&self.place)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{line}");
    }

    fn said(&self) -> Vec<String> {
        self.apple.log.lock().unwrap().clone()
    }

    fn wait(&self, what: &str) {
        for _ in 0..150 {
            if self.said().iter().any(|l| l.starts_with(what)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        panic!("never reached Apple: {what}; Apple heard {:?}", self.said());
    }

    fn at_apple(&self) -> Vec<DriveItem> {
        self.apple.files.lock().unwrap().clone()
    }

    /// The save went into Apple's Report.docx itself: its id kept, the last save's bytes in
    /// it, and nothing else done at Apple — no upload beside it, no rename, nothing deleted.
    fn saved_in_place(&self) {
        self.wait("replace Report.docx");
        // A delete or rename Windows told of waits for the save to settle: given time to.
        std::thread::sleep(std::time::Duration::from_secs(6));
        let said = self.said();
        println!("Apple heard: {said:?}");
        assert!(
            !said.iter().any(|l| l.contains("conflicted copy")),
            "a save made a conflicted copy: {said:?}"
        );
        assert!(
            said.iter().all(|l| l.starts_with("replace Report.docx")),
            "a save is no upload, delete, rename or move: {said:?}"
        );
        assert_eq!(dir(&self.place), ["Report.docx"], "no copies beside it");
        let at_apple = self.at_apple();
        assert_eq!(at_apple.len(), 1, "one file at Apple: {at_apple:?}");
        assert_eq!(at_apple[0].drivewsid, REPORT, "the same file at Apple");
        let here = std::fs::metadata(self.place.join("Report.docx"))
            .unwrap()
            .len();
        assert_eq!(at_apple[0].size, Some(here as i64), "Apple has the save");
        assert_eq!(
            cloud::identity_of(&self.place.join("Report.docx")).map(|i| i.drivewsid),
            Some(REPORT.to_string()),
            "the file here is Apple's file again"
        );
    }
}

impl Drop for Saves {
    fn drop(&mut self) {
        drop(self.folder.take());
        cloud::unregister(&self.place, &self.id);
        let _ = std::fs::remove_dir_all(&self.place);
        let _ = std::fs::remove_dir_all(&self.out);
    }
}

/// A save written beside the file and renamed over it (MoveFileEx with REPLACE_EXISTING: Qt's
/// QSaveFile, JetBrains' safe write, many editors) goes into the same file at Apple: never
/// "Report (conflicted copy …).docx" beside it (#265).
#[test]
fn a_save_renamed_over_the_file_goes_into_it() {
    let s = Saves::start("renamed-over");
    s.cmd("echo second save> Report.docx.tmp && move /y Report.docx.tmp Report.docx");
    s.saved_in_place();
}

/// Word's save: the original renamed to ~WRLnnnn.tmp, the new one renamed in, the original
/// deleted. The same file at Apple takes the save: Apple's is never renamed to ~WRL…, never
/// deleted into Recently Deleted, and no new file is uploaded in its place (#265).
#[test]
fn words_save_goes_into_the_same_file() {
    let s = Saves::start("word");
    s.cmd("echo third save> ~WRD0001.tmp");
    s.cmd("ren Report.docx ~WRL0001.tmp && ren ~WRD0001.tmp Report.docx && del ~WRL0001.tmp");
    s.saved_in_place();
    assert!(
        !s.said().iter().any(|l| l.contains("~WRL")),
        "{:?}",
        s.said()
    );
}

/// ReplaceFileW (as .NET's File.Replace calls it, from another program), as .NET apps and many
/// editors save: the same file at Apple takes the save (#265).
#[test]
fn a_save_by_replace_file_goes_into_the_same_file() {
    let s = Saves::start("replacefile");
    // Full paths: .NET resolves a relative one against its own current directory, which
    // PowerShell does not keep in step with the process's. And no backup as [NullString]:
    // PowerShell passes $null to a string parameter as "", which Replace refuses.
    let (from, to) = (s.place.join("Report.new"), s.place.join("Report.docx"));
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            // Written and put in place in one go, as a program saving does: a file left a
            // while would be sent as a file of its own first.
            &format!(
                "[System.IO.File]::WriteAllText('{from}', 'fourth save!'); \
                 [System.IO.File]::Replace('{from}', '{to}', [NullString]::Value)",
                from = from.display(),
                to = to.display()
            ),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "File.Replace failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    s.saved_in_place();
}

/// A real conflict stays one: another device saved Report.docx after it was opened here, so a
/// save that replaces the file goes beside Apple's as exactly one conflicted copy, and Apple's
/// is left as that device saved it.
#[test]
fn a_replacing_save_over_a_file_changed_elsewhere_is_one_conflicted_copy() {
    let s = Saves::start("conflict");
    {
        let mut files = s.apple.files.lock().unwrap();
        files[0].etag = Some("e2".into());
        files[0].size = Some(7);
    }
    s.cmd("echo ours> Report.docx.tmp && move /y Report.docx.tmp Report.docx");
    s.wait("upload Report (conflicted copy ");
    std::thread::sleep(std::time::Duration::from_secs(6));
    let said = s.said();
    println!("Apple heard: {said:?}");
    assert_eq!(
        said.iter()
            .filter(|l| l.contains("conflicted copy"))
            .count(),
        1,
        "{said:?}"
    );
    assert!(
        !said.iter().any(|l| l.starts_with("replace")
            || l.starts_with("delete")
            || l.starts_with("rename")),
        "Apple's file is never written over, renamed or deleted: {said:?}"
    );
    let at_apple = s.at_apple();
    assert_eq!(at_apple.len(), 2, "{at_apple:?}");
    let theirs = at_apple.iter().find(|i| i.drivewsid == REPORT).unwrap();
    assert_eq!(
        (theirs.etag.as_deref(), theirs.size),
        (Some("e2"), Some(7)),
        "theirs untouched"
    );
    // Ours was offered over the version it was opened at and Apple refused it: that refusal,
    // not Apple's listing, is what says the file changed elsewhere (a listing can lag, #593).
    let refused = s.apple.refused.lock().unwrap().clone();
    assert_eq!(refused.len(), 1, "one write refused: {refused:?}");
}

/// A file written into in place (still its placeholder) while another device changed it at
/// Apple goes beside it as exactly one conflicted copy, and that copy then stays put. Before,
/// the copy was "converted" to a placeholder it already was, which failed, so it still named
/// the file it clashed with and clashed again: a copy of a copy every round (#265).
#[test]
fn a_file_written_in_place_over_a_change_elsewhere_is_one_conflicted_copy() {
    let s = Saves::start("inplace-conflict");
    {
        let mut files = s.apple.files.lock().unwrap();
        files[0].etag = Some("e2".into());
        files[0].size = Some(7);
    }
    s.cmd("echo more>> Report.docx");
    s.wait("upload Report (conflicted copy ");
    std::thread::sleep(std::time::Duration::from_secs(10));
    let said = s.said();
    println!("Apple heard: {said:?}");
    assert_eq!(
        said.iter()
            .filter(|l| l.contains("conflicted copy"))
            .count(),
        1,
        "one copy, never a copy of a copy: {said:?}"
    );
}

impl Saves {
    /// Another device saved Report.docx after it was read here.
    fn changed_elsewhere(&self) {
        let mut files = self.apple.files.lock().unwrap();
        files[0].etag = Some("e2".into());
        files[0].size = Some(7);
    }

    /// Every call Apple heard once nothing more has come for `quiet`.
    fn said_once_quiet(&self, quiet: std::time::Duration) -> Vec<String> {
        let mut said = self.said();
        loop {
            std::thread::sleep(quiet);
            let now = self.said();
            if now == said {
                return said;
            }
            said = now;
        }
    }

    /// One conflicted copy at Apple and only that, with Apple's Report.docx left as the other
    /// device saved it, the file here become that copy (its name and its identity) and holding
    /// what the copy at Apple holds.
    fn became_one_copy(&self, said: &[String]) {
        println!("Apple heard: {said:?}");
        let copies = said
            .iter()
            .filter(|l| l.starts_with("upload Report (conflicted copy "))
            .count();
        assert_eq!(copies, 1, "one conflict, one copy: {said:?}");
        assert!(
            said.iter()
                .all(|l| l.starts_with("upload Report (conflicted copy ")
                    || l.starts_with("replace Report (conflicted copy ")),
            "later saves go into the copy, never Apple's file, never renamed or deleted: {said:?}"
        );
        let at_apple = self.at_apple();
        assert_eq!(at_apple.len(), 2, "theirs and one copy: {at_apple:?}");
        let theirs = at_apple.iter().find(|i| i.drivewsid == REPORT).unwrap();
        assert_eq!(
            (theirs.etag.as_deref(), theirs.size),
            (Some("e2"), Some(7)),
            "theirs untouched"
        );
        let copy = at_apple.iter().find(|i| i.drivewsid != REPORT).unwrap();
        let here = self.place.join(copy.display_name());
        assert_eq!(
            cloud::identity_of(&here).map(|i| i.drivewsid),
            Some(copy.drivewsid.clone()),
            "the file here is the copy: {:?}",
            dir(&self.place)
        );
        assert_eq!(
            copy.size,
            Some(std::fs::metadata(&here).unwrap().len() as i64),
            "the copy at Apple has the last save"
        );
    }
}

/// A real conflict saved again and again while it goes (#497: an app holding the file and
/// writing to it, ten copies of one Word document at once): exactly one conflicted copy, and
/// every later save goes into that copy. Before, a conflicted send the file changed during
/// left the file naming Apple's version it was read at, so each next send clashed again and
/// put another copy beside it, for as long as the file kept changing.
#[test]
fn a_conflict_saved_again_while_it_goes_is_still_one_copy() {
    let s = Saves::start("conflict-busy");
    s.changed_elsewhere();
    // Each send takes three seconds, and the app saves again during each of the first three.
    s.apple
        .slow
        .store(3000, std::sync::atomic::Ordering::SeqCst);
    // The app (another process: Skykeep's own writes never mark a file out of sync) saves the
    // document it has open, under whatever name it has now.
    let save = |what: &str| {
        let here = dir(&s.place);
        assert_eq!(here.len(), 1, "one file here: {here:?}");
        // A space before >>: "save 0>>" is cmd's redirect of handle 0.
        s.cmd(&format!("echo {what} >> \"{}\"", here[0]));
    };
    save("save 0");
    for round in 1..=3 {
        for _ in 0..150 {
            if s.said().len() >= round {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(
            s.said().len() >= round,
            "send {round} never came: {:?}",
            s.said()
        );
        save(&format!("save {round}"));
    }
    let said = s.said_once_quiet(std::time::Duration::from_secs(8));
    s.became_one_copy(&said);
}

/// A real conflict found while Word still has the file open (it lets others read it, never
/// rename it): one conflicted copy, sent once. The file becomes that copy once Word lets go of
/// it. Before, the rename failed, the send was counted as failed, and every 25 seconds the file
/// was sent again as another copy for as long as Word held it (#497).
#[test]
fn a_conflict_found_while_word_holds_the_file_is_one_copy() {
    let s = Saves::start("conflict-held");
    s.changed_elsewhere();
    // Word, another process: the document saved, then opened again at once and held, letting
    // others only read it, as Word holds a document it has just saved.
    let path = s.place.join("Report.docx");
    let mut word = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "[System.IO.File]::AppendAllText('{p}', 'saved in Word'); \
                 $held = [System.IO.File]::Open('{p}', 'Open', 'ReadWrite', 'Read'); \
                 Start-Sleep -Seconds 600",
                p = path.display()
            ),
        ])
        .spawn()
        .unwrap();
    s.wait("upload Report (conflicted copy ");
    // Held for longer than any try again.
    std::thread::sleep(std::time::Duration::from_secs(35));
    let held = s.said();
    // Word closes the document.
    let _ = word.kill();
    let _ = word.wait();
    assert_eq!(held.len(), 1, "one send while Word holds it: {held:?}");
    let mut became = false;
    for _ in 0..60 {
        if dir(&s.place).iter().any(|n| n.contains("conflicted copy")) {
            became = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    assert!(became, "never became the copy: {:?}", dir(&s.place));
    let said = s.said_once_quiet(std::time::Duration::from_secs(6));
    s.became_one_copy(&said);
    assert_eq!(said.len(), 1, "nothing more to send: {said:?}");
}

/// Word opening a document and closing it unchanged: the file opened for writing and held, its
/// owner file "~$port.docx" made beside it and deleted again. Nothing goes to Apple.
#[test]
fn a_file_only_opened_in_word_sends_nothing() {
    let s = Saves::start("open-only");
    let (path, owner) = (s.place.join("Report.docx"), s.place.join("~$port.docx"));
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "$held = [System.IO.File]::Open('{p}', 'Open', 'ReadWrite', 'Read'); \
                 $read = New-Object byte[] 64; [void]$held.Read($read, 0, 64); \
                 [System.IO.File]::WriteAllText('{o}', 'owner'); \
                 Start-Sleep -Seconds 5; $held.Close(); Remove-Item -LiteralPath '{o}'",
                p = path.display(),
                o = owner.display()
            ),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let said = s.said_once_quiet(std::time::Duration::from_secs(6));
    assert!(said.is_empty(), "opening sent something: {said:?}");
    assert_eq!(dir(&s.place), ["Report.docx"]);
}

impl Saves {
    /// `from` renamed to `to` in Explorer's way, and nothing else: one rename at Apple after what
    /// it had heard before (`before`), nothing refused, no bytes sent and no conflicted copy;
    /// here the file under its new name, Apple's same file at the version the rename made.
    fn renamed_only(&self, from: &str, to: &str, before: &[String]) {
        let id = cloud::identity_of(&self.place.join(from))
            .unwrap()
            .drivewsid;
        self.cmd(&format!("ren {from} {to}"));
        let said = self.said_once_quiet(std::time::Duration::from_secs(6));
        let refused = self.apple.refused.lock().unwrap().clone();
        println!("Apple heard: {said:?}, refused: {refused:?}");
        let mut want = before.to_vec();
        want.push(format!("rename {from} {to}"));
        assert_eq!(said, want, "a rename sends a rename and nothing else");
        assert!(
            refused.is_empty(),
            "nothing sent over another version: {refused:?}"
        );
        let at_apple = self.at_apple();
        let it = at_apple.iter().find(|i| i.drivewsid == id).unwrap();
        assert_eq!(it.display_name(), to, "renamed at Apple: {at_apple:?}");
        let here = cloud::identity_of(&self.place.join(to)).unwrap();
        assert_eq!(
            (here.drivewsid, here.etag),
            (id, it.etag.clone()),
            "the file here is Apple's, at the version the rename made"
        );
    }
}

/// A synced file renamed in Explorer, with Apple's listing a moment slow: renamed at Apple and
/// nothing else (#711). Before, the watcher sent the renamed file's bytes over the version
/// before the rename, Apple refused them (the rename had moved it on), and they went up as
/// "Report1 (conflicted copy …).docx", which the file here then became.
#[test]
fn a_rename_is_only_a_rename() {
    let s = Saves::start("rename-slow");
    s.apple.lag.store(400, std::sync::atomic::Ordering::SeqCst);
    s.renamed_only("Report.docx", "Report1.docx", &[]);
    assert_eq!(s.at_apple().len(), 1, "one file at Apple");
    assert_eq!(dir(&s.place), ["Report1.docx"]);
}

/// The same with Apple's listing quick: before, the rename sent the file's bytes into it too,
/// and renamed it twice (#711).
#[test]
fn a_rename_with_a_quick_listing_is_only_a_rename() {
    let s = Saves::start("rename-quick");
    s.renamed_only("Report.docx", "Report1.docx", &[]);
    assert_eq!(s.at_apple().len(), 1, "one file at Apple");
    assert_eq!(dir(&s.place), ["Report1.docx"]);
}

/// A file made here, sent up and in sync, then renamed: one upload, one rename (#711).
#[test]
fn a_file_sent_from_here_then_renamed_is_only_renamed() {
    let s = Saves::start("rename-new");
    s.apple.lag.store(400, std::sync::atomic::Ordering::SeqCst);
    s.cmd("echo new notes> Notes.txt");
    s.wait("upload Notes.txt");
    // Marked in sync once Apple has it.
    let before = s.said_once_quiet(std::time::Duration::from_secs(4));
    assert_eq!(before, ["upload Notes.txt 11"]);
    s.renamed_only("Notes.txt", "Notes1.txt", &before);
    assert_eq!(s.at_apple().len(), 2, "Report.docx and the notes");
    assert_eq!(dir(&s.place), ["Notes1.txt", "Report.docx"]);
}

/// A file deleted here, with nothing saved in its place, is still deleted at Apple (into
/// Recently Deleted) once the delete has settled.
#[test]
fn a_file_deleted_here_is_deleted_at_apple() {
    let s = Saves::start("delete");
    s.cmd("del Report.docx");
    s.wait("delete Report.docx");
    std::thread::sleep(std::time::Duration::from_secs(3));
    let said = s.said();
    assert_eq!(said, ["delete Report.docx"], "{said:?}");
    assert!(s.at_apple().is_empty());
    assert!(dir(&s.place).is_empty());
}

/// The program in the save tests (tests/patterns): this test binary run again, making one part
/// of a session — its opening, one save, its closing — in the folder it is given, call by call,
/// as the program itself makes it. From another process, as every app's calls reach Windows:
/// Skykeep's own never mark a file out of sync. Does nothing when not run as that program.
#[test]
fn a_program_saving() {
    let Ok(job) = std::env::var("SKYKEEP_SAVE") else {
        return;
    };
    let job: Vec<&str> = job.split('\n').collect();
    let [dir, name, saves, part] = job[..] else {
        panic!("SKYKEEP_SAVE: {job:?}");
    };
    let s = patterns::session(name, saves.parse().unwrap());
    let steps = match part {
        "open" => s.open,
        "close" => s.close,
        n => s.saves[n.parse::<usize>().unwrap()].clone(),
    };
    patterns::replay(Path::new(dir), &steps);
}

/// One part of session `name` (`a_program_saving`) made by another program in `dir`.
fn as_the_program(dir: &Path, name: &str, saves: usize, part: &str) {
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "a_program_saving",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(
            "SKYKEEP_SAVE",
            format!("{}\n{name}\n{saves}\n{part}", dir.display()),
        )
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{name}, {part}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A Drive folder over the save tests' Apple (patterns::apple), taken down when dropped.
struct Saving {
    folder: Option<cloud::CloudFolder>,
    place: PathBuf,
    out: PathBuf,
    id: String,
    cloud: Arc<patterns::apple::Cloud>,
    rt: tokio::runtime::Runtime,
}

impl Saving {
    fn start(tag: &str, cloud: &Arc<patterns::apple::Cloud>) -> Saving {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let base = PathBuf::from(std::env::var("USERPROFILE").unwrap());
        let place = base.join(format!("Skykeep {tag} {}", std::process::id()));
        let out = std::env::temp_dir().join(format!("skykeep-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let id = cloud::sync_root_id(&format!("{tag}{}", std::process::id())).unwrap();
        let mut me = Saving {
            folder: None,
            place,
            out,
            id,
            cloud: Arc::clone(cloud),
            rt,
        };
        me.connect();
        me
    }

    fn connect(&mut self) {
        let shown = Shown {
            id: &self.id,
            name: "Skykeep saves",
            icon: "%SystemRoot%\\system32\\imageres.dll,-1043",
        };
        let folder = cloud::start(
            &self.place,
            &shown,
            Provider::new(
                Arc::new(patterns::apple::Apple(Arc::clone(&self.cloud))) as Arc<dyn Remote>,
                Arc::new(patterns::apple::Library(Arc::clone(&self.cloud))),
                self.rt.handle().clone(),
                self.out.join("sending"),
            ),
        )
        .expect("the cloud folder registers and connects");
        self.folder = Some(folder);
    }

    /// Skykeep quit and started again: the folder as Windows kept it, nothing of the last run
    /// remembered.
    fn restart(&mut self) {
        drop(self.folder.take());
        self.connect();
        // The start's walk of the folder done.
        std::thread::sleep(std::time::Duration::from_secs(2));
    }

    /// The app's library brought up to Apple and the folder brought up to the library, as a sync
    /// pass does.
    fn synced(&self) {
        self.cloud.sync();
        self.folder.as_ref().unwrap().refresh(ROOT);
    }

    /// Every change Apple made, once nothing more has come for longer than any save settles.
    fn said_once_quiet(&self) -> Vec<String> {
        let mut said = self.cloud.log();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(8));
            let now = self.cloud.log();
            if now == said {
                return said;
            }
            said = now;
        }
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        drop(self.folder.take());
        cloud::unregister(&self.place, &self.id);
        let _ = std::fs::remove_dir_all(&self.place);
        let _ = std::fs::remove_dir_all(&self.out);
    }
}

/// How a session is played on Windows.
#[derive(Clone, Copy, Default)]
struct Played {
    /// Skykeep restarted after the document was opened here (its bytes here from before).
    restarted: bool,
    /// Another device saves the document after the program opened it, brought down here before
    /// the program saves (a sync pass renews the file).
    saved_elsewhere: bool,
}

/// Session `name` played in a folder holding its document at Apple: the document's bytes
/// brought here by a program reading it, the program's opening, its saves 700 ms apart while
/// each write to Apple takes 1.5 s, and its closing, each by another program; then left until
/// nothing more reaches Apple.
fn played(name: &str, saves: usize, how: Played) -> (Saving, patterns::Session, Vec<String>) {
    let s = patterns::session(name, saves);
    let cloud = patterns::apple::Cloud::with(Some(s.doc));
    *cloud.slow.lock().unwrap() = std::time::Duration::from_millis(1500);
    let tag: String = name.chars().filter(char::is_ascii_alphanumeric).collect();
    let mut f = Saving::start(&format!("save{tag}"), &cloud);
    assert_eq!(listed(&f.place), sorted(&[s.doc, patterns::apple::OTHER]));
    copy_out(&f.place.join(s.doc), &f.out.join("read"));
    // Every mark Windows sets after the read settled.
    std::thread::sleep(std::time::Duration::from_secs(3));
    if how.restarted {
        f.restart();
    }
    as_the_program(&f.place, name, saves, "open");
    // Open a while: a lock or owner file made at the opening would have been sent by now.
    std::thread::sleep(std::time::Duration::from_millis(2500));
    if how.saved_elsewhere {
        cloud.saved_elsewhere();
        f.synced();
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    for n in 0..saves {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(700));
        }
        as_the_program(&f.place, name, saves, &n.to_string());
    }
    as_the_program(&f.place, name, saves, "close");
    let said = f.said_once_quiet();
    (f, s, said)
}

fn sorted(names: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    v.sort();
    v
}

/// What another program lists in `place` (`dir`), sorted as `sorted` sorts: cmd lists in the
/// file system's own order, which ignores case.
fn listed(place: &Path) -> Vec<String> {
    let mut here = dir(place);
    here.sort();
    here
}

/// The document is still one file at Apple, its own id, written over in place with the last
/// save; nothing else went to Apple; and the file here is Apple's file again.
fn kept_as_one_file(f: &Saving, s: &patterns::Session, said: &[String]) {
    let cloud = &f.cloud;
    let what = format!(
        "{}: Apple heard {said:?}, refused {:?}; Apple has {:?}; here {:?}",
        s.app,
        cloud.refused.lock().unwrap(),
        cloud.names(),
        listed(&f.place)
    );
    println!("{what}");
    assert!(!said.is_empty(), "nothing reached Apple: {what}");
    assert!(
        said.iter().all(|l| *l == format!("replace {}", s.doc)),
        "only writes into the document itself, never an upload, rename or delete: {what}"
    );
    assert!(
        cloud.refused.lock().unwrap().is_empty(),
        "no write over a version that was not Apple's: {what}"
    );
    let at_apple = sorted(&[s.doc, patterns::apple::OTHER]);
    assert_eq!(
        cloud.names(),
        at_apple,
        "one file, nothing beside it: {what}"
    );
    assert_eq!(
        cloud.file(s.doc).map(|i| i.drivewsid),
        Some(patterns::apple::DOC.to_string()),
        "the same file at Apple: {what}"
    );
    assert_eq!(
        cloud.bytes_of(s.doc).as_ref(),
        s.saved.last(),
        "Apple has the last save: {what}"
    );
    let mut here = at_apple;
    here.extend(s.kept_here.iter().cloned());
    here.sort();
    assert_eq!(listed(&f.place), here, "here as at Apple: {what}");
    assert_eq!(
        cloud::identity_of(&f.place.join(s.doc)).map(|i| i.drivewsid),
        Some(patterns::apple::DOC.to_string()),
        "the file here is Apple's file again: {what}"
    );
}

/// A save over another device's: exactly one conflicted copy, holding this computer's save, the
/// other device's document left as it saved it, nothing deleted or renamed at Apple.
fn kept_beside_as_one_copy(f: &Saving, s: &patterns::Session, said: &[String]) {
    let cloud = &f.cloud;
    let what = format!(
        "{}: Apple heard {said:?}, refused {:?}; Apple has {:?}; here {:?}",
        s.app,
        cloud.refused.lock().unwrap(),
        cloud.names(),
        listed(&f.place)
    );
    println!("{what}");
    let (stem, ext) = s.doc.rsplit_once('.').unwrap();
    let copies: Vec<String> = cloud
        .names()
        .into_iter()
        .filter(|n| n.starts_with(&format!("{stem} (conflicted copy ")) && n.ends_with(ext))
        .collect();
    assert_eq!(copies.len(), 1, "exactly one conflicted copy: {what}");
    assert!(
        said.iter()
            .all(|l| l.starts_with("upload ") || l.starts_with("replace ")),
        "nothing deleted or renamed at Apple: {what}"
    );
    assert_eq!(
        said.iter().filter(|l| l.starts_with("upload ")).count(),
        1,
        "the copy uploaded once: {what}"
    );
    assert!(
        !said.iter().any(|l| *l == format!("replace {}", s.doc)),
        "the other device's document never written over: {what}"
    );
    assert_eq!(
        cloud.bytes_of(s.doc).as_deref(),
        Some(patterns::apple::THEIRS),
        "{what}"
    );
    assert_eq!(
        cloud.bytes_of(&copies[0]).as_ref(),
        s.saved.last(),
        "the copy holds this computer's save: {what}"
    );
}

/// `name`'s session saved three times over a document nobody else changed.
fn saves_keep_one_file(name: &str) {
    let (f, s, said) = played(name, 3, Played::default());
    kept_as_one_file(&f, &s, &said);
}

#[test]
fn obsidian_saves() {
    saves_keep_one_file("obsidian");
}

#[test]
fn vs_code_saves() {
    saves_keep_one_file("vscode");
}

#[test]
fn keepassxc_saves() {
    saves_keep_one_file("keepassxc");
}

#[test]
fn keepassxc_saves_with_safe_saves_off() {
    saves_keep_one_file("keepassxc-unsafe");
}

#[test]
fn keepass_2_saves() {
    saves_keep_one_file("keepass2");
}

#[test]
fn keepass_2_saves_through_transactional_ntfs() {
    saves_keep_one_file("keepass2-txf");
}

#[test]
fn libreoffice_saves() {
    saves_keep_one_file("libreoffice");
}

#[test]
fn jetbrains_ides_save() {
    saves_keep_one_file("jetbrains");
}

#[test]
fn microsoft_word_saves() {
    saves_keep_one_file("word");
}

#[test]
fn microsoft_excel_saves() {
    saves_keep_one_file("excel");
}

#[test]
fn dotnet_file_replace_saves() {
    saves_keep_one_file("dotnet-replace");
}

/// File.Replace with a backup: the document keeps its file at Apple; the backup it asks for is a
/// file of its own beside it (the program's, as it made it), never the document renamed. One
/// save: a second onto the same backup name replaces that backup with no notice from Windows,
/// which these tests do not cover yet.
#[test]
fn dotnet_file_replace_saves_with_a_backup() {
    let (f, s, said) = played("dotnet-replace-backup", 1, Played::default());
    let cloud = &f.cloud;
    let what = format!("Apple heard {said:?}; Apple has {:?}", cloud.names());
    println!("{what}");
    assert_eq!(
        cloud.file(s.doc).map(|i| i.drivewsid),
        Some(patterns::apple::DOC.to_string()),
        "the same file at Apple: {what}"
    );
    assert_eq!(cloud.bytes_of(s.doc).as_ref(), s.saved.last(), "{what}");
    assert_eq!(
        said,
        [
            format!("replace {}", s.doc),
            "upload settings.json.bak".to_string()
        ],
        "the document written over in place, the backup its own file: {what}"
    );
    assert!(
        !said
            .iter()
            .any(|l| l.starts_with("delete ") || l.starts_with("rename ")),
        "{what}"
    );
    assert_eq!(
        cloud.names(),
        sorted(&[s.doc, patterns::apple::OTHER, "settings.json.bak"]),
        "{what}"
    );
}

/// Saves that put a new file in the document's place (renamed over it, moved in, ReplaceFileW,
/// written whole) of a document opened before Skykeep last started — after every reboot, every
/// update — go into the same file. Windows tells of none of these, and the last run's memory of
/// what the file was is gone: each made a conflicted copy (#265).
#[test]
fn saves_after_a_restart_keep_one_file() {
    for name in [
        "libreoffice",
        "keepassxc",
        "keepass2-txf",
        "dotnet-replace",
        "obsidian",
    ] {
        let (f, s, said) = played(
            name,
            2,
            Played {
                restarted: true,
                ..Played::default()
            },
        );
        kept_as_one_file(&f, &s, &said);
    }
}

/// Another device saved the document after the program opened it here, and that save was
/// brought down before the program saved (a sync pass renews the file): the program's save is
/// kept beside it as exactly one conflicted copy, never written over it. For a save that puts a
/// new file in the document's place, renames it away or deletes it first.
///
/// Not for one that writes the file over in place: run 48968329705 saw Obsidian's save (opened
/// to be written whole) go over the other device's version with no refusal. Windows, it seems,
/// fetches a renewed file's bytes for any open that writes, and a fetch is all Skykeep hears of a
/// program reading a file: such a save is then taken as one made after reading that version. On
/// Linux the same save is a conflict (saves.rs), as FUSE hears only real reads.
fn saved_over_a_change_made_elsewhere(name: &str) {
    let (f, s, said) = played(
        name,
        1,
        Played {
            saved_elsewhere: true,
            ..Played::default()
        },
    );
    kept_beside_as_one_copy(&f, &s, &said);
}

#[test]
fn libreoffice_saves_over_a_change_made_elsewhere() {
    saved_over_a_change_made_elsewhere("libreoffice");
}

#[test]
fn microsoft_word_saves_over_a_change_made_elsewhere() {
    saved_over_a_change_made_elsewhere("word");
}

#[test]
fn keepass_2_saves_over_a_change_made_elsewhere() {
    saved_over_a_change_made_elsewhere("keepass2");
}
