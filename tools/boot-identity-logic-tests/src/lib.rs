// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/drivers/fb/identity_logic.rs` (OT-123): the `cpu:` and
//! `fb:` boot-identity lines.
//!
//! Oracles written out by hand, not computed from the code under test:
//! - the AMD A8-6410's CPUID words, copied from the raw InstLatx64 dump
//!   `AuthenticAMD/AuthenticAMD0730F01_K16_Beema_CPUID.txt`
//!   (github.com/InstLatx64/InstLatx64 at `17be9a9`), EAX-EBX-ECX-EDX:
//!   `00000000: 0000000D-68747541-444D4163-69746E65`,
//!   `00000001: 00730F01-00040800-7ED8220B-178BFBFF`,
//!   `00000007: 00000000-00000008-00000000-00000000`,
//!   `80000007: 00000000-00000001-00002800-000033D9`;
//!   decoded by hand in docs/THINK-2026-12-04-lenovo-80e3-bringup.md §1.6;
//! - the Lenovo 80E3's GOP mode from Linux probe logs
//!   (`efifb: mode is 1366x768x32, linelength=5632`, x8r8g8b8).

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/fb/identity_logic.rs"]
mod boot_identity_logic;
#[path = "../../../kernel/src/drivers/fb/present_logic.rs"]
mod present_logic;

/// The present blit's row copy (lost keys, 2026-12-06): one byte copy per
/// row writes exactly what the old per-pixel loop wrote, clipping included.
#[cfg(test)]
mod present_row_tests {
    use super::present_logic::{copy_row, row_copy_px};

    /// The old loop, as `PresentTarget::copy_row_px` had it, over a byte row:
    /// each pixel rebuilt from its little-endian bytes and stored as a
    /// little-endian `u32`.
    fn old_copy(row: &mut [u8], width: usize, dst_x: usize, src: &[u8]) {
        if dst_x >= width {
            return;
        }
        let px = (src.len() / 4).min(width - dst_x);
        for i in 0..px {
            let v =
                u32::from_le_bytes([src[i * 4], src[i * 4 + 1], src[i * 4 + 2], src[i * 4 + 3]]);
            row[(dst_x + i) * 4..(dst_x + i) * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    }

    /// A row of `width` pixels whose bytes count up from `seed`.
    fn row_of(width: usize, seed: u8) -> Vec<u8> {
        (0..width * 4).map(|i| seed.wrapping_add(i as u8)).collect()
    }

    #[test]
    fn a_hand_laid_row() {
        // Width 3, two source pixels at pixel 1: bytes 4..12 take them,
        // pixel 0 is untouched.
        let mut row = [0xEE; 12];
        let src = [0x11, 0x22, 0x33, 0x44, 0xAA, 0xBB, 0xCC, 0xDD];
        assert_eq!(copy_row(&mut row, 3, 1, &src), 2);
        assert_eq!(
            row,
            [
                0xEE, 0xEE, 0xEE, 0xEE, 0x11, 0x22, 0x33, 0x44, 0xAA, 0xBB, 0xCC, 0xDD
            ]
        );
    }

    #[test]
    fn clipping_is_the_old_loop_s() {
        // Off the row, at its last pixel, past its end, and partial pixels.
        assert_eq!(row_copy_px(4, 4, 16), 0);
        assert_eq!(row_copy_px(4, 9, 16), 0);
        assert_eq!(row_copy_px(4, 3, 16), 1);
        assert_eq!(row_copy_px(4, 0, 16), 4);
        assert_eq!(row_copy_px(4, 0, 15), 3);
        assert_eq!(row_copy_px(4, 1, 3), 0);
        assert_eq!(row_copy_px(1920, 0, 1920 * 4), 1920);
    }

    #[test]
    fn every_offset_and_length_matches_the_old_loop() {
        for width in [1usize, 2, 3, 7, 16, 33] {
            for dst_x in 0..width + 2 {
                for src_len in 0..(width * 4 + 9) {
                    let src = row_of(src_len.div_ceil(4).max(1), 0x40);
                    let src = &src[..src_len];
                    let mut old = row_of(width, 0x90);
                    let mut new = old.clone();
                    old_copy(&mut old, width, dst_x, src);
                    copy_row(&mut new, width, dst_x, src);
                    assert_eq!(old, new, "width {width} dst_x {dst_x} src_len {src_len}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::boot_identity_logic::*;

    fn a8_6410() -> CpuWords {
        CpuWords {
            leaf0: [0x0000_000D, 0x6874_7541, 0x6974_6E65, 0x444D_4163],
            leaf1: [0x0073_0F01, 0x7ED8_220B, 0x178B_FBFF],
            leaf7_ebx: Some(0x0000_0008),
            ext7_edx: Some(0x0000_33D9),
        }
    }

    #[test]
    fn signatures() {
        // A8-6410: base family F + ext 7 = 0x16; model ext 3, base 0 = 0x30.
        assert_eq!(signature(0x0073_0F01), (0x16, 0x30, 1));
        // An Intel family-6 part: model ext 9, base E = 0x9E, stepping 0xA.
        assert_eq!(signature(0x0009_06EA), (6, 0x9E, 0xA));
        // Family 5: the extended model is not added.
        assert_eq!(signature(0x0001_0543), (5, 4, 3));
    }

    #[test]
    fn the_a8_6410_line() {
        assert_eq!(
            CpuLine(a8_6410()).to_string(),
            "cpu: vendor=AuthenticAMD family=0x16 model=0x30 stepping=1 maxleaf=0xd \
             x2apic=0 tsc-deadline=0 rdrand=1 xsave=1 avx=1 avx2=0 smep=0 smap=0 rdseed=0 invtsc=1"
        );
    }

    #[test]
    fn missing_leaves_are_named() {
        let w = CpuWords {
            leaf0: [1, 0x756E_6547, 0x4965_6E69, 0x6C65_746E],
            leaf1: [0x0000_0633, 0, 0],
            leaf7_ebx: None,
            ext7_edx: None,
        };
        assert_eq!(
            CpuLine(w).to_string(),
            "cpu: vendor=GenuineIntel family=0x6 model=0x3 stepping=3 maxleaf=0x1 \
             x2apic=0 tsc-deadline=0 rdrand=0 xsave=0 avx=0 leaf7=none invtsc=?"
        );
    }

    fn lenovo_gop() -> FbMode {
        FbMode {
            width: 1366,
            height: 768,
            pitch: 5632,
            bpp: 32,
            red: (8, 16),
            green: (8, 8),
            blue: (8, 0),
        }
    }

    #[test]
    fn the_lenovo_gop_line() {
        assert!(lenovo_gop().is_xrgb8888());
        assert_eq!(
            FbLine(lenovo_gop()).to_string(),
            "fb: 1366x768 pitch=5632 (1408 px) bpp=32 r=8@16 g=8@8 b=8@0 layout=xrgb8888"
        );
    }

    #[test]
    fn an_rgb_layout_is_called_out() {
        let m = FbMode {
            red: (8, 0),
            blue: (8, 16),
            ..lenovo_gop()
        };
        assert!(!m.is_xrgb8888());
        assert!(
            FbLine(m)
                .to_string()
                .ends_with("layout=OTHER (colours will be wrong; we draw xrgb8888)")
        );
    }

    #[test]
    fn a_24_bpp_mode_is_not_ours() {
        let m = FbMode {
            bpp: 24,
            pitch: 4098,
            ..lenovo_gop()
        };
        assert!(!m.is_xrgb8888());
        assert!(
            FbLine(m)
                .to_string()
                .contains("pitch=4098 (1366 px) bpp=24")
        );
    }

    /// Review #140, item 2: the boot ordering itself. A 24- or 16-bpp mode is
    /// recorded, then shown with its refusal, and only then refused; a 32-bpp
    /// mode records and goes on. `fb::init` runs exactly this plan.
    #[test]
    fn an_unsupported_depth_is_shown_before_the_boot_stops() {
        use InitStep::*;
        for bpp in [8u16, 15, 16, 24] {
            assert_eq!(
                init_plan(bpp),
                &[RecordMode, ShowRefusal, Refuse],
                "bpp={bpp}"
            );
        }
        assert_eq!(init_plan(32), &[RecordMode, Continue]);
    }

    #[test]
    fn the_refusal_line() {
        let m = FbMode {
            bpp: 24,
            pitch: 4098,
            ..lenovo_gop()
        };
        let mut buf = LineBuf::new();
        use core::fmt::Write as _;
        write!(buf, "{}", RefusalLine(m)).unwrap();
        assert_eq!(
            buf.as_str(),
            "fb: REFUSED bpp=24 - this kernel draws 32-bpp only; boot stops here"
        );
    }

    /// The refusal is drawn at any depth: a lit pixel is 0xFF in every byte
    /// of the pixel, an unlit one 0x00, and nothing outside the glyph cell is
    /// written. Hand-laid: a 24-bpp framebuffer 8 pixels (24 bytes) wide with
    /// 8 bytes of padding per row (pitch 32), glyph row 0 = 0b1010_0000.
    #[test]
    fn text_is_drawn_byte_wise_at_24_bpp() {
        let m = FbMode {
            width: 8,
            height: 16,
            pitch: 32,
            bpp: 24,
            ..lenovo_gop()
        };
        let mut glyph = [0u8; 16];
        glyph[0] = 0b1010_0000;
        let mut fb = vec![0x55u8; 32 * 16];
        draw_text(m, 0, "A", |_| glyph, |at, v| fb[at] = v);
        // Row 0: pixel 0 lit (bytes 0-2), pixel 1 dark (3-5), pixel 2 lit
        // (6-8), pixels 3-7 dark (9-23); bytes 24-31 are pitch padding.
        assert_eq!(&fb[0..3], &[0xFF; 3]);
        assert_eq!(&fb[3..6], &[0x00; 3]);
        assert_eq!(&fb[6..9], &[0xFF; 3]);
        assert_eq!(&fb[9..24], &[0x00; 15]);
        assert_eq!(&fb[24..32], &[0x55; 8]);
        // Rows 1-15 are dark across the cell, padding untouched.
        for y in 1..16 {
            assert_eq!(&fb[y * 32..y * 32 + 24], &[0x00; 24], "row {y}");
            assert_eq!(&fb[y * 32 + 24..y * 32 + 32], &[0x55; 8], "row {y}");
        }
    }

    /// Text past the right edge is clipped by whole characters, and 16 bpp
    /// writes two bytes per pixel.
    #[test]
    fn text_is_clipped_and_16_bpp_is_two_bytes() {
        let m = FbMode {
            width: 8,
            height: 16,
            pitch: 16,
            bpp: 16,
            ..lenovo_gop()
        };
        let mut writes = Vec::new();
        draw_text(m, 0, "AB", |_| [0xFF; 16], |at, v| writes.push((at, v)));
        // One character (8 px wide screen), 16 rows x 8 px x 2 bytes.
        assert_eq!(writes.len(), 16 * 8 * 2);
        assert!(writes.iter().all(|&(at, v)| at < 16 * 16 && v == 0xFF));
    }

    #[test]
    fn a_line_buffer_cuts_at_its_capacity() {
        use core::fmt::Write as _;
        let mut buf = LineBuf::new();
        for _ in 0..20 {
            write!(buf, "0123456789").unwrap();
        }
        assert_eq!(buf.as_str().len(), 160);
        let mut buf = LineBuf::new();
        write!(buf, "{}", "x".repeat(159)).unwrap();
        write!(buf, "é").unwrap(); // two bytes: does not fit, cut whole
        assert_eq!(buf.as_str().len(), 159);
    }
}
