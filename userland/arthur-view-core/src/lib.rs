// SPDX-License-Identifier: MPL-2.0
//! A0b (`docs/THINK-2026-12-04-arthur-acts.md` §4b, "AVM2"): the read-only
//! view model of what Arthur did and holds, the seam between Seat L (who owns
//! the data and what it means) and Seat M (who draws it). No I/O and no
//! syscalls, so the WM fills it on the desktop and a scene that draws it is
//! checked on the host.
//!
//! - [`Entry`]: one action, grant (standing or live) or undo entry, with the
//!   turn it served and the NAL1 record it came from. [`Entry::encode`] /
//!   [`decode`] are `AVM2`, its canonical bytes (hand-laid example in the
//!   THINK and in `tests.rs`).
//! - [`GrantId`] and [`RevokeResult`]: what a hand revoke names and returns;
//!   [`revoke`]: what it does, in every case.
//! - [`from_log`]: the history entries, from the action log (NAL1).
//! - [`VaultState`]: the vault's state as plain data, never its contents.
//! - [`confirm`]: the view model of a consequential-act confirm (A5.1).

#![no_std]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

pub mod confirm;
pub mod from_log;
pub mod revoke;

pub const MAGIC: [u8; 4] = *b"AVM2";
pub const VERSION: u16 = 2;
pub const HEADER_LEN: usize = 44;
/// The longest path or intent an entry holds (the atrium
/// `PERMISSION_PATH_MAX`).
pub const TEXT_MAX: usize = 255;

/// What an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Action = 1,
    /// A standing grant, or a cap lent now (its scope says which).
    Grant = 2,
    Undo = 3,
}

impl Kind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Action),
            2 => Some(Self::Grant),
            3 => Some(Self::Undo),
            _ => None,
        }
    }

    /// The largest outcome value this kind has.
    const fn outcome_max(self) -> u8 {
        match self {
            Self::Action => outcome::ACTION_FAILED,
            Self::Grant => outcome::GRANT_REVOKED,
            Self::Undo => outcome::UNDO_USED,
        }
    }
}

/// The outcome values, per kind.
pub mod outcome {
    pub const ACTION_DONE: u8 = 0;
    pub const ACTION_DENIED: u8 = 1;
    pub const ACTION_REFUSED: u8 = 2;
    pub const ACTION_FAILED: u8 = 3;
    pub const GRANT_ACTIVE: u8 = 0;
    pub const GRANT_REVOKED: u8 = 1;
    pub const UNDO_AVAILABLE: u8 = 0;
    pub const UNDO_USED: u8 = 1;
}

/// How long a grant lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    ThisRequest = 0,
    ThisTurn = 1,
    Standing = 2,
    /// An entry that has no scope (an undo entry, a refusal before any lend).
    None = 0xFF,
}

impl Scope {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::ThisRequest),
            1 => Some(Self::ThisTurn),
            2 => Some(Self::Standing),
            0xFF => Some(Self::None),
            _ => None,
        }
    }
}

/// One view-model entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    /// See [`outcome`].
    pub outcome: u8,
    /// The WM's turn number (0: not caused by a turn, e.g. a hand revoke).
    pub turn: u64,
    /// The NAL1 record this entry comes from (0: none).
    pub log_seq: u64,
    pub time_s: u64,
    /// The `OP_PERMISSION` action (1 read, 2 list, 3 write, 4 undo).
    pub action: u16,
    /// The file rights lent (`FileRights` bits); 0 when nothing was lent.
    pub rights: u16,
    pub scope: Scope,
    pub path: String,
    pub intent: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Short,
    Magic,
    Version,
    Kind,
    Outcome,
    Scope,
    Reserved,
    Length,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    Outcome,
    Length,
}

fn put_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}

impl Entry {
    /// `AVM2` for this entry.
    pub fn encode(&self, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        if self.outcome > self.kind.outcome_max() {
            return Err(EncodeError::Outcome);
        }
        if self.path.len() > TEXT_MAX || self.intent.len() > TEXT_MAX {
            return Err(EncodeError::Length);
        }
        out.clear();
        out.extend_from_slice(&MAGIC);
        put_u16(out, VERSION);
        out.push(self.kind as u8);
        out.push(self.outcome);
        put_u64(out, self.turn);
        put_u64(out, self.log_seq);
        put_u64(out, self.time_s);
        put_u16(out, self.action);
        put_u16(out, self.rights);
        out.push(self.scope as u8);
        out.push(0);
        put_u16(out, self.path.len() as u16);
        put_u16(out, self.intent.len() as u16);
        put_u16(out, 0);
        out.extend_from_slice(self.path.as_bytes());
        out.extend_from_slice(self.intent.as_bytes());
        Ok(())
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

/// Decode one whole `AVM2` entry.
pub fn decode(bytes: &[u8]) -> Result<Entry, DecodeError> {
    if bytes.len() < HEADER_LEN {
        return Err(DecodeError::Short);
    }
    if bytes[0..4] != MAGIC {
        return Err(DecodeError::Magic);
    }
    if u16_at(bytes, 4) != VERSION {
        return Err(DecodeError::Version);
    }
    let kind = Kind::from_u8(bytes[6]).ok_or(DecodeError::Kind)?;
    let outcome = bytes[7];
    if outcome > kind.outcome_max() {
        return Err(DecodeError::Outcome);
    }
    let scope = Scope::from_u8(bytes[36]).ok_or(DecodeError::Scope)?;
    if bytes[37] != 0 || u16_at(bytes, 42) != 0 {
        return Err(DecodeError::Reserved);
    }
    let path_len = usize::from(u16_at(bytes, 38));
    let intent_len = usize::from(u16_at(bytes, 40));
    if path_len > TEXT_MAX
        || intent_len > TEXT_MAX
        || bytes.len() != HEADER_LEN + path_len + intent_len
    {
        return Err(DecodeError::Length);
    }
    let text = |from: usize, len: usize| {
        core::str::from_utf8(&bytes[from..from + len])
            .map(String::from)
            .map_err(|_| DecodeError::Text)
    };
    Ok(Entry {
        kind,
        outcome,
        turn: u64_at(bytes, 8),
        log_seq: u64_at(bytes, 16),
        time_s: u64_at(bytes, 24),
        action: u16_at(bytes, 32),
        rights: u16_at(bytes, 34),
        scope,
        path: text(HEADER_LEN, path_len)?,
        intent: text(HEADER_LEN + path_len, intent_len)?,
    })
}

/// What a hand revoke names: the grant itself, not a log sequence (the
/// record, `grants.json` v1, has none; THINK §4b, AVM2 item 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantId {
    pub path: String,
    pub rights: u16,
    /// A standing grant (the record's entry), or a cap lent now.
    pub standing: bool,
}

impl GrantId {
    /// The grant an entry shows, if it is one.
    pub fn of(entry: &Entry) -> Option<Self> {
        (entry.kind == Kind::Grant && entry.outcome == outcome::GRANT_ACTIVE).then(|| Self {
            path: entry.path.clone(),
            rights: entry.rights,
            standing: entry.scope == Scope::Standing,
        })
    }
}

/// What `revoke()` returns, and what a view draws from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevokeResult {
    Revoked,
    /// It was already gone (revoked, done, or never there).
    NotFound,
    /// The grant record couldn't be read or rewritten: any cap lent from it
    /// was revoked, but its entry may still stand (A0b-2, [`revoke`]).
    Failed,
    /// Nothing was changed: too many earlier revokes still wait on caps
    /// Arthur holds (Seat M). Each clears when its cap goes: Arthur's done,
    /// the lock, or his session's end. The grant stands; try again then.
    Busy,
}

/// The vault's state as plain data: never anything from inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VaultState {
    NotSetUp,
    Locked,
    /// Unlocked by the owner's sign-in at `since_s` (J.c., §6 Q5).
    Unlocked {
        since_s: u64,
    },
}

#[cfg(test)]
mod tests;
