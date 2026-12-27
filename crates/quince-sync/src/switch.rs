//! Settings' Apps Using iCloud, as a Mac has it: one switch per app, kept in the library with
//! the account's other settings. On until it is turned off. An app switched off is not read
//! from Apple and nothing of it is sent: what is here stays, changes made meanwhile wait in the
//! queue, and both go on as it is turned back on.

use crate::library_lock::LibraryLock;
use quince_core::Library;

/// The apps with a switch, by the service name their passes and queues use, in a Mac's order.
pub const APPS: [&str; 6] = [
    "photos",
    "drive",
    "notes",
    "reminders",
    "contacts",
    "calendar",
];

/// Where `service`'s switch is kept: with the account's records, not with this computer's own
/// choices (`settings.*`). As `settings.sync.*` (0.4.0) a switch stayed for the next account to
/// sign in, and an account's own came back overwritten when its library was brought back.
#[must_use]
pub fn key(service: &str) -> String {
    format!("sync.{service}")
}

/// Whether `service` syncs. On unless Settings turned it off; any queue other than the six
/// apps' own (another account's, `calendar:…`) has no switch and always goes.
#[must_use]
pub fn on(library: &Library, service: &str) -> bool {
    library.state(&key(service)).ok().flatten().as_deref() != Some("off")
}

/// [`on`], read beside a pass. A library that can't be read counts as on: a switch never turns
/// itself off.
pub async fn is_on(data: &LibraryLock, service: &str) -> bool {
    data.read(|library| Ok(on(library, service)))
        .await
        .unwrap_or(true)
}

/// Turn `service`'s switch on or off.
pub fn set(library: &mut Library, service: &str, on: bool) -> quince_core::Result<()> {
    library.set_state(&key(service), if on { "on" } else { "off" })
}

/// Said when something asks Apple for an app whose switch is off.
#[must_use]
pub fn off_words(service: &str) -> String {
    let name = match service {
        "drive" => "iCloud Drive",
        "calendar" => "Calendars",
        other => crate::pass::label(other),
    };
    format!("{name} is turned off in Settings › Apps Using iCloud.")
}

/// `Ok` while `service` syncs; switched off, why nothing is asked of Apple for it.
pub async fn ensure_on(data: &LibraryLock, service: &str) -> Result<(), String> {
    if is_on(data, service).await {
        Ok(())
    } else {
        Err(off_words(service))
    }
}
