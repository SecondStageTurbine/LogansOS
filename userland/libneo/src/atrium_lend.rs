// SPDX-License-Identifier: MPL-2.0
//! PR #15 re-check item 3 (input B): the WM lends a cap over a client's
//! channel without ever waiting on the client.
//!
//! A lend is four steps on the channel, in [`LEND`] order: the WM's offer
//! `O`, the peer's ready `R`, the grant, the peer's ack `A`. Each step is a
//! try. A step the peer isn't ready for yet is tried again after `between`
//! (the WM's turns for its other clients and the pointer), until the
//! deadline; then the lend fails as the peer's, never with the WM parked.
//! A peer that answers each step at once is lent to with no `between` at all.
//! `tools/atrium-logic-tests` checks this against peers that never take the
//! offer, answer late, or answer wrong.

/// One try's outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Try {
    Done,
    /// The peer isn't parked on its side yet (`EAGAIN`).
    NotReady,
    /// The channel failed, or the peer sent the wrong control byte.
    Failed,
}

/// One step of a lend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    Offer,
    Ready,
    Grant,
    Ack,
}

/// The only order a lend runs in.
pub const LEND: [Step; 4] = [Step::Offer, Step::Ready, Step::Grant, Step::Ack];

/// The channel side of a lend: each call is one try, never a wait.
pub trait LendIo {
    /// Send `O`.
    fn try_offer(&mut self) -> Try;
    /// Receive one control byte; anything but `expected` is `Failed`.
    fn try_control(&mut self, expected: u8) -> Try;
    /// Grant the lent cap.
    fn try_grant(&mut self) -> Try;
}

/// Why a lend didn't complete.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LendError<E> {
    /// The peer's channel failed (or answered wrong) at this step.
    Failed(Step),
    /// The peer wasn't ready for this step by the deadline.
    TimedOut(Step),
    /// `between` failed: the WM's own error, passed through.
    Between(E),
}

/// Run a lend on `io`: each step tried until done, `between` run before each
/// retry, and no retry once `now()` has reached `deadline`.
pub fn lend<I: LendIo, E>(
    io: &mut I,
    deadline: u64,
    mut now: impl FnMut() -> u64,
    mut between: impl FnMut() -> Result<(), E>,
) -> Result<(), LendError<E>> {
    for step in LEND {
        loop {
            let tried = match step {
                Step::Offer => io.try_offer(),
                Step::Ready => io.try_control(b'R'),
                Step::Grant => io.try_grant(),
                Step::Ack => io.try_control(b'A'),
            };
            match tried {
                Try::Done => break,
                Try::Failed => return Err(LendError::Failed(step)),
                Try::NotReady => {
                    if now() >= deadline {
                        return Err(LendError::TimedOut(step));
                    }
                    between().map_err(LendError::Between)?;
                }
            }
        }
    }
    Ok(())
}

/// The permission lend's decision byte (#138 re-check, Chad 3; ADR-060
/// amendment): after the peer's `R`, `G` and then the grant, or `N` and
/// nothing.
pub const LEND_GRANT: u8 = b'G';
pub const LEND_NONE: u8 = b'N';
/// A lend the WM gave up (its bound ran out): sent where the peer waits for
/// the offer or for the decision, it ends the lend with nothing granted.
pub const LEND_ABANDONED: u8 = b'X';

/// What a lend the WM gave up still owes the peer, so both sides end it in
/// step (the lend's channel is a rendezvous: a try lands only on a peer
/// parked on its side, so a peer the WM stopped trying would wait for good).
/// The WM owes it until it is done, and takes no request of the peer's
/// meanwhile, except while releasing a grant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tail {
    /// The peer will wait for the offer or the decision: send it
    /// [`LEND_ABANDONED`] there.
    Abandon,
    /// The offer landed and the peer's `R` hasn't: take it (the peer sends it
    /// before anything else), then [`Tail::Abandon`].
    TakeReady,
    /// `G` was sent and the grant didn't land: release the peer's grant
    /// receive (it fails), until the peer's next message shows it is past it.
    ReleaseGrant,
    /// The grant landed and the peer's `A` hasn't: take it.
    TakeAck,
}

/// The tail a lend that ended in `error` owes, given whether `G` was sent.
/// `None`: nothing (the peer's channel failed or it answered wrong, so it
/// is no longer in the lend; or `between` failed, the WM's own error).
pub fn tail<E>(error: &LendError<E>, granting: bool) -> Option<Tail> {
    match *error {
        LendError::TimedOut(Step::Offer) => Some(Tail::Abandon),
        LendError::TimedOut(Step::Ready) => Some(Tail::TakeReady),
        // The decision byte didn't land (`G` and `N` both wait for the peer).
        LendError::TimedOut(Step::Grant) if !granting => Some(Tail::Abandon),
        // `G` landed; the grant itself waited and failed.
        LendError::Failed(Step::Grant) | LendError::TimedOut(Step::Grant) if granting => {
            Some(Tail::ReleaseGrant)
        }
        LendError::TimedOut(Step::Ack) => Some(Tail::TakeAck),
        _ => None,
    }
}

/// The channel side of a lend's tail: each call one try.
pub trait TailIo {
    fn try_send(&mut self, byte: u8) -> Try;
    /// Receive one control byte; anything but `expected` is `Failed`.
    fn try_control(&mut self, expected: u8) -> Try;
    /// Fail the peer's grant receive if it is parked in one (a no-op if not).
    fn release_grant(&mut self);
}

/// One try at `tail`: what is still owed (`None`: done, or the peer's channel
/// failed or it answered wrong, and nothing more can be owed to it).
pub fn drive<I: TailIo>(tail: Tail, io: &mut I) -> Option<Tail> {
    match tail {
        Tail::Abandon => match io.try_send(LEND_ABANDONED) {
            Try::NotReady => Some(Tail::Abandon),
            Try::Done | Try::Failed => None,
        },
        Tail::TakeReady => match io.try_control(b'R') {
            Try::Done => drive(Tail::Abandon, io),
            Try::NotReady => Some(Tail::TakeReady),
            Try::Failed => None,
        },
        Tail::ReleaseGrant => {
            io.release_grant();
            Some(Tail::ReleaseGrant)
        }
        Tail::TakeAck => match io.try_control(b'A') {
            Try::NotReady => Some(Tail::TakeAck),
            Try::Done | Try::Failed => None,
        },
    }
}

/// The channel side of a permission lend's grant step.
pub trait DecidedGrantIo {
    /// Whether the grant may still go out: the cap is still the one lent,
    /// and the screen isn't locked.
    fn may(&mut self) -> bool;
    /// Send one decision byte (a try).
    fn try_send(&mut self, byte: u8) -> Try;
    /// The grant, once `G` is sent: it waits for the peer itself (bounded),
    /// so it is `Done` or `Failed`, never `NotReady`. A retry would run the
    /// WM's `between`, which serves the lock, between `G` and the grant.
    fn grant(&mut self) -> Try;
}

/// The grant step of a permission lend, as [`LendIo::try_grant`] runs it:
/// until `G` is sent, every try asks [`DecidedGrantIo::may`] first (a lock
/// that engaged at any earlier retry is seen); `false` sends `N` and the
/// lend ends as [`Decision::refused`], never as the peer's failure. Once `G`
/// is sent, the grant follows with no retry between.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Decision {
    granting: bool,
    refused: bool,
}

impl Decision {
    pub fn try_grant<I: DecidedGrantIo>(&mut self, io: &mut I) -> Try {
        if !self.granting {
            if !io.may() {
                return match io.try_send(LEND_NONE) {
                    Try::Done => {
                        self.refused = true;
                        Try::Failed
                    }
                    other => other,
                };
            }
            match io.try_send(LEND_GRANT) {
                Try::Done => self.granting = true,
                other => return other,
            }
        }
        match io.grant() {
            // The contract: no retry once `G` is out.
            Try::NotReady => Try::Failed,
            other => other,
        }
    }

    /// `N` was sent: the lend ended with nothing granted, by the WM's choice.
    pub fn refused(&self) -> bool {
        self.refused
    }

    /// `G` was sent: the peer is in (or entering) its grant receive.
    pub fn granting(&self) -> bool {
        self.granting
    }
}
