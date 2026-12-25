// SPDX-License-Identifier: MPL-2.0
//! PR #15 re-check item 3 (input B) discriminator: the WM's lend of a
//! permission cap to Arthur. Before the fix the lend's first step was a
//! blocking send, so an Arthur that took his permission reply and then
//! stopped receiving parked the WM for good: no other client's turn, no
//! reaping, no pointer. These peers check that a lend only ever tries, runs
//! the WM's turns between tries, and gives up at its deadline as the peer's
//! failure.

use super::atrium_lend::{LEND, LendError, LendIo, Step, Try, lend};
use std::cell::Cell;

/// A scripted peer: for each step, how many tries answer `NotReady` before
/// it answers `last` (`None`: `NotReady` forever).
struct Peer {
    waits: [Option<u32>; 4],
    last: [Try; 4],
    wrong_byte_at: Option<Step>,
    tries: Vec<Step>,
}

impl Peer {
    fn ready() -> Self {
        Peer {
            waits: [Some(0); 4],
            last: [Try::Done; 4],
            wrong_byte_at: None,
            tries: Vec::new(),
        }
    }

    fn answer(&mut self, step: Step) -> Try {
        self.tries.push(step);
        let i = LEND.iter().position(|&s| s == step).unwrap();
        match self.waits[i] {
            None => Try::NotReady,
            Some(0) => self.last[i],
            Some(n) => {
                self.waits[i] = Some(n - 1);
                Try::NotReady
            }
        }
    }
}

impl LendIo for Peer {
    fn try_offer(&mut self) -> Try {
        self.answer(Step::Offer)
    }
    fn try_control(&mut self, expected: u8) -> Try {
        let step = if expected == b'R' {
            Step::Ready
        } else {
            Step::Ack
        };
        assert!(expected == b'R' || expected == b'A');
        let t = self.answer(step);
        if t == Try::Done && self.wrong_byte_at == Some(step) {
            // The byte arrived but isn't `expected`.
            return Try::Failed;
        }
        t
    }
    fn try_grant(&mut self) -> Try {
        self.answer(Step::Grant)
    }
}

/// A clock that moves `tick` ns each time it is read.
fn clock(tick: u64) -> impl FnMut() -> u64 {
    let t = Cell::new(0u64);
    move || {
        let now = t.get();
        t.set(now + tick);
        now
    }
}

#[test]
fn a_ready_peer_is_lent_to_in_order_without_a_turn_between() {
    let mut peer = Peer::ready();
    let mut turns = 0;
    let r: Result<(), LendError<()>> = lend(&mut peer, 10, clock(1), || {
        turns += 1;
        Ok(())
    });
    assert_eq!(r, Ok(()));
    assert_eq!(peer.tries, LEND.to_vec());
    assert_eq!(turns, 0);
}

/// Chad's input B: the permission reply was taken, then Arthur never takes
/// the offer. The WM's turns keep running, and the lend ends at its deadline
/// as Arthur's failure; the pre-fix blocking send would never return.
#[test]
fn a_peer_that_never_takes_the_offer_times_out_with_the_turns_served() {
    let mut peer = Peer::ready();
    peer.waits[0] = None;
    let mut turns = 0u32;
    let r: Result<(), LendError<()>> = lend(&mut peer, 1_000, clock(10), || {
        turns += 1;
        Ok(())
    });
    assert_eq!(r, Err(LendError::TimedOut(Step::Offer)));
    // The clock reads 0, 10, ..., 1000: 100 retries, each after a turn.
    assert_eq!(turns, 100);
    assert!(peer.tries.iter().all(|&s| s == Step::Offer));
    assert_eq!(peer.tries.len(), 101);
}

#[test]
fn a_peer_that_stalls_at_any_later_step_times_out_there() {
    for (i, &step) in LEND.iter().enumerate().skip(1) {
        let mut peer = Peer::ready();
        peer.waits[i] = None;
        let mut turns = 0u32;
        let r: Result<(), LendError<()>> = lend(&mut peer, 50, clock(10), || {
            turns += 1;
            Ok(())
        });
        assert_eq!(r, Err(LendError::TimedOut(step)), "{step:?}");
        assert_eq!(turns, 5, "{step:?}");
        // Every step before it was done once, in order.
        assert_eq!(&peer.tries[..i], &LEND[..i]);
    }
}

#[test]
fn a_slow_peer_is_lent_to_with_a_turn_per_retry() {
    let mut peer = Peer::ready();
    peer.waits = [Some(2), Some(3), Some(0), Some(1)];
    let mut turns = 0u32;
    let r: Result<(), LendError<()>> = lend(&mut peer, u64::MAX, clock(1), || {
        turns += 1;
        Ok(())
    });
    assert_eq!(r, Ok(()));
    assert_eq!(turns, 6);
}

#[test]
fn a_wrong_control_byte_or_a_failed_channel_is_the_peer_s_failure() {
    let mut peer = Peer::ready();
    peer.wrong_byte_at = Some(Step::Ready);
    let r: Result<(), LendError<()>> = lend(&mut peer, 10, clock(1), || Ok(()));
    assert_eq!(r, Err(LendError::Failed(Step::Ready)));
    // Never granted after a wrong ready byte.
    assert!(!peer.tries.contains(&Step::Grant));

    let mut peer = Peer::ready();
    peer.last[2] = Try::Failed;
    let r: Result<(), LendError<()>> = lend(&mut peer, 10, clock(1), || Ok(()));
    assert_eq!(r, Err(LendError::Failed(Step::Grant)));
    assert!(!peer.tries.contains(&Step::Ack));
}

#[test]
fn the_wm_s_own_error_between_tries_is_passed_through() {
    let mut peer = Peer::ready();
    peer.waits[1] = None;
    let r = lend(&mut peer, u64::MAX, clock(1), || Err(141));
    assert_eq!(r, Err(LendError::Between(141)));
}

#[test]
fn a_deadline_already_passed_still_takes_a_ready_peer() {
    let mut peer = Peer::ready();
    let r: Result<(), LendError<()>> = lend(&mut peer, 0, clock(1), || Ok(()));
    assert_eq!(r, Ok(()));
}

// ── #138 re-check (Chad 3): the permission lend's decision byte ──────────────

mod decided {
    use super::super::atrium_lend::{
        DecidedGrantIo, Decision, LEND_GRANT, LEND_NONE, LendError, LendIo, Step, Try, lend,
    };
    use std::cell::Cell;

    /// Arthur's side and the WM's state: the lock (set by the WM's `between`,
    /// which serves it), what the WM sent, and whether it granted.
    struct Wm<'a> {
        locked: &'a Cell<bool>,
        /// How many tries of `R` (and of the decision byte) answer `NotReady`.
        ready_waits: u32,
        byte_waits: u32,
        sent: Vec<u8>,
        granted: u32,
        decision: Decision,
    }

    struct Chan<'a, 'b>(&'b mut Wm<'a>);

    impl DecidedGrantIo for Chan<'_, '_> {
        fn may(&mut self) -> bool {
            !self.0.locked.get()
        }
        fn try_send(&mut self, byte: u8) -> Try {
            if self.0.byte_waits > 0 {
                self.0.byte_waits -= 1;
                return Try::NotReady;
            }
            self.0.sent.push(byte);
            Try::Done
        }
        fn grant(&mut self) -> Try {
            self.0.granted += 1;
            Try::Done
        }
    }

    impl LendIo for Wm<'_> {
        fn try_offer(&mut self) -> Try {
            Try::Done
        }
        fn try_control(&mut self, expected: u8) -> Try {
            if expected == b'R' && self.ready_waits > 0 {
                self.ready_waits -= 1;
                return Try::NotReady;
            }
            Try::Done
        }
        fn try_grant(&mut self) -> Try {
            let mut decision = self.decision;
            let t = decision.try_grant(&mut Chan(self));
            self.decision = decision;
            t
        }
    }

    fn wm(locked: &Cell<bool>, ready_waits: u32, byte_waits: u32) -> Wm<'_> {
        Wm {
            locked,
            ready_waits,
            byte_waits,
            sent: Vec::new(),
            granted: 0,
            decision: Decision::default(),
        }
    }

    /// Dexter D1: the decision bytes, pinned to the ADR-060 amendment's
    /// literals (not to the constants the code sends).
    #[test]
    fn the_decision_bytes_are_g_and_n() {
        assert_eq!(LEND_GRANT, 0x47);
        assert_eq!(LEND_NONE, 0x4e);
    }

    #[test]
    fn a_lock_at_a_retry_before_the_ready_grants_nothing() {
        // Chad 3's input: Arthur holds his `R`; the owner's Super+L is served
        // at the WM's second retry; then `R` comes.
        let locked = Cell::new(false);
        let mut io = wm(&locked, 3, 0);
        let mut retries = 0;
        let r = lend(
            &mut io,
            u64::MAX,
            || 0,
            || -> Result<(), ()> {
                retries += 1;
                if retries == 2 {
                    locked.set(true);
                }
                Ok(())
            },
        );
        assert_eq!(r, Err(LendError::Failed(Step::Grant)));
        assert!(
            io.decision.refused(),
            "the WM's choice, not Arthur's failure"
        );
        assert_eq!(io.sent, [0x4e], "`N`, byte for byte");
        assert_eq!(io.granted, 0);
    }

    #[test]
    fn a_lock_while_the_decision_waits_is_seen_before_any_grant() {
        // `R` came unlocked, but `G` couldn't be sent yet; the lock is served
        // at that retry. The next try decides again: `N`, nothing granted.
        let locked = Cell::new(false);
        let mut io = wm(&locked, 0, 1);
        let r = lend(
            &mut io,
            u64::MAX,
            || 0,
            || -> Result<(), ()> {
                locked.set(true);
                Ok(())
            },
        );
        assert_eq!(r, Err(LendError::Failed(Step::Grant)));
        assert!(io.decision.refused());
        assert_eq!(io.sent, [0x4e], "`N`, byte for byte");
        assert_eq!(io.granted, 0);
    }

    #[test]
    fn unlocked_the_grant_follows_g_with_no_retry_between() {
        let locked = Cell::new(false);
        let mut io = wm(&locked, 2, 0);
        let mut retries = 0;
        let r = lend(
            &mut io,
            u64::MAX,
            || 0,
            || -> Result<(), ()> {
                retries += 1;
                Ok(())
            },
        );
        assert_eq!(r, Ok(()));
        assert!(!io.decision.refused());
        assert_eq!(io.sent, [0x47], "`G`, byte for byte");
        assert_eq!(io.granted, 1);
        // Only the two waits for `R` ran `between`: none between `G` and the
        // grant (`grant` waits itself).
        assert_eq!(retries, 2);
    }

    /// A `grant` that broke the contract (answered `NotReady`) ends the lend
    /// as a failure instead of letting `between` run with `G` already sent.
    #[test]
    fn a_grant_that_isnt_ready_after_g_is_a_failure_not_a_retry() {
        struct Late;
        impl DecidedGrantIo for Late {
            fn may(&mut self) -> bool {
                true
            }
            fn try_send(&mut self, _: u8) -> Try {
                Try::Done
            }
            fn grant(&mut self) -> Try {
                Try::NotReady
            }
        }
        let mut d = Decision::default();
        assert_eq!(d.try_grant(&mut Late), Try::Failed);
        assert!(!d.refused());
    }
}

// ── Landing run 47735067681: a lend the WM gave up ends in step ─────────────

mod given_up {
    use super::super::atrium_lend::{
        LEND_ABANDONED, LendError, Step, Tail, TailIo, Try, drive, tail,
    };
    use std::collections::VecDeque;

    /// The peer's side of the channel, as a rendezvous: `parked` says whether
    /// it waits in a receive (a send lands only then), `outbox` holds the
    /// messages it is blocked sending, in order.
    struct Peer {
        parked: bool,
        in_grant_receive: bool,
        outbox: VecDeque<Vec<u8>>,
        received: Vec<u8>,
        released: u32,
    }

    impl TailIo for Peer {
        fn try_send(&mut self, byte: u8) -> Try {
            if !self.parked {
                return Try::NotReady;
            }
            self.received.push(byte);
            self.parked = false;
            Try::Done
        }
        fn try_control(&mut self, expected: u8) -> Try {
            match self.outbox.pop_front() {
                None => Try::NotReady,
                Some(m) if m == [expected] => Try::Done,
                Some(_) => Try::Failed,
            }
        }
        fn release_grant(&mut self) {
            if self.in_grant_receive {
                self.in_grant_receive = false;
                self.released += 1;
            }
        }
    }

    fn peer() -> Peer {
        Peer {
            parked: false,
            in_grant_receive: false,
            outbox: VecDeque::new(),
            received: Vec::new(),
            released: 0,
        }
    }

    /// The ADR-060 amendment's literal, not the constant the code sends.
    #[test]
    fn the_abandon_byte_is_x() {
        assert_eq!(LEND_ABANDONED, 0x58);
    }

    #[test]
    fn each_way_a_lend_is_given_up_owes_its_own_tail() {
        let t = |e: LendError<()>, g| tail(&e, g);
        assert_eq!(
            t(LendError::TimedOut(Step::Offer), false),
            Some(Tail::Abandon)
        );
        assert_eq!(
            t(LendError::TimedOut(Step::Ready), false),
            Some(Tail::TakeReady)
        );
        assert_eq!(
            t(LendError::TimedOut(Step::Grant), false),
            Some(Tail::Abandon)
        );
        assert_eq!(
            t(LendError::Failed(Step::Grant), true),
            Some(Tail::ReleaseGrant)
        );
        assert_eq!(
            t(LendError::TimedOut(Step::Ack), false),
            Some(Tail::TakeAck)
        );
        // A failed channel or a wrong byte: the peer is out of the lend.
        for step in [Step::Offer, Step::Ready, Step::Ack] {
            assert_eq!(t(LendError::Failed(step), false), None);
        }
        // `N` sent (the decision's refusal ends as `Failed(Grant)`, not granting).
        assert_eq!(t(LendError::Failed(Step::Grant), false), None);
        assert_eq!(t(LendError::Between(()), false), None);
    }

    #[test]
    fn the_abandon_waits_for_the_peer_to_park_then_lands_once() {
        let mut p = peer();
        // The peer is still in its hold: nothing lands, the tail stays owed.
        assert_eq!(drive(Tail::Abandon, &mut p), Some(Tail::Abandon));
        assert_eq!(drive(Tail::Abandon, &mut p), Some(Tail::Abandon));
        assert!(p.received.is_empty());
        // It parks for the offer: `X` lands there, and nothing more is owed.
        p.parked = true;
        assert_eq!(drive(Tail::Abandon, &mut p), None);
        assert_eq!(p.received, [LEND_ABANDONED]);
    }

    #[test]
    fn a_late_ready_is_taken_then_answered_and_the_next_request_is_left_alone() {
        // The PM's leg: timed out at Ready; the peer's late `R`, then (once
        // answered) its next request.
        let mut p = peer();
        let mut owed = Some(Tail::TakeReady);
        // Not sent yet.
        owed = drive(owed.unwrap(), &mut p);
        assert_eq!(owed, Some(Tail::TakeReady));
        // The late `R`: taken, and the peer parks for the decision.
        p.outbox.push_back(vec![b'R']);
        p.parked = true;
        owed = drive(owed.unwrap(), &mut p);
        assert_eq!(owed, None);
        assert_eq!(p.received, [LEND_ABANDONED]);
        // The peer's next request (sent only after `X`) is on the channel
        // untouched, for the session loop.
        p.outbox.push_back(b"request header and body".to_vec());
        assert_eq!(p.outbox.front().map(Vec::len), Some(23));
    }

    #[test]
    fn a_wrong_byte_where_the_ready_is_owed_ends_the_tail() {
        let mut p = peer();
        p.outbox.push_back(b"not a control byte".to_vec());
        assert_eq!(drive(Tail::TakeReady, &mut p), None);
        assert!(p.received.is_empty());
    }

    #[test]
    fn a_released_grant_stays_owed_until_the_caller_sees_the_peer_move_on() {
        let mut p = peer();
        assert_eq!(drive(Tail::ReleaseGrant, &mut p), Some(Tail::ReleaseGrant));
        assert_eq!(p.released, 0);
        p.in_grant_receive = true;
        assert_eq!(drive(Tail::ReleaseGrant, &mut p), Some(Tail::ReleaseGrant));
        assert_eq!(p.released, 1);
    }

    #[test]
    fn a_late_ack_is_taken() {
        let mut p = peer();
        assert_eq!(drive(Tail::TakeAck, &mut p), Some(Tail::TakeAck));
        p.outbox.push_back(vec![b'A']);
        assert_eq!(drive(Tail::TakeAck, &mut p), None);
        assert!(p.outbox.is_empty());
    }
}
