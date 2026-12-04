// SPDX-License-Identifier: MPL-2.0
//! Property tests for `AVM2` (backlog B-9, the pilot). The byte oracle in
//! `tests.rs` pins one hand-laid entry; these check the same four things over
//! generated inputs:
//!
//! 1. `decode(encode(x)) == x` for every valid `x`;
//! 2. `decode` never panics, on any bytes;
//! 3. every accepted input re-encodes to the same bytes (one encoding per
//!    value);
//! 4. every field's bounds hold on whatever `decode` accepts.
//!
//! The bounds in (4) are restated here from the THINK's table, not read from
//! the decoder, so a decoder that loosens one fails.
//!
//! Deterministic by default: a fixed seed and 256 cases per property. A
//! longer or different run is opt-in, through proptest's own variables:
//!
//! ```text
//! PROPTEST_CASES=200000 cargo test -p arthur-view-core properties
//! PROPTEST_RNG_SEED=7 cargo test -p arthur-view-core properties
//! ```
//!
//! A failure prints the shrunk input; the seed and case count above replay it.

use alloc::string::String;
use alloc::vec::Vec;

use proptest::prelude::*;
use proptest::test_runner::RngSeed;

use super::*;

/// Cases per property in the host job.
const CASES: u32 = 256;
/// The host job's seed ("B9 PILOT" in ASCII).
const SEED: u64 = 0x4239_2050_494c_4f54;

fn config() -> ProptestConfig {
    // `default()` reads the PROPTEST_* variables; the two below are pinned
    // only when the caller didn't set them.
    let mut config = ProptestConfig::default();
    if std::env::var_os("PROPTEST_CASES").is_none() {
        config.cases = CASES;
    }
    if std::env::var_os("PROPTEST_RNG_SEED").is_none() {
        config.rng_seed = RngSeed::Fixed(SEED);
    }
    // No regression files: the seed replays a failure, and a test must not
    // write into the source tree.
    config.failure_persistence = None;
    config
}

/// The largest outcome each kind has (THINK §4b, the AVM2 table).
fn spec_outcome_max(kind: u8) -> Option<u8> {
    match kind {
        1 => Some(3),
        2 | 3 => Some(1),
        _ => None,
    }
}

fn kind() -> impl Strategy<Value = Kind> {
    prop_oneof![Just(Kind::Action), Just(Kind::Grant), Just(Kind::Undo)]
}

fn scope() -> impl Strategy<Value = Scope> {
    prop_oneof![
        Just(Scope::ThisRequest),
        Just(Scope::ThisTurn),
        Just(Scope::Standing),
        Just(Scope::None),
    ]
}

/// A number with its edges drawn often.
fn edgy_u64() -> impl Strategy<Value = u64> {
    prop_oneof![
        1 => Just(0),
        1 => Just(1),
        1 => Just(u64::MAX),
        5 => any::<u64>(),
    ]
}

/// `s`, cut to at most `max` bytes on a character boundary.
fn cut(mut s: String, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
    s
}

/// A text of 0 to `TEXT_MAX` bytes: any characters, with the empty and the
/// exactly-full texts drawn often.
fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(String::new()),
        1 => "[ -~]{255}",
        1 => "/neofs/[a-z0-9._/ -]{0,40}",
        3 => any::<String>().prop_map(|s| cut(s, TEXT_MAX)),
        1 => "\\PC{0,255}".prop_map(|s| cut(s, TEXT_MAX)),
    ]
}

/// Every valid entry.
fn entry() -> impl Strategy<Value = Entry> {
    (
        kind(),
        any::<u8>(),
        (edgy_u64(), edgy_u64(), edgy_u64()),
        (any::<u16>(), any::<u16>()),
        scope(),
        text(),
        text(),
    )
        .prop_map(
            |(kind, outcome, (turn, log_seq, time_s), (action, rights), scope, path, intent)| {
                let max = spec_outcome_max(kind as u8).expect("a valid kind");
                Entry {
                    kind,
                    outcome: outcome % (max + 1),
                    turn,
                    log_seq,
                    time_s,
                    action,
                    rights,
                    scope,
                    path,
                    intent,
                }
            },
        )
}

fn encoded(entry: &Entry) -> Vec<u8> {
    let mut out = Vec::new();
    entry.encode(&mut out).expect("a valid entry encodes");
    out
}

/// One change to a valid record.
#[derive(Clone, Debug)]
enum Damage {
    /// Set the byte at this position (modulo the length).
    Set(usize, u8),
    /// Flip one bit.
    Flip(usize, u8),
    /// Keep only this many bytes (modulo the length + 1).
    Truncate(usize),
    /// Append these bytes.
    Append(Vec<u8>),
}

fn damage() -> impl Strategy<Value = Damage> {
    prop_oneof![
        // The header is where the checks are, so half the changes land there.
        2 => (0..HEADER_LEN, any::<u8>()).prop_map(|(at, v)| Damage::Set(at, v)),
        2 => (0..HEADER_LEN, 0u8..8).prop_map(|(at, bit)| Damage::Flip(at, bit)),
        1 => (any::<usize>(), any::<u8>()).prop_map(|(at, v)| Damage::Set(at, v)),
        1 => (any::<usize>(), 0u8..8).prop_map(|(at, bit)| Damage::Flip(at, bit)),
        1 => any::<usize>().prop_map(Damage::Truncate),
        1 => proptest::collection::vec(any::<u8>(), 1..8).prop_map(Damage::Append),
    ]
}

fn apply(bytes: &mut Vec<u8>, damage: &Damage) {
    match damage {
        Damage::Set(at, v) => {
            if !bytes.is_empty() {
                let at = at % bytes.len();
                bytes[at] = *v;
            }
        }
        Damage::Flip(at, bit) => {
            if !bytes.is_empty() {
                let at = at % bytes.len();
                bytes[at] ^= 1 << bit;
            }
        }
        Damage::Truncate(keep) => bytes.truncate(keep % (bytes.len() + 1)),
        Damage::Append(more) => bytes.extend_from_slice(more),
    }
}

/// Bytes for the decoder: a valid record with up to three changes (most of
/// what a decoder must refuse is one field away from valid), or any bytes at
/// all.
fn input() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        4 => (entry(), proptest::collection::vec(damage(), 0..=3)).prop_map(|(entry, damages)| {
            let mut bytes = encoded(&entry);
            for damage in &damages {
                apply(&mut bytes, damage);
            }
            bytes
        }),
        1 => proptest::collection::vec(any::<u8>(), 0..600),
    ]
}

/// Properties 3 and 4 on one input; `Err` says which bound broke.
fn check_accepted(bytes: &[u8], entry: &Entry) -> Result<(), TestCaseError> {
    // 4. Bounds, from the format's table.
    let max = spec_outcome_max(bytes[6]);
    prop_assert!(max.is_some(), "accepted kind byte {}", bytes[6]);
    prop_assert!(
        entry.outcome <= max.unwrap(),
        "outcome {} for kind {}",
        entry.outcome,
        bytes[6]
    );
    prop_assert!(
        matches!(bytes[36], 0 | 1 | 2 | 0xFF),
        "accepted scope byte {:#x}",
        bytes[36]
    );
    prop_assert!(
        entry.path.len() <= 255,
        "path of {} bytes",
        entry.path.len()
    );
    prop_assert!(
        entry.intent.len() <= 255,
        "intent of {} bytes",
        entry.intent.len()
    );
    prop_assert_eq!(bytes.len(), 44 + entry.path.len() + entry.intent.len());
    prop_assert_eq!(&bytes[..4], b"AVM2");
    prop_assert_eq!(&bytes[4..6], &[2, 0]);
    prop_assert_eq!(bytes[37], 0, "reserved byte 37");
    prop_assert_eq!(&bytes[42..44], &[0, 0], "reserved bytes 42..44");
    // 3. One encoding per value.
    let mut again = Vec::new();
    prop_assert_eq!(entry.encode(&mut again), Ok(()));
    prop_assert_eq!(&again[..], bytes, "an accepted input isn't canonical");
    Ok(())
}

proptest! {
    #![proptest_config(config())]

    /// 1. Round trip, and the encoder's own output passes (3) and (4).
    #[test]
    fn every_valid_entry_round_trips(entry in entry()) {
        let bytes = encoded(&entry);
        let back = decode(&bytes);
        prop_assert_eq!(back.as_ref(), Ok(&entry));
        check_accepted(&bytes, &entry)?;
    }

    /// 2, 3 and 4. `decode` returns on any bytes (a panic fails the test),
    /// and what it accepts is canonical and in bounds.
    #[test]
    fn decode_refuses_or_accepts_canonical_in_bounds(bytes in input()) {
        if let Ok(entry) = decode(&bytes) {
            check_accepted(&bytes, &entry)?;
        }
    }

    /// The encoder refuses exactly what the format can't hold, and leaves no
    /// partial record behind when it does.
    #[test]
    fn encode_refuses_only_what_the_format_cannot_hold(
        mut entry in entry(),
        outcome in any::<u8>(),
        long_path in proptest::option::of("[a-z]{256,300}"),
        long_intent in proptest::option::of("[a-z]{256,300}"),
    ) {
        entry.outcome = outcome;
        if let Some(path) = long_path {
            entry.path = path;
        }
        if let Some(intent) = long_intent {
            entry.intent = intent;
        }
        let fits = entry.outcome <= spec_outcome_max(entry.kind as u8).unwrap()
            && entry.path.len() <= 255
            && entry.intent.len() <= 255;
        let mut out = Vec::new();
        let result = entry.encode(&mut out);
        prop_assert_eq!(result.is_ok(), fits);
        if fits {
            prop_assert_eq!(decode(&out), Ok(entry));
        } else {
            prop_assert!(out.is_empty(), "a refused entry left {} bytes", out.len());
        }
    }

    /// `GrantId::of` reads whatever `decode` accepted, so it runs over the
    /// same damaged records: it names a grant exactly for an active grant
    /// entry, with that entry's path and scope.
    #[test]
    fn a_grant_id_agrees_with_its_accepted_entry(entry in entry(), damages in proptest::collection::vec(damage(), 0..=3)) {
        let mut bytes = encoded(&entry);
        for damage in &damages {
            apply(&mut bytes, damage);
        }
        if let Ok(entry) = decode(&bytes) {
            match GrantId::of(&entry) {
                Some(id) => {
                    prop_assert_eq!(entry.kind, Kind::Grant);
                    prop_assert_eq!(entry.outcome, outcome::GRANT_ACTIVE);
                    prop_assert_eq!(&id.path, &entry.path);
                    prop_assert_eq!(id.standing, entry.scope == Scope::Standing);
                }
                None => prop_assert!(
                    entry.kind != Kind::Grant || entry.outcome != outcome::GRANT_ACTIVE
                ),
            }
        }
    }
}

/// A property over inputs the decoder always refuses proves nothing. Over the
/// host job's own seed, the generated inputs must include accepted records,
/// and a refusal for each reason the decoder has.
#[test]
fn the_generator_covers_every_decode_result() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;

    let mut runner = TestRunner::new(ProptestConfig {
        rng_seed: RngSeed::Fixed(SEED),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    let strategy = input();
    let mut accepted = 0;
    let mut refused: Vec<DecodeError> = Vec::new();
    for _ in 0..4096 {
        let bytes = strategy.new_tree(&mut runner).unwrap().current();
        match decode(&bytes) {
            Ok(_) => accepted += 1,
            Err(e) => {
                if !refused.contains(&e) {
                    refused.push(e);
                }
            }
        }
    }
    assert!(
        accepted > 400,
        "only {accepted} of 4096 inputs were accepted"
    );
    for reason in [
        DecodeError::Short,
        DecodeError::Magic,
        DecodeError::Version,
        DecodeError::Kind,
        DecodeError::Outcome,
        DecodeError::Scope,
        DecodeError::Reserved,
        DecodeError::Length,
        DecodeError::Text,
    ] {
        assert!(
            refused.contains(&reason),
            "no generated input was refused for {reason:?}"
        );
    }
}
