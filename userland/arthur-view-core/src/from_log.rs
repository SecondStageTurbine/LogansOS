// SPDX-License-Identifier: MPL-2.0
//! The history half of the view model, from the action log (A0b-2): what
//! Arthur did, and the standing grants the log shows being made and taken
//! back. NAL1's records are read with `action-log-core` (its byte oracle);
//! this only maps them, so the WM's fill and Seat M's fixtures agree on the
//! host.
//!
//! What the log can't say, the WM adds from the live stores itself:
//! - the undo entry, from the undo store (`AUN1`): only its state says whether
//!   an undo would work, and the WM keeps one copy, for the latest write;
//! - a this-request grant, from the cap lent now;
//! - a standing grant whose `AllowedAlways` was rotated out of the log, from
//!   the grant record.

use alloc::string::String;
use alloc::vec::Vec;

use action_log_core::{Kind as LogKind, Record};

use super::{Entry, Kind, Scope, outcome};

/// The `OP_PERMISSION` undo action (the atrium `PERMISSION_UNDO`).
pub const ACTION_UNDO: u16 = 4;

/// The view entries `records` show, oldest first.
///
/// - `turn_of(seq)`: the turn that NAL1 record `seq` served (0: none, e.g. a
///   hand revoke); the WM joins records to turns in memory (THINK §4b).
/// - `rights_of(action)`: the file rights the WM lends for an action
///   (`FileRights` bits).
pub fn entries<'a>(
    records: impl IntoIterator<Item = Record<'a>>,
    turn_of: impl Fn(u64) -> u64,
    rights_of: impl Fn(u16) -> u16,
) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    // How the action in progress was lent (the WM lends one at a time).
    let mut lent: Option<Scope> = None;
    for r in records {
        let action = u16::from(r.action);
        let entry = |kind, outcome, scope, rights| Entry {
            kind,
            outcome,
            turn: turn_of(r.seq),
            log_seq: r.seq,
            time_s: r.time_s,
            action,
            rights,
            scope,
            path: String::from(r.path),
            intent: String::from(r.intent),
        };
        match r.kind {
            // An answer, a lend or the done record follows.
            LogKind::Asked | LogKind::Setup => {}
            LogKind::AllowedOnce => lent = Some(Scope::ThisRequest),
            LogKind::LentFromRecord => lent = Some(Scope::Standing),
            LogKind::AllowedAlways => {
                lent = Some(Scope::Standing);
                out.push(entry(
                    Kind::Grant,
                    outcome::GRANT_ACTIVE,
                    Scope::Standing,
                    rights_of(action),
                ));
            }
            LogKind::Denied => {
                out.push(entry(Kind::Action, outcome::ACTION_DENIED, Scope::None, 0))
            }
            LogKind::Refused => {
                // A revoke that didn't take (Depak 736) is no refused
                // action: its grant simply stays active.
                if !action_log_core::is_rotation(&r)
                    && r.detail != action_log_core::REFUSED_REVOKE_FAILED
                {
                    out.push(entry(Kind::Action, outcome::ACTION_REFUSED, Scope::None, 0));
                }
            }
            LogKind::Done => {
                // Only Arthur's report of 0 is done: a failure he reported,
                // and every end the WM made for him (the lock, his next
                // request, a revoke), count as failed.
                let done = if r.detail == 0 {
                    outcome::ACTION_DONE
                } else {
                    outcome::ACTION_FAILED
                };
                let (scope, rights) = match lent.take() {
                    Some(scope) => (scope, rights_of(action)),
                    // Its lend was rotated out of the log.
                    None => (Scope::None, 0),
                };
                out.push(entry(Kind::Action, done, scope, rights));
            }
            // The record holds one entry per grant (path, rights), and a
            // revoke removes it, so every active entry of that grant in the
            // history is revoked by it: a grant recorded again after a failed
            // revoke has two (PM, relay 898).
            LogKind::GrantRevoked => {
                let rights = rights_of(action);
                for grant in out.iter_mut().filter(|e| {
                    e.kind == Kind::Grant
                        && e.outcome == outcome::GRANT_ACTIVE
                        && e.path == r.path
                        && e.rights == rights
                }) {
                    grant.outcome = outcome::GRANT_REVOKED;
                }
            }
            LogKind::Undone => {
                let mut undone = entry(Kind::Action, outcome::ACTION_DONE, Scope::None, 0);
                undone.action = ACTION_UNDO;
                out.push(undone);
            }
        }
    }
    out
}
