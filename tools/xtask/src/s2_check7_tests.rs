// SPDX-License-Identifier: MPL-2.0
//! OT-61 S2 check 7's predicate (`script-closure-probe`'s `check7_logic.rs`,
//! `#[path]`-included as the kernel's `*_logic.rs` files are). Times are
//! plain milliseconds here; the probe passes send stamps (`Instant`). The
//! anchor is the script's `console.log`, sent right after its mutation (the
//! PM's ruling on Janus's review of #129). Hand-written cases.

#[path = "../../../userland/script-closure-probe/src/check7_logic.rs"]
mod check7_logic;

use check7_logic::displayed_after;

/// A list sent only before the script's log (at 10 ms, the log at 20 ms,
/// nothing after): it laid out the DOM before the mutation, so check 7 fails.
#[test]
fn a_list_only_before_the_log_fails() {
    assert!(!displayed_after(&[10u64], Some(20)));
}

#[test]
fn a_list_after_the_log_passes() {
    assert!(displayed_after(&[30u64], Some(20)));
    // One before and one after: the one after is enough.
    assert!(displayed_after(&[10u64, 30], Some(20)));
}

/// No log stamp at all: check 7 can't pass without its anchor.
#[test]
fn no_log_stamp_fails() {
    assert!(!displayed_after(&[30u64], None));
    assert!(!displayed_after::<u64>(&[], None));
}

/// "Strictly after": a list stamped at the log's own instant isn't after it.
#[test]
fn a_list_at_the_same_instant_fails() {
    assert!(!displayed_after(&[20u64], Some(20)));
}

#[test]
fn no_list_fails() {
    assert!(!displayed_after::<u64>(&[], Some(20)));
}
