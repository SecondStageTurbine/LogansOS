// SPDX-License-Identifier: MPL-2.0
//! What a hand revoke does (A0b-2, THINK §A0b.2), as a pure decision the WM
//! performs: which lent cap goes, whether the grant record is rewritten, and
//! what the view is told. The WM reads the record, asks [`plan`], revokes the
//! lent cap first (the enforcement), rewrites the record with libneo's
//! `grant_store::revoke_grant` (the record's own writer and byte oracle),
//! then reports [`after_rewrite`].
//!
//! Every case fails closed: a record the WM can't read still has its lent cap
//! revoked, and is reported [`RevokeResult::Failed`], never `NotFound`, so the
//! view never says a grant is gone while it can still be used.

use super::{GrantId, RevokeResult};

/// What the WM found in the grant record for the grant's path and scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    /// It couldn't be read (a negative read, or too large).
    Unreadable,
    /// There is no record, or it doesn't parse (a malformed record grants
    /// nothing: the WM lends nothing from it).
    Absent,
    /// It parses, with no entry for this grant.
    NoMatch,
    /// It has this grant's entry.
    Match,
}

/// The cap lent now for the action in progress, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lent<'a> {
    pub path: &'a str,
    /// The file rights the cap carries (`FileRights` bits).
    pub rights: u16,
}

/// What the WM does for one revoke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Revoke the lent cap through the cap graph, before anything else.
    pub revoke_lent: bool,
    /// Rewrite the record without this grant's entry.
    pub rewrite: bool,
    /// The answer, unless it waits on the rewrite ([`after_rewrite`]).
    pub result: Option<RevokeResult>,
}

/// Whether the lent cap came from (or is) the grant `id` names.
fn lent_from(id: &GrantId, lent: Option<Lent<'_>>) -> bool {
    lent.is_some_and(|l| {
        l.path == id.path
            && if id.standing {
                // Lent from the record entry: the action's rights, within the
                // entry's (a write entry lends a read too).
                l.rights & id.rights == l.rights
            } else {
                // The cap lent now is the grant itself.
                l.rights == id.rights
            }
    })
}

/// The decision for revoking `id`, given the record and the cap lent now.
pub fn plan(id: &GrantId, record: Record, lent: Option<Lent<'_>>) -> Plan {
    let revoke_lent = lent_from(id, lent);
    if !id.standing {
        // Nothing of a this-request grant is in the record.
        return Plan {
            revoke_lent,
            rewrite: false,
            result: Some(if revoke_lent {
                RevokeResult::Revoked
            } else {
                RevokeResult::NotFound
            }),
        };
    }
    match record {
        // Fail closed: the cap goes, the entry may still stand, and the view
        // says so.
        Record::Unreadable => Plan {
            revoke_lent,
            rewrite: false,
            result: Some(RevokeResult::Failed),
        },
        // Nothing standing to take back; a cap lent now on that path came
        // from a pick, a grant of its own, which keeps its own row.
        Record::Absent | Record::NoMatch => Plan {
            revoke_lent: false,
            rewrite: false,
            result: Some(RevokeResult::NotFound),
        },
        Record::Match => Plan {
            revoke_lent,
            rewrite: true,
            result: None,
        },
    }
}

/// The `OP_PERMISSION` action the log names for a revoke of a grant with
/// these file rights (`FileRights` bits: read 0x1, write 0x2, readdir 0x8):
/// the grant's own action, never the cap lent now's (Depak 721 F2). A grant
/// that can write is a write (3), one that can list a folder a list (2),
/// any other a read (1).
pub const fn grant_action(rights: u16) -> u16 {
    if rights & 0x2 != 0 {
        3
    } else if rights & 0x8 != 0 {
        2
    } else {
        1
    }
}

/// The answer once the record's rewrite was tried: `Failed` leaves the entry
/// in the record (the next request is still lent from it), and says so.
pub const fn after_rewrite(written: bool) -> RevokeResult {
    if written {
        RevokeResult::Revoked
    } else {
        RevokeResult::Failed
    }
}
