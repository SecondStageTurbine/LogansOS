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
