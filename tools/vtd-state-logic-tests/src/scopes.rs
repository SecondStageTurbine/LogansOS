// SPDX-License-Identifier: MPL-2.0
//! Unit coverage, the RMRR range check and the preflight, over Seat K's
//! `dmar_logic` scope walk, against a DMAR table laid out byte by byte here
//! from the specification's offsets (§8.1, §8.3, §8.3.1, §8.4), not produced
//! by any writer.

use crate::dmar_logic::{
    DMAR_TYPE_DRHD, DMAR_TYPE_RMRR, DmarStructs, ScopeMatch, device_scopes, drhd_include_pci_all,
    drhd_segment, rmrr_base_limit, rmrr_segment, scope_match, scope_source_id,
};
use crate::dmar_scope_logic::*;

/// 194 bytes: the 48-byte header, then
/// - DRHD A (34 bytes): flags 0, segment 0, base 0xfed9_0000, scopes:
///   endpoint 00:02.0 (one hop) and endpoint 00:1c.0 -> 00.0 (two hops);
/// - DRHD B (16 bytes): INCLUDE_PCI_ALL, base 0xfed9_1000;
/// - RMRR 1 (32 bytes): [0x1000, 0x1fff], endpoint 00:14.0;
/// - RMRR 2 (32 bytes): [0x3000, 0x2fff] (reversed), endpoint 00:02.0;
/// - RMRR 3 (32 bytes): [0xffff_ffff_ffff_f000, u64::MAX], an I/O APIC scope.
#[rustfmt::skip]
const TABLE: [u8; 194] = [
    // SDT header: "DMAR", length 194, revision 1, checksum (unchecked here),
    // OEM id, OEM table id, OEM revision, creator id, creator revision.
    b'D', b'M', b'A', b'R', 0xc2, 0x00, 0x00, 0x00, 0x01, 0x00,
    b'N', b'E', b'O', b'T', b'S', b'T',
    b'O', b'T', b'1', b'3', b'2', 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, b'N', b'E', b'O', b'P', 0x01, 0x00, 0x00, 0x00,
    // host address width 38 (39 bits), flags 0x05, 10 reserved bytes
    0x26, 0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    // DRHD A: type 0, length 34, flags 0, size 0, segment 0, base
    0x00, 0x00, 0x22, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0xd9, 0xfe, 0x00, 0x00, 0x00, 0x00,
    //   endpoint, len 8, reserved, enum id 0, start bus 0, (02, 0)
    0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
    //   endpoint, len 10, reserved, enum id 0, start bus 0, (1c, 0), (00, 0)
    0x01, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x1c, 0x00, 0x00, 0x00,
    // DRHD B: type 0, length 16, flags INCLUDE_PCI_ALL, segment 0, base
    0x00, 0x00, 0x10, 0x00, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x10, 0xd9, 0xfe, 0x00, 0x00, 0x00, 0x00,
    // RMRR 1: type 1, length 32, reserved, segment 0, base 0x1000, limit 0x1fff
    0x01, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0x1f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    //   endpoint 00:14.0
    0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x14, 0x00,
    // RMRR 2: base 0x3000, limit 0x2fff (reversed), endpoint 00:02.0
    0x01, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0x2f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00,
    // RMRR 3: base 0xffff_ffff_ffff_f000, limit u64::MAX, I/O APIC scope
    0x01, 0x00, 0x20, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0xf0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0x03, 0x08, 0x00, 0x00, 0x02, 0xf0, 0x1f, 0x00,
];

/// The machine behind the table: root port 00:1c.0 bridges to bus 1.
fn secondary(bus: u8, device: u8, function: u8) -> Option<u8> {
    ((bus, device, function) == (0, 0x1c, 0)).then_some(1)
}

fn no_bridges(_: u8, _: u8, _: u8) -> Option<u8> {
    None
}

const fn sid(bus: u8, device: u8, function: u8) -> u16 {
    ((bus as u16) << 8) | ((device as u16) << 3) | function as u16
}

/// Each DRHD's coverage facts for one requester.
fn units_for(requester: u16, bridges: fn(u8, u8, u8) -> Option<u8>) -> Vec<UnitScope> {
    DmarStructs::new(&TABLE)
        .filter(|s| s.kind == DMAR_TYPE_DRHD)
        .map(|s| {
            let mut scopes = device_scopes(&s);
            let names = scope_match(scopes.by_ref(), requester, bridges);
            UnitScope {
                segment: drhd_segment(&s).unwrap(),
                include_all: drhd_include_pci_all(&s).unwrap(),
                names: names.cut_short(scopes.malformed()),
            }
        })
        .collect()
}

/// Each RMRR's preflight facts, with 00:14.0 the only USB controller.
fn rmrr_facts() -> Vec<RmrrFacts> {
    DmarStructs::new(&TABLE)
        .filter(|s| s.kind == DMAR_TYPE_RMRR)
        .map(|s| {
            let (base, limit) = rmrr_base_limit(&s).unwrap();
            let mut scopes = device_scopes(&s);
            let mut usb_only = true;
            for scope in scopes.by_ref() {
                if scope.entry_type == 1 || scope.entry_type == 2 {
                    usb_only &= scope_source_id(&scope, secondary) == Some(sid(0, 0x14, 0));
                }
            }
            usb_only &= !scopes.malformed();
            RmrrFacts {
                segment: rmrr_segment(&s).unwrap(),
                base,
                limit,
                usb_only,
            }
        })
        .collect()
}

#[test]
fn the_table_reads_as_laid_out() {
    assert_eq!(TABLE.len(), 48 + 34 + 16 + 32 + 32 + 32);
    let facts = rmrr_facts();
    assert_eq!(
        facts,
        vec![
            RmrrFacts {
                segment: 0,
                base: 0x1000,
                limit: 0x1fff,
                usb_only: true
            },
            RmrrFacts {
                segment: 0,
                base: 0x3000,
                limit: 0x2fff,
                usb_only: false
            },
            RmrrFacts {
                segment: 0,
                base: 0xffff_ffff_ffff_f000,
                limit: u64::MAX,
                usb_only: true
            },
        ]
    );
}

#[test]
fn coverage_prefers_a_named_scope_then_include_all() {
    // 00:02.0 and, through the root port, 01:00.0 are named by unit 0.
    assert_eq!(
        covering_unit(&units_for(sid(0, 2, 0), secondary)),
        Ok(Some(0))
    );
    assert_eq!(
        covering_unit(&units_for(sid(1, 0, 0), secondary)),
        Ok(Some(0))
    );
    // 00:14.0 falls to the INCLUDE_PCI_ALL unit.
    assert_eq!(
        covering_unit(&units_for(sid(0, 0x14, 0), secondary)),
        Ok(Some(1))
    );
    // Without the bridge read, unit 0's two-hop scope can't be resolved, so
    // 01:00.0 might be unit 0's: fail closed rather than give it to unit 1.
    assert_eq!(covering_unit(&units_for(sid(1, 0, 0), no_bridges)), Err(()));
    // A one-hop name before the unresolved entry still wins.
    assert_eq!(
        covering_unit(&units_for(sid(0, 2, 0), no_bridges)),
        Ok(Some(0))
    );
    // Nothing covers a function when no unit names it and none includes all.
    let only_scoped = [UnitScope {
        segment: 0,
        include_all: false,
        names: ScopeMatch::Absent,
    }];
    assert_eq!(covering_unit(&only_scoped), Ok(None));
    // Another segment's units are not ours.
    let far = [
        UnitScope {
            segment: 1,
            include_all: false,
            names: ScopeMatch::Names,
        },
        UnitScope {
            segment: 1,
            include_all: true,
            names: ScopeMatch::Absent,
        },
    ];
    assert_eq!(covering_unit(&far), Ok(None));
}

#[test]
fn rmrr_ranges() {
    assert_eq!(rmrr_range(0x1000, 0x1fff), Ok((0x1000, 0x2000)));
    assert_eq!(rmrr_range(0x3000, 0x2fff), Err(RangeError::Reversed));
    assert_eq!(
        rmrr_range(0xffff_ffff_ffff_f000, u64::MAX),
        Err(RangeError::Overflow)
    );
    assert_eq!(rmrr_range(0x1001, 0x1fff), Err(RangeError::Misaligned));
    assert_eq!(rmrr_range(0x1000, 0x1ffe), Err(RangeError::Misaligned));
}

fn reserved(_: u64, _: u64) -> Memory {
    Memory::Reserved
}

#[test]
fn the_preflight_on_the_table() {
    let facts = rmrr_facts();
    // RMRR 2 is reversed and names 00:02.0, not USB: refused.
    assert_eq!(
        preflight(&facts, reserved, &[]),
        Err((1, Refusal::Range(RangeError::Reversed)))
    );
    // Without RMRR 2: RMRR 3 overflows but names no PCI function: ignored.
    let kept = [facts[0], facts[2]];
    assert_eq!(
        preflight(&kept, reserved, &[]),
        Ok(vec![
            RmrrLine::Kept { reserve: false },
            RmrrLine::IgnoredMalformed(RangeError::Overflow)
        ])
    );
}

#[test]
fn the_preflight_rows() {
    let gpu = |base, limit| RmrrFacts {
        segment: 0,
        base,
        limit,
        usb_only: false,
    };
    assert_eq!(
        preflight(&[gpu(0x1000, 0x1fff)], |_, _| Memory::UsableFree, &[]),
        Ok(vec![RmrrLine::Kept { reserve: true }])
    );
    assert_eq!(
        preflight(&[gpu(0x1000, 0x1fff)], |_, _| Memory::UsableAllocated, &[]),
        Err((0, Refusal::Conflict))
    );
    for arena in [(0x1000, 0x2000), (0x0, 0x1001), (0x1fff, 0x3000)] {
        assert_eq!(
            preflight(&[gpu(0x1000, 0x1fff)], reserved, &[arena]),
            Err((0, Refusal::Conflict)),
            "{arena:x?}"
        );
    }
    assert!(preflight(&[gpu(0x1000, 0x1fff)], reserved, &[(0x2000, 0x3000)]).is_ok());
    let top = IDENTITY_END - PAGE;
    assert!(preflight(&[gpu(top, IDENTITY_END - 1)], reserved, &[]).is_ok());
    assert_eq!(
        preflight(&[gpu(top, IDENTITY_END + PAGE - 1)], reserved, &[]),
        Err((0, Refusal::AboveIdentity))
    );
    let far = RmrrFacts {
        segment: 1,
        ..gpu(0x1000, 0x1fff)
    };
    assert_eq!(preflight(&[far], reserved, &[]), Err((0, Refusal::Segment)));
    // A malformed range used only by USB is ignored, never refused.
    let usb_bad = RmrrFacts {
        usb_only: true,
        ..gpu(0x3000, 0x2fff)
    };
    assert_eq!(
        preflight(&[usb_bad], reserved, &[]),
        Ok(vec![RmrrLine::IgnoredMalformed(RangeError::Reversed)])
    );
}
