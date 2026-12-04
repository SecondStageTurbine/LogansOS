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
}
