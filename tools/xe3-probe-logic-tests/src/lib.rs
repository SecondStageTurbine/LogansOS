// SPDX-License-Identifier: MPL-2.0
//! Host KATs for OT-128 G1's pure logic, `kernel/src/drivers/xe3/probe_logic.rs`,
//! mounted through `#[path]` so these run the exact code the kernel runs.
//!
//! The oracles are independent of the code under test: register values laid
//! out by hand from the field positions in Linux's `xe` headers at
//! `292ac9b693fa` (`GMD_ID` 31:22 / 21:14 / 5:0; `GGC` GMS 15:8, GGMS 7:6;
//! `DSMBASE` 63:20), the stolen-size table in `xe_ttm_stolen_mgr.c:132`-`:139`,
//! and the offsets copied from the headers' lines, not from the module.

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/xe3/probe_logic.rs"]
mod probe_logic;

#[cfg(test)]
mod tests {
    use super::probe_logic::*;

    #[test]
    fn offsets_are_the_headers() {
        // regs/xe_gt_regs.h:38 GMD_ID 0xd8c; :16 MEDIA_GT_GSI_OFFSET 0x380000;
        // :648 FORCEWAKE_ACK_GT 0x130044; regs/xe_regs.h:35 GGC 0x108040;
        // :39 DSMBASE 0x1080C0 (64-bit, two dwords).
        let offs: Vec<u32> = READS.iter().map(|&(_, o)| o).collect();
        assert_eq!(
            offs,
            [0xd8c, 0x380d8c, 0x130044, 0x108040, 0x1080c0, 0x1080c4]
        );
        assert!(offs.iter().all(|&o| o % 4 == 0 && o < ROOT_TILE_BYTES));
        assert_eq!(ROOT_TILE_BYTES, 0x100_0000);
    }

    #[test]
    fn gmd_id_fields() {
        // Xe3 30.00 rev 0: arch 30 << 22.
        assert_eq!(
            gmd_id(0x0780_0000),
            GmdId {
                arch: 30,
                release: 0,
                revid: 0
            }
        );
        // 30.01 rev 3: + 1 << 14 + 3.
        assert_eq!(
            gmd_id(0x0780_4003),
            GmdId {
                arch: 30,
                release: 1,
                revid: 3
            }
        );
        // Bits 13:6 belong to no field.
        assert_eq!(
            gmd_id(0x0780_3FC0),
            GmdId {
                arch: 30,
                release: 0,
                revid: 0
            }
        );
        assert_eq!(
            gmd_id(u32::MAX),
            GmdId {
                arch: 0x3ff,
                release: 0xff,
                revid: 0x3f
            }
        );
    }

    #[test]
    fn ggc_fields_and_stolen_size() {
        // GGMS 0x3 (bits 7:6 = 0xC0), GMS 0xF0 (bits 15:8).
        assert_eq!(ggc(0xF0C0), Ggc { ggms: 3, gms: 0xF0 });
        assert_eq!(stolen_bytes(0xF0), Some(4 << 20));
        assert_eq!(stolen_bytes(0xFE), Some(15 * (4 << 20)));
        assert_eq!(stolen_bytes(0x00), Some(0));
        assert_eq!(stolen_bytes(0x04), Some(128 << 20));
        assert_eq!(stolen_bytes(0x05), None);
        assert_eq!(stolen_bytes(0xEF), None);
        assert_eq!(stolen_bytes(0xFF), None);
    }

    #[test]
    fn dsm_base_drops_the_low_20_bits() {
        assert_eq!(dsm_base(0x7C80_1234, 0x1), 0x1_7C80_0000);
        assert_eq!(dsm_base(0x000F_FFFF, 0), 0);
    }

    #[test]
    fn power_states() {
        assert_eq!(
            [0u16, 1, 2, 3, 0x8103].map(power_state),
            ["D0", "D1", "D2", "D3", "D3"]
        );
    }

    #[test]
    fn panther_lake_ids() {
        assert!(is_ptl(0xB0A0));
        assert!(is_ptl(0xB080) && is_ptl(0xB08F) && is_ptl(0xB0B0));
        assert!(!is_ptl(0xB088) && !is_ptl(0x1234) && !is_ptl(0xFD80));
        assert_eq!(PTL_IDS.len(), 13);
    }

    #[test]
    fn mmio_skip_order() {
        const DECODE: u16 = 0x2;
        assert_eq!(mmio_skip(false, DECODE, Some(0), true), Some("not_ptl"));
        assert_eq!(
            mmio_skip(true, DECODE, Some(0), false),
            Some("bar0_not_mem")
        );
        assert_eq!(mmio_skip(true, 0, Some(0), true), Some("decode_off"));
        assert_eq!(mmio_skip(true, DECODE, Some(3), true), Some("not_d0"));
        assert_eq!(mmio_skip(true, DECODE, None, true), None);
        assert_eq!(mmio_skip(true, DECODE | 0x4, Some(0), true), None);
    }

    #[test]
    fn decoded_lines_are_exact() {
        let raw = [0x0780_4003, u32::MAX, 0x0001_0001, 0xF0C0, 0x7C80_0000, 0x1];
        let mut got = Vec::new();
        decoded_lines(&raw, |l| got.push(l.to_string()));
        assert_eq!(
            got,
            [
                "xe: gmd_id gt=primary raw=0x07804003 arch=30 release=1 rev=3 allones=0",
                "xe: gmd_id gt=media raw=0xffffffff arch=1023 release=255 rev=63 allones=1",
                "xe: forcewake_ack_gt raw=0x00010001 allones=0",
                "xe: ggc raw=0x0000f0c0 ggms=0x3 gtt_8mib=1 gms=0xf0 stolen_mib=4",
                "xe: dsmbase raw_lo=0x7c800000 raw_hi=0x00000001 base=0x17c800000",
            ]
        );
    }

    #[test]
    fn an_invalid_gms_says_so() {
        let raw = [0, 0, 0, 0x0500, 0, 0];
        let mut got = Vec::new();
        decoded_lines(&raw, |l| got.push(l.to_string()));
        assert_eq!(
            got[3],
            "xe: ggc raw=0x00000500 ggms=0x0 gtt_8mib=0 gms=0x5 stolen_mib=invalid"
        );
    }

    #[test]
    fn line_truncates_on_a_char_boundary() {
        use core::fmt::Write;
        let mut l = Line::new();
        for _ in 0..80 {
            let _ = l.write_str("é");
        }
        assert_eq!(l.as_str().len(), 160);
        let _ = l.write_str("x");
        assert_eq!(l.as_str().len(), 160);
    }
}
