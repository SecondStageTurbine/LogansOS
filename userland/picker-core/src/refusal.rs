// SPDX-License-Identifier: MPL-2.0
//! Every way the WM refuses an `OP_PERMISSION`, and the action-log record
//! each one leaves (#138 re-check, Chad 5: a refusal with no record). The WM
//! decides a request as `Result<lend, Refusal>`, and its one exit for a
//! [`Refusal`] logs the line and appends the record before it answers, so a
//! refusal can't leave without its record. The host tests check the table is
//! whole: every variant has a record and a line, and [`Refusal::ALL`] lists
//! every variant.

use action_log_core as nal1;

/// Which NAL1 record a refusal leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    /// `Refused` (kind 6): refused before the owner was asked.
    Refused,
    /// `Denied` (kind 4): the owner said no, or the lock did.
    Denied,
}

impl Record {
    /// The NAL1 kind.
    pub const fn kind(self) -> nal1::Kind {
        match self {
            Self::Refused => nal1::Kind::Refused,
            Self::Denied => nal1::Kind::Denied,
        }
    }
}

/// Why a request lends nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The path or intent didn't arrive whole in time.
    Incomplete,
    /// The request named another surface than its channel's.
    Identity,
    /// The path isn't UTF-8.
    Encoding,
    /// The path isn't one the WM lends (hidden, outside `/neofs/`, ...).
    Path,
    /// A write or an undo, with writes off.
    ReadOnly,
    /// The owner already said no to this path and action this session.
    DeniedThisSession,
    /// The screen is locked, or locked while the owner was asked.
    Locked,
    /// The owner cancelled the picker.
    Cancelled,
    /// The WM couldn't open the path to lend it.
    Open,
    /// A write whose undo copy couldn't be kept or armed.
    NoUndo,
    /// The lend couldn't be written to the action log, so it isn't made.
    Unlogged,
    /// The reply, path or cap didn't reach the client in its bound (it
    /// stalled, or closed its channel): the cap is revoked.
    Undelivered,
}

impl Refusal {
    /// Every refusal, in declaration order.
    pub const ALL: [Self; 12] = [
        Self::Incomplete,
        Self::Identity,
        Self::Encoding,
        Self::Path,
        Self::ReadOnly,
        Self::DeniedThisSession,
        Self::Locked,
        Self::Cancelled,
        Self::Open,
        Self::NoUndo,
        Self::Unlogged,
        Self::Undelivered,
    ];

    /// The record it leaves, and its reason (the record's `detail`).
    pub const fn record(self) -> (Record, u32) {
        match self {
            Self::Incomplete => (Record::Refused, nal1::REFUSED_INCOMPLETE),
            Self::Identity => (Record::Refused, nal1::REFUSED_IDENTITY),
            Self::Encoding | Self::Path => (Record::Refused, nal1::REFUSED_PATH),
            Self::ReadOnly => (Record::Refused, nal1::REFUSED_READ_ONLY),
            Self::DeniedThisSession => (Record::Refused, nal1::REFUSED_DENIED_THIS_SESSION),
            Self::Locked => (Record::Denied, nal1::REFUSED_LOCKED),
            Self::Cancelled => (Record::Denied, 0),
            Self::Open => (Record::Refused, nal1::REFUSED_OPEN),
            Self::NoUndo => (Record::Refused, nal1::REFUSED_NO_UNDO),
            Self::Unlogged => (Record::Refused, nal1::REFUSED_UNLOGGED),
            Self::Undelivered => (Record::Refused, nal1::REFUSED_UNDELIVERED),
        }
    }

    /// The WM's serial line for it, after `PERMISSION `.
    pub const fn line(self) -> &'static [u8] {
        match self {
            Self::Incomplete => b"refused reason=incomplete",
            Self::Identity => b"refused reason=identity",
            Self::Encoding => b"refused reason=encoding",
            Self::Path => b"refused reason=path",
            Self::ReadOnly => b"refused reason=read-only",
            Self::DeniedThisSession => b"refused reason=denied-this-session",
            Self::Locked => b"answer=deny reason=locked",
            Self::Cancelled => b"answer=deny",
            Self::Open => b"refused reason=open",
            Self::NoUndo => b"refused reason=no-undo",
            Self::Unlogged => b"refused reason=log",
            Self::Undelivered => b"refused reason=undelivered",
        }
    }
}
