// SPDX-License-Identifier: MPL-2.0
//! The DMAR scope parse and the RMRR preflight against a DMAR table laid out
//! byte by byte here, from the specification's offsets (§8.1, §8.3, §8.3.1,
//! §8.4), not produced by any writer.

use crate::dmar_logic::{DMAR_TYPE_DRHD, DMAR_TYPE_RMRR, DmarStructs};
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

/// The machine behind the table: root port 00:1c.0 bridges to bus 1..=1.
fn buses(b: Bdf) -> Option<(u8, u8)> {
    (b == Bdf::new(0, 0x1c, 0)).then_some((1, 1))
}

fn no_bridges(_: Bdf) -> Option<(u8, u8)> {
    None
}

fn split(lookup: &impl BusLookup) -> (Vec<Drhd>, Vec<Rmrr>) {
    let mut units = Vec::new();
    let mut rmrrs = Vec::new();
    for s in DmarStructs::new(&TABLE) {
        match s.kind {
            DMAR_TYPE_DRHD => units.push(parse_drhd(s.bytes, lookup).unwrap()),
            DMAR_TYPE_RMRR => rmrrs.push(parse_rmrr(s.bytes, lookup).unwrap()),
            _ => {}
        }
    }
    (units, rmrrs)
}

#[test]
fn the_table_parses_to_the_hand_laid_values() {
    assert_eq!(TABLE.len(), 48 + 34 + 16 + 32 + 32 + 32);
    let (units, rmrrs) = split(&buses);
    assert_eq!(
        units,
        vec![
            Drhd {
                segment: 0,
                include_all: false,
                base: 0xfed9_0000,
                scopes: vec![
                    Scope::Endpoint(Bdf::new(0, 2, 0)),
                    Scope::Endpoint(Bdf::new(1, 0, 0)),
                ],
            },
            Drhd {
                segment: 0,
                include_all: true,
                base: 0xfed9_1000,
                scopes: vec![]
            },
        ]
    );
    assert_eq!(rmrrs.len(), 3);
    assert_eq!((rmrrs[0].base, rmrrs[0].limit), (0x1000, 0x1fff));
    assert_eq!(rmrrs[0].scopes, vec![Scope::Endpoint(Bdf::new(0, 0x14, 0))]);
    assert_eq!((rmrrs[1].base, rmrrs[1].limit), (0x3000, 0x2fff));
    assert_eq!(
        (rmrrs[2].base, rmrrs[2].limit),
        (0xffff_ffff_ffff_f000, u64::MAX)
    );
    assert_eq!(rmrrs[2].scopes, vec![Scope::NotPci]);
}

#[test]
fn a_path_we_cannot_walk_is_unresolved() {
    let (units, _) = split(&no_bridges);
    assert_eq!(units[0].scopes[1], Scope::Unresolved);
    assert_eq!(units[0].scopes[0], Scope::Endpoint(Bdf::new(0, 2, 0)));
}

#[test]
fn coverage_prefers_a_named_scope_then_include_all() {
    let (units, _) = split(&buses);
    assert_eq!(covering_unit(&units, Bdf::new(0, 2, 0)), Some(0));
    assert_eq!(covering_unit(&units, Bdf::new(1, 0, 0)), Some(0));
    assert_eq!(covering_unit(&units, Bdf::new(0, 0x14, 0)), Some(1));
    assert_eq!(covering_unit(&units[..1], Bdf::new(0, 0x14, 0)), None);
}

#[test]
fn bridge_scopes_and_malformed_entries() {
    // A bridge scope 00:1c.0 names every bus behind it.
    let bridge = [0x02, 0x08, 0, 0, 0, 0x00, 0x1c, 0x00];
    let s = parse_scopes(&bridge, &buses);
    assert_eq!(
        s,
        vec![Scope::Bridge {
            bridge: Bdf::new(0, 0x1c, 0),
            secondary: 1,
            subordinate: 1
        }]
    );
    assert!(s[0].names(Bdf::new(1, 3, 0)) && !s[0].names(Bdf::new(2, 0, 0)));
    assert_eq!(parse_scopes(&bridge, &no_bridges), vec![Scope::Unresolved]);
    // A length below the header, an odd path, a length past the end, a
    // truncated header, and a device number above 31: each ends the list.
    for bad in [
        &[0x01, 0x04, 0, 0, 0, 0][..],
        &[0x01, 0x07, 0, 0, 0, 0, 2][..],
        &[0x01, 0x0a, 0, 0, 0, 0, 2, 0][..],
        &[0x01, 0x08, 0][..],
        &[0x01, 0x08, 0, 0, 0, 0, 0x20, 0][..],
    ] {
        assert_eq!(
            parse_scopes(bad, &buses).last(),
            Some(&Scope::Unresolved),
            "{bad:x?}"
        );
    }
    assert!(parse_drhd(&TABLE[48..48 + 15], &buses).is_none());
    assert!(parse_rmrr(&TABLE[48..48 + 23], &buses).is_none());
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
    assert_eq!(rmrr_range(0x1000, 0x1000 + 4095), Ok((0x1000, 0x2000)));
}

fn usb(b: Bdf) -> bool {
    b == Bdf::new(0, 0x14, 0)
}

fn reserved(_: u64, _: u64) -> Memory {
    Memory::Reserved
}

#[test]
fn the_preflight_on_the_table() {
    let (_, rmrrs) = split(&buses);
    // RMRR 2 is reversed and names 00:02.0, not USB: refused.
    assert_eq!(
        preflight(&rmrrs, usb, reserved, &[]),
        Err((1, Refusal::Range(RangeError::Reversed)))
    );
    // With RMRR 2 out, RMRR 3 overflows but names no PCI function: ignored.
    let kept = [rmrrs[0].clone(), rmrrs[2].clone()];
    assert_eq!(
        preflight(&kept, usb, reserved, &[]),
        Ok(vec![
            RmrrLine::Kept { reserve: false },
            RmrrLine::IgnoredMalformed(RangeError::Overflow)
        ])
    );
    // A malformed range scoped only to USB is ignored, not refused.
    let usb_bad = Rmrr {
        base: 0x3000,
        limit: 0x2fff,
        ..rmrrs[0].clone()
    };
    assert_eq!(
        preflight(&[usb_bad], usb, reserved, &[]),
        Ok(vec![RmrrLine::IgnoredMalformed(RangeError::Reversed)])
    );
}

#[test]
fn the_preflight_rows() {
    let one = |base: u64, limit: u64, scopes: Vec<Scope>| Rmrr {
        segment: 0,
        base,
        limit,
        scopes,
    };
    let gpu = vec![Scope::Endpoint(Bdf::new(0, 2, 0))];
    // Usable and free: kept, its frames reserved now.
    assert_eq!(
        preflight(
            &[one(0x1000, 0x1fff, gpu.clone())],
            usb,
            |_, _| Memory::UsableFree,
            &[]
        ),
        Ok(vec![RmrrLine::Kept { reserve: true }])
    );
    // Usable and already handed out.
    assert_eq!(
        preflight(
            &[one(0x1000, 0x1fff, gpu.clone())],
            usb,
            |_, _| Memory::UsableAllocated,
            &[]
        ),
        Err((0, Refusal::Conflict))
    );
    // Overlapping an arena, by one page at either edge; touching is fine.
    for arena in [(0x1000, 0x2000), (0x0, 0x1001), (0x1fff, 0x3000)] {
        assert_eq!(
            preflight(&[one(0x1000, 0x1fff, gpu.clone())], usb, reserved, &[arena]),
            Err((0, Refusal::Conflict)),
            "{arena:x?}"
        );
    }
    assert!(
        preflight(
            &[one(0x1000, 0x1fff, gpu.clone())],
            usb,
            reserved,
            &[(0x2000, 0x3000)]
        )
        .is_ok()
    );
    // Above the identity's 512 GiB.
    let top = IDENTITY_END - PAGE;
    assert!(
        preflight(
            &[one(top, IDENTITY_END - 1, gpu.clone())],
            usb,
            reserved,
            &[]
        )
        .is_ok()
    );
    assert_eq!(
        preflight(
            &[one(top, IDENTITY_END + PAGE - 1, gpu.clone())],
            usb,
            reserved,
            &[]
        ),
        Err((0, Refusal::AboveIdentity))
    );
    // Another segment.
    let mut far = one(0x1000, 0x1fff, gpu.clone());
    far.segment = 1;
    assert_eq!(
        preflight(&[far], usb, reserved, &[]),
        Err((0, Refusal::Segment))
    );
    // An unresolved scope counts as a non-USB device: a malformed range refuses.
    let unresolved = one(
        0x1001,
        0x1fff,
        vec![Scope::Endpoint(Bdf::new(0, 0x14, 0)), Scope::Unresolved],
    );
    assert_eq!(
        preflight(&[unresolved], usb, reserved, &[]),
        Err((0, Refusal::Range(RangeError::Misaligned)))
    );
}
