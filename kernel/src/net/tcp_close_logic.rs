// SPDX-License-Identifier: MPL-2.0
//! What a TCP close does, state by state (docs/THINK-2026-12-07-tcp-close-fin.md
//! §2), and the orphan slot reservation (§3). Pure, with no kernel types, so
//! the host tests (`action-logic-tests`) cover every row.
//!
//! "The close" is the last handle going: an explicit close, exit or kill
//! (the PM's D1). A revoke or a refused install is not a close; it stays
//! K1's reset.

/// The connection states a close can find (the kernel's `TcpState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Closed,
    Listen,
    SynSent,
    SynReceived,
    Established,
    FinWait1,
    FinWait2,
    CloseWait,
    Closing,
    LastAck,
    TimeWait,
}

/// What goes on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Send {
    Nothing,
    Fin,
    Rst,
}

/// What the close does with the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub send: Send,
    /// Kept as an orphan (no handle) until its FIN exchange or its deadline
    /// ends it; otherwise deleted now.
    pub orphan: bool,
    /// The state after the close (`Closed` when deleted).
    pub next: State,
}

/// Whether a close in `state` with `unread` data needs an orphan slot: the
/// rows that keep the connection for its FIN exchange.
pub fn wants_orphan(state: State, unread: bool) -> bool {
    !unread
        && matches!(
            state,
            State::SynReceived
                | State::Established
                | State::CloseWait
                | State::FinWait1
                | State::FinWait2
                | State::Closing
                | State::LastAck
        )
}

/// The close decision (§2's table). `reserved` is whether an orphan slot was
/// reserved, asked only when [`wants_orphan`] says so; a failed reservation
/// turns the close into a reset (Linux at `tcp_max_orphans`).
pub fn decide(state: State, unread: bool, reserved: bool) -> Action {
    let delete = |send| Action {
        send,
        orphan: false,
        next: State::Closed,
    };
    match state {
        // Nothing to tell: no connection, or not yet one.
        State::Closed | State::Listen | State::SynSent => delete(Send::Nothing),
        // The TIME-WAIT entry keeps the tuple its full time; the socket goes.
        State::TimeWait => delete(Send::Nothing),
        // RFC 1122 4.2.2.13: a close with unread data resets.
        _ if unread => delete(Send::Rst),
        _ if !reserved => delete(Send::Rst),
        State::SynReceived | State::Established => Action {
            send: Send::Fin,
            orphan: true,
            next: State::FinWait1,
        },
        State::CloseWait => Action {
            send: Send::Fin,
            orphan: true,
            next: State::LastAck,
        },
        // A FIN already went (a shutdown); it stands.
        State::FinWait1 | State::FinWait2 | State::Closing | State::LastAck => Action {
            send: Send::Nothing,
            orphan: true,
            next: state,
        },
    }
}

/// At most this many orphans, globally (Linux's `tcp_max_orphans` idea).
pub const MAX_ORPHANS: usize = 64;
/// At most this many of them closed by one owner (relay 874 item 8), so one
/// process can't take every slot.
pub const MAX_ORPHANS_PER_OWNER: usize = 16;
/// An orphan keeps at most this many unacknowledged bytes (relay 874 items 3
/// and 8): a close with more resets instead. It bounds what an orphan holds,
/// what one retransmission copies, and what its deadline frees, and so the
/// bytes all orphans hold: `MAX_ORPHANS` × this = 4 MiB, at most
/// `MAX_ORPHANS_PER_OWNER` × this = 1 MiB per owner.
pub const ORPHAN_MAX_UNACKED: u32 = 64 * 1024;

/// Whether a close with `unacked` bytes still unacknowledged may keep the
/// connection as an orphan.
pub fn admits(unacked: u32) -> bool {
    unacked <= ORPHAN_MAX_UNACKED
}

/// The orphan slots, globally and per owner. The kernel keeps one behind a
/// lock, so a reservation (both counts) is one step: two closes racing for the
/// last slot get one slot and one refusal.
pub struct OrphanLedger {
    /// (owner, count); count 0 is a free entry.
    owners: [(u32, u8); MAX_ORPHANS],
    total: usize,
}

impl Default for OrphanLedger {
    fn default() -> Self {
        Self::new()
    }
}

impl OrphanLedger {
    pub const fn new() -> Self {
        Self {
            owners: [(0, 0); MAX_ORPHANS],
            total: 0,
        }
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn of(&self, owner: u32) -> usize {
        self.owners
            .iter()
            .find(|e| e.1 != 0 && e.0 == owner)
            .map_or(0, |e| usize::from(e.1))
    }

    /// Take one slot for `owner`: below the global cap and below the owner's.
    pub fn reserve(&mut self, owner: u32) -> bool {
        if self.total >= MAX_ORPHANS || self.of(owner) >= MAX_ORPHANS_PER_OWNER {
            return false;
        }
        let entry = match self.owners.iter().position(|e| e.1 != 0 && e.0 == owner) {
            Some(i) => i,
            // A free entry exists: at most `total` < MAX_ORPHANS are in use.
            None => match self.owners.iter().position(|e| e.1 == 0) {
                Some(i) => i,
                None => return false,
            },
        };
        self.owners[entry] = (owner, self.owners[entry].1 + 1);
        self.total += 1;
        true
    }

    /// Give one of `owner`'s slots back. Returns false (and changes nothing)
    /// if `owner` holds none: a release without a reservation.
    pub fn release(&mut self, owner: u32) -> bool {
        let Some(entry) = self.owners.iter_mut().find(|e| e.1 != 0 && e.0 == owner) else {
            return false;
        };
        entry.1 -= 1;
        self.total -= 1;
        true
    }
}

/// Whether an orphan whose deadline has passed is still in its FIN exchange
/// (and so is ended by the deadline: RST, deleted, its tuple held in
/// TIME-WAIT). One that reached TIME-WAIT or CLOSED was ended by the exchange.
pub fn deadline_ends(state: State) -> bool {
    matches!(
        state,
        State::FinWait1 | State::FinWait2 | State::Closing | State::LastAck
    )
}

/// Whether payload that reaches an orphan in `state` resets it (RFC 1122
/// 4.2.2.13: data after the close, with no reader).
pub fn data_after_close_resets(state: State, payload: bool) -> bool {
    payload && matches!(state, State::FinWait1 | State::FinWait2)
}

/// The TIME-WAIT input rule (§2): what a segment for a tuple in TIME-WAIT
/// gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeWaitInput {
    /// A retransmitted FIN: ACK it again and restart the entry's timer.
    AckAndRestart,
    /// A SYN: refused (no new connection on the tuple while the entry lives).
    RefuseSyn,
    /// Anything else: dropped.
    Drop,
}

/// "A SYN" is a bare SYN, a connection request. A SYN|ACK answers a SYN of
/// ours, and a tuple in TIME-WAIT has none outstanding, so it is dropped.
pub fn time_wait_input(syn: bool, ack: bool, fin: bool, rst: bool) -> TimeWaitInput {
    if rst {
        TimeWaitInput::Drop
    } else if syn && !ack {
        TimeWaitInput::RefuseSyn
    } else if syn {
        TimeWaitInput::Drop
    } else if fin {
        TimeWaitInput::AckAndRestart
    } else {
        TimeWaitInput::Drop
    }
}
