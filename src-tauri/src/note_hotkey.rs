//! The "new note" key on Windows, held by Skykeep itself (MODDED).
//!
//! It used to be the hotkey of the Start menu's "Nueva nota" shortcut: Explorer waits about
//! three seconds before it runs a shortcut's key, and then a second skykeep.exe had to start
//! only to hand the launch to this one. Registered here, the key reaches the process already
//! running and the note's window is made at once.
//!
//! The chord is kept in `note-hotkey.txt` in the state folder, written as the window writes it
//! ("Ctrl+Alt+Shift+N"). A key still on the shortcut is taken over at startup and cleared from
//! it, so the two never fire together.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use tauri::AppHandle;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PostThreadMessageW, MSG, WM_APP, WM_HOTKEY,
};

/// The thread that holds the key, told to read the chord again with `WM_APP`.
static THREAD: AtomicU32 = AtomicU32::new(0);
static FILE: OnceLock<PathBuf> = OnceLock::new();
/// Told to the thread as Skykeep ends, and set once the shortcut has its key back.
const GIVE_BACK: u32 = WM_APP + 1;
static GIVEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const HELD: i32 = 1;
const PROBE: i32 = 2;

const NAMED: [(&str, u32); 6] = [
    ("Backspace", 0x08),
    ("ArrowLeft", 0x25),
    ("ArrowUp", 0x26),
    ("ArrowRight", 0x27),
    ("ArrowDown", 0x28),
    ("Delete", 0x2E),
];

/// A chord as the window writes it, for `RegisterHotKey`. None without a modifier: a bare key
/// taken from every program is never meant.
fn parse(chord: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let (held, key) = chord.rsplit_once('+')?;
    let mut mods = MOD_NOREPEAT;
    for part in held.split('+') {
        mods |= match part {
            "Ctrl" => MOD_CONTROL,
            "Alt" => MOD_ALT,
            "Shift" => MOD_SHIFT,
            _ => return None,
        };
    }
    let vk = match key.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => u32::from(c.to_ascii_uppercase()),
        _ => match NAMED.iter().find(|(name, _)| *name == key) {
            Some((_, vk)) => *vk,
            None => {
                let n: u32 = key.strip_prefix('F')?.parse().ok()?;
                if !(1..=12).contains(&n) {
                    return None;
                }
                0x70 + n - 1
            }
        },
    };
    Some((mods, vk))
}

/// A shortcut file's hotkey word (key in the low byte, HOTKEYF_* in the high) as a chord.
fn chord_of(word: u16) -> Option<String> {
    let (vk, flags) = (u32::from(word & 0xFF), word >> 8);
    let key = match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from(vk as u8).to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        _ => NAMED.iter().find(|(_, v)| *v == vk)?.0.to_string(),
    };
    if flags & 0b111 == 0 {
        return None;
    }
    let mut chord = String::new();
    for (bit, name) in [(2, "Ctrl+"), (4, "Alt+"), (1, "Shift+")] {
        if flags & bit != 0 {
            chord.push_str(name);
        }
    }
    Some(chord + &key)
}

/// A chord as a shortcut file's hotkey word.
fn word_of(chord: &str) -> Option<u16> {
    let (mods, vk) = parse(chord)?;
    let mut flags = 0u16;
    for (held, bit) in [(MOD_SHIFT, 1), (MOD_CONTROL, 2), (MOD_ALT, 4)] {
        if mods.0 & held.0 != 0 {
            flags |= bit;
        }
    }
    // The arrows and Delete are extended keys (HOTKEYF_EXT).
    if matches!(vk, 0x25..=0x28 | 0x2E) {
        flags |= 8;
    }
    Some((flags << 8) | vk as u16)
}

/// The key on the Start menu's "Nueva nota" shortcut, cleared from it: Explorer lets go of it,
/// and it is ours to register.
fn take_from_shortcut() -> Option<String> {
    chord_of(shortcut_key(0)?)
}

/// The shortcut's hotkey word made `put`, and what it was before.
fn shortcut_key(put: u16) -> Option<u16> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    let path = PathBuf::from(std::env::var_os("APPDATA")?)
        .join(r"Microsoft\Windows\Start Menu\Programs\Nueva nota.lnk");
    if !path.is_file() {
        return None;
    }
    let at = HSTRING::from(path.as_os_str());
    // SAFETY: COM on this thread of our own; every object released before it is uninitialized.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let taken = (|| -> windows::core::Result<u16> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = link.cast()?;
            file.Load(&at, STGM_READWRITE)?;
            let word = link.GetHotkey()?;
            if word != put {
                link.SetHotkey(put)?;
                file.Save(&at, true)?;
                SHChangeNotify(
                    SHCNE_UPDATEITEM,
                    SHCNF_PATHW | SHCNF_FLUSH,
                    Some(at.as_ptr().cast()),
                    None,
                );
            }
            Ok(word)
        })();
        CoUninitialize();
        taken.ok()
    }
}

/// Skykeep is ending: the key goes back to the Start menu's shortcut, so that with nothing
/// running it still opens a new note — Windows starting Skykeep for it, as slowly as it does.
/// The next start takes it over again. Waited for, briefly: the process ends right after.
pub fn give_back() {
    let thread = THREAD.load(Ordering::SeqCst);
    // SAFETY: a message to our own thread.
    if thread == 0 || unsafe { PostThreadMessageW(thread, GIVE_BACK, WPARAM(0), LPARAM(0)) }.is_err()
    {
        return;
    }
    for _ in 0..40 {
        if GIVEN.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Hold the chord in the file, if there is one. Tried for a few seconds: Explorer gives up a
/// shortcut's key a moment after the shortcut loses it.
fn register(file: &Path) -> bool {
    let chord = std::fs::read_to_string(file).unwrap_or_default();
    let Some((mods, vk)) = parse(chord.trim()) else {
        return false;
    };
    for _ in 0..20 {
        // SAFETY: a hotkey of this thread's own, with no window.
        if unsafe { RegisterHotKey(None, HELD, mods, vk) }.is_ok() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    quiet!("the new-note key {} is taken by another program", chord.trim());
    false
}

/// Listen for the key for as long as Skykeep runs.
pub fn start(app: AppHandle, dir: &Path) {
    let file = dir.join("note-hotkey.txt");
    let _ = FILE.set(file.clone());
    std::thread::spawn(move || {
        if let Some(chord) = take_from_shortcut() {
            let _ = std::fs::write(&file, chord);
        }
        // SAFETY: plain calls on this thread; the message loop is its own.
        THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
        let mut held = register(&file);
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
            match msg.message {
                WM_HOTKEY => crate::apps::new_float(app.clone()),
                WM_APP => {
                    if held {
                        let _ = unsafe { UnregisterHotKey(None, HELD) };
                    }
                    held = register(&file);
                }
                GIVE_BACK => {
                    // Let go first: Explorer cannot take a key this process still holds.
                    if held {
                        let _ = unsafe { UnregisterHotKey(None, HELD) };
                    }
                    let chord = std::fs::read_to_string(&file).unwrap_or_default();
                    if let Some(word) = word_of(chord.trim()) {
                        shortcut_key(word);
                    }
                    GIVEN.store(true, Ordering::SeqCst);
                    return;
                }
                _ => {}
            }
        }
    });
}

/// Settings changed the chord ("" for none): refused if another program has it.
pub fn set(chord: &str) -> Result<(), String> {
    let file = FILE.get().ok_or("The shortcut is not ready yet.")?;
    let current = std::fs::read_to_string(file).unwrap_or_default();
    if !chord.is_empty() && chord != current.trim() {
        let (mods, vk) = parse(chord).ok_or("Invalid shortcut")?;
        // SAFETY: registered and let go on this same thread, only to learn whether it is free.
        unsafe {
            RegisterHotKey(None, PROBE, mods, vk)
                .map_err(|_| "Windows ya tiene asignada esta combinación.".to_string())?;
            let _ = UnregisterHotKey(None, PROBE);
        }
    }
    std::fs::write(file, chord).map_err(|e| e.to_string())?;
    let thread = THREAD.load(Ordering::SeqCst);
    if thread != 0 {
        // SAFETY: a message to our own thread.
        let _ = unsafe { PostThreadMessageW(thread, WM_APP, WPARAM(0), LPARAM(0)) };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_round_trip() {
        // Ctrl+Alt+Shift+N as a shortcut file keeps it: N, with SHIFT|CONTROL|ALT.
        assert_eq!(chord_of(0x074E).as_deref(), Some("Ctrl+Alt+Shift+N"));
        let (mods, vk) = parse("Ctrl+Alt+Shift+N").unwrap();
        assert_eq!(vk, 0x4E);
        assert_eq!(mods, MOD_NOREPEAT | MOD_CONTROL | MOD_ALT | MOD_SHIFT);
        assert_eq!(parse("Ctrl+F12").map(|(_, vk)| vk), Some(0x7B));
        assert_eq!(parse("Ctrl+Alt+ArrowUp").map(|(_, vk)| vk), Some(0x26));
        assert!(parse("N").is_none());
        assert!(parse("").is_none());
        assert!(chord_of(0x004E).is_none());
        assert_eq!(word_of("Ctrl+Alt+Shift+N"), Some(0x074E));
        assert_eq!(chord_of(word_of("Ctrl+Alt+ArrowUp").unwrap()).as_deref(), Some("Ctrl+Alt+ArrowUp"));
    }
}
