fn main() {
    windows_main_stack();
    let attributes = tauri_build::Attributes::new().windows_attributes(windows_manifest());
    if let Err(error) = tauri_build::try_build(attributes) {
        // As tauri_build::build() says it.
        println!("{error:#}");
        std::process::exit(1);
    }
}

/// Tauri's Windows manifest (Common Controls 6) in every program this package links: the app,
/// and the tests.
///
/// tauri-build puts it in the app's resource file, which Cargo links into the program alone
/// (`rustc-link-arg-bins`). The app's unit tests are the library's (lib.rs), a program of their
/// own with no manifest: Windows gave it the old Common Controls, without the TaskDialogIndirect
/// the dialog plugin imports, and the tests ended before the first one ran
/// (STATUS_ENTRYPOINT_NOT_FOUND, tauri#13419). With MSVC the linker embeds the same manifest
/// (windows-app-manifest.xml, tauri-build's own) in each instead; /MANIFESTUAC:NO adds no
/// execution level, so the app's manifest is what it was. The GNU target keeps Tauri's way.
fn windows_manifest() -> tauri_build::WindowsAttributes {
    let msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !msvc {
        return tauri_build::WindowsAttributes::new();
    }
    let manifest =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("windows-app-manifest.xml");
    println!("cargo:rerun-if-changed=windows-app-manifest.xml");
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFESTUAC:NO");
    tauri_build::WindowsAttributes::new_without_app_manifest()
}

/// The main thread's stack on Windows the size it is on Linux and macOS: 8 MiB, not the 1 MiB
/// Windows gives a program that asks for nothing.
///
/// Every command the windows call starts on the main thread (WebView2 hands its messages there),
/// and in a release build Tauri passes an async command's future by value into the runtime's
/// spawn, copied through several frames on the way. With Skykeep's command table that came to
/// more than 1 MiB on some starts, and Windows ended the process with a stack overflow
/// (0xc00000fd) right after the session was taken up — no panic, so no report (#434, #444,
/// #512). Linux and macOS never saw it, with eight times the room. The futures are kept small
/// too (tests/command_futures.rs); this is the room every platform gives besides.
///
/// Reserved address space, not memory: the pages are committed only as the stack reaches them.
fn windows_main_stack() {
    const STACK: u32 = 8 * 1024 * 1024;
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bins=/STACK:{STACK}"),
        Ok("gnu") => println!("cargo:rustc-link-arg-bins=-Wl,--stack,{STACK}"),
        _ => {}
    }
}
