// Skykeep, the program: everything it does is the library's (lib.rs). Tauri's context — the
// configuration and the window's built files — is made here, so a rebuilt interface compiles
// this file again and not the whole app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    quince_app_lib::run(|| tauri::generate_context!());
}
