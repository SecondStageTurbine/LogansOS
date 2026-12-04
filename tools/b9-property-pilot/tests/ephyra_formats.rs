// SPDX-License-Identifier: MPL-2.0
//! The pilot's properties for `AVM2` and `NAL1`, written a second time with
//! ephyra, to see the library on our own formats beside proptest (whose
//! versions are each crate's `src/properties.rs`). The same four properties
//! per format, the same field-by-field layout generators, a fixed seed and
//! the same number of inputs as the host job, and no regression files.
//!
//! The last test asks ephyra for the pilot's finding 1 (`verify` overflows
//! its record count after a rotation marker at `u64::MAX`).

use action_log_core as nal;
use arthur_view_core as avm;
use ephyra::Status;
use ephyra::prelude::*;

const SEED: u64 = 0x4239_2050_494c_4f54;
const TESTS: u64 = 1024;

fn config() -> Config {
    Config::default().tests(TESTS).seed(SEED).no_regressions()
}

/// A number with its edges drawn often.
fn edgy_u64(g: &mut Source) -> u64 {
    match *g.weighted(&[(1, 0u8), (1, 1), (1, 2), (5, 3)]) {
        0 => 0,
        1 => 1,
        2 => u64::MAX,
        _ => g.int(..),
    }
}

/// A text of at most 255 bytes: empty, exactly full, a path, or any
/// characters.
fn text(g: &mut Source) -> String {
    match *g.weighted(&[(1, 0u8), (1, 1), (2, 2), (3, 3)]) {
        0 => String::new(),
        1 => "x".repeat(255),
        2 => {
            let len = g.int(0usize..=40);
            let tail: String = (0..len)
                .map(|_| char::from(*g.pick(b"abcz09._/ -")))
                .collect();
            format!("/neofs/{tail}")
        }
        _ => {
            let len = g.int(0usize..=80);
            let mut s: String = (0..len)
                .map(|_| char::from_u32(g.int(0u32..=0x10_FFFF)).unwrap_or('?'))
                .collect();
            while s.len() > 255 {
                s.pop();
            }
            s
        }
    }
}

/// Text bytes for a laid-out record: valid, too long, or not UTF-8.
fn raw_text(g: &mut Source) -> Vec<u8> {
    match *g.weighted(&[(12, 0u8), (1, 1), (1, 2)]) {
        0 => text(g).into_bytes(),
        1 => vec![b'a'; g.int(256usize..=300)],
        _ => (0..g.int(0usize..40)).map(|_| g.int(0u8..=255)).collect(),
    }
}

/// A length field for a text of `len` bytes: right, or wrong.
fn raw_len(g: &mut Source, len: usize) -> u16 {
    let len = len as u16;
    match *g.weighted(&[(16, 0u8), (1, 1), (1, 2), (1, 3)]) {
        0 => len,
        1 => len.wrapping_add(1),
        2 => len.wrapping_sub(1),
        _ => g.int(..),
    }
}

/// `usual` most of the time, else any byte.
fn mostly(g: &mut Source, usual: u8) -> u8 {
    if g.bool_with(0.95) { usual } else { g.int(..) }
}

fn avm_entry(g: &mut Source) -> avm::Entry {
    let kind = *g.pick(&[avm::Kind::Action, avm::Kind::Grant, avm::Kind::Undo]);
    let max = if kind == avm::Kind::Action { 3 } else { 1 };
    avm::Entry {
        kind,
        outcome: g.int(0u8..=max),
        turn: edgy_u64(g),
        log_seq: edgy_u64(g),
        time_s: edgy_u64(g),
        action: g.int(..),
        rights: g.int(..),
        scope: *g.pick(&[
            avm::Scope::ThisRequest,
            avm::Scope::ThisTurn,
            avm::Scope::Standing,
            avm::Scope::None,
        ]),
        path: text(g),
        intent: text(g),
    }
}

/// An `AVM2` record laid out field by field, each field valid or just not.
fn avm_raw(g: &mut Source) -> Vec<u8> {
    let (path, intent) = (raw_text(g), raw_text(g));
    let mut b = Vec::new();
    if g.bool_with(0.95) {
        b.extend_from_slice(b"AVM2");
    } else {
        b.extend((0..4).map(|_| g.int(0u8..=255)));
    }
    b.extend_from_slice(&u16::from(mostly(g, 2)).to_le_bytes());
    b.push(*g.weighted(&[(2, 1u8), (2, 2), (2, 3), (1, 0), (1, 4)]));
    b.push(g.int(0u8..=5));
    for _ in 0..3 {
        b.extend_from_slice(&edgy_u64(g).to_le_bytes());
    }
    b.extend_from_slice(&g.int::<u16>(..).to_le_bytes());
    b.extend_from_slice(&g.int::<u16>(..).to_le_bytes());
    b.push(*g.weighted(&[(3, 0u8), (3, 1), (3, 2), (3, 0xFF), (1, 3), (1, 0xFE)]));
    b.push(mostly(g, 0));
    b.extend_from_slice(&raw_len(g, path.len()).to_le_bytes());
    b.extend_from_slice(&raw_len(g, intent.len()).to_le_bytes());
    b.extend_from_slice(&u16::from(mostly(g, 0)).to_le_bytes());
    b.extend_from_slice(&path);
    b.extend_from_slice(&intent);
    b
}

#[test]
fn avm2_round_trips() {
    check(&config(), avm_entry, |entry: avm::Entry| {
        let mut bytes = Vec::new();
        entry.encode(&mut bytes).is_ok() && avm::decode(&bytes) == Ok(entry)
    })
    .assert_passed();
}

#[test]
fn avm2_decode_refuses_or_accepts_canonical_in_bounds() {
    let accepted = std::cell::Cell::new(0u64);
    check(&config(), avm_raw, |bytes: Vec<u8>| {
        let Ok(entry) = avm::decode(&bytes) else {
            return true;
        };
        accepted.set(accepted.get() + 1);
        let max = match bytes[6] {
            1 => 3,
            2 | 3 => 1,
            _ => return false,
        };
        let mut again = Vec::new();
        entry.outcome <= max
            && matches!(bytes[36], 0 | 1 | 2 | 0xFF)
            && entry.path.len() <= 255
            && entry.intent.len() <= 255
            && bytes.len() == 44 + entry.path.len() + entry.intent.len()
            && entry.encode(&mut again).is_ok()
            && again == bytes
    })
    .assert_passed();
    assert!(accepted.get() >= 50, "only {} accepted", accepted.get());
}

/// A `NAL1` record's fields, owning its texts.
#[derive(Clone, Debug)]
struct Owned {
    kind: u8,
    action: u8,
    seq: u64,
    time_s: u64,
    detail: u32,
    path: String,
    intent: String,
    prev: [u8; 16],
    flags: u8,
}

impl Owned {
    fn bytes(&self) -> Vec<u8> {
        nal::encode(&nal::Record {
            kind: nal::Kind::from_u8(self.kind).expect("a valid kind"),
            action: self.action,
            seq: self.seq,
            time_s: self.time_s,
            detail: self.detail,
            path: &self.path,
            intent: &self.intent,
            prev: self.prev,
            flags: self.flags,
        })
        .expect("a valid record encodes")
    }
}

fn nal_record(g: &mut Source) -> Owned {
    let mut prev = [0u8; 16];
    for b in &mut prev {
        *b = g.int(..);
    }
    Owned {
        kind: g.int(1u8..=10),
        action: g.int(..),
        seq: edgy_u64(g),
        time_s: edgy_u64(g),
        detail: match *g.weighted(&[(2, 0u8), (1, 1), (1, 2), (3, 3)]) {
            0 => g.int(0u32..8),
            1 => nal::REFUSED_ROTATED,
            2 => nal::REFUSED_CHAIN_BROKEN,
            _ => g.int(..),
        },
        path: text(g),
        intent: text(g),
        prev,
        flags: g.int(0u8..=1),
    }
}

/// A `NAL1` record laid out field by field, each field valid or just not,
/// sometimes with bytes after it.
fn nal_raw(g: &mut Source) -> Vec<u8> {
    let (path, intent) = (raw_text(g), raw_text(g));
    let mut b = Vec::new();
    if g.bool_with(0.95) {
        b.extend_from_slice(b"NAL1");
    } else {
        b.extend((0..4).map(|_| g.int(0u8..=255)));
    }
    b.extend_from_slice(&u16::from(mostly(g, 1)).to_le_bytes());
    let valid_kind = g.int(1u8..=10);
    b.push(*g.weighted(&[(6, valid_kind), (1, 0), (1, 11)]));
    b.push(g.int(..));
    b.extend_from_slice(&edgy_u64(g).to_le_bytes());
    b.extend_from_slice(&edgy_u64(g).to_le_bytes());
    b.extend_from_slice(&g.int::<u32>(..).to_le_bytes());
    b.extend_from_slice(&raw_len(g, path.len()).to_le_bytes());
    b.extend_from_slice(&raw_len(g, intent.len()).to_le_bytes());
    b.extend((0..16).map(|_| g.int(0u8..=255)));
    b.push(*g.weighted(&[(6, 0u8), (6, 1), (1, 2), (1, 3)]));
    b.extend((0..15).map(|_| mostly(g, 0)));
    b.extend_from_slice(&path);
    b.extend_from_slice(&intent);
    if g.bool_with(0.3) {
        b.extend((0..g.int(0usize..300)).map(|_| g.int(0x20u8..0x7f)));
    }
    b
}

#[test]
fn nal1_round_trips() {
    check(&config(), nal_record, |record: Owned| {
        let bytes = record.bytes();
        matches!(nal::decode(&bytes), Some((back, len))
            if len == bytes.len() && nal::encode(&back).as_deref() == Some(&bytes[..]))
    })
    .assert_passed();
}

#[test]
fn nal1_decode_refuses_or_accepts_canonical_in_bounds() {
    let accepted = std::cell::Cell::new(0u64);
    check(&config(), nal_raw, |bytes: Vec<u8>| {
        let Some((record, len)) = nal::decode(&bytes) else {
            return true;
        };
        accepted.set(accepted.get() + 1);
        len <= bytes.len()
            && len == 64 + record.path.len() + record.intent.len()
            && record.path.len() <= 255
            && record.intent.len() <= 255
            && (1..=10).contains(&bytes[6])
            && record.flags <= 1
            && bytes[49..64].iter().all(|&b| b == 0)
            && nal::encode(&record).as_deref() == Some(&bytes[..len])
    })
    .assert_passed();
    assert!(accepted.get() >= 50, "only {} accepted", accepted.get());
}

/// Finding 1, asked of ephyra: a rotation marker at any sequence, then
/// records chained from it; `verify` must return. With the marker's sequence
/// drawn from `edgy_u64` (as in the proptest version) ephyra finds the
/// overflow too, and reports the panic's message and place. The test asserts
/// that it is found, so it turns red, and is to be rewritten, when the fix
/// lands.
#[test]
fn nal1_verify_overflow_is_found() {
    let generator = |g: &mut Source| {
        let mut marker = nal_record(g);
        marker.kind = 6;
        marker.detail = nal::REFUSED_ROTATED;
        let bodies: Vec<Owned> = (0..g.int(0usize..4)).map(|_| nal_record(g)).collect();
        (marker, bodies)
    };
    let report = check(
        &config(),
        generator,
        |(marker, bodies): (Owned, Vec<Owned>)| {
            let mut log = marker.bytes();
            let mut prev = marker.prev;
            for (i, mut body) in bodies.into_iter().enumerate() {
                body.seq = marker.seq.wrapping_add(i as u64);
                body.prev = prev;
                if body.kind == 6 && body.detail == nal::REFUSED_ROTATED {
                    body.detail = nal::REFUSED_PATH;
                }
                let bytes = body.bytes();
                prev = nal::link(&bytes);
                log.extend_from_slice(&bytes);
            }
            nal::verify(&log).len <= log.len()
        },
    );
    println!("{report}");
    assert_eq!(report.status, Status::Failed);
    let failure = report.failure.expect("a failed run has a failure");
    assert!(
        failure
            .message
            .as_deref()
            .is_some_and(|m| m.contains("overflow")),
        "{:?}",
        failure.message
    );
}
