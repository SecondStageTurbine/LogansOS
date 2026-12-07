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

    /// Relay 745 item 2: the PM capability is 8 bytes (PCI PM 1.2 §3.2), so its
    /// header must sit at or below 0xF8. A header at 0xFC (the last aligned
    /// capability slot) would put PMCSR at 0x100, past configuration space;
    /// unchecked `u8` addition wraps it to 0x00, the vendor ID.
    #[test]
    fn pm_capability_extent() {
        assert_eq!(pm_csr_offset(0xFC), None);
        assert_eq!(pm_csr_offset(0xF8), Some(0xFC));
        assert_eq!(pm_csr_offset(0x40), Some(0x44));
        assert_eq!(pm_csr_offset(0xD0), Some(0xD4));
        // Below the capability area, or not dword-aligned: malformed.
        assert_eq!(pm_csr_offset(0x3C), None);
        assert_eq!(pm_csr_offset(0x00), None);
        assert_eq!(pm_csr_offset(0x42), None);
        assert_eq!(pm_csr_offset(0xFF), None);
        // Every accepted offset keeps the whole capability inside 0x00..=0xFF.
        for cap in 0u8..=255 {
            if let Some(off) = pm_csr_offset(cap) {
                assert_eq!(off, cap + 4);
                assert!(u16::from(cap) + u16::from(PM_CAP_LEN) <= 0x100);
            }
        }
    }

    #[test]
    fn header_type_zero_only() {
        assert!(is_type0(0x00));
        assert!(is_type0(0x80)); // multi-function, type 0
        assert!(!is_type0(0x01)); // PCI-to-PCI bridge
        assert!(!is_type0(0x81));
        assert!(!is_type0(0x02)); // CardBus
    }

    #[test]
    fn outcomes() {
        assert_eq!(outcome(false, false), "absent");
        assert_eq!(outcome(false, true), "absent");
        assert_eq!(outcome(true, true), "identified_ptl");
        assert_eq!(outcome(true, false), "identified_other");
        assert_eq!(OUTCOME_UNSUPPORTED_HEADER, "unsupported_header");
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
