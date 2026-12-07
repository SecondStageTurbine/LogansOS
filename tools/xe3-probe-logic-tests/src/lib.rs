// SPDX-License-Identifier: MPL-2.0
//! Host KATs for OT-128 G1's pure logic, `kernel/src/drivers/xe3/probe_logic.rs`,
//! mounted through `#[path]` so these run the exact code the kernel runs.
//!
//! The oracles are independent of the code under test: BAR dwords laid out by
//! hand from the PCI Local Bus 3.0 BAR encoding (bit 0 I/O; bits 2:1 type, 2 =
//! 64-bit; bit 3 prefetchable), PMCSR bits 1:0, the capability IDs from the
//! spec's table, and the Panther Lake IDs copied from
//! `include/drm/intel/pciids.h:871`-`:884` at Linux `292ac9b693fa`.

#![allow(dead_code)]

#[path = "../../../kernel/src/drivers/xe3/probe_logic.rs"]
mod probe_logic;

#[cfg(test)]
mod tests {
    use super::probe_logic::*;

    #[test]
    fn panther_lake_ids_are_pciids_h() {
        assert_eq!(
            PTL_IDS,
            [
                0xB080, 0xB081, 0xB082, 0xB083, 0xB084, 0xB085, 0xB086, 0xB087, 0xB08F, 0xB090,
                0xB0A0, 0xB0A1, 0xB0B0
            ]
        );
        assert!(is_ptl(DEVICE_PTL_B0A0));
        assert!(!is_ptl(0xB088) && !is_ptl(0xFD80) && !is_ptl(0x1111));
    }

    #[test]
    fn capability_ids_are_the_spec_table() {
        assert_eq!(
            [CAP_PM, CAP_MSI, CAP_PCIE, CAP_MSIX],
            [0x01, 0x05, 0x10, 0x11]
        );
    }

    #[test]
    fn slot_and_class() {
        assert_eq!(SLOT, (0, 2, 0));
        assert_eq!(CLASS_DISPLAY, 0x03);
        assert_eq!(VENDOR_INTEL, 0x8086);
    }

    #[test]
    fn bar_64bit_memory() {
        // lo: base 0x6000_0000, bits 2:1 = 2 (64-bit), bit 3 clear.
        assert_eq!(
            bar(0x6000_0004, 0x0000_0040),
            Bar {
                is_io: false,
                is64: true,
                prefetch: false,
                base: 0x40_6000_0000
            }
        );
        // Prefetchable 64-bit.
        assert_eq!(
            bar(0x8000_000C, 0x1),
            Bar {
                is_io: false,
                is64: true,
                prefetch: true,
                base: 0x1_8000_0000
            }
        );
    }

    #[test]
    fn bar_32bit_memory_ignores_the_high_dword() {
        assert_eq!(
            bar(0xFD00_0008, 0xFFFF_FFFF),
            Bar {
                is_io: false,
                is64: false,
                prefetch: true,
                base: 0xFD00_0000
            }
        );
    }

    #[test]
    fn bar_io() {
        assert_eq!(
            bar(0x0000_C001, 0),
            Bar {
                is_io: true,
                is64: false,
                prefetch: false,
                base: 0xC000
            }
        );
    }

    #[test]
    fn power_states() {
        assert_eq!(
            [0u16, 1, 2, 3, 0x0103].map(power_state),
            ["D0", "D1", "D2", "D3hot", "D3hot"]
        );
    }

    #[test]
    fn outcomes() {
        assert_eq!(outcome(false, false), "absent");
        assert_eq!(outcome(false, true), "absent");
        assert_eq!(outcome(true, true), "identified_ptl");
        assert_eq!(outcome(true, false), "identified_other");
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
