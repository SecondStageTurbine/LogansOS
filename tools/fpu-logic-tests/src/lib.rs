// SPDX-License-Identifier: MPL-2.0
//! Host KATs for `kernel/src/arch/x86_64/fpu_logic.rs`: the XSAVE area size.
//!
//! The real module is mounted through `#[path]`, so these tests exercise the
//! exact code the kernel runs. The component offsets and sizes are written
//! out by hand from the Intel SDM Vol. 1, 13.4 ("XSAVE Area") / table
//! "Offsets and Sizes of State Components" (standard format): AVX (YMM_Hi128)
//! 256 bytes at 576; AVX-512 opmask 64 at 1088, ZMM_Hi256 512 at 1152,
//! Hi16_ZMM 1024 at 1664; PKRU 8 at 2688. Not computed from the code under
//! test.

#![allow(dead_code)]

#[path = "../../../kernel/src/arch/x86_64/fpu_logic.rs"]
mod fpu_logic;

#[cfg(test)]
mod tests {
    use super::fpu_logic::{Component, XSAVE_LEGACY_AND_HEADER, ebx_understated, xsave_area_size};

    const AVX: Component = Component {
        size: 256,
        offset: 576,
    };
    const OPMASK: Component = Component {
        size: 64,
        offset: 1088,
    };
    const ZMM_HI256: Component = Component {
        size: 512,
        offset: 1152,
    };
    const HI16_ZMM: Component = Component {
        size: 1024,
        offset: 1664,
    };
    const PKRU: Component = Component {
        size: 8,
        offset: 2688,
    };

    #[test]
    fn legacy_plus_header_is_576() {
        assert_eq!(XSAVE_LEGACY_AND_HEADER, 576);
    }

    /// The preview under WHPX: EBX said 576 with XCR0 = x87|SSE|AVX. The
    /// area must still end past AVX: 576 + 256 = 832.
    #[test]
    fn whpx_understated_ebx_is_overruled_by_avx() {
        assert_eq!(xsave_area_size(576, [AVX]), 832);
        assert!(ebx_understated(576, 832));
    }

    /// A correct EBX (TCG, real CPUs) gives the same 832.
    #[test]
    fn correct_ebx_agrees() {
        assert_eq!(xsave_area_size(832, [AVX]), 832);
        assert!(!ebx_understated(832, 832));
    }

    /// x87|SSE only (no component >= 2): the legacy region plus the header,
    /// even if EBX were reported as 0.
    #[test]
    fn no_extended_components() {
        assert_eq!(xsave_area_size(576, []), 576);
        assert_eq!(xsave_area_size(0, []), 576);
    }

    /// EBX larger than the components need is kept (it may cover padding
    /// the kernel doesn't model).
    #[test]
    fn larger_ebx_is_kept() {
        assert_eq!(xsave_area_size(1024, [AVX]), 1024);
    }

    /// AVX-512 and PKRU: the furthest end wins (PKRU, 2688 + 8 = 2696),
    /// rounded up to 64: 2752.
    #[test]
    fn avx512_and_pkru_round_up_to_64() {
        assert_eq!(
            xsave_area_size(576, [AVX, OPMASK, ZMM_HI256, HI16_ZMM]),
            2688
        );
        assert_eq!(
            xsave_area_size(576, [AVX, OPMASK, ZMM_HI256, HI16_ZMM, PKRU]),
            2752
        );
    }

    /// An odd EBX is rounded up to the 64-byte alignment.
    #[test]
    fn odd_ebx_rounds_up() {
        assert_eq!(xsave_area_size(833, [AVX]), 896);
    }

    /// Components are order-independent.
    #[test]
    fn order_does_not_matter() {
        assert_eq!(
            xsave_area_size(576, [HI16_ZMM, AVX]),
            xsave_area_size(576, [AVX, HI16_ZMM])
        );
    }

    mod ap_policy {
        use super::super::fpu_logic::{ApVerdict, ApXsave, Policy, ap_verdict};

        /// x87|SSE|AVX, sized 832 (AVX ends at 576 + 256).
        const XSAVE_AVX: Policy = Policy {
            xsave: true,
            mask: 0x7,
            area: 832,
        };
        const FXSAVE: Policy = Policy {
            xsave: false,
            mask: 0x3,
            area: 512,
        };
        const SAME_CPU: ApXsave = ApXsave {
            plan_supported: true,
            xcr0: Some(0x7),
            need: 832,
        };

        #[test]
        fn same_cpu_is_admitted() {
            assert_eq!(ap_verdict(XSAVE_AVX, SAME_CPU), ApVerdict::Admit);
        }

        #[test]
        fn a_smaller_need_is_admitted_and_changes_nothing() {
            let ap = ApXsave {
                need: 768,
                ..SAME_CPU
            };
            assert_eq!(ap_verdict(XSAVE_AVX, ap), ApVerdict::Admit);
        }

        #[test]
        fn a_larger_need_is_rejected() {
            let ap = ApXsave {
                need: 896,
                ..SAME_CPU
            };
            assert_eq!(
                ap_verdict(XSAVE_AVX, ap),
                ApVerdict::AreaTooSmall {
                    need: 896,
                    area: 832
                }
            );
        }

        #[test]
        fn no_xsave_under_an_xsave_policy_is_rejected() {
            let ap = ApXsave {
                plan_supported: false,
                xcr0: None,
                need: 512,
            };
            assert_eq!(ap_verdict(XSAVE_AVX, ap), ApVerdict::NoXsave);
            let ap = ApXsave {
                xcr0: None,
                ..SAME_CPU
            };
            assert_eq!(ap_verdict(XSAVE_AVX, ap), ApVerdict::NoXsave);
        }

        #[test]
        fn an_xcr0_that_did_not_take_the_mask_is_rejected() {
            let ap = ApXsave {
                xcr0: Some(0x3),
                ..SAME_CPU
            };
            assert_eq!(
                ap_verdict(XSAVE_AVX, ap),
                ApVerdict::Xcr0Mismatch { xcr0: 0x3 }
            );
            // More than the mask is a mismatch too: XSAVE would write it.
            let ap = ApXsave {
                xcr0: Some(0xe7),
                ..SAME_CPU
            };
            assert_eq!(
                ap_verdict(XSAVE_AVX, ap),
                ApVerdict::Xcr0Mismatch { xcr0: 0xe7 }
            );
        }

        #[test]
        fn the_fxsave_policy_admits_any_cpu() {
            let ap = ApXsave {
                plan_supported: false,
                xcr0: None,
                need: 0,
            };
            assert_eq!(ap_verdict(FXSAVE, ap), ApVerdict::Admit);
            assert_eq!(ap_verdict(FXSAVE, SAME_CPU), ApVerdict::Admit);
        }
    }

    mod pointer_leak {
        use super::super::fpu_logic::{
            FNSTENV_LEN, Scrub, ScrubReport, VENDOR_AMD, XSAVEERPTR, choose_scrub, env_pointers,
            pointer_leak_expected, scrub_code,
        };

        // "GenuineIntel" in (EBX, EDX, ECX), and "AuthenticAMD", spelled out
        // from the ASCII bytes, not taken from the code under test.
        const INTEL: (u32, u32, u32) = (0x756e_6547, 0x4965_6e69, 0x6c65_746e);
        const AMD: (u32, u32, u32) = (
            u32::from_le_bytes(*b"Auth"),
            u32::from_le_bytes(*b"enti"),
            u32::from_le_bytes(*b"cAMD"),
        );

        #[test]
        fn the_vendor_constant_is_authenticamd() {
            assert_eq!(VENDOR_AMD, AMD);
        }

        #[test]
        fn amd_without_xsaveerptr_leaks() {
            // The A8-6410: max extended leaf 8000_001Eh, 8000_0008h EBX = 0
            // (docs/THINK-2026-12-04-lenovo-80e3-bringup.md, CPUID dump).
            assert!(pointer_leak_expected(AMD, 0x8000_001e, 0));
            // A part with no 8000_0008h leaf at all can't report the bit.
            assert!(pointer_leak_expected(AMD, 0x8000_0007, 1 << 2));
            // Other EBX bits don't count (CLZERO bit 0, IRPERF bit 1).
            assert!(pointer_leak_expected(AMD, 0x8000_0008, 0b11));
        }

        #[test]
        fn amd_with_xsaveerptr_and_intel_do_not() {
            assert_eq!(XSAVEERPTR, 1 << 2);
            assert!(!pointer_leak_expected(AMD, 0x8000_0008, 1 << 2));
            assert!(!pointer_leak_expected(AMD, 0x8000_0021, 0x0000_1007));
            assert!(!pointer_leak_expected(INTEL, 0x8000_0008, 0));
            assert!(!pointer_leak_expected((0, 0, 0), 0, 0));
        }

        #[test]
        fn fninit_only_when_verified_else_the_dummy_load() {
            assert_eq!(choose_scrub(true, true), Scrub::Fninit);
            // FNINIT left a pointer, or FNSTENV gave nothing usable: fail
            // closed to the dummy load, never to no scrub.
            assert_eq!(choose_scrub(true, false), Scrub::Fild);
            assert_eq!(choose_scrub(false, true), Scrub::Fild);
            assert_eq!(choose_scrub(false, false), Scrub::Fild);
        }

        #[test]
        fn scrub_codes_match_the_shim() {
            // The restore shim skips on 0 (not decided), runs FNINIT on 1, and
            // the dummy load on anything else.
            assert_eq!(scrub_code(Scrub::Fninit), 1);
            assert_eq!(scrub_code(Scrub::Fild), 2);
        }

        #[test]
        fn the_boot_line_reads_exactly() {
            let r = ScrubReport {
                expected: true,
                observed: true,
                fnstenv_ok: true,
                fninit_zeroed: true,
                scrub: Scrub::Fninit,
            };
            assert_eq!(
                r.to_string(),
                "cpu: x87 pointers leak_expected=1 leak_seen=1 fnstenv=ok fninit_zeroes=1 scrub=fninit"
            );
            let r = ScrubReport {
                expected: false,
                observed: false,
                fnstenv_ok: false,
                fninit_zeroed: false,
                scrub: Scrub::Fild,
            };
            assert_eq!(
                r.to_string(),
                "cpu: x87 pointers leak_expected=0 leak_seen=0 fnstenv=unusable fninit_zeroes=0 scrub=fild-hhdm"
            );
        }

        #[test]
        fn env_pointers_reads_fip_at_12_and_fdp_at_20() {
            // A 32-bit protected-mode FNSTENV image laid out by hand (FCW,
            // FSW, FTW, FIP offset, FCS and opcode, FDP offset, FDS), as
            // QEMU v10.2.0's `do_fstenv` (data32) stores it.
            let mut env = [0u8; FNSTENV_LEN];
            env[0..4].copy_from_slice(&0x0000_037fu32.to_le_bytes());
            env[4..8].copy_from_slice(&0x0000_3800u32.to_le_bytes());
            env[8..12].copy_from_slice(&0x0000_ffffu32.to_le_bytes());
            env[12..16].copy_from_slice(&[0x78, 0x56, 0x34, 0x12]);
            env[16..20].copy_from_slice(&0x0123_0008u32.to_le_bytes());
            env[20..24].copy_from_slice(&[0xef, 0xcd, 0xab, 0x89]);
            env[24..28].copy_from_slice(&0x0000_0010u32.to_le_bytes());
            assert_eq!(env_pointers(&env), (0x1234_5678, 0x89ab_cdef));
            assert_eq!(env_pointers(&[0u8; FNSTENV_LEN]), (0, 0));
        }
    }
}
