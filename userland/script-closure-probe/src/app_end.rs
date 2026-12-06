// SPDX-License-Identifier: MPL-2.0
//! OT-61 S4a: how the browser with script ends once its engine is running
//! (Chad's T6 on relay 572). Every way out after `ScriptThread::create`, a
//! failed check, a commit or channel error, or the WM closing the session in
//! the middle of a frame, returns an [`End`] instead of exiting on the spot.
//! The app's one teardown then sends `ExitScriptThread` and waits for the
//! script thread and the font service before the process exits (CP-85), and
//! [`exit_code`] says what the process exits with.
//!
//! The pieces a mid-frame failure passes through live here, over two small
//! traits, so a host test drives them with fakes (Chad's re-check, relay
//! 619): [`commit`], a frame's whole commit (the buffer's damage, then
//! [`send_all`] and [`recv_reply`] over a [`Peer`], the app's surface
//! channel, then the reply's check), and [`finish`], the one
//! teardown (over an [`Engine`], the app's host). The app implements the
//! traits over `std::os::neoplutarch::channel` and `host::Host`
//! (`browser_script.rs`); `tools/xtask/src/s4a_end_tests.rs` over fakes.

use std::io::{self, ErrorKind};

use nmc1_client::{Identity, OP_COMMIT_DAMAGE, REPLY_LEN};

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

/// The channel a commit goes over (the app's surface channel to the WM).
pub trait Peer {
    fn send(&mut self, msg: &[u8]) -> io::Result<usize>;
    fn recv(&mut self, buf: &mut [u8]) -> io::Result<usize>;
}

/// What the teardown shuts down (the app's host: the script thread and the
/// font service).
pub trait Engine {
    /// `ExitScriptThread`, the script thread's join, then the font service's
    /// exit. Whether both ended.
    fn exit(self) -> bool;
}

/// Send all of `msg` on `peer` (a commit's `COMMIT_DAMAGE`, check `code`).
/// A closed peer is [`End::Closed`]; any other error, or a short send,
/// fails `code`. Never exits: the caller's teardown runs either way.
pub fn send_all<P: Peer>(
    peer: &mut P,
    code: i32,
    what: &str,
    msg: &[u8],
    log: &mut dyn FnMut(&str),
) -> Result<(), End> {
    match peer.send(msg) {
        Ok(n) if n == msg.len() => Ok(()),
        Ok(n) => {
            log(&format!(
                "FAIL({code}) {what}: sent {n} of {} bytes",
                msg.len()
            ));
            Err(End::Failed(code))
        }
        Err(e) => {
            log(&format!("{what}: {e:?}"));
            Err(on_error(e.kind(), code))
        }
    }
}

/// Receive one reply on `peer` into `buf` (check `code`): its length, or
/// the [`End`] a closed peer or an error makes. Never exits.
pub fn recv_reply<P: Peer>(
    peer: &mut P,
    code: i32,
    what: &str,
    buf: &mut [u8],
    log: &mut dyn FnMut(&str),
) -> Result<usize, End> {
    match peer.recv(buf) {
        Ok(n) => Ok(n),
        Err(e) => {
            log(&format!("{what}: {e:?}"));
            Err(on_error(e.kind(), code))
        }
    }
}

/// A frame's commit to the WM (the app's `Window::commit`): the buffer's
/// damage (`damage`), then `COMMIT_DAMAGE` for `rect` with `serial` as
/// request `id` on `peer`, then the WM's reply, which must be that
/// request's success. Checks `code` (the damage and the send) and
/// `code + 1` (the reply). A closed peer anywhere in it is [`End::Closed`];
/// it never exits.
#[allow(clippy::too_many_arguments)]
pub fn commit<P: Peer>(
    peer: &mut P,
    damage: impl FnOnce() -> io::Result<()>,
    identity: Identity,
    serial: u64,
    id: u64,
    rect: (u16, u16, u16, u16),
    code: i32,
    log: &mut dyn FnMut(&str),
) -> Result<(), End> {
    if let Err(e) = damage() {
        log(&format!(
            "commit the whole surface's damage on the buffer: {e:?}"
        ));
        return Err(on_error(e.kind(), code));
    }
    let m = nmc1_client::commit_damage(id, identity, serial, rect);
    send_all(peer, code, "send COMMIT_DAMAGE", m.as_bytes(), log)?;
    let mut b = [0u8; REPLY_LEN];
    let what = "the WM's reply to COMMIT_DAMAGE";
    let n = recv_reply(peer, code + 1, what, &mut b, log)?;
    match nmc1_client::decode_reply(&b[..n]) {
        Ok(r) if r.opcode == OP_COMMIT_DAMAGE && r.request_id == id && r.status == 0 => Ok(()),
        other => {
            log(&format!("FAIL({}) {what}: {other:?}", code + 1));
            Err(End::Failed(code + 1))
        }
    }
}

/// The one teardown: whatever ended the app, the engine exits
/// (`ExitScriptThread`, the script thread joins, then the font service)
/// before the process does, and this returns the process's exit code
/// ([`exit_code`]). Each line goes to `log`.
pub fn finish<E: Engine>(engine: E, end: End, log: &mut dyn FnMut(&str)) -> i32 {
    match end {
        End::Closed => log("session closed: ExitScriptThread, then exit"),
        End::Failed(code) => log(&format!(
            "ending after FAIL({code}): ExitScriptThread first, then exit {code}"
        )),
    }
    let joined = engine.exit();
    let what = "ExitScriptThread: the script thread joined, then the font service exited";
    if joined {
        log(&format!("ok({TEARDOWN_CODE}) {what}"));
    } else {
        log(&format!("FAIL({TEARDOWN_CODE}) {what}"));
    }
    let code = exit_code(end, joined);
    if code == 0 {
        log("done");
    }
    code
}
