// SPDX-License-Identifier: MPL-2.0
//! S2 check 7's predicate, pure so xtask's host tests can include it
//! (`#[path]`, the `*_logic.rs` precedent) without Servo.
//!
//! Check 7 asks for the script thread's own display reflow *after* the load
//! event, not just any display list: a list sent before the load completed
//! with none after it must fail (Janus's review of #129, relay 437). Both
//! times are stamped on the script thread when the message is sent (the
//! paint callback and the embedder channel's waker run during the send), so
//! they are in that thread's program order.

/// Whether some display list was sent strictly after the load completed.
/// `false` when the load never completed.
pub fn displayed_after_load<T: PartialOrd + Copy>(lists: &[T], complete_at: Option<T>) -> bool {
    match complete_at {
        Some(done) => lists.iter().any(|&t| t > done),
        None => false,
    }
}
