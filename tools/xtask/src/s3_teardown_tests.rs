// SPDX-License-Identifier: MPL-2.0
//! OT-61 S3a check 11's predicate (`script-closure-probe`'s
//! `teardown_logic.rs`, `#[path]`-included as `s2_check7_tests` includes
//! check 7's). Hand-written cases, including the schedule from Janus's
//! re-check of #151 (relay 461): a pool of two where one worker hasn't reached
//! its start handler yet.

#[path = "../../../userland/script-closure-probe/src/teardown_logic.rs"]
mod teardown_logic;

use teardown_logic::{Teardown, both_ended};

/// A frame whose instance is fully torn down, with a pool of `n`.
fn done(n: usize) -> Teardown {
    Teardown {
        scene_builder_ended: true,
        backend_ended: true,
        released: true,
        workers_total: n,
        workers_started: n,
        workers_exited: n,
        ..Teardown::default()
    }
}

#[test]
fn a_full_teardown_passes() {
    assert!(done(2).all_ended());
    assert!(both_ended(&[Some(done(2)), Some(done(4))]));
}

/// Janus's schedule: pool of 2, worker #1 descheduled before its start
/// handler, worker #0 started and exited. Started == exited, but not the
/// pool's size, so the frame isn't torn down and check 11 fails, on either
/// frame.
#[test]
fn a_worker_not_yet_started_fails_check_11() {
    let late = Teardown {
        workers_started: 1,
        workers_exited: 1,
        ..done(2)
    };
    assert!(!late.all_ended());
    assert!(!both_ended(&[Some(late), Some(done(2))]));
    assert!(!both_ended(&[Some(done(2)), Some(late)]));
}

#[test]
fn a_worker_started_but_not_exited_fails() {
    let t = Teardown {
        workers_exited: 1,
        ..done(2)
    };
    assert!(!t.all_ended());
}

/// A pool whose size wasn't read (0) can't pass, even with matching counts.
#[test]
fn an_unknown_pool_size_fails() {
    assert!(!done(0).all_ended());
}

#[test]
fn each_loop_and_the_release_are_required() {
    for t in [
        Teardown {
            scene_builder_ended: false,
            ..done(2)
        },
        Teardown {
            backend_ended: false,
            ..done(2)
        },
        Teardown {
            released: false,
            ..done(2)
        },
    ] {
        assert!(!t.all_ended(), "{t:?}");
        assert!(!both_ended(&[Some(t), Some(done(2))]));
        assert!(!both_ended(&[Some(done(2)), Some(t)]));
    }
}

/// A frame that wasn't drawn has no teardown, and check 11 fails.
#[test]
fn a_missing_frame_fails() {
    assert!(!both_ended(&[None, Some(done(2))]));
    assert!(!both_ended(&[Some(done(2)), None]));
}
