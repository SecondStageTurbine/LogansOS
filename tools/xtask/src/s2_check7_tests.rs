// SPDX-License-Identifier: MPL-2.0
//! OT-61 S2 check 7's predicate (`script-closure-probe`'s `check7_logic.rs`,
//! `#[path]`-included as the kernel's `*_logic.rs` files are). Times are
//! plain milliseconds here; the probe passes send stamps (`Instant`).
//! Hand-written cases, the first from Janus's review of #129.

#[path = "../../../userland/script-closure-probe/src/check7_logic.rs"]
mod check7_logic;

use check7_logic::displayed_after_load;

/// The review's case: a list at 10 ms, the load at 20 ms, nothing after.
/// Any list existed, but none followed the load, so check 7 must fail.
#[test]
fn a_list_only_before_the_load_fails() {
    assert!(!displayed_after_load(&[10u64], Some(20)));
}

#[test]
fn a_list_after_the_load_passes() {
    assert!(displayed_after_load(&[30u64], Some(20)));
    // One before and one after: the one after is enough.
    assert!(displayed_after_load(&[10u64, 30], Some(20)));
}

/// "Strictly after": a list stamped at the load's own instant isn't after it.
#[test]
fn a_list_at_the_same_instant_fails() {
    assert!(!displayed_after_load(&[20u64], Some(20)));
}

#[test]
fn no_list_or_no_load_fails() {
    assert!(!displayed_after_load::<u64>(&[], Some(20)));
    assert!(!displayed_after_load(&[30u64], None));
}
