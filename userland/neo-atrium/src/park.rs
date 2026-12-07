// SPDX-License-Identifier: MPL-2.0
//! The WM's park rule: **the WM never parks with work it has already read.**
//!
//! The session loop serves its clients (`apps::turns`), then reads input (the
//! pointer tick: the route's records, the SAK latch), then parks in
//! `SYS_WAIT_ANY` until an item is ready or a deadline passes. Reading input
//! consumes it: a press and its release both read leave the route empty and
//! the latch clear, so nothing in the wait is ready any more. Work that read
//! only *noted* (a Spine chip click, a window click, Super+Tab), to be done by
//! the next turn, would then wait for an unrelated wake: a key, a client's
//! commit, a timer. On an idle desktop, that is never (#197's batch red: a
//! click on Arthur's chip, read with its release, never ran).
//!
//! Every such note is one [`PendingWork`] variant. The session loop builds the
//! [`Pending`] set from them before it parks, and [`park_deadline`] makes the
//! park not sleep while any is set. A new note must be added to the list in
//! [`pending_work!`] (the enum and [`PendingWork::ALL`] are made from that one
//! list, so they can't disagree), and the host test below checks every
//! variant.
//!
//! What this rule is not:
//! - **Retries.** A reply still owed to a client, or a client being reaped,
//!   is retried on a tick (`apps::needs_tick`), not at once: retrying
//!   immediately would spin while the peer isn't ready.
//! - **Other loops.** Only the session loop consults it. Home, the Lens view
//!   and the launch-proof wait park on their own items; the session loop
//!   drops its notes when it hands the screen to Home or ends, so a stale
//!   click neither spins those loops nor runs later.

/// Defines [`PendingWork`] and [`PendingWork::ALL`] from one list.
macro_rules! pending_work {
    ($($(#[$doc:meta])* $name:ident = $bit:expr, $label:literal;)+) => {
        /// One kind of work the session loop has read and the next turn does.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum PendingWork {
            $($(#[$doc])* $name,)+
        }

        impl PendingWork {
            /// Every variant, in declaration order.
            pub const ALL: &'static [PendingWork] = &[$(PendingWork::$name,)+];

            const fn bit(self) -> u32 {
                match self {
                    $(PendingWork::$name => 1 << $bit,)+
                }
            }

            /// Its name in the WM's log.
            pub const fn label(self) -> &'static str {
                match self {
                    $(PendingWork::$name => $label,)+
                }
            }
        }
    };
}

pending_work! {
    /// Super+Tab, taken from the SAK latch: the switch to the next client
    /// (A3p).
    NextClient = 0, "next-client";
    /// A press on a Spine chip (A2): launch, switch, minimise or restore.
    ChipClick = 1, "chip-click";
    /// A press on another window (A1b): focus and raise it.
    WindowClick = 2, "window-click";
    /// Files' "open with", held while the session locked, now unlocked: the
    /// next turn launches it (A1b relay 668 item 3). Without this, an unlock
    /// that gives the route back to Home (no resume step) left it waiting.
    OpenWithReleasable = 3, "open-with-releasable";
    /// Super+G noted, served by the next turn when nothing's owed to Arthur
    /// (OT-127 I1a). With a reply owed, the owed-reply tick bounds the park.
    GrantsRequested = 4, "grants-requested";
    /// SAK bits held in CARRY from an unlock, handed to the next take: the
    /// kernel's latch is already empty, so it won't wake the park (OT-127 I1a).
    SakCarried = 5, "sak-carried";
}

/// The set of [`PendingWork`] the session loop holds before it parks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pending(u32);

impl Pending {
    pub const NONE: Pending = Pending(0);

    /// `self` with `work` added when `on`.
    #[must_use]
    pub const fn note(self, work: PendingWork, on: bool) -> Pending {
        if on {
            Pending(self.0 | work.bit())
        } else {
            self
        }
    }

    pub const fn contains(self, work: PendingWork) -> bool {
        self.0 & work.bit() != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The first pending work, for the log.
    pub fn first(self) -> Option<PendingWork> {
        PendingWork::ALL.iter().copied().find(|w| self.contains(*w))
    }
}

/// The park's deadline (absolute monotonic ns): 0, don't sleep, while any
/// work is pending; else `deadline_ns` unchanged.
pub const fn park_deadline(pending: Pending, deadline_ns: u64) -> u64 {
    if pending.is_empty() { deadline_ns } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATER: u64 = 123_456_789;

    #[test]
    fn nothing_pending_keeps_the_deadline() {
        assert_eq!(park_deadline(Pending::NONE, LATER), LATER);
        assert_eq!(park_deadline(Pending::NONE, u64::MAX), u64::MAX);
        assert_eq!(park_deadline(Pending::default(), 0), 0);
    }

    /// The rule, for every kind of work: alone, it stops the park sleeping
    /// (even with no deadline at all), and noting it off leaves the set empty.
    #[test]
    fn every_pending_work_stops_the_park() {
        assert!(!PendingWork::ALL.is_empty());
        for &work in PendingWork::ALL {
            let pending = Pending::NONE.note(work, true);
            assert!(pending.contains(work), "{work:?}");
            assert_eq!(park_deadline(pending, LATER), 0, "{work:?}");
            assert_eq!(park_deadline(pending, u64::MAX), 0, "{work:?}");
            assert_eq!(pending.first(), Some(work), "{work:?}");
            assert!(Pending::NONE.note(work, false).is_empty(), "{work:?}");
        }
    }

    /// Each variant has its own bit and its own label: one can't stand in
    /// for (or clear) another.
    #[test]
    fn variants_are_distinct() {
        for (i, &a) in PendingWork::ALL.iter().enumerate() {
            assert!(a.bit().is_power_of_two(), "{a:?}");
            assert!(!a.label().is_empty(), "{a:?}");
            for &b in &PendingWork::ALL[i + 1..] {
                assert_ne!(a.bit(), b.bit(), "{a:?} {b:?}");
                assert_ne!(a.label(), b.label(), "{a:?} {b:?}");
                let one = Pending::NONE.note(a, true);
                assert!(!one.contains(b), "{a:?} {b:?}");
            }
        }
    }

    /// All of them together, and any subset, still stop the park.
    #[test]
    fn any_subset_stops_the_park() {
        let n = PendingWork::ALL.len();
        for mask in 1u32..(1 << n) {
            let pending = PendingWork::ALL
                .iter()
                .enumerate()
                .fold(Pending::NONE, |p, (i, &w)| p.note(w, mask & (1 << i) != 0));
            assert!(!pending.is_empty());
            assert_eq!(park_deadline(pending, LATER), 0, "mask {mask:#b}");
        }
    }

    /// The list this rule was written against (#197, A1b relay 668). Adding a
    /// variant fails here until it is added to this list too: a reminder to
    /// feed it from the session loop (`desktop_session.rs`, `pending_work`).
    #[test]
    fn the_list_is_the_reviewed_one() {
        let labels: alloc::vec::Vec<&str> = PendingWork::ALL.iter().map(|w| w.label()).collect();
        assert_eq!(
            labels,
            [
                "next-client",
                "chip-click",
                "window-click",
                "open-with-releasable",
                "grants-requested",
                "sak-carried"
            ]
        );
    }
}
