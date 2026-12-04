fn main() {
    windows_main_stack();
    tauri_build::build()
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
