// SPDX-License-Identifier: MPL-2.0
//! OT-61 S4a's ending (`script-closure-probe`'s `app_end.rs`,
//! `#[path]`-included as `s3b_click_tests` includes `click_logic.rs`): once
//! the engine runs, how a check, a commit or channel error, or a closed
//! session ends the browser with script, and what it exits with after its
//! one teardown (Chad's T6 on relay 572).
//!
//! Chad's re-check (relay 619): the tests drive the app's real commit
//! (`app_end::commit`, which `Window::commit` is) and its real teardown
//! (`app_end::finish`, which the app's `finish` is) through a mid-frame
//! failure, with a fake channel and a fake engine, and assert the teardown
//! ran in order and the final status. A direct `process::exit` anywhere on
//! that path ends this test binary before the asserts, so the test fails.

#[path = "../../../userland/script-closure-probe/src/app_end.rs"]
mod app_end;

use std::cell::RefCell;
use std::io::{self, ErrorKind};
use std::rc::Rc;

use app_end::{End, Engine, Peer, TEARDOWN_CODE, commit, exit_code, finish, on_error, verify};
use nmc1_client::{
    Identity, MAGIC, OP_COMMIT_DAMAGE, REPLY_LEN, REPLY_OPCODE_BIT, REPLY_PAYLOAD_LEN, VERSION,
};

const IDENTITY: Identity = Identity {
    namespace_id: 0x4252_5753_4150_0001,
    surface_id: 7,
    surface_cap_provenance: 0,
};

/// A surface channel that answers one send and one receive as scripted.
struct FakePeer {
    send: Option<io::Result<usize>>,
    reply: Option<io::Result<Vec<u8>>>,
    sent: Vec<Vec<u8>>,
}

impl FakePeer {
    fn new(send: io::Result<usize>, reply: io::Result<Vec<u8>>) -> FakePeer {
        FakePeer {
            send: Some(send),
            reply: Some(reply),
            sent: Vec::new(),
        }
    }
}

impl Peer for FakePeer {
    fn send(&mut self, msg: &[u8]) -> io::Result<usize> {
        self.sent.push(msg.to_vec());
        match self.send.take().expect("one send") {
            Ok(_) => Ok(msg.len()),
            Err(e) => Err(e),
        }
    }
    fn recv(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let r = self.reply.take().expect("one receive")?;
        buf[..r.len()].copy_from_slice(&r);
        Ok(r.len())
    }
}

/// An engine that records its teardown, step by step.
struct FakeEngine {
    steps: Rc<RefCell<Vec<&'static str>>>,
    joined: bool,
}

impl Engine for FakeEngine {
    fn exit(self) -> bool {
        let mut steps = self.steps.borrow_mut();
        steps.push("ExitScriptThread");
        steps.push("script thread joined");
        steps.push("font service exited");
        self.joined
    }
}

fn closed() -> io::Error {
    io::Error::from(ErrorKind::BrokenPipe)
}

/// The WM's success reply to request `id` (`opcode`), laid out by hand from
/// the NMC1 reply layout `decode_reply` reads.
fn reply_bytes(opcode: u16, id: u64, status: u32) -> Vec<u8> {
    let mut b = vec![0u8; REPLY_LEN];
    b[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    b[4..6].copy_from_slice(&VERSION.to_le_bytes());
    b[6..8].copy_from_slice(&(opcode | REPLY_OPCODE_BIT).to_le_bytes());
    b[8..12].copy_from_slice(&REPLY_PAYLOAD_LEN.to_le_bytes());
    b[16..24].copy_from_slice(&id.to_le_bytes());
    b[24..28].copy_from_slice(&status.to_le_bytes());
    b[32..40].copy_from_slice(&IDENTITY.namespace_id.to_le_bytes());
    b[40..48].copy_from_slice(&IDENTITY.surface_id.to_le_bytes());
    b
}

/// One frame's commit (check 13, the reply 14), then the teardown, as the
/// app runs them: what the commit ended with, the engine's steps, the final
/// status, and every line logged.
fn present_then_finish(
    mut peer: FakePeer,
    damage: io::Result<()>,
    joined: bool,
) -> (
    Result<(), End>,
    Vec<&'static str>,
    i32,
    Vec<String>,
    FakePeer,
) {
    let mut lines = Vec::new();
    let mut log = |l: &str| lines.push(l.to_string());
    let committed = commit(
        &mut peer,
        || damage,
        IDENTITY,
        3,
        42,
        (0, 0, 640, 400),
        13,
        &mut log,
    );
    // `serve` returns the commit's End through `show`; `run` hands it to
    // `finish`. A commit that went through is the session closing later.
    let end = committed.err().unwrap_or(End::Closed);
    let steps = Rc::new(RefCell::new(Vec::new()));
    let status = finish(
        FakeEngine {
            steps: steps.clone(),
            joined,
        },
        end,
        &mut log,
    );
    let steps = steps.borrow().clone();
    (committed, steps, status, lines, peer)
}

const TEARDOWN: [&str; 3] = [
    "ExitScriptThread",
    "script thread joined",
    "font service exited",
];

#[test]
fn a_session_closed_at_the_commit_send_tears_the_engine_down_first() {
    // Chad's T6 input: the WM closes the session after the frame is drawn,
    // before COMMIT_DAMAGE goes out.
    let (committed, steps, status, lines, peer) =
        present_then_finish(FakePeer::new(Err(closed()), Ok(Vec::new())), Ok(()), true);
    assert_eq!(committed, Err(End::Closed));
    assert_eq!(peer.sent.len(), 1, "the commit was sent once");
    assert_eq!(steps, TEARDOWN);
    assert_eq!(status, 0);
    assert_eq!(
        lines[lines.len() - 3..],
        [
            "session closed: ExitScriptThread, then exit".to_string(),
            "ok(17) ExitScriptThread: the script thread joined, then the font service exited"
                .to_string(),
            "done".to_string(),
        ]
    );
}

#[test]
fn a_session_closed_before_the_commit_reply_tears_the_engine_down_first() {
    // The send went out; the WM closed before replying.
    let (committed, steps, status, _, _) =
        present_then_finish(FakePeer::new(Ok(64), Err(closed())), Ok(()), true);
    assert_eq!(committed, Err(End::Closed));
    assert_eq!(steps, TEARDOWN);
    assert_eq!(status, 0);
}

#[test]
fn a_surface_closed_at_the_buffer_commit_tears_the_engine_down_first() {
    let (committed, steps, status, _, peer) =
        present_then_finish(FakePeer::new(Ok(64), Ok(Vec::new())), Err(closed()), true);
    assert_eq!(committed, Err(End::Closed));
    assert!(
        peer.sent.is_empty(),
        "nothing is sent after the damage failed"
    );
    assert_eq!(steps, TEARDOWN);
    assert_eq!(status, 0);
}

#[test]
fn a_commit_that_fails_otherwise_still_tears_down_and_keeps_its_code() {
    let (committed, steps, status, lines, _) = present_then_finish(
        FakePeer::new(
            Err(io::Error::from(ErrorKind::PermissionDenied)),
            Ok(Vec::new()),
        ),
        Ok(()),
        true,
    );
    assert_eq!(committed, Err(End::Failed(13)));
    assert_eq!(steps, TEARDOWN);
    assert_eq!(status, 13);
    assert!(
        lines
            .iter()
            .any(|l| l == "ending after FAIL(13): ExitScriptThread first, then exit 13")
    );
    // A refused reply fails the reply's check, 14, and still tears down.
    let (committed, steps, status, _, _) = present_then_finish(
        FakePeer::new(Ok(64), Ok(reply_bytes(OP_COMMIT_DAMAGE, 42, 3))),
        Ok(()),
        true,
    );
    assert_eq!(committed, Err(End::Failed(14)));
    assert_eq!(steps, TEARDOWN);
    assert_eq!(status, 14);
}

#[test]
fn a_commit_that_goes_through_sends_commit_damage_and_takes_the_reply() {
    let (committed, _, _, _, peer) = present_then_finish(
        FakePeer::new(Ok(64), Ok(reply_bytes(OP_COMMIT_DAMAGE, 42, 0))),
        Ok(()),
        true,
    );
    assert_eq!(committed, Ok(()));
    let sent = &peer.sent[0];
    assert_eq!(&sent[0..4], &MAGIC.to_le_bytes());
    assert_eq!(&sent[6..8], &OP_COMMIT_DAMAGE.to_le_bytes());
    // The reply to another request is refused (check 14).
    let (committed, ..) = present_then_finish(
        FakePeer::new(Ok(64), Ok(reply_bytes(OP_COMMIT_DAMAGE, 41, 0))),
        Ok(()),
        true,
    );
    assert_eq!(committed, Err(End::Failed(14)));
}

#[test]
fn an_engine_that_does_not_shut_down_fails_the_teardown_check() {
    let (_, steps, status, lines, _) =
        present_then_finish(FakePeer::new(Err(closed()), Ok(Vec::new())), Ok(()), false);
    assert_eq!(steps, TEARDOWN);
    assert_eq!(status, TEARDOWN_CODE);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("FAIL(17) ExitScriptThread"))
    );
    assert!(!lines.iter().any(|l| l == "done"));
}

#[test]
fn a_closed_peer_is_the_normal_end_and_anything_else_fails_its_check() {
    assert_eq!(on_error(ErrorKind::BrokenPipe, 13), End::Closed);
    for kind in [
        ErrorKind::PermissionDenied,
        ErrorKind::InvalidInput,
        ErrorKind::WouldBlock,
        ErrorKind::Other,
    ] {
        assert_eq!(on_error(kind, 13), End::Failed(13), "{kind:?}");
    }
    assert_eq!(verify(12, true), Ok(()));
    assert_eq!(verify(12, false), Err(End::Failed(12)));
    assert_eq!(exit_code(End::Closed, true), 0);
    assert_eq!(exit_code(End::Closed, false), TEARDOWN_CODE);
    assert_eq!(exit_code(End::Failed(12), false), 12);
    assert_eq!(TEARDOWN_CODE, 17);
}
