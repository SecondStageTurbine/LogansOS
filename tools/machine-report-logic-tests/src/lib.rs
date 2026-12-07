// SPDX-License-Identifier: MPL-2.0
//! Host KATs for OT-128 T0b's pure logic, `kernel/src/machine_report_logic.rs`,
//! mounted through `#[path]` so these run the exact code the kernel and libneo
//! run.
//!
//! The oracles are independent of the code under test:
//! - a `SYS_MACHINE_REPORT` record laid out by hand from the module's table;
//! - CPUID and XCR0 values whose bit positions come from the Intel SDM
//!   (vol. 2A, CPUID; vol. 1 §13.3, XCR0). Leaf 1 ECX `0xfed8320b`, leaf 7.1
//!   EAX `0x1c00` and XCR0 `0x7` are what QEMU's `-cpu max` reported in the
//!   OT-128 C0 scenario's log.

#![allow(dead_code)]

#[path = "../../../kernel/src/machine_report_logic.rs"]
mod machine_report_logic;

#[cfg(test)]
mod tests {
    use super::machine_report_logic::*;

    /// 31 GiB usable, 27.5 GiB free, AVX2 + AVX-VNNI, 16 CPUs, bandwidth
    /// 90,000 MB/s, no GPU.
    #[rustfmt::skip]
    const RECORD: [u8; 40] = [
        0x01, 0x00, 0x00, 0x00,                         // version 1
        0x03, 0x00, 0x00, 0x00,                         // AVX2 | AVX-VNNI
        0x00, 0x00, 0x00, 0xC0, 0x07, 0x00, 0x00, 0x00, // 0x7_C000_0000 = 31 GiB
        0x00, 0x00, 0x00, 0xE0, 0x06, 0x00, 0x00, 0x00, // 0x6_E000_0000 = 27.5 GiB
        0x10, 0x00, 0x00, 0x00,                         // 16 CPUs
        0x90, 0x5F, 0x01, 0x00,                         // 0x15F90 = 90,000 MB/s
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // no GPU
    ];

    fn report() -> MachineReport {
        MachineReport {
            features: FEATURE_AVX2 | FEATURE_AVX_VNNI,
            ram_usable_bytes: 31 << 30,
            free_bytes: 55 << 29,
            cores_online: 16,
            bandwidth_mbps: 90_000,
            usable_gpu_bytes: 0,
        }
    }

    #[test]
    fn encode_matches_the_hand_laid_record() {
        assert_eq!(encode(&report()), RECORD);
    }

    #[test]
    fn decode_reads_the_hand_laid_record() {
        assert_eq!(decode(&RECORD), Some(report()));
    }

    #[test]
    fn decode_refuses_a_wrong_length() {
        assert_eq!(decode(&RECORD[..39]), None);
        let mut long = [0u8; 41];
        long[..40].copy_from_slice(&RECORD);
        assert_eq!(decode(&long), None);
    }

    #[test]
    fn decode_refuses_another_version() {
        let mut r = RECORD;
        r[0] = 2;
        assert_eq!(decode(&r), None);
        r[0] = 0;
        assert_eq!(decode(&r), None);
    }

    #[test]
    fn decode_refuses_an_undefined_feature_bit() {
        let mut r = RECORD;
        r[4] = 0x13; // bit 4 is not defined in version 1
        assert_eq!(decode(&r), None);
        let mut r = RECORD;
        r[7] = 0x80;
        assert_eq!(decode(&r), None);
    }

    const OSXSAVE_AVX: u32 = (1 << 27) | (1 << 28);

    /// A Panther Lake-like client: AVX2 and AVX-VNNI, no AVX-512, no AMX.
    fn client() -> CpuidRegs {
        CpuidRegs {
            max_leaf: 0x23,
            leaf1_ecx: OSXSAVE_AVX,
            leaf7_eax: 1,
            leaf7_ebx: 1 << 5,
            leaf7_ecx: 0,
            leaf7_edx: 0,
            leaf7_1_eax: 1 << 4,
            xcr0: 0x7,
        }
    }

    #[test]
    fn a_client_part_has_avx2_and_avx_vnni() {
        assert_eq!(usable_features(&client()), FEATURE_AVX2 | FEATURE_AVX_VNNI);
    }

    #[test]
    fn qemu_max_as_logged_has_avx2_but_no_avx_vnni() {
        let r = CpuidRegs {
            leaf1_ecx: 0xfed8_320b,
            leaf7_1_eax: 0x1c00,
            ..client()
        };
        assert_eq!(usable_features(&r), FEATURE_AVX2);
    }

    #[test]
    fn nothing_without_osxsave() {
        let r = CpuidRegs {
            leaf1_ecx: 1 << 28,
            xcr0: 0,
            ..client()
        };
        assert_eq!(usable_features(&r), 0);
    }

    #[test]
    fn nothing_without_leaf_7() {
        let r = CpuidRegs {
            max_leaf: 6,
            ..client()
        };
        assert_eq!(usable_features(&r), 0);
    }

    #[test]
    fn avx_state_off_in_xcr0_turns_off_avx2_and_vnni() {
        let r = CpuidRegs {
            xcr0: 0x3,
            ..client()
        };
        assert_eq!(usable_features(&r), 0);
    }

    #[test]
    fn avx2_needs_the_avx_bit_too() {
        let r = CpuidRegs {
            leaf1_ecx: 1 << 27,
            ..client()
        };
        assert_eq!(usable_features(&r), 0);
    }

    #[test]
    fn avx_vnni_needs_subleaf_1() {
        let r = CpuidRegs {
            leaf7_eax: 0,
            ..client()
        };
        assert_eq!(usable_features(&r), FEATURE_AVX2);
    }

    /// A server part: AVX-512 F + VNNI and AMX-INT8 reported.
    fn server() -> CpuidRegs {
        CpuidRegs {
            leaf7_ebx: (1 << 5) | (1 << 16),
            leaf7_ecx: 1 << 11,
            leaf7_edx: 1 << 25,
            leaf7_1_eax: 0,
            ..client()
        }
    }

    #[test]
    fn avx512_and_amx_count_only_with_their_xcr0_state() {
        // XCR0 = x87 | SSE | AVX only (the kernel hasn't enabled the rest).
        assert_eq!(usable_features(&server()), FEATURE_AVX2);
        // + opmask, ZMM_Hi256, Hi16_ZMM.
        let r = CpuidRegs {
            xcr0: 0xE7,
            ..server()
        };
        assert_eq!(usable_features(&r), FEATURE_AVX2 | FEATURE_AVX512_VNNI);
        // + XTILECFG, XTILEDATA.
        let r = CpuidRegs {
            xcr0: 0x6_00E7,
            ..server()
        };
        assert_eq!(usable_features(&r), FEATURES_ALL & !FEATURE_AVX_VNNI);
        // Only one of the two AMX bits: no AMX.
        let r = CpuidRegs {
            xcr0: 0x2_00E7,
            ..server()
        };
        assert_eq!(usable_features(&r), FEATURE_AVX2 | FEATURE_AVX512_VNNI);
    }

    #[test]
    fn avx512_vnni_needs_avx512f() {
        let r = CpuidRegs {
            leaf7_ebx: 1 << 5,
            xcr0: 0xE7,
            ..server()
        };
        assert_eq!(usable_features(&r), FEATURE_AVX2);
    }

    #[test]
    fn the_feature_bits_match_tier_core() {
        // tier-core's CpuFeatures: AVX2 1, AVX_VNNI 2, AVX512_VNNI 4, AMX_INT8 8.
        assert_eq!(
            [
                FEATURE_AVX2,
                FEATURE_AVX_VNNI,
                FEATURE_AVX512_VNNI,
                FEATURE_AMX_INT8
            ],
            [1, 2, 4, 8]
        );
    }
}
