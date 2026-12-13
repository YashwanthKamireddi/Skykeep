//! One turn of a loop that runs for as long as the app does, with a panic inside it ending
//! that turn alone.
//!
//! The outbox's sender, the subscribed calendars' refresher and each calendar account's
//! watch are tasks that loop for the whole run. A panic in one (a record or a file its reader
//! did not expect) unwound the task and ended it: from then on nothing more was sent, or
//! refreshed, until Skykeep was started again, and nothing said so. A sync pass already ends
//! as failed on a panic and the others carry on (`quince_sync::pass::guarded`, issue #14);
//! these turns now do the same. What failed is said where the turn has a place to say it,
//! and the loop goes on.

use futures_util::FutureExt;
use std::panic::AssertUnwindSafe;

/// `turn` run to its end, or `None` when it panicked: written down (never what the panic
/// said, which may hold a record's text), and the caller carries on.
pub async fn turn<F: std::future::Future>(what: &str, turn: F) -> Option<F::Output> {
    match AssertUnwindSafe(turn).catch_unwind().await {
        Ok(done) => Some(done),
        Err(_) => {
            told(what);
            None
        }
    }
}

/// [`turn`] for work that does not wait: reading a file already in memory.
pub fn now<T>(what: &str, turn: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(AssertUnwindSafe(turn)) {
        Ok(done) => Some(done),
        Err(_) => {
            told(what);
            None
        }
    }
}

fn told(what: &str) {
    quiet!("{what} panicked; carried on");
    crate::diagnostics::note(&format!("{what} hit a problem and carried on"));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn that panics is `None` and the caller goes on to the next; one that ends is its
    /// answer.
    #[test]
    fn a_panicking_turn_ends_alone() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            let mut done = Vec::new();
            for n in 0..3 {
                let got = turn("a test loop", async move {
                    assert!(n != 1, "a record nobody expected");
                    n
                })
                .await;
                done.push(got);
            }
            assert_eq!(done, [Some(0), None, Some(2)]);
        });
        assert_eq!(now("a test read", || 7), Some(7));
        assert_eq!(now("a test read", || -> i32 { panic!("unreadable") }), None);
    }
}
