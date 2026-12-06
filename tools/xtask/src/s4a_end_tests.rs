// SPDX-License-Identifier: MPL-2.0
//! OT-61 S4a's ending (`script-closure-probe`'s `app_end.rs`,
//! `#[path]`-included as `s3b_click_tests` includes `click_logic.rs`): once
//! the engine runs, how a check, a commit or channel error, or a closed
//! session ends the browser with script, and what it exits with after its
//! one teardown (Chad's T6 on relay 572).

#[path = "../../../userland/script-closure-probe/src/app_end.rs"]
mod app_end;

use app_end::{End, TEARDOWN_CODE, exit_code, on_error, verify};
use std::io::ErrorKind;

#[test]
fn a_closed_peer_is_the_normal_end_and_anything_else_fails_its_check() {
    // The WM closing the session or the surface mid-frame: the COMMIT_DAMAGE
    // send or its reply sees BrokenPipe (T6's input).
    assert_eq!(on_error(ErrorKind::BrokenPipe, 13), End::Closed);
    for kind in [
        ErrorKind::PermissionDenied,
        ErrorKind::InvalidInput,
        ErrorKind::WouldBlock,
        ErrorKind::Other,
    ] {
        assert_eq!(on_error(kind, 13), End::Failed(13), "{kind:?}");
    }
}

#[test]
fn a_failed_check_is_an_end_not_an_exit() {
    assert_eq!(verify(12, true), Ok(()));
    assert_eq!(verify(12, false), Err(End::Failed(12)));
}

#[test]
fn the_exit_code_follows_the_end_after_the_teardown() {
    // A closed session whose engine shut down is the app's success.
    assert_eq!(exit_code(End::Closed, true), 0);
    // A closed session whose engine didn't shut down fails the teardown.
    assert_eq!(exit_code(End::Closed, false), TEARDOWN_CODE);
    // A failure keeps its own code, whether or not the teardown also failed.
    assert_eq!(exit_code(End::Failed(12), true), 12);
    assert_eq!(exit_code(End::Failed(12), false), 12);
    // The teardown's code is the check the scenario requires (`ok(17)`).
    assert_eq!(TEARDOWN_CODE, 17);
}
