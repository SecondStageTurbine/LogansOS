// SPDX-License-Identifier: MPL-2.0
//! OT-61 S4a: how the browser with script ends once its engine is running
//! (Chad's T6 on relay 572). Every way out after `ScriptThread::create`, a
//! failed check, a commit or channel error, or the WM closing the session in
//! the middle of a frame, returns an [`End`] instead of exiting on the spot.
//! The app's one teardown then sends `ExitScriptThread` and waits for the
//! script thread and the font service before the process exits (CP-85), and
//! [`exit_code`] says what the process exits with. Pure logic, host-tested
//! (`tools/xtask/src/s4a_end_tests.rs`).

use std::io::ErrorKind;

/// Why the app is ending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The WM closed the session (or the surface): the app's normal end,
    /// wherever it was.
    Closed,
    /// A check failed, or a channel or commit error other than a closed
    /// peer: the failing check's code.
    Failed(i32),
}

/// The check code the teardown itself reports: `ExitScriptThread` joined the
/// script thread and then the font service.
pub const TEARDOWN_CODE: i32 = 17;

/// A channel or commit error at check `code`: a closed peer (`BrokenPipe`,
/// the WM ended the session) is the normal end; anything else fails `code`.
pub fn on_error(kind: ErrorKind, code: i32) -> End {
    if kind == ErrorKind::BrokenPipe {
        End::Closed
    } else {
        End::Failed(code)
    }
}

/// A check: `Ok` if it held, otherwise the failure that ends the app.
pub fn verify(code: i32, ok: bool) -> Result<(), End> {
    if ok { Ok(()) } else { Err(End::Failed(code)) }
}

/// The process's exit code once the teardown has run: 0 for a closed
/// session whose engine shut down; the first failing check's code for a
/// failure (a teardown that then also fails doesn't hide it); and
/// [`TEARDOWN_CODE`] for a closed session whose engine didn't shut down.
pub fn exit_code(end: End, joined: bool) -> i32 {
    match end {
        End::Closed if joined => 0,
        End::Closed => TEARDOWN_CODE,
        End::Failed(code) => code,
    }
}
