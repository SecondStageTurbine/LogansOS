// SPDX-License-Identifier: MPL-2.0
//! What a TCP close does, state by state (docs/THINK-2026-12-07-tcp-close-fin.md
//! §2), and the orphan slot reservation (§3). Pure, with no kernel types, so
//! the host tests (`action-logic-tests`) cover every row.
//!
//! "The close" is the last handle going: an explicit close, exit or kill
//! (the PM's D1). A revoke or a refused install is not a close; it stays
//! K1's reset.

use core::sync::atomic::{AtomicUsize, Ordering};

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

/// Reserve one of `max` orphan slots: increment only while below `max`, in
/// one atomic step, so two closes racing for the last slot get one slot and
/// one refusal, never `max + 1` orphans.
pub fn reserve(count: &AtomicUsize, max: usize) -> bool {
    count
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < max).then_some(n + 1)
        })
        .is_ok()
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

pub fn time_wait_input(syn: bool, ack: bool, fin: bool, rst: bool) -> TimeWaitInput {
    if rst {
        TimeWaitInput::Drop
    } else if syn && !ack {
        TimeWaitInput::RefuseSyn
    } else if fin {
        TimeWaitInput::AckAndRestart
    } else {
        TimeWaitInput::Drop
    }
}
