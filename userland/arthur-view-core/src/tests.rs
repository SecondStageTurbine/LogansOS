// SPDX-License-Identifier: MPL-2.0
//! The `AVM2` byte oracle. The entry below is hand-laid, independent of
//! [`Entry::encode`]: each field written from the THINK's §4b table by a
//! separate script (Python `struct`, field by field), and it is the same 79
//! bytes the THINK prints.

extern crate std;

use super::confirm::{Act, ConfirmView, Field, Reason, Source};
use super::*;
use alloc::vec;

/// A standing grant (kind 2, active), read (rights 1), from turn 3, made by
/// NAL1 record 17, at 2026-12-04 04:00:00 UTC (1796356800), for
/// `/neofs/todo.txt`, intent "read /neofs/todo.txt".
const STANDING_TODO: [u8; 79] = [
    0x41, 0x56, 0x4d, 0x32, 0x02, 0x00, 0x02, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x11, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xc0, 0x3a, 0x12, 0x6b, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x02, 0x00, 0x0f, 0x00, 0x14, 0x00, 0x00, 0x00, 0x2f, 0x6e, 0x65, 0x6f,
    0x66, 0x73, 0x2f, 0x74, 0x6f, 0x64, 0x6f, 0x2e, 0x74, 0x78, 0x74, 0x72, 0x65, 0x61, 0x64, 0x20,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x74, 0x6f, 0x64, 0x6f, 0x2e, 0x74, 0x78, 0x74,
];

fn standing_todo() -> Entry {
    Entry {
        kind: Kind::Grant,
        outcome: outcome::GRANT_ACTIVE,
        turn: 3,
        log_seq: 17,
        time_s: 1_796_356_800,
        action: 1,
        rights: 1,
        scope: Scope::Standing,
        path: String::from("/neofs/todo.txt"),
        intent: String::from("read /neofs/todo.txt"),
    }
}

#[test]
fn avm2_matches_the_hand_laid_bytes() {
    let mut out = Vec::new();
    standing_todo().encode(&mut out).unwrap();
    assert_eq!(out, STANDING_TODO);
    assert_eq!(decode(&STANDING_TODO), Ok(standing_todo()));
}

#[test]
fn avm2_rejects_malformed_entries() {
    use DecodeError::*;
    let bad = |at: usize, value: u8| {
        let mut b = STANDING_TODO;
        b[at] = value;
        decode(&b)
    };
    assert_eq!(decode(&STANDING_TODO[..43]), Err(Short));
    assert_eq!(bad(0, b'X'), Err(Magic));
    assert_eq!(bad(4, 1), Err(Version));
    assert_eq!(bad(6, 4), Err(Kind));
    // A grant's outcomes are 0 and 1 only.
    assert_eq!(bad(7, 2), Err(Outcome));
    for scope in [3u8, 0x7f, 0xfe] {
        assert_eq!(bad(36, scope), Err(Scope), "scope {scope}");
    }
    assert_eq!(bad(37, 1), Err(Reserved));
    assert_eq!(bad(43, 1), Err(Reserved));
    assert_eq!(bad(38, 16), Err(Length));
    assert_eq!(decode(&STANDING_TODO[..78]), Err(Length));
    assert_eq!(bad(44, 0xff), Err(Text));
    // An over-long path is refused both ways.
    let mut long = standing_todo();
    long.path = "x".repeat(TEXT_MAX + 1);
    assert_eq!(long.encode(&mut Vec::new()), Err(EncodeError::Length));
    let mut wrong = standing_todo();
    wrong.outcome = 2;
    assert_eq!(wrong.encode(&mut Vec::new()), Err(EncodeError::Outcome));
}

#[test]
fn every_kind_and_scope_round_trips() {
    let mut out = Vec::new();
    for (kind, max) in [(Kind::Action, 3u8), (Kind::Grant, 1), (Kind::Undo, 1)] {
        for outcome in 0..=max {
            for scope in [
                Scope::ThisRequest,
                Scope::ThisTurn,
                Scope::Standing,
                Scope::None,
            ] {
                let e = Entry {
                    kind,
                    outcome,
                    scope,
                    ..standing_todo()
                };
                e.encode(&mut out).unwrap();
                assert_eq!(decode(&out), Ok(e));
            }
        }
    }
}

#[test]
fn a_grant_id_names_only_an_active_grant() {
    let e = standing_todo();
    assert_eq!(
        GrantId::of(&e),
        Some(GrantId {
            path: String::from("/neofs/todo.txt"),
            rights: 1,
            standing: true
        })
    );
    let live = Entry {
        scope: Scope::ThisRequest,
        ..standing_todo()
    };
    assert_eq!(GrantId::of(&live).map(|g| g.standing), Some(false));
    let revoked = Entry {
        outcome: outcome::GRANT_REVOKED,
        ..standing_todo()
    };
    assert_eq!(GrantId::of(&revoked), None);
    let action = Entry {
        kind: Kind::Action,
        ..standing_todo()
    };
    assert_eq!(GrantId::of(&action), None);
}

fn field(name: &'static str, said: Option<&str>, about_to: &str) -> Field {
    Field {
        name,
        said: said.map(String::from),
        about_to: String::from(about_to),
    }
}

#[test]
fn a_fields_confirm_lists_exactly_what_differs() {
    // "pay the $40 invoice to Ada", about to pay $45 to Ada.
    let view = ConfirmView::for_fields(
        Act::Pay,
        vec![
            field("amount", Some("40.00 USD"), "45.00 USD"),
            field("payee", Some("Ada"), "Ada"),
            field("item", None, "invoice 1182"),
        ],
    )
    .unwrap();
    assert_eq!(view.reason, Reason::Fields(vec!["amount", "item"]));
    let drawn: Vec<&str> = view.mismatched().map(|f| f.name).collect();
    assert_eq!(drawn, ["amount", "item"]);
    // Every field as he said it: no (b) confirm.
    assert_eq!(
        ConfirmView::for_fields(
            Act::Pay,
            vec![field("amount", Some("40.00 USD"), "40.00 USD")]
        ),
        None
    );
}

#[test]
fn the_reasons_carry_their_case() {
    let c = ConfirmView {
        act: Act::Submit,
        fields: vec![field(
            "origin",
            Some("registrar.example.edu"),
            "registrar.example.edu",
        )],
        reason: Reason::NotFromOwner(Source::Page),
    };
    assert_eq!(c.mismatched().count(), 0);
    assert!(matches!(c.reason, Reason::NotFromOwner(Source::Page)));
    for s in [
        Source::NoTurn,
        Source::StaleTurn,
        Source::Page,
        Source::File,
        Source::Message,
        Source::Memory,
    ] {
        assert_ne!(Reason::NotFromOwner(s), Reason::NotNamed);
    }
}

#[test]
fn the_vault_state_is_plain_data() {
    assert_ne!(VaultState::NotSetUp, VaultState::Locked);
    assert_eq!(
        VaultState::Unlocked { since_s: 5 },
        VaultState::Unlocked { since_s: 5 }
    );
    assert_ne!(VaultState::Locked, VaultState::Unlocked { since_s: 0 });
}

mod revoke_plan {
    use super::super::revoke::{Lent, Plan, Record, after_rewrite, grant_action, plan};
    use super::super::{GrantId, RevokeResult};
    use alloc::string::String;

    // FileRights bits, as the WM lends them: read 0x1, write 0x2.
    const READ: u16 = 0x1;
    const READ_WRITE: u16 = 0x3;

    #[test]
    fn a_grant_names_its_own_action() {
        assert_eq!(grant_action(READ), 1);
        assert_eq!(grant_action(READ_WRITE), 3);
        // A list: lookup 0x4 and readdir 0x8.
        assert_eq!(grant_action(0x4 | 0x8), 2);
    }

    fn standing(path: &str, rights: u16) -> GrantId {
        GrantId {
            path: String::from(path),
            rights,
            standing: true,
        }
    }

    fn now(path: &str, rights: u16) -> GrantId {
        GrantId {
            path: String::from(path),
            rights,
            standing: false,
        }
    }

    const TODO: Lent<'static> = Lent {
        path: "/neofs/todo.txt",
        rights: READ,
    };

    #[test]
    fn a_standing_match_revokes_the_lent_cap_then_rewrites() {
        let p = plan(
            &standing("/neofs/todo.txt", READ),
            Record::Match,
            Some(TODO),
        );
        assert_eq!(
            p,
            Plan {
                revoke_lent: true,
                rewrite: true,
                result: None
            }
        );
        assert_eq!(after_rewrite(true), RevokeResult::Revoked);
        // The rewrite failing leaves the entry, and the view is told so.
        assert_eq!(after_rewrite(false), RevokeResult::Failed);
    }

    #[test]
    fn a_write_entry_takes_a_read_lent_from_it_with_it() {
        let p = plan(
            &standing("/neofs/todo.txt", READ_WRITE),
            Record::Match,
            Some(TODO),
        );
        assert!(p.revoke_lent && p.rewrite);
        // A read entry doesn't cover a write cap: that cap is another grant.
        let write = Lent {
            path: "/neofs/todo.txt",
            rights: READ_WRITE,
        };
        assert!(
            !plan(
                &standing("/neofs/todo.txt", READ),
                Record::Match,
                Some(write)
            )
            .revoke_lent
        );
    }

    #[test]
    fn an_unreadable_record_fails_closed() {
        // The cap still goes; nothing is rewritten; never `NotFound`.
        let p = plan(
            &standing("/neofs/todo.txt", READ),
            Record::Unreadable,
            Some(TODO),
        );
        assert_eq!(
            p,
            Plan {
                revoke_lent: true,
                rewrite: false,
                result: Some(RevokeResult::Failed)
            }
        );
        let p = plan(&standing("/neofs/todo.txt", READ), Record::Unreadable, None);
        assert_eq!(p.result, Some(RevokeResult::Failed));
    }

    #[test]
    fn nothing_standing_is_not_found_and_touches_nothing() {
        for record in [Record::Absent, Record::NoMatch] {
            let p = plan(&standing("/neofs/todo.txt", READ), record, Some(TODO));
            assert_eq!(
                p,
                Plan {
                    revoke_lent: false,
                    rewrite: false,
                    result: Some(RevokeResult::NotFound)
                }
            );
        }
    }

    #[test]
    fn another_path_keeps_its_cap() {
        let other = Lent {
            path: "/neofs/notes.txt",
            rights: READ,
        };
        assert!(
            !plan(
                &standing("/neofs/todo.txt", READ),
                Record::Match,
                Some(other)
            )
            .revoke_lent
        );
        // A path that only shares a prefix is another path.
        let longer = Lent {
            path: "/neofs/todo.txt.bak",
            rights: READ,
        };
        assert!(
            !plan(
                &standing("/neofs/todo.txt", READ),
                Record::Match,
                Some(longer)
            )
            .revoke_lent
        );
    }

    #[test]
    fn a_this_request_grant_is_the_lent_cap_only() {
        // The record is never read or rewritten for it.
        for record in [
            Record::Unreadable,
            Record::Absent,
            Record::NoMatch,
            Record::Match,
        ] {
            let p = plan(&now("/neofs/todo.txt", READ), record, Some(TODO));
            assert_eq!(
                p,
                Plan {
                    revoke_lent: true,
                    rewrite: false,
                    result: Some(RevokeResult::Revoked)
                }
            );
            let p = plan(&now("/neofs/todo.txt", READ), record, None);
            assert_eq!(p.result, Some(RevokeResult::NotFound));
            assert!(!p.rewrite && !p.revoke_lent);
        }
        // Rights must match exactly: a write grant isn't a read cap.
        assert!(
            !plan(
                &now("/neofs/todo.txt", READ_WRITE),
                Record::Match,
                Some(TODO)
            )
            .revoke_lent
        );
    }
}

mod history {
    use super::super::from_log::{ACTION_UNDO, entries};
    use super::super::{Entry, Kind, Scope, decode, outcome};
    use action_log_core::{Kind as LogKind, PREV_LEN, REFUSED_ROTATED, Record};
    use alloc::vec::Vec;

    const READ: u16 = 1;
    const LIST: u16 = 2;
    const WRITE: u16 = 3;

    fn rec(
        seq: u64,
        kind: LogKind,
        action: u8,
        detail: u32,
        path: &'static str,
    ) -> Record<'static> {
        Record {
            kind,
            action,
            seq,
            time_s: 1_796_356_800 + seq,
            detail,
            path,
            intent: "",
            prev: [0; PREV_LEN],
            flags: 0,
        }
    }

    // FileRights bits as the WM lends them: read 0x1; list 0x30 (lookup,
    // readdir); write 0x3 (read, write).
    fn rights_of(action: u16) -> u16 {
        match action {
            READ => 0x1,
            LIST => 0x30,
            _ => 0x3,
        }
    }

    // Records 0..=2 are turn 1, 3..=5 turn 2, 6..=8 turn 3; the rest none.
    fn turn_of(seq: u64) -> u64 {
        match seq {
            0..=8 => seq / 3 + 1,
            _ => 0,
        }
    }

    /// A day of Arthur's: a standing read, a read lent from the record that
    /// the lock ended, a write once and its undo, a denial, a refusal, the
    /// owner's revoke, and records the view doesn't show.
    fn day() -> Vec<Record<'static>> {
        let todo = "/neofs/todo.txt";
        let notes = "/neofs/notes.txt";
        Vec::from([
            rec(0, LogKind::Asked, 1, 0, todo),
            rec(1, LogKind::AllowedAlways, 1, 0, todo),
            rec(2, LogKind::Done, 1, 0, todo),
            rec(3, LogKind::Asked, 1, 0, todo),
            rec(4, LogKind::LentFromRecord, 1, 0, todo),
            rec(5, LogKind::Done, 1, 0xFFFF_FFFE, todo),
            rec(6, LogKind::Asked, 3, 0, notes),
            rec(7, LogKind::AllowedOnce, 3, 0, notes),
            rec(8, LogKind::Done, 3, 0, notes),
            rec(9, LogKind::Undone, 3, 0, notes),
            rec(10, LogKind::Denied, 2, 0, "/neofs/docs/"),
            rec(11, LogKind::Refused, 1, 1, "/neofs/.system/x"),
            rec(12, LogKind::GrantRevoked, 1, 0, todo),
            rec(13, LogKind::Setup, 0, 0, "welcome"),
        ])
    }

    fn summary(e: &Entry) -> (Kind, u8, u64, u64, u16, u16, Scope, &str) {
        (
            e.kind,
            e.outcome,
            e.turn,
            e.log_seq,
            e.action,
            e.rights,
            e.scope,
            e.path.as_str(),
        )
    }

    #[test]
    fn a_day_maps_record_by_record() {
        let got = entries(day(), turn_of, rights_of);
        let got: Vec<_> = got.iter().map(summary).collect();
        let todo = "/neofs/todo.txt";
        let notes = "/neofs/notes.txt";
        assert_eq!(
            got,
            [
                // The standing grant, taken back by the owner (record 12).
                (
                    Kind::Grant,
                    outcome::GRANT_REVOKED,
                    1,
                    1,
                    READ,
                    0x1,
                    Scope::Standing,
                    todo
                ),
                (
                    Kind::Action,
                    outcome::ACTION_DONE,
                    1,
                    2,
                    READ,
                    0x1,
                    Scope::Standing,
                    todo
                ),
                // Lent from the record; the lock ended it, so it isn't "done".
                (
                    Kind::Action,
                    outcome::ACTION_FAILED,
                    2,
                    5,
                    READ,
                    0x1,
                    Scope::Standing,
                    todo
                ),
                (
                    Kind::Action,
                    outcome::ACTION_DONE,
                    3,
                    8,
                    WRITE,
                    0x3,
                    Scope::ThisRequest,
                    notes
                ),
                (
                    Kind::Action,
                    outcome::ACTION_DONE,
                    0,
                    9,
                    ACTION_UNDO,
                    0,
                    Scope::None,
                    notes
                ),
                (
                    Kind::Action,
                    outcome::ACTION_DENIED,
                    0,
                    10,
                    LIST,
                    0,
                    Scope::None,
                    "/neofs/docs/"
                ),
                (
                    Kind::Action,
                    outcome::ACTION_REFUSED,
                    0,
                    11,
                    READ,
                    0,
                    Scope::None,
                    "/neofs/.system/x"
                ),
            ]
        );
    }

    #[test]
    fn every_entry_is_valid_avm2() {
        for e in entries(day(), turn_of, rights_of) {
            let mut bytes = Vec::new();
            e.encode(&mut bytes).expect("encodes");
            assert_eq!(decode(&bytes).expect("decodes"), e);
        }
    }

    /// Depak 721 F2: a record with a read and a write grant on one path, a
    /// write cap lent from the write grant, and the owner revokes the read
    /// row. The log must name the read grant (its own action), so the
    /// history shows the read revoked and the write still standing; naming
    /// the lent cap's action showed the inverse.
    #[test]
    fn a_revoke_names_the_grant_not_the_cap_lent() {
        use super::super::revoke::grant_action;
        let todo = "/neofs/todo.txt";
        let revoked_read = grant_action(0x1) as u8;
        assert_eq!(revoked_read, READ as u8);
        let log = [
            rec(0, LogKind::AllowedAlways, 1, 0, todo),
            rec(1, LogKind::AllowedAlways, 3, 0, todo),
            rec(2, LogKind::LentFromRecord, 3, 0, todo),
            rec(3, LogKind::GrantRevoked, revoked_read, 0, todo),
        ];
        let grants: Vec<_> = entries(log, turn_of, rights_of)
            .into_iter()
            .filter(|e| e.kind == Kind::Grant)
            .map(|e| (e.log_seq, e.outcome))
            .collect();
        assert_eq!(
            grants,
            [(0, outcome::GRANT_REVOKED), (1, outcome::GRANT_ACTIVE)]
        );
    }

    /// Depak 736: a revoke that didn't take is recorded with its own detail,
    /// and the history shows no refused action for it: the grant stays
    /// active until a revoke that takes.
    #[test]
    fn a_failed_revoke_leaves_the_grant_active() {
        let todo = "/neofs/todo.txt";
        let failed = action_log_core::REFUSED_REVOKE_FAILED;
        let log = [
            rec(0, LogKind::AllowedAlways, 1, 0, todo),
            rec(1, LogKind::Refused, 1, failed, todo),
        ];
        let out = entries(log, turn_of, rights_of);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].kind, Kind::Grant);
        assert_eq!(out[0].outcome, outcome::GRANT_ACTIVE);
        let log = [
            rec(0, LogKind::AllowedAlways, 1, 0, todo),
            rec(1, LogKind::Refused, 1, failed, todo),
            rec(2, LogKind::GrantRevoked, 1, 0, todo),
        ];
        let out = entries(log, turn_of, rights_of);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].outcome, outcome::GRANT_REVOKED);
    }

    /// PM, relay 898: a grant whose revoke failed and which the owner then
    /// recorded again ("whenever") is one grant in the record, so one row in
    /// the grants view. The history lists both grant events; it must agree
    /// with the view on the grant's state: active before a revoke, and,
    /// after the one revoke that takes, revoked in every entry for it (the
    /// record has no entry for it left).
    #[test]
    fn a_regranted_grant_revoked_once_is_revoked() {
        let todo = "/neofs/todo.txt";
        let failed = action_log_core::REFUSED_REVOKE_FAILED;
        let mut log = alloc::vec![
            rec(0, LogKind::AllowedAlways, 1, 0, todo),
            rec(1, LogKind::Refused, 1, failed, todo),
            rec(2, LogKind::AllowedAlways, 1, 0, todo),
        ];
        let states = |log: &[_]| -> Vec<u8> {
            entries(log.iter().cloned(), turn_of, rights_of)
                .into_iter()
                .filter(|e| e.kind == Kind::Grant)
                .map(|e| e.outcome)
                .collect()
        };
        assert_eq!(states(&log), [outcome::GRANT_ACTIVE, outcome::GRANT_ACTIVE]);
        log.push(rec(3, LogKind::GrantRevoked, 1, 0, todo));
        assert_eq!(
            states(&log),
            [outcome::GRANT_REVOKED, outcome::GRANT_REVOKED]
        );
    }

    #[test]
    fn a_revoke_takes_back_only_its_own_grant() {
        let todo = "/neofs/todo.txt";
        let log = [
            rec(0, LogKind::AllowedAlways, 1, 0, todo),
            rec(1, LogKind::Done, 1, 0, todo),
            rec(2, LogKind::AllowedAlways, 3, 0, todo),
            rec(3, LogKind::Done, 3, 0, todo),
            rec(4, LogKind::AllowedAlways, 1, 0, "/neofs/notes.txt"),
            rec(5, LogKind::Done, 1, 0, "/neofs/notes.txt"),
            // The write grant on todo.txt is revoked: the read stays.
            rec(6, LogKind::GrantRevoked, 3, 0, todo),
        ];
        let grants: Vec<_> = entries(log, turn_of, rights_of)
            .into_iter()
            .filter(|e| e.kind == Kind::Grant)
            .map(|e| (e.log_seq, e.outcome))
            .collect();
        assert_eq!(
            grants,
            [
                (0, outcome::GRANT_ACTIVE),
                (2, outcome::GRANT_REVOKED),
                (4, outcome::GRANT_ACTIVE),
            ]
        );
        // A revoke the log has no grant for changes nothing.
        let lone = [rec(0, LogKind::GrantRevoked, 1, 0, todo)];
        assert!(entries(lone, turn_of, rights_of).is_empty());
    }

    #[test]
    fn a_done_whose_lend_was_rotated_out_lends_nothing_it_can_name() {
        let log = [
            rec(40, LogKind::Refused, 0, REFUSED_ROTATED, ""),
            rec(41, LogKind::Done, 1, 0, "/neofs/todo.txt"),
        ];
        let all = entries(log, turn_of, rights_of);
        let got: Vec<_> = all.iter().map(summary).collect();
        // The rotation marker isn't shown; the done has no scope or rights.
        assert_eq!(
            got,
            [(
                Kind::Action,
                outcome::ACTION_DONE,
                0,
                41,
                READ,
                0,
                Scope::None,
                "/neofs/todo.txt"
            )]
        );
    }

    #[test]
    fn every_end_the_wm_made_is_failed_not_done() {
        for detail in [1, 0xFFFF_FFFD, 0xFFFF_FFFE, 0xFFFF_FFFF] {
            let log = [
                rec(0, LogKind::AllowedOnce, 1, 0, "/neofs/a.txt"),
                rec(1, LogKind::Done, 1, detail, "/neofs/a.txt"),
            ];
            let e = entries(log, turn_of, rights_of);
            assert_eq!(e[0].outcome, outcome::ACTION_FAILED, "detail {detail:#x}");
        }
    }
}
