//! A service's sync, shared by the desktop app and the phone's engine (see Cargo.toml).

pub mod calendar;
pub mod contacts;
pub mod library_lock;
pub mod notes;
pub mod pass;
pub mod photos;
pub mod queue;
pub mod reminders;
pub mod shared_albums;
pub mod switch;

/// What went wrong in the background, never with anything of the person's in it — no names,
/// record ids, addresses or Apple's answers: on the terminal in a development build, and in the
/// diagnostics log while the person has it on (`quince_icloud::quiet`).
#[macro_export]
macro_rules! quiet {
    ($($t:tt)*) => {
        $crate::__quiet(concat!(file!(), ":", line!()), format_args!($($t)*))
    };
}

#[doc(hidden)]
pub use quince_icloud::quiet as __quiet;
