// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0c: the tier keys (ids 8 to 16), and the cut test of
//! `docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md` §5 (relay 852 item 3):
//! every T0c transition is one record write, so a cut leaves the whole old
//! tuple or the whole new one.

use super::*;
use tier_core::facts::{CoreRun, Facts, Now, answer, boot};

#[test]
fn sixteen_keys_the_record_limit() {
    assert_eq!(
        KEYS.map(Key::id),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
    );
    assert_eq!(KEYS.len(), MAX_ENTRIES);
}

#[test]
fn the_tier_keys_are_the_wms_alone() {
    for id in 8..=16 {
        let key = Key::from_id(id).unwrap();
        assert!(!key.client_writable(), "key {id}");
        assert_eq!(key.default_value(), 0);
    }
    assert_eq!(Key::TierChoice.kind(), Type::Choice);
    assert!(Key::TierChoice.valid(6) && !Key::TierChoice.valid(7));
    assert_eq!(Key::CoreRun.kind(), Type::Raw32);
    assert!(Key::CoreRun.valid(u32::MAX));
}

#[test]
fn raw32_values_round_trip_through_the_record() {
    let mut s = Settings::default();
    for (i, id) in (8u16..=16).enumerate() {
        s = s.with(id, 0xA5A5_0000 | i as u32).unwrap_or(s);
    }
    // TierChoice refused 0xA5A5_0000 (out of range): still 0.
    assert_eq!(s.get(Key::TierChoice), 0);
    let s = s.with(8, 3).unwrap();
    let back = decode(&encode(&s, 7)).unwrap();
    assert_eq!(back.settings, s);
    assert_eq!(back.settings.get(Key::CoreRun), 0xA5A5_0008);
}

/// The stored tuple a T0c transition writes, read back from settings.
fn tuple(s: &Settings) -> [u32; 4] {
    [
        s.get(Key::CoreRun),
        s.get(Key::FactsCpus),
        s.get(Key::FactsFeatures),
        s.get(Key::MeasuredMsPerToken),
    ]
}

fn with_facts(base: &Settings, f: &Facts, run: CoreRun, ms: u32) -> Settings {
    base.with(9, f.cpus_reported | f.cpus_admitted_max << 16)
        .and_then(|s| s.with(10, f.features))
        .and_then(|s| s.with(11, f.gpu_gib))
        .and_then(|s| s.with(12, ms))
        .and_then(|s| s.with(16, run.to_raw()))
        .unwrap()
}

/// One transition, written as one record over every cut the torn-write model
/// produces: the record read back is the whole old tuple, or (only if the new
/// bytes are whole) the whole new one.
fn every_cut(old: &Settings, new: &Settings) {
    let (_, first) = plan(None, old).unwrap();
    let current = select(Some(&first), None).unwrap();
    let (file, bytes) = plan(Some(&current), new).unwrap();
    assert_eq!(file, File::B);
    let check = |b: &[u8]| {
        let got = select(Some(&first), Some(b)).unwrap();
        if b == bytes.as_slice() {
            assert_eq!(tuple(&got.record.settings), tuple(new));
        } else {
            assert_eq!(tuple(&got.record.settings), tuple(old), "{b:02x?}");
        }
    };
    for k in 0..=bytes.len() {
        check(&bytes[..k]);
        let mut over = first.clone();
        over[..k].copy_from_slice(&bytes[..k]);
        check(&over);
    }
    for byte in 0..bytes.len() {
        for bit in 0..8 {
            let mut torn = bytes.clone();
            torn[byte] ^= 1 << bit;
            check(&torn);
        }
    }
}

const STORED: Facts = Facts {
    cpus_reported: 16,
    cpus_admitted_max: 16,
    features: 3,
    gpu_gib: 0,
};

const fn now(b: u32, features: u32) -> Now {
    Now {
        cpus_reported: 16,
        cpus_admitted: b,
        features,
        gpu_gib: 0,
    }
}

#[test]
fn every_t0c_transition_survives_every_cut() {
    let base = Settings::default();
    let asked = with_facts(&base, &STORED, CoreRun::Asked { b: 14 }, 42);
    // Row 11: accept.
    let a = answer(&STORED, CoreRun::Asked { b: 14 }, &now(14, 1), true).unwrap();
    let accepted = with_facts(&base, &a.facts.unwrap(), a.run, 0);
    assert_eq!(tuple(&accepted), [0, 16 | 14 << 16, 1, 0]);
    every_cut(&asked, &accepted);
    // Row 13: decline.
    let d = answer(&STORED, CoreRun::Asked { b: 14 }, &now(14, 1), false).unwrap();
    every_cut(&asked, &with_facts(&base, &STORED, d.run, 42));
    // Row 5: the threshold.
    let counting = with_facts(&base, &STORED, CoreRun::Counting { b: 14, n: 2 }, 42);
    let t = boot(
        Some(&STORED),
        CoreRun::Counting { b: 14, n: 2 },
        Default::default(),
        &now(14, 1),
    );
    assert_eq!(t.run, CoreRun::Asked { b: 14 });
    every_cut(&counting, &asked);
    // Rows 7 and 10 composed with a feature change: reset, new features, speed 0.
    for (run, from) in [
        (CoreRun::Counting { b: 14, n: 1 }, &counting),
        (CoreRun::Asked { b: 14 }, &asked),
    ] {
        let t = boot(Some(&STORED), run, Default::default(), &now(16, 1));
        let after = with_facts(&base, &t.facts.unwrap(), t.run, 0);
        assert_eq!(tuple(&after), [0, 16 | 16 << 16, 1, 0]);
        every_cut(from, &after);
    }
    // Row 14: a hardware change.
    let other = Now {
        cpus_reported: 8,
        cpus_admitted: 8,
        features: 1,
        gpu_gib: 0,
    };
    let t = boot(
        Some(&STORED),
        CoreRun::Asked { b: 14 },
        Default::default(),
        &other,
    );
    every_cut(&asked, &with_facts(&base, &t.facts.unwrap(), t.run, 0));
}
