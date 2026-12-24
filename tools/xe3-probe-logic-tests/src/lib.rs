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

    /// A config space laid out by hand, recording every offset read (relay
    /// 752 item 2: the read order, not only the predicates).
    struct Stub {
        space: [u8; 256],
        reads: Vec<u8>,
    }

    impl Stub {
        fn new(header_type: u8) -> Self {
            let mut space = [0u8; 256];
            // 00:02.0 as the review's case: 8086:B0A0, class 030000.
            space[0x00..0x04].copy_from_slice(&[0x86, 0x80, 0xA0, 0xB0]);
            space[0x04..0x06].copy_from_slice(&[0x07, 0x04]); // COMMAND 0x0407
            space[0x06..0x08].copy_from_slice(&[0x10, 0x00]); // STATUS 0x0010
            space[0x0B] = 0x03;
            space[0x0E] = header_type;
            // BAR0: 64-bit memory, base 0x4_1000_0000 (lo 0x1000_0004, hi 0x4).
            space[0x10..0x14].copy_from_slice(&[0x04, 0x00, 0x00, 0x10]);
            space[0x14..0x18].copy_from_slice(&[0x04, 0x00, 0x00, 0x00]);
            // BAR2: 32-bit prefetchable memory, base 0x8000_0000.
            space[0x18..0x1C].copy_from_slice(&[0x08, 0x00, 0x00, 0x80]);
            space[0x1C..0x20].copy_from_slice(&[0xEE, 0xEE, 0xEE, 0xEE]);
            // Subsystem 1234:5678 for type 0; for type 1 these bytes are the
            // bridge's own fields, which the probe must not read as IDs.
            space[0x2C..0x30].copy_from_slice(&[0x34, 0x12, 0x78, 0x56]);
            Stub {
                space,
                reads: Vec::new(),
            }
        }
    }

    impl ConfigRead for Stub {
        fn read16(&mut self, off: u8) -> u16 {
            self.reads.push(off);
            let o = off as usize;
            u16::from_le_bytes([self.space[o], self.space[o + 1]])
        }
        fn read32(&mut self, off: u8) -> u32 {
            self.reads.push(off);
            let o = off as usize;
            u32::from_le_bytes([
                self.space[o],
                self.space[o + 1],
                self.space[o + 2],
                self.space[o + 3],
            ])
        }
    }

    #[test]
    fn non_type0_header_reads_only_command_and_status() {
        // Type 1 (bridge), type 1 multi-function, type 2 (CardBus), and a
        // reserved type: no subsystem, BAR or other type-0 offset is read.
        for ht in [0x01u8, 0x81, 0x02, 0x7F] {
            let mut c = Stub::new(ht);
            let h = read_header(&mut c, ht);
            assert_eq!(c.reads, vec![0x04, 0x06], "header_type {ht:#04x}");
            assert_eq!(h.command, 0x0407);
            assert_eq!(h.status, 0x0010);
            assert_eq!(h.type0, None);
        }
    }

    #[test]
    fn type0_header_reads_subsystem_then_bars() {
        for ht in [0x00u8, 0x80] {
            let mut c = Stub::new(ht);
            let h = read_header(&mut c, ht);
            // BAR0 is 64-bit, so its upper dword (0x14) is read; BAR2 is
            // 32-bit, so 0x1C isn't.
            assert_eq!(c.reads, vec![0x04, 0x06, 0x2C, 0x2E, 0x10, 0x14, 0x18]);
            assert_eq!(
                h.type0,
                Some(Type0 {
                    subsys_vendor: 0x1234,
                    subsys_id: 0x5678,
                    bars: [(0, 0x1000_0004, 0x4), (2, 0x8000_0008, 0)],
                })
            );
        }
    }
}
