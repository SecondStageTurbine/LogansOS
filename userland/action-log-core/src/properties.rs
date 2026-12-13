// SPDX-License-Identifier: MPL-2.0
//! Property tests for `NAL1` (backlog B-9, the pilot). The byte oracle in
//! `tests.rs` pins two hand-laid records; these check the same things over
//! generated inputs:
//!
//! 1. `decode(encode(x)) == x` for every valid `x`;
//! 2. `decode` and `verify` never panic, on any bytes;
//! 3. every accepted record re-encodes to the same bytes (one encoding per
//!    value);
//! 4. every field's bounds hold on whatever `decode` accepts;
//! 5. the chain: `verify` accepts every well-formed log whole, a change to
//!    any record but the last shows at that record or the next, and a wrong
//!    sequence number stops the walk at its record.
//!
//! The bounds in (4) are restated here from the record layout in `lib.rs`'s
//! header, not read from the decoder, so a decoder that loosens one fails.
//!
//! Deterministic by default: a fixed seed and 1024 cases per property. A
//! longer or different run is opt-in, through two variables read here under
//! proptest's own names:
//!
//! ```text
//! PROPTEST_CASES=200000 cargo test -p action-log-core properties
//! PROPTEST_RNG_SEED=7 cargo test -p action-log-core properties
//! ```
//!
//! A failure prints the shrunk input; the same seed and case count replay it.

use alloc::string::String;
use alloc::vec::Vec;

use proptest::prelude::*;
use proptest::test_runner::RngSeed;

use super::*;

/// Cases per property in the host job.
const CASES: u32 = 1024;
/// The host job's seed ("B9 PILOT" in ASCII).
const SEED: u64 = 0x4239_2050_494c_4f54;

fn config() -> ProptestConfig {
    // proptest is built without `std` (see Cargo.toml), so it reads no
    // environment and writes no regression files; these two variables are
    // read here, under proptest's own names.
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    ProptestConfig {
        cases: number("PROPTEST_CASES").map_or(CASES, |n| n as u32),
        rng_seed: RngSeed::Fixed(number("PROPTEST_RNG_SEED").unwrap_or(SEED)),
        ..ProptestConfig::default()
    }
}

/// A string of `len` characters drawn from `chars`. (Without `std`,
/// proptest has no regex strategies.)
fn string_of(
    chars: impl Strategy<Value = char>,
    len: core::ops::RangeInclusive<usize>,
) -> impl Strategy<Value = String> {
    proptest::collection::vec(chars, len).prop_map(|chars| chars.into_iter().collect())
}

fn printable() -> impl Strategy<Value = char> {
    (0x20u8..0x7f).prop_map(char::from)
}

fn lower() -> impl Strategy<Value = char> {
    (b'a'..=b'z').prop_map(char::from)
}

/// `run`'s result, or a failed case if it panics. proptest without `std`
/// doesn't catch a panic itself, so it couldn't shrink the input.
fn returns<T>(run: impl FnOnce() -> T + std::panic::UnwindSafe) -> Result<T, TestCaseError> {
    std::panic::catch_unwind(run).map_err(|_| TestCaseError::fail("the call panicked"))
}

/// A record that owns its texts (a `Record` borrows them).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Owned {
    kind: Kind,
    action: u8,
    seq: u64,
    time_s: u64,
    detail: u32,
    path: String,
    intent: String,
    prev: [u8; PREV_LEN],
    flags: u8,
}

impl Owned {
    fn record(&self) -> Record<'_> {
        Record {
            kind: self.kind,
            action: self.action,
            seq: self.seq,
            time_s: self.time_s,
            detail: self.detail,
            path: &self.path,
            intent: &self.intent,
            prev: self.prev,
            flags: self.flags,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        encode(&self.record()).expect("a valid record encodes")
    }
}

fn kind() -> impl Strategy<Value = Kind> {
    (1u8..=10).prop_map(|v| Kind::from_u8(v).expect("kinds 1 to 10"))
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

/// A detail: the values the format gives a meaning, and any other.
fn detail() -> impl Strategy<Value = u32> {
    prop_oneof![
        2 => 0u32..8,
        1 => Just(REFUSED_ROTATED),
        1 => Just(REFUSED_CHAIN_BROKEN),
        1 => Just(REFUSED_TRUNCATED),
        3 => any::<u32>(),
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

/// A path under `/neofs/`, as the WM writes them.
fn path_like() -> impl Strategy<Value = String> {
    let chars = proptest::sample::select(b"abcxyz0189._/ -".to_vec()).prop_map(char::from);
    string_of(chars, 0..=40).prop_map(|tail| alloc::format!("/neofs/{tail}"))
}

/// A text of 0 to `TEXT_MAX` bytes: any characters, with the empty and the
/// exactly-full texts drawn often.
fn text() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(String::new()),
        1 => string_of(printable(), 255..=255),
        2 => path_like(),
        2 => string_of(any::<char>(), 0..=80).prop_map(|s| cut(s, TEXT_MAX)),
        1 => string_of(any::<char>(), 0..=255).prop_map(|s| cut(s, TEXT_MAX)),
    ]
}

/// Every valid record.
fn record() -> impl Strategy<Value = Owned> {
    (
        kind(),
        any::<u8>(),
        (edgy_u64(), edgy_u64()),
        detail(),
        (text(), text()),
        any::<[u8; PREV_LEN]>(),
        0u8..=1,
    )
        .prop_map(
            |(kind, action, (seq, time_s), detail, (path, intent), prev, flags)| Owned {
                kind,
                action,
                seq,
                time_s,
                detail,
                path,
                intent,
                prev,
                flags,
            },
        )
}

/// A well-formed log: an optional rotation marker, then `bodies` chained from
/// where it starts (sequence `start`, each `prev` the link of the record
/// before). Returns the bytes and each chained record's (offset, length).
fn chain(marker: Option<&Owned>, start: u64, bodies: &[Owned]) -> (Vec<u8>, Vec<(usize, usize)>) {
    let mut log = Vec::new();
    let mut spans = Vec::new();
    let mut prev = [0u8; PREV_LEN];
    if let Some(marker) = marker {
        prev = marker.prev;
        log.extend_from_slice(&marker.bytes());
    }
    for (i, body) in bodies.iter().enumerate() {
        let mut body = body.clone();
        body.seq = start.wrapping_add(i as u64);
        body.prev = prev;
        let bytes = body.bytes();
        prev = link(&bytes);
        spans.push((log.len(), bytes.len()));
        log.extend_from_slice(&bytes);
    }
    (log, spans)
}

/// A record that isn't a rotation marker (one of those may only open a log).
fn body() -> impl Strategy<Value = Owned> {
    record().prop_map(|mut r| {
        if is_rotation(&r.record()) {
            r.detail = REFUSED_PATH;
        }
        r
    })
}

/// A rotation marker carrying `seq` and any `prev`.
fn marker(seq: impl Strategy<Value = u64>) -> impl Strategy<Value = Owned> {
    (record(), seq).prop_map(|(mut r, seq)| {
        r.kind = Kind::Refused;
        r.detail = REFUSED_ROTATED;
        r.seq = seq;
        r
    })
}

/// One change to a log's bytes.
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

/// Text bytes for a hand-laid record: a valid text, one byte too long or
/// more, or bytes that aren't UTF-8.
fn raw_text() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        12 => text().prop_map(String::into_bytes),
        1 => string_of(lower(), 256..=300).prop_map(String::into_bytes),
        1 => proptest::collection::vec(any::<u8>(), 0..40),
    ]
}

/// A length field for a text of `len` bytes: right, or wrong.
fn raw_len(len: usize) -> impl Strategy<Value = u16> {
    let len = len as u16;
    prop_oneof![
        16 => Just(len),
        1 => Just(len.wrapping_add(1)),
        1 => Just(len.wrapping_sub(1)),
        1 => any::<u16>(),
    ]
}

/// A record laid out field by field from the layout in `lib.rs`'s header,
/// without the crate's encoder, each field drawn from its valid values and,
/// now and then, from just outside them; sometimes with bytes after it, as
/// in a log. A flipped bit rarely lands on a second field; this reaches a
/// bound that needs two fields wrong together (a text one byte too long with
/// its length to match).
fn raw() -> impl Strategy<Value = Vec<u8>> {
    let header = (
        prop_oneof![19 => Just(*b"NAL1"), 1 => any::<[u8; 4]>()],
        prop_oneof![19 => Just(1u16), 1 => 0u16..4],
        prop_oneof![6 => 1u8..=10, 1 => 0u8..=12, 1 => any::<u8>()],
        (any::<u8>(), edgy_u64(), edgy_u64(), detail()),
        any::<[u8; PREV_LEN]>(),
        prop_oneof![12 => 0u8..=1, 2 => 0u8..=4, 1 => any::<u8>()],
        prop_oneof![19 => Just([0u8; 15]), 1 => any::<[u8; 15]>()],
    );
    (header, raw_text(), raw_text())
        .prop_flat_map(|(header, path, intent)| {
            let lens = (raw_len(path.len()), raw_len(intent.len()));
            let after = prop_oneof![
                6 => Just(Vec::new()),
                2 => string_of(printable(), 0..=300).prop_map(String::into_bytes),
                1 => proptest::collection::vec(any::<u8>(), 1..40),
            ];
            (Just(header), Just(path), Just(intent), lens, after)
        })
        .prop_map(|(header, path, intent, (path_len, intent_len), after)| {
            let (magic, version, kind, numbers, prev, flags, reserved) = header;
            let (action, seq, time_s, detail) = numbers;
            let mut b = Vec::new();
            b.extend_from_slice(&magic);
            b.extend_from_slice(&version.to_le_bytes());
            b.push(kind);
            b.push(action);
            b.extend_from_slice(&seq.to_le_bytes());
            b.extend_from_slice(&time_s.to_le_bytes());
            b.extend_from_slice(&detail.to_le_bytes());
            b.extend_from_slice(&path_len.to_le_bytes());
            b.extend_from_slice(&intent_len.to_le_bytes());
            b.extend_from_slice(&prev);
            b.push(flags);
            b.extend_from_slice(&reserved);
            assert_eq!(b.len(), 64);
            b.extend_from_slice(&path);
            b.extend_from_slice(&intent);
            b.extend_from_slice(&after);
            b
        })
}

/// Bytes for the decoder: a valid record with up to three changes (most of
/// what a decoder must refuse is one field away from valid), a record laid
/// out field by field, or any bytes at all.
fn input() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        4 => raw(),
        4 => (record(), proptest::collection::vec(damage(), 0..=3)).prop_map(|(record, damages)| {
            let mut bytes = record.bytes();
            for damage in &damages {
                apply(&mut bytes, damage);
            }
            bytes
        }),
        1 => proptest::collection::vec(any::<u8>(), 0..700),
    ]
}

/// Properties 3 and 4 on one accepted input.
fn check_accepted(bytes: &[u8], record: &Record<'_>, len: usize) -> Result<(), TestCaseError> {
    // 4. Bounds, from the record layout.
    prop_assert!(len <= bytes.len(), "a record longer than its input");
    prop_assert_eq!(len, 64 + record.path.len() + record.intent.len());
    prop_assert!(
        record.path.len() <= 255,
        "path of {} bytes",
        record.path.len()
    );
    prop_assert!(
        record.intent.len() <= 255,
        "intent of {} bytes",
        record.intent.len()
    );
    prop_assert_eq!(&bytes[..4], b"NAL1");
    prop_assert_eq!(&bytes[4..6], &[1, 0]);
    prop_assert!(
        (1..=10).contains(&bytes[6]),
        "accepted kind byte {}",
        bytes[6]
    );
    prop_assert!(record.flags <= 1, "accepted flags {:#x}", record.flags);
    prop_assert!(
        bytes[49..64].iter().all(|&b| b == 0),
        "accepted non-zero reserved bytes"
    );
    // 3. One encoding per value.
    let again = encode(record);
    prop_assert_eq!(
        again.as_deref(),
        Some(&bytes[..len]),
        "an accepted record isn't canonical"
    );
    Ok(())
}

proptest! {
    #![proptest_config(config())]

    /// 1. Round trip, alone and with bytes after it (a record in a log).
    #[test]
    fn every_valid_record_round_trips(
        record in record(),
        after in proptest::collection::vec(any::<u8>(), 0..40),
    ) {
        let mut bytes = record.bytes();
        let len = bytes.len();
        prop_assert_eq!(decode(&bytes), Some((record.record(), len)));
        bytes.extend_from_slice(&after);
        prop_assert_eq!(decode(&bytes), Some((record.record(), len)));
        check_accepted(&bytes, &record.record(), len)?;
    }

    /// 2, 3 and 4. `decode` returns on any bytes (a panic fails the test),
    /// and what it accepts is canonical and in bounds.
    #[test]
    fn decode_refuses_or_accepts_canonical_in_bounds(bytes in input()) {
        if let Some((record, len)) = returns(|| decode(&bytes))? {
            check_accepted(&bytes, &record, len)?;
        }
    }

    /// The encoder refuses exactly what the format can't hold.
    #[test]
    fn encode_refuses_only_what_the_format_cannot_hold(
        mut record in record(),
        flags in any::<u8>(),
        long_path in proptest::option::of(string_of(lower(), 256..=300)),
        long_intent in proptest::option::of(string_of(lower(), 256..=300)),
    ) {
        record.flags = flags;
        if let Some(path) = long_path {
            record.path = path;
        }
        if let Some(intent) = long_intent {
            record.intent = intent;
        }
        let fits = record.flags <= 1 && record.path.len() <= 255 && record.intent.len() <= 255;
        let bytes = encode(&record.record());
        prop_assert_eq!(bytes.is_some(), fits);
        if let Some(bytes) = bytes {
            prop_assert_eq!(decode(&bytes), Some((record.record(), bytes.len())));
        }
    }

    /// 2 for `verify`: it returns on any bytes, and its head stays inside
    /// the log and on a record boundary it reached by decoding.
    #[test]
    fn verify_returns_a_head_inside_any_log(
        records in proptest::collection::vec(record(), 0..5),
        damages in proptest::collection::vec(damage(), 0..=3),
    ) {
        let mut log = Vec::new();
        for record in &records {
            log.extend_from_slice(&record.bytes());
        }
        for damage in &damages {
            apply(&mut log, damage);
        }
        let head = returns(|| verify(&log))?;
        prop_assert!(head.len <= log.len());
        prop_assert_eq!(head.broken_at.is_none(), head.len == log.len());
        if let Some(at) = head.broken_at {
            prop_assert_eq!(at, head.records);
        }
    }

    /// 5a. `verify` accepts every well-formed log whole: records chained from
    /// sequence 0, or from wherever a rotation marker says.
    #[test]
    fn verify_accepts_every_well_formed_log(
        mut marker in proptest::option::of(marker(edgy_u64())),
        bodies in proptest::collection::vec(body(), 0..6),
    ) {
        // A log can't hold more records than sequence numbers are left, so a
        // marker too near the end is moved to where the last record is the
        // last number. What `verify` does past that point is finding 1, below.
        if let Some(marker) = &mut marker {
            marker.seq = marker.seq.min(u64::MAX - bodies.len() as u64);
        }
        let start = marker.as_ref().map_or(0, |m| m.seq);
        let (log, spans) = chain(marker.as_ref(), start, &bodies);
        let head = returns(|| verify(&log))?;
        prop_assert_eq!(head.broken_at, None);
        prop_assert_eq!(head.len, log.len());
        prop_assert_eq!(head.records, start + bodies.len() as u64);
        let want = match (spans.last(), &marker) {
            (Some(&(at, len)), _) => link(&log[at..at + len]),
            (None, Some(marker)) => marker.prev,
            (None, None) => [0u8; PREV_LEN],
        };
        prop_assert_eq!(head.link, want);
    }

    /// 5c. A sequence number is checked on its own: a log whose links are all
    /// right, but where one record carries the wrong sequence, stops at that
    /// record. (A changed bit can't show this: it also changes the link.)
    #[test]
    fn a_wrong_sequence_number_stops_the_walk_there(
        bodies in proptest::collection::vec(body(), 1..6),
        which in any::<proptest::sample::Index>(),
        wrong in edgy_u64(),
    ) {
        let i = which.index(bodies.len());
        // Built, not filtered: a discarded case is a case not run.
        let wrong = if wrong == i as u64 { wrong + 1 } else { wrong };
        let mut log = Vec::new();
        let mut start_of_wrong = 0;
        let mut prev = [0u8; PREV_LEN];
        for (n, body) in bodies.iter().enumerate() {
            let mut body = body.clone();
            body.seq = if n == i { wrong } else { n as u64 };
            body.prev = prev;
            let bytes = body.bytes();
            prev = link(&bytes);
            if n == i {
                start_of_wrong = log.len();
            }
            log.extend_from_slice(&bytes);
        }
        let head = returns(|| verify(&log))?;
        prop_assert_eq!(head.broken_at, Some(i as u64));
        prop_assert_eq!(head.len, start_of_wrong);
    }

    /// 5b. The chain's purpose: change any record but the last, and `verify`
    /// stops at that record or the one after it. (A change to the last record
    /// that keeps it well formed can't show: nothing links to it yet.)
    #[test]
    fn a_changed_record_breaks_the_chain_there_or_next(
        bodies in proptest::collection::vec(body(), 2..6),
        which in any::<proptest::sample::Index>(),
        at in any::<proptest::sample::Index>(),
        bit in 0u8..8,
    ) {
        let (mut log, spans) = chain(None, 0, &bodies);
        let i = which.index(spans.len() - 1);
        let (start, len) = spans[i];
        log[start + at.index(len)] ^= 1 << bit;
        let head = verify(&log);
        let i = i as u64;
        prop_assert!(
            head.broken_at == Some(i) || head.broken_at == Some(i + 1),
            "record {i} changed; verify says {:?}",
            head.broken_at
        );
        // Where the head's length lands isn't fixed: a changed length field
        // moves the record's end, and a first record changed into a rotation
        // marker is read as one (the walk then stops at the next record,
        // still reporting record 0).
        prop_assert!(head.len < log.len());
    }
}

/// A property over inputs the decoder always refuses proves nothing. Over the
/// host job's own seed, the generated inputs must include many accepted
/// records and many refused ones.
#[test]
fn the_generator_covers_accept_and_refuse() {
    use proptest::strategy::ValueTree;
    use proptest::test_runner::TestRunner;

    let mut runner = TestRunner::new(ProptestConfig {
        rng_seed: RngSeed::Fixed(SEED),
        ..ProptestConfig::default()
    });
    let strategy = input();
    let (mut accepted, mut refused) = (0, 0);
    for _ in 0..4096 {
        let bytes = strategy.new_tree(&mut runner).unwrap().current();
        match decode(&bytes) {
            Some(_) => accepted += 1,
            None => refused += 1,
        }
    }
    assert!(
        accepted > 400,
        "only {accepted} of 4096 inputs were accepted"
    );
    assert!(refused > 400, "only {refused} of 4096 inputs were refused");
}

/// **Finding 1 of the pilot, on `main`.** `verify` counts records with
/// `head.records += 1`. A rotation marker sets that count to its own `seq`,
/// so a marker at `u64::MAX` followed by one record that chains from it
/// overflows the count: a panic where overflow checks are on (a dev build,
/// and this test), a wrap to sequence 0 where they are off. The log is a
/// file, so `verify` must return on any bytes.
///
/// `verify_accepts_every_well_formed_log` found it as soon as its marker's
/// sequence drew `u64::MAX` (it now steps round that case). This is the
/// smallest input, kept ignored until the fix lands in its own PR; the fix
/// removes the `ignore` and decides what the head says.
#[test]
#[ignore = "B-9 finding 1: verify overflows its record count after a rotation marker at u64::MAX"]
fn verify_returns_on_a_log_whose_sequence_numbers_run_out() {
    let marker = Owned {
        kind: Kind::Refused,
        action: 0,
        seq: u64::MAX,
        time_s: 0,
        detail: REFUSED_ROTATED,
        path: String::new(),
        intent: String::new(),
        prev: [0u8; PREV_LEN],
        flags: 0,
    };
    let body = Owned {
        kind: Kind::Asked,
        detail: 0,
        ..marker.clone()
    };
    let (log, _) = chain(Some(&marker), u64::MAX, &[body]);
    assert_eq!(log.len(), 128);
    let head = verify(&log);
    assert!(head.len <= log.len());
}
