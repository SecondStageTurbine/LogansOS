// SPDX-License-Identifier: MPL-2.0
//! The `NAL1` byte oracle (L2.1). The two records below are hand-laid,
//! independent of [`encode`]: each field written from THINK-2026-10-30-l2
//! §2's table by a separate script (Python `struct`, field by field), and the
//! links (`prev`) are BLAKE3 from the Python `blake3` package over those
//! bytes, not this crate's [`link`].

use super::*;

/// Record 0: asked, read, seq 0, 1761830400 s, detail 0, the path, the intent.
const R0: [u8; 101] = [
    0x4e, 0x41, 0x4c, 0x31, 0x01, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x66, 0x03, 0x69, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x15, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x6e, 0x6f, 0x74, 0x65, 0x73, 0x2e, 0x74, 0x78, 0x74,
    0x72, 0x65, 0x61, 0x64, 0x20, 0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x6e, 0x6f, 0x74, 0x65,
    0x73, 0x2e, 0x74, 0x78, 0x74,
];
/// BLAKE3(R0)[..16].
const L0: [u8; 16] = [
    0x8f, 0x70, 0xab, 0xda, 0x49, 0xcb, 0xed, 0xa3, 0xb3, 0x41, 0xaf, 0x50, 0x46, 0xd4, 0xad, 0xa6,
];
/// Record 1: done, read, seq 1, 1761830405 s, detail 13 (EACCES), the path,
/// no intent, prev = L0.
const R1: [u8; 80] = [
    0x4e, 0x41, 0x4c, 0x31, 0x01, 0x00, 0x07, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x05, 0x66, 0x03, 0x69, 0x00, 0x00, 0x00, 0x00, 0x0d, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00,
    0x8f, 0x70, 0xab, 0xda, 0x49, 0xcb, 0xed, 0xa3, 0xb3, 0x41, 0xaf, 0x50, 0x46, 0xd4, 0xad, 0xa6,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x6e, 0x6f, 0x74, 0x65, 0x73, 0x2e, 0x74, 0x78, 0x74,
];
/// BLAKE3(R1)[..16].
const L1: [u8; 16] = [
    0x6d, 0xb5, 0x1f, 0xe5, 0xd2, 0x96, 0x86, 0xe0, 0x58, 0xdd, 0x78, 0x79, 0x77, 0xe0, 0x12, 0xca,
];

fn r0() -> Record<'static> {
    Record {
        kind: Kind::Asked,
        action: 1,
        seq: 0,
        time_s: 1_761_830_400,
        detail: 0,
        path: "/neofs/notes.txt",
        intent: "read /neofs/notes.txt",
        prev: [0; 16],
        flags: 0,
    }
}

fn r1() -> Record<'static> {
    Record {
        kind: Kind::Done,
        action: 1,
        seq: 1,
        time_s: 1_761_830_405,
        detail: 13,
        path: "/neofs/notes.txt",
        intent: "",
        prev: L0,
        flags: 0,
    }
}

/// Record 2 (THINK-2026-11-02 §2.7): done, read, seq 2, 1793618940 s
/// (2026-11-02T11:29:00Z), detail 0, the path, no intent, prev = L1, flags
/// = TIME_UTC (byte 48 = 0x01). Laid out by the same separate script.
const R2: [u8; 80] = [
    0x4e, 0x41, 0x4c, 0x31, 0x01, 0x00, 0x07, 0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xfc, 0x73, 0xe8, 0x6a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00,
    0x6d, 0xb5, 0x1f, 0xe5, 0xd2, 0x96, 0x86, 0xe0, 0x58, 0xdd, 0x78, 0x79, 0x77, 0xe0, 0x12, 0xca,
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x6e, 0x6f, 0x74, 0x65, 0x73, 0x2e, 0x74, 0x78, 0x74,
];
/// BLAKE3(R2)[..16].
const L2: [u8; 16] = [
    0x6b, 0x72, 0x3e, 0x0e, 0x33, 0xe2, 0x4d, 0xbf, 0x53, 0x2a, 0x84, 0x71, 0x55, 0x33, 0xbb, 0x5c,
];

fn r2() -> Record<'static> {
    Record {
        kind: Kind::Done,
        action: 1,
        seq: 2,
        time_s: 1_793_618_940,
        detail: 0,
        path: "/neofs/notes.txt",
        intent: "",
        prev: L1,
        flags: TIME_UTC,
    }
}

/// The time-basis flag: written at byte 48, read back, chained like any
/// field. Records 0 and 1 (flags 0) are the bytes they always were.
#[test]
fn the_utc_flag_is_byte_48() {
    assert_eq!(encode(&r2()).unwrap(), R2);
    assert_eq!(decode(&R2), Some((r2(), R2.len())));
    assert_eq!(link(&R2), L2);
    let mut three = log();
    three.extend_from_slice(&R2);
    let head = verify(&three);
    assert_eq!((head.records, head.link, head.broken_at), (3, L2, None));
}

/// A flag this version doesn't define, or a non-zero byte after the flags,
/// is not a record; `encode` refuses to write an undefined flag.
#[test]
fn undefined_flags_and_reserved_bytes_are_refused() {
    for bit in 1..8 {
        let mut bad = R2;
        bad[48] |= 1 << bit;
        assert_eq!(decode(&bad), None, "flag bit {bit}");
        assert_eq!(
            encode(&Record {
                flags: TIME_UTC | 1 << bit,
                ..r2()
            }),
            None
        );
    }
    for at in 49..64 {
        let mut bad = R2;
        bad[at] = 1;
        assert_eq!(decode(&bad), None, "reserved byte {at}");
    }
}

fn log() -> Vec<u8> {
    let mut log = R0.to_vec();
    log.extend_from_slice(&R1);
    log
}

#[test]
fn encode_is_the_oracle() {
    assert_eq!(encode(&r0()).unwrap(), R0);
    assert_eq!(encode(&r1()).unwrap(), R1);
}

#[test]
fn decode_reads_the_oracle() {
    assert_eq!(decode(&R0), Some((r0(), R0.len())));
    assert_eq!(decode(&R1), Some((r1(), R1.len())));
}

#[test]
fn link_is_the_oracle() {
    assert_eq!(link(&R0), L0);
    assert_eq!(link(&R1), L1);
}

#[test]
fn verify_walks_the_chain() {
    let head = verify(&log());
    assert_eq!(
        head,
        Head {
            records: 2,
            len: R0.len() + R1.len(),
            link: L1,
            broken_at: None,
        }
    );
    assert_eq!(
        verify(&[]),
        Head {
            records: 0,
            len: 0,
            link: [0; 16],
            broken_at: None
        }
    );
}

/// Any one byte changed in record 0 breaks the chain at record 0 or 1: a
/// field check refuses record 0 itself, or its link no longer matches
/// record 1's `prev`. Nothing in it changes silently.
#[test]
fn any_flipped_byte_is_caught() {
    for at in 0..R0.len() {
        for bit in 0..8 {
            let mut bad = log();
            bad[at] ^= 1 << bit;
            let head = verify(&bad);
            assert!(head.broken_at.is_some(), "byte {at} bit {bit}");
            assert!(head.records < 2, "byte {at} bit {bit}");
        }
    }
}

#[test]
fn a_removed_or_reordered_record_is_caught() {
    // Record 1 alone: its sequence is 1 and its prev isn't zero.
    assert_eq!(verify(&R1).broken_at, Some(0));
    // Swapped.
    let mut swapped = R1.to_vec();
    swapped.extend_from_slice(&R0);
    assert_eq!(verify(&swapped).broken_at, Some(0));
    // A truncated tail: the good record stands, the stub is reported.
    let mut cut = log();
    cut.truncate(R0.len() + 10);
    let head = verify(&cut);
    assert_eq!((head.records, head.link, head.broken_at), (1, L0, Some(1)));
}

#[test]
fn texts_over_255_are_refused() {
    let long = "x".repeat(256);
    let mut r = r0();
    r.intent = &long;
    assert_eq!(encode(&r), None);
}

/// A rotated log: its first record is a rotation marker, outside the
/// chain, naming the sequence and link the first kept record carries; that
/// record's bytes (and so every later link) are unchanged. A rotation
/// marker anywhere but first is an ordinary record and must chain.
#[test]
fn a_rotated_log_verifies_from_its_marker() {
    let marker = Record {
        kind: Kind::Refused,
        action: 0,
        seq: 1,
        time_s: 0,
        detail: REFUSED_ROTATED,
        path: "",
        intent: "",
        prev: L0,
        flags: 0,
    };
    let m = encode(&marker).unwrap();
    // Record 0 dropped; record 1 kept as it was.
    let mut log = m.clone();
    log.extend_from_slice(&R1);
    let head = verify(&log);
    assert_eq!((head.records, head.link, head.broken_at), (2, L1, None));
    // A marker that names the wrong link: the first kept record breaks.
    let wrong = encode(&Record { prev: L1, ..marker }).unwrap();
    let mut bad = wrong.clone();
    bad.extend_from_slice(&R1);
    assert_eq!(verify(&bad).broken_at, Some(1));
    // Not first: it has to chain like any record (the right one does; one
    // naming another link doesn't).
    let mut late = R0.to_vec();
    late.extend_from_slice(&m);
    assert_eq!(verify(&late).broken_at, None);
    let mut late = R0.to_vec();
    late.extend_from_slice(&wrong);
    assert_eq!(verify(&late).broken_at, Some(1));
    // Any other first record must still start at 0 with a zero link.
    assert_eq!(verify(&R1).broken_at, Some(0));
}

/// Record 3 (F11 S3, setup-menu THINK §4.4): setup (kind 10), action 0,
/// seq 3, 1793512735 s (2026-11-01T05:58:55Z: the wizard's Welcome choice,
/// just before the New York confirm), detail 0, path `welcome`, intent
/// `begin`, prev = L2, flags = TIME_UTC. Laid out by the same separate
/// script (Python `struct`, BLAKE3 from the `blake3` package).
const R3: [u8; 76] = [
    0x4e, 0x41, 0x4c, 0x31, 0x01, 0x00, 0x0a, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x1f, 0xd5, 0xe6, 0x6a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, 0x00, 0x05, 0x00,
    0x6b, 0x72, 0x3e, 0x0e, 0x33, 0xe2, 0x4d, 0xbf, 0x53, 0x2a, 0x84, 0x71, 0x55, 0x33, 0xbb, 0x5c,
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x77, 0x65, 0x6c, 0x63, 0x6f, 0x6d, 0x65, 0x62, 0x65, 0x67, 0x69, 0x6e,
];
/// BLAKE3(R3)[..16].
const L3: [u8; 16] = [
    0xba, 0x5d, 0x27, 0x02, 0xa7, 0xc7, 0xbb, 0xc3, 0x57, 0xbd, 0x72, 0xb6, 0x9d, 0x99, 0xaa, 0x00,
];

fn r3() -> Record<'static> {
    Record {
        kind: Kind::Setup,
        action: 0,
        seq: 3,
        time_s: 1_793_512_735,
        detail: 0,
        path: "welcome",
        intent: "begin",
        prev: L2,
        flags: TIME_UTC,
    }
}

/// The setup kind (byte 6 = 10): encoded, decoded, linked and chained after
/// the earlier kinds like any record; 11 is still not a kind.
#[test]
fn the_setup_kind_is_the_oracle() {
    assert_eq!(encode(&r3()).unwrap(), R3);
    assert_eq!(decode(&R3), Some((r3(), R3.len())));
    assert_eq!(link(&R3), L3);
    let mut log = log();
    log.extend_from_slice(&R2);
    log.extend_from_slice(&R3);
    assert_eq!(
        verify(&log),
        Head {
            records: 4,
            len: R0.len() + R1.len() + R2.len() + R3.len(),
            link: L3,
            broken_at: None,
        }
    );
    let mut bad = R3;
    bad[6] = 11;
    assert_eq!(decode(&bad), None);
}

/// Record 4 (A0b-2, Janus 720 item 3): grant revoked (kind 8), read, seq 4,
/// 1796601600 s (2026-12-07T00:00:00Z), detail 0, path `/neofs/todo.txt`, no
/// intent, prev = L3, flags = TIME_UTC. Laid out by the same separate script
/// (Python `struct`, field by field; BLAKE3 from the `blake3` package).
const R4: [u8; 79] = [
    0x4e, 0x41, 0x4c, 0x31, 0x01, 0x00, 0x08, 0x01, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xf7, 0x15, 0x6b, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x00, 0x00, 0x00,
    0xba, 0x5d, 0x27, 0x02, 0xa7, 0xc7, 0xbb, 0xc3, 0x57, 0xbd, 0x72, 0xb6, 0x9d, 0x99, 0xaa, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x74, 0x6f, 0x64, 0x6f, 0x2e, 0x74, 0x78, 0x74,
];
/// BLAKE3(R4)[..16].
const L4: [u8; 16] = [
    0xd9, 0x25, 0x24, 0xf9, 0xee, 0x40, 0x28, 0x6d, 0xea, 0x88, 0x2c, 0x22, 0x86, 0x99, 0x7d, 0xb2,
];
/// Record 5: done (kind 7), read, seq 5, 1796601605 s, detail 0xFFFF_FFFD
/// (`DONE_REVOKED`: the owner revoked the cap's grant by hand), the path, no
/// intent, prev = L4, flags = TIME_UTC. The same script.
const R5: [u8; 79] = [
    0x4e, 0x41, 0x4c, 0x31, 0x01, 0x00, 0x07, 0x01, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x05, 0xf7, 0x15, 0x6b, 0x00, 0x00, 0x00, 0x00, 0xfd, 0xff, 0xff, 0xff, 0x0f, 0x00, 0x00, 0x00,
    0xd9, 0x25, 0x24, 0xf9, 0xee, 0x40, 0x28, 0x6d, 0xea, 0x88, 0x2c, 0x22, 0x86, 0x99, 0x7d, 0xb2,
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x74, 0x6f, 0x64, 0x6f, 0x2e, 0x74, 0x78, 0x74,
];
/// BLAKE3(R5)[..16].
const L5: [u8; 16] = [
    0x38, 0xb8, 0xaf, 0xfd, 0xc1, 0xe7, 0x34, 0x4f, 0xb7, 0x64, 0x75, 0x06, 0x8c, 0x36, 0x47, 0x96,
];

fn r4() -> Record<'static> {
    Record {
        kind: Kind::GrantRevoked,
        action: 1,
        seq: 4,
        time_s: 1_796_601_600,
        detail: 0,
        path: "/neofs/todo.txt",
        intent: "",
        prev: L3,
        flags: TIME_UTC,
    }
}

fn r5() -> Record<'static> {
    Record {
        kind: Kind::Done,
        action: 1,
        seq: 5,
        time_s: 1_796_601_605,
        detail: DONE_REVOKED,
        path: "/neofs/todo.txt",
        intent: "",
        prev: L4,
        flags: TIME_UTC,
    }
}

/// A hand revoke's two records (A0b-2): the grant revoked, and the held
/// cap's `Done` with `DONE_REVOKED` at bytes 24..28 (`fd ff ff ff`),
/// encoded, decoded, linked and chained after the earlier records.
#[test]
fn a_hand_revoke_is_the_oracle() {
    assert_eq!(DONE_REVOKED, 0xFFFF_FFFD);
    assert_eq!(encode(&r4()).unwrap(), R4);
    assert_eq!(decode(&R4), Some((r4(), R4.len())));
    assert_eq!(link(&R4), L4);
    assert_eq!(encode(&r5()).unwrap(), R5);
    assert_eq!(decode(&R5), Some((r5(), R5.len())));
    assert_eq!(link(&R5), L5);
    let mut log = log();
    for r in [&R2[..], &R3, &R4, &R5] {
        log.extend_from_slice(r);
    }
    assert_eq!(
        verify(&log),
        Head {
            records: 6,
            len: R0.len() + R1.len() + R2.len() + R3.len() + R4.len() + R5.len(),
            link: L5,
            broken_at: None,
        }
    );
}

/// Record 6 (A0b-2, Depak 736): a revoke that didn't take: refused (kind 6),
/// read, seq 6, 1796601610 s, detail 14 (`REFUSED_REVOKE_FAILED`, bytes
/// 24..28 = `0e 00 00 00`), the path, no intent, prev = L5, flags =
/// TIME_UTC. The same separate script.
const R6: [u8; 79] = [
    0x4e, 0x41, 0x4c, 0x31, 0x01, 0x00, 0x06, 0x01, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x0a, 0xf7, 0x15, 0x6b, 0x00, 0x00, 0x00, 0x00, 0x0e, 0x00, 0x00, 0x00, 0x0f, 0x00, 0x00, 0x00,
    0x38, 0xb8, 0xaf, 0xfd, 0xc1, 0xe7, 0x34, 0x4f, 0xb7, 0x64, 0x75, 0x06, 0x8c, 0x36, 0x47, 0x96,
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x2f, 0x6e, 0x65, 0x6f, 0x66, 0x73, 0x2f, 0x74, 0x6f, 0x64, 0x6f, 0x2e, 0x74, 0x78, 0x74,
];
/// BLAKE3(R6)[..16].
const L6: [u8; 16] = [
    0x77, 0xcb, 0x2b, 0x85, 0x53, 0xb9, 0x87, 0x49, 0x49, 0x60, 0x97, 0x26, 0x59, 0xcf, 0xd4, 0x79,
];

#[test]
fn a_failed_revoke_is_the_oracle() {
    assert_eq!(REFUSED_REVOKE_FAILED, 14);
    let r6 = Record {
        kind: Kind::Refused,
        action: 1,
        seq: 6,
        time_s: 1_796_601_610,
        detail: REFUSED_REVOKE_FAILED,
        path: "/neofs/todo.txt",
        intent: "",
        prev: L5,
        flags: TIME_UTC,
    };
    assert_eq!(encode(&r6).unwrap(), R6);
    assert_eq!(decode(&R6), Some((r6, R6.len())));
    assert_eq!(link(&R6), L6);
}
