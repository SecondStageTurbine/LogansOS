// SPDX-License-Identifier: MPL-2.0
//! `.ucode` container KATs against a hand-laid 472-byte fixture.
//!
//! Layout (every offset hand-computed; TLV = type(4) len(4) payload, padded to 4):
//!
//! ```text
//!   0  header: zero, "IWL\n", "TESTFW"+NULs (64), ver 109, build 0x11223344, 8×0
//!  88  FW_VERSION(36)  len 12  {109, 0x11223344, 0}
//! 108  PHY_SKU(23)     len 4   0x00330018
//! 120  DEF_CALIB(22)   len 12  {0, 0x01020304, 0x0a0b0c0d}
//! 140  CMD_VERSIONS(48) len 8  {0d 01 12 00} {01 00 63 08}
//! 156  SEC_RT len 9    load 0x00200000, 5 bytes  (+3 pad)  -> LMAC #0 @168 len 5
//! 176  SEC_RT len 8    load 0x00201000, 4 bytes             -> LMAC #1 @188 len 4
//! 192  SEC_RT len 8    0xFFFFCCCC (CPU1/CPU2 separator)
//! 208  SEC_RT len 6    load 0x80000000, 2 bytes  (+2 pad)  -> UMAC #0 @220 len 2
//! 224  SEC_RT len 8    0xAAAABBBB (paging separator)
//! 240  SEC_RT len 7    load 0x01000000, 3 bytes  (+1 pad)  -> PAGING #0 @252 len 3
//! 256  IML(52)         len 3  9a 9b 9c (+1 pad)            -> IML @264 len 3
//! 268  PNVM_DATA(74)   len 188                              -> payload @276 len 188
//!      276 PNVM_SKU {1,0,0}   296 HW_TYPE 0x048/0x112 (FM)  308 SEC_RT chunk e1 e2 @320
//!      324 PNVM_SKU {1,0,0}   344 HW_TYPE 0x048/0x113 (WH)  356 PNVM_VERSION 0x12345678
//!      368 SEC_RT 0xDDDDEEEE (skipped)  384 SEC_RT c1 c2 c3 @396  400 SEC_RT d1 @412
//!      416 PNVM_SKU {2,0,0}   436 HW_TYPE 0x048/0x113       448 SEC_RT f1 @460
//! 464  type 0x01000005 len 0 (a debug TLV: accepted, ignored)
//! 472  end
//! ```

use crate::ucode_logic::*;

#[rustfmt::skip]
pub const FIXTURE: [u8; 472] = [
    // 0: header
    0x00, 0x00, 0x00, 0x00,  0x49, 0x57, 0x4c, 0x0a,
    b'T', b'E', b'S', b'T', b'F', b'W', 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0,  0, 0, 0, 0, 0, 0, 0, 0,
    0x6d, 0x00, 0x00, 0x00,  0x44, 0x33, 0x22, 0x11,  0, 0, 0, 0, 0, 0, 0, 0,
    // 88: FW_VERSION
    0x24, 0x00, 0x00, 0x00,  0x0c, 0x00, 0x00, 0x00,
    0x6d, 0x00, 0x00, 0x00,  0x44, 0x33, 0x22, 0x11,  0x00, 0x00, 0x00, 0x00,
    // 108: PHY_SKU
    0x17, 0x00, 0x00, 0x00,  0x04, 0x00, 0x00, 0x00,  0x18, 0x00, 0x33, 0x00,
    // 120: DEF_CALIB
    0x16, 0x00, 0x00, 0x00,  0x0c, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,  0x04, 0x03, 0x02, 0x01,  0x0d, 0x0c, 0x0b, 0x0a,
    // 140: CMD_VERSIONS
    0x30, 0x00, 0x00, 0x00,  0x08, 0x00, 0x00, 0x00,
    0x0d, 0x01, 0x12, 0x00,  0x01, 0x00, 0x63, 0x08,
    // 156: SEC_RT LMAC #0
    0x13, 0x00, 0x00, 0x00,  0x09, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x20, 0x00,  0xaa, 0xbb, 0xcc, 0xdd,  0xee, 0x00, 0x00, 0x00,
    // 176: SEC_RT LMAC #1
    0x13, 0x00, 0x00, 0x00,  0x08, 0x00, 0x00, 0x00,
    0x00, 0x10, 0x20, 0x00,  0x01, 0x02, 0x03, 0x04,
    // 192: CPU1/CPU2 separator
    0x13, 0x00, 0x00, 0x00,  0x08, 0x00, 0x00, 0x00,
    0xcc, 0xcc, 0xff, 0xff,  0x00, 0x00, 0x00, 0x00,
    // 208: SEC_RT UMAC #0
    0x13, 0x00, 0x00, 0x00,  0x06, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x80,  0x11, 0x22, 0x00, 0x00,
    // 224: paging separator
    0x13, 0x00, 0x00, 0x00,  0x08, 0x00, 0x00, 0x00,
    0xbb, 0xbb, 0xaa, 0xaa,  0x00, 0x00, 0x00, 0x00,
    // 240: SEC_RT PAGING #0
    0x13, 0x00, 0x00, 0x00,  0x07, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x01,  0x55, 0x66, 0x77, 0x00,
    // 256: IML
    0x34, 0x00, 0x00, 0x00,  0x03, 0x00, 0x00, 0x00,  0x9a, 0x9b, 0x9c, 0x00,
    // 268: PNVM_DATA, len 188
    0x4a, 0x00, 0x00, 0x00,  0xbc, 0x00, 0x00, 0x00,
    // 276: PNVM_SKU {1,0,0}
    0x40, 0x00, 0x00, 0x00,  0x0c, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 296: HW_TYPE mac 0x048 rf 0x112
    0x3a, 0x00, 0x00, 0x00,  0x04, 0x00, 0x00, 0x00,  0x48, 0x00, 0x12, 0x01,
    // 308: SEC_RT chunk e1 e2
    0x13, 0x00, 0x00, 0x00,  0x06, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,  0xe1, 0xe2, 0x00, 0x00,
    // 324: PNVM_SKU {1,0,0}
    0x40, 0x00, 0x00, 0x00,  0x0c, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 344: HW_TYPE mac 0x048 rf 0x113
    0x3a, 0x00, 0x00, 0x00,  0x04, 0x00, 0x00, 0x00,  0x48, 0x00, 0x13, 0x01,
    // 356: PNVM_VERSION
    0x3e, 0x00, 0x00, 0x00,  0x04, 0x00, 0x00, 0x00,  0x78, 0x56, 0x34, 0x12,
    // 368: SEC_RT deprecated separator
    0x13, 0x00, 0x00, 0x00,  0x08, 0x00, 0x00, 0x00,
    0xee, 0xee, 0xdd, 0xdd,  0x00, 0x00, 0x00, 0x00,
    // 384: SEC_RT chunk c1 c2 c3
    0x13, 0x00, 0x00, 0x00,  0x07, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,  0xc1, 0xc2, 0xc3, 0x00,
    // 400: SEC_RT chunk d1
    0x13, 0x00, 0x00, 0x00,  0x05, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,  0xd1, 0x00, 0x00, 0x00,
    // 416: PNVM_SKU {2,0,0}
    0x40, 0x00, 0x00, 0x00,  0x0c, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,  0x00, 0x00, 0x00, 0x00,
    // 436: HW_TYPE mac 0x048 rf 0x113
    0x3a, 0x00, 0x00, 0x00,  0x04, 0x00, 0x00, 0x00,  0x48, 0x00, 0x13, 0x01,
    // 448: SEC_RT chunk f1
    0x13, 0x00, 0x00, 0x00,  0x05, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,  0xf1, 0x00, 0x00, 0x00,
    // 464: debug TLV, empty
    0x05, 0x00, 0x00, 0x01,  0x00, 0x00, 0x00, 0x00,
];

fn put32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

#[test]
fn header_fields() {
    let h = parse_header(&FIXTURE).unwrap();
    assert_eq!(h.human, b"TESTFW");
    assert_eq!(h.ver, 109);
    assert_eq!(h.build, 0x1122_3344);
}

#[test]
fn validate_fixture() {
    let i = validate(&FIXTURE).unwrap();
    assert_eq!(i.tlv_count, 13);
    assert_eq!(
        i.version,
        FwVersion {
            major: 109,
            minor: 0x1122_3344,
            local: 0
        }
    );
    assert_eq!(
        i.lmac,
        ImageStats {
            count: 2,
            bytes: 9,
            largest: 5
        }
    );
    assert_eq!(
        i.umac,
        ImageStats {
            count: 1,
            bytes: 2,
            largest: 2
        }
    );
    assert_eq!(
        i.paging,
        ImageStats {
            count: 1,
            bytes: 3,
            largest: 3
        }
    );
    assert_eq!(i.iml, Span { off: 264, len: 3 });
    assert_eq!(i.iml.of(&FIXTURE), &[0x9a, 0x9b, 0x9c]);
    assert_eq!(i.pnvm, Some(Span { off: 276, len: 188 }));
    assert_eq!(i.cmd_versions, Some(Span { off: 148, len: 8 }));
    assert_eq!(i.phy_sku, Some(0x0033_0018));
    assert_eq!(i.def_calib, Some((0, 0x0102_0304, 0x0a0b_0c0d)));
    assert_eq!(i.num_cpus, None);
}

#[test]
fn sections_in_order_with_load_addresses() {
    let mut got = Vec::new();
    for_each_section(&FIXTURE, |img, idx, load, sp| {
        got.push((img, idx, load, sp.off, sp.len))
    })
    .unwrap();
    assert_eq!(
        got,
        vec![
            (Image::Lmac, 0, 0x0020_0000, 168, 5),
            (Image::Lmac, 1, 0x0020_1000, 188, 4),
            (Image::Umac, 0, 0x8000_0000, 220, 2),
            (Image::Paging, 0, 0x0100_0000, 252, 3),
        ]
    );
    assert_eq!(&FIXTURE[168..173], &[0xaa, 0xbb, 0xcc, 0xdd, 0xee]);
}

#[test]
fn cmd_version_lookup() {
    let t = Span { off: 148, len: 8 };
    assert_eq!(
        cmd_version(&FIXTURE, t, 0x01, 0x0d),
        Some(CmdVersion {
            cmd: 0x0d,
            group: 0x01,
            cmd_ver: 0x12,
            notif_ver: 0
        })
    );
    assert_eq!(
        cmd_version(&FIXTURE, t, 0x00, 0x01).map(|v| v.notif_ver),
        Some(8)
    );
    assert_eq!(cmd_version(&FIXTURE, t, 0x02, 0x03), None);
}

#[test]
fn pnvm_select_matches_sku_and_hw() {
    let p = Span { off: 276, len: 188 };
    // SKU {1,0,0} on a WH radio: the first {1,0,0} block is FM -> skipped;
    // the second wins, the 0xDDDDEEEE separator is skipped.
    let s = pnvm_select(&FIXTURE, p, [1, 0, 0], 0x048, 0x113).unwrap();
    assert_eq!(s.sku_at, 324);
    assert_eq!(s.version, Some(0x1234_5678));
    assert_eq!(s.n_chunks, 2);
    assert_eq!(s.chunks[0], Span { off: 396, len: 3 });
    assert_eq!(s.chunks[1], Span { off: 412, len: 1 });
    assert_eq!(s.total_bytes(), 4);
    assert_eq!(s.chunks[0].of(&FIXTURE), &[0xc1, 0xc2, 0xc3]);
    // the same SKU on an FM radio takes the first block
    let f = pnvm_select(&FIXTURE, p, [1, 0, 0], 0x048, 0x112).unwrap();
    assert_eq!(
        (f.sku_at, f.n_chunks, f.chunks[0]),
        (276, 1, Span { off: 320, len: 2 })
    );
    // the last block, terminated by the end of the stream
    let b = pnvm_select(&FIXTURE, p, [2, 0, 0], 0x048, 0x113).unwrap();
    assert_eq!((b.sku_at, b.version, b.n_chunks), (416, None, 1));
    assert_eq!(b.chunks[0], Span { off: 460, len: 1 });
    // no match, and the all-zero SKU
    assert_eq!(
        pnvm_select(&FIXTURE, p, [3, 0, 0], 0x048, 0x113),
        Err(PnvmError::NoMatch)
    );
    assert_eq!(
        pnvm_select(&FIXTURE, p, [2, 0, 0], 0x049, 0x113),
        Err(PnvmError::NoMatch)
    );
    assert_eq!(
        pnvm_select(&FIXTURE, p, [0, 0, 0], 0x048, 0x113),
        Err(PnvmError::NoSkuRequested)
    );
}

#[test]
fn pnvm_block_listing() {
    let mut v = Vec::new();
    pnvm_blocks(&FIXTURE, Span { off: 276, len: 188 }, |b| v.push(b)).unwrap();
    assert_eq!(v.len(), 3);
    assert_eq!(
        (v[0].sku_at, v[0].sku, v[0].hw),
        (276, [1, 0, 0], Some((0x048, 0x112)))
    );
    assert_eq!(
        (v[1].n_chunks, v[1].chunk_bytes, v[1].version),
        (2, 4, Some(0x1234_5678))
    );
    assert_eq!(
        (v[2].sku, v[2].n_chunks, v[2].chunk_bytes),
        ([2, 0, 0], 1, 1)
    );
}

#[test]
fn header_refusals() {
    assert_eq!(
        validate(&FIXTURE[..87]),
        Err(UcodeError::TooShort { len: 87 })
    );
    let mut b = FIXTURE;
    b[0] = 1;
    assert_eq!(
        validate(&b),
        Err(UcodeError::NotTlvFormat { first_word: 1 })
    );
    let mut b = FIXTURE;
    b[7] = 0x0b;
    assert_eq!(
        validate(&b),
        Err(UcodeError::BadMagic { magic: 0x0b4c_5749 })
    );
}

#[test]
fn framing_refusals() {
    // cut inside the last TLV header: 6 bytes left at 464
    assert_eq!(
        validate(&FIXTURE[..470]),
        Err(UcodeError::TornTlvHeader { at: 464 })
    );
    // IML length huge: no wrap, an overrun at 256
    let mut b = FIXTURE;
    put32(&mut b, 260, 0xFFFF_FFFF);
    assert_eq!(
        validate(&b),
        Err(UcodeError::TlvOverrun {
            at: 256,
            ty: 52,
            len: 0xFFFF_FFFF
        })
    );
    // last TLV says 1 byte and one byte follows: its padding does not fit
    let mut v = FIXTURE.to_vec();
    put32(&mut v, 468, 1);
    v.push(0x77);
    assert_eq!(
        validate(&v),
        Err(UcodeError::PaddingOverrun {
            at: 464,
            ty: 0x0100_0005,
            len: 1
        })
    );
}

#[test]
fn structural_refusals() {
    // header ver disagrees with FW_VERSION
    let mut b = FIXTURE;
    b[72] = 108;
    assert_eq!(
        validate(&b),
        Err(UcodeError::VersionMismatch {
            header: 108,
            tlv: 109
        })
    );
    // core outside 102..=109
    let mut b = FIXTURE;
    b[72] = 101;
    b[96] = 101;
    assert_eq!(validate(&b), Err(UcodeError::CoreOutOfRange { core: 101 }));
    // no CPU1/CPU2 separator: the paging separator then arrives in LMAC
    let mut b = FIXTURE;
    put32(&mut b, 200, 0x0030_0000);
    assert_eq!(validate(&b), Err(UcodeError::SeparatorOrder { at: 224 }));
    // paging separator first
    let mut b = FIXTURE;
    put32(&mut b, 200, SEP_PAGING);
    assert_eq!(validate(&b), Err(UcodeError::SeparatorOrder { at: 192 }));
    // FW_VERSION of the wrong size
    let mut b = FIXTURE;
    put32(&mut b, 92, 8);
    assert_eq!(
        validate(&b),
        Err(UcodeError::BadTlvLen {
            at: 88,
            ty: 36,
            len: 8
        })
    );
    // a second IML is a duplicate (turn the debug TLV into an empty IML first
    // fails as BadTlvLen; use the PNVM TLV's type instead)
    let mut b = FIXTURE;
    put32(&mut b, 268, ty::IML);
    assert_eq!(
        validate(&b),
        Err(UcodeError::DuplicateTlv { at: 268, ty: 52 })
    );
    // SEC_INIT is refused
    let mut b = FIXTURE;
    put32(&mut b, 156, ty::SEC_INIT);
    assert_eq!(
        validate(&b),
        Err(UcodeError::UnexpectedInitImage { at: 156 })
    );
}

#[test]
fn no_cpu_separator_at_all() {
    // turn both separators into ordinary LMAC sections
    let mut b = FIXTURE;
    put32(&mut b, 200, 0x0030_0000);
    put32(&mut b, 232, 0x0031_0000);
    assert_eq!(validate(&b), Err(UcodeError::NoCpuSeparator));
}

#[test]
fn section_limits() {
    // a section of 32 KiB + 1 byte is refused; exactly 32 KiB is accepted
    let build = |payload: usize| {
        let mut v = FIXTURE[..88].to_vec();
        // FW_VERSION
        v.extend_from_slice(&[0x24, 0, 0, 0, 12, 0, 0, 0, 109, 0, 0, 0]);
        v.extend_from_slice(&[0x44, 0x33, 0x22, 0x11, 0, 0, 0, 0]);
        // big LMAC section
        v.extend_from_slice(&[0x13, 0, 0, 0]);
        v.extend_from_slice(&((payload + 4) as u32).to_le_bytes());
        v.extend_from_slice(&[0, 0, 0x20, 0]);
        v.extend(std::iter::repeat_n(0u8, (payload + 3) & !3));
        // separator, one UMAC section, IML
        v.extend_from_slice(&[
            0x13, 0, 0, 0, 8, 0, 0, 0, 0xcc, 0xcc, 0xff, 0xff, 0, 0, 0, 0,
        ]);
        v.extend_from_slice(&[0x13, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0x80, 1, 2, 3, 4]);
        v.extend_from_slice(&[0x34, 0, 0, 0, 4, 0, 0, 0, 1, 2, 3, 4]);
        v
    };
    assert!(validate(&build(32 * 1024)).is_ok());
    assert_eq!(
        validate(&build(32 * 1024 + 1)),
        Err(UcodeError::SectionTooBig {
            at: 108,
            len: 32 * 1024 + 1
        })
    );
}

#[test]
fn every_truncation_is_total() {
    // No prefix panics. The only prefixes that validate are the two that end
    // on a TLV boundary after every required TLV (IML at 256..268) is in:
    // 268 (before the PNVM TLV) and 464 (before the debug TLV).
    let ok: Vec<usize> = (0..FIXTURE.len())
        .filter(|&n| validate(&FIXTURE[..n]).is_ok())
        .collect();
    assert_eq!(ok, vec![268, 464]);
}

/// Insert `bytes` at `at` and rewrite the listed length fields (each at a
/// TLV's length offset, i.e. its header + 4) with new values.
fn with_insert(at: usize, bytes: &[u8], lens: &[(usize, u32)]) -> Vec<u8> {
    let mut v = FIXTURE[..at].to_vec();
    v.extend_from_slice(bytes);
    v.extend_from_slice(&FIXTURE[at..]);
    for &(off, len) in lens {
        put32(&mut v, off, len);
    }
    v
}

#[test]
fn pnvm_stream_is_validated_to_its_end() {
    // Relay 511's case: after the last valid block, a PNVM_SKU claiming
    // 0xffff_ffff bytes, with PNVM_DATA (length at 272) grown to hold its
    // header. The outer TLV is well framed; the inner one overruns.
    let v = with_insert(464, &[0x40, 0, 0, 0, 0xff, 0xff, 0xff, 0xff], &[(272, 196)]);
    assert_eq!(
        validate(&v),
        Err(UcodeError::TlvOverrun {
            at: 464,
            ty: 64,
            len: 0xffff_ffff
        })
    );
    // selection of an earlier, valid SKU refuses too: it checks the whole stream first
    let span = Span { off: 276, len: 196 };
    assert_eq!(
        pnvm_select(&v, span, [1, 0, 0], 0x048, 0x113),
        Err(PnvmError::Tlv(UcodeError::TlvOverrun {
            at: 464,
            ty: 64,
            len: 0xffff_ffff
        }))
    );
    assert!(pnvm_blocks(&v, span, |_| {}).is_err());
}

#[test]
fn pnvm_fixed_lengths() {
    // PNVM_SKU (at 276, length at 280) grown to 16 bytes
    let v = with_insert(296, &[0; 4], &[(280, 16), (272, 192)]);
    assert_eq!(
        validate(&v),
        Err(UcodeError::BadTlvLen {
            at: 276,
            ty: 64,
            len: 16
        })
    );
    // PNVM_VERSION (at 356, length at 360) grown to 8 bytes
    let v = with_insert(368, &[0; 4], &[(360, 8), (272, 192)]);
    assert_eq!(
        validate(&v),
        Err(UcodeError::BadTlvLen {
            at: 356,
            ty: 62,
            len: 8
        })
    );
    // HW_TYPE (at 296, length at 300): 12 bytes, the pinned image's form, is accepted
    let v = with_insert(308, &[0, 0, 0, 0, 1, 0, 0, 0], &[(300, 12), (272, 196)]);
    assert!(validate(&v).is_ok());
    // ... 8 bytes is not
    let v = with_insert(308, &[0; 4], &[(300, 8), (272, 192)]);
    assert_eq!(
        validate(&v),
        Err(UcodeError::BadTlvLen {
            at: 296,
            ty: 58,
            len: 8
        })
    );
}

#[test]
fn pnvm_structure() {
    // a TLV before the first PNVM_SKU
    let mut b = FIXTURE;
    put32(&mut b, 276, 0x99);
    assert_eq!(
        validate(&b),
        Err(UcodeError::PnvmOrphanTlv { at: 276, ty: 0x99 })
    );
    // the last block's HW_TYPE (at 436) turned into an unknown TLV: no HW type
    let mut b = FIXTURE;
    put32(&mut b, 436, 0x99);
    assert_eq!(
        validate(&b),
        Err(UcodeError::PnvmBlockIncomplete { sku_at: 416 })
    );
    // the last block's only chunk (at 448) turned into an unknown TLV: no chunk
    let mut b = FIXTURE;
    put32(&mut b, 448, 0x99);
    assert_eq!(
        validate(&b),
        Err(UcodeError::PnvmBlockIncomplete { sku_at: 416 })
    );
    // the fixture itself: three blocks
    assert_eq!(pnvm_check(&FIXTURE, Span { off: 276, len: 188 }), Ok(3));
}
