//! The iPhone on this computer: its notifications over Bluetooth LE, as a smartwatch gets them
//! (Apple Notification Center Service), with nothing installed on the iPhone.
//!
//! [`ancs`] is the protocol as Apple's specification defines it; [`session`] is one connection's
//! worth of it, apart from any Bluetooth stack — bytes in, requests and typed updates out — so
//! every system drives the same logic and only moves bytes. Proven end to end on a real iPhone
//! (iOS 27.3) and Linux (BlueZ 5.88) on 16 Dec 2026: pairing, the iPhone reconnecting by itself,
//! and a notification arriving within a tenth of a second of the phone posting it.

pub mod ancs;
pub mod code;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod session;

pub use ancs::{Action, Category};
pub use code::one_time_code;
pub use session::{Notification, Session, Update, WriteError};
