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
            Decision, FNSTENV_LEN, FSW_PE, FXSAVE_POINTERS, SCRUB_ENV, Scrub, ScrubReport,
            VENDOR_AMD, XSAVEERPTR, choose_scrub, env_pointers, fxsave64_pointers,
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

        const NONE: Decision = Decision {
            scrub: None,
            verified: true,
        };
        const FNINIT: Decision = Decision {
            scrub: Some(Scrub::Fninit),
            verified: true,
        };
        const FLDENV: Decision = Decision {
            scrub: Some(Scrub::Fldenv),
            verified: true,
        };
        const UNVERIFIED: Decision = Decision {
            scrub: Some(Scrub::Fninit),
            verified: false,
        };

        #[test]
        fn no_scrub_when_nothing_says_the_part_leaks() {
            // Intel, or AMD with XSaveErPtr, and the self-test saw no leak:
            // the restore costs what it did without the feature.
            for (i, f) in [(false, false), (false, true), (true, false), (true, true)] {
                assert_eq!(choose_scrub(false, i, f), NONE);
            }
        }

        #[test]
        fn a_leaking_part_gets_the_first_verified_scrub() {
            assert_eq!(choose_scrub(true, true, true), FNINIT);
            assert_eq!(choose_scrub(true, true, false), FNINIT);
            assert_eq!(choose_scrub(true, false, true), FLDENV);
        }

        #[test]
        fn a_leaking_part_with_nothing_verified_still_gets_a_scrub() {
            // Fail closed: never no scrub, and the line says UNVERIFIED.
            assert_eq!(choose_scrub(true, false, false), UNVERIFIED);
        }

        #[test]
        fn scrub_codes_match_the_shim() {
            // The restore shim skips on 0, runs FNINIT on 1, and FLDENV on
            // anything else.
            assert_eq!(scrub_code(None), 0);
            assert_eq!(scrub_code(Some(Scrub::Fninit)), 1);
            assert_eq!(scrub_code(Some(Scrub::Fldenv)), 2);
        }

        #[test]
        fn the_boot_line_reads_exactly() {
            // The 80E3's expected line: FNINIT verified, FLDENV not measured.
            let r = ScrubReport {
                expected: true,
                observed: true,
                fnstenv_ok: true,
                fop_seeded: true,
                wide: true,
                fninit_clears: true,
                fldenv_clears: None,
                decision: FNINIT,
            };
            assert_eq!(
                r.to_string(),
                "cpu: x87 pointers leak_expected=1 leak_seen=1 fnstenv=ok fop=seeded wide=fxsave64 fninit_clears=1 fldenv_clears=- scrub=fninit"
            );
            assert_eq!(r.warning(), None);
            let r = ScrubReport {
                expected: true,
                observed: false,
                fnstenv_ok: true,
                fop_seeded: false,
                wide: false,
                fninit_clears: false,
                fldenv_clears: Some(true),
                decision: FLDENV,
            };
            assert_eq!(
                r.to_string(),
                "cpu: x87 pointers leak_expected=1 leak_seen=0 fnstenv=ok fop=untested wide=unobservable fninit_clears=0 fldenv_clears=1 scrub=fldenv"
            );
            let r = ScrubReport {
                expected: false,
                observed: false,
                fnstenv_ok: true,
                fop_seeded: true,
                wide: true,
                fninit_clears: true,
                fldenv_clears: None,
                decision: NONE,
            };
            assert_eq!(
                r.to_string(),
                "cpu: x87 pointers leak_expected=0 leak_seen=0 fnstenv=ok fop=seeded wide=fxsave64 fninit_clears=1 fldenv_clears=- scrub=none"
            );
        }

        #[test]
        fn unverified_gets_its_own_warning_line() {
            let r = ScrubReport {
                expected: true,
                observed: false,
                fnstenv_ok: false,
                fop_seeded: false,
                wide: false,
                fninit_clears: false,
                fldenv_clears: Some(false),
                decision: UNVERIFIED,
            };
            assert_eq!(
                r.to_string(),
                "cpu: x87 pointers leak_expected=1 leak_seen=0 fnstenv=unusable fop=untested wide=unobservable fninit_clears=0 fldenv_clears=0 scrub=fninit UNVERIFIED"
            );
            assert_eq!(
                r.warning(),
                Some(
                    "WARNING: x87 pointer scrub UNVERIFIED: the self-test did not see it clear the pointers; another thread's x87 pointers may be visible"
                )
            );
        }

        #[test]
        fn fxsave64_pointers_reads_all_64_bits() {
            // A 64-bit FXSAVE legacy area laid out by hand: FCW 0..2, FSW
            // 2..4, FTW 4, reserved 5, FOP 6..8, FIP 8..16, FDP 16..24.
            let mut area = [0u8; 512];
            area[0..2].copy_from_slice(&0x037fu16.to_le_bytes());
            area[2..4].copy_from_slice(&0x0020u16.to_le_bytes());
            area[6..8].copy_from_slice(&[0x35, 0xf8]);
            area[8..16].copy_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x80, 0xff, 0xff, 0xff]);
            area[16..24].copy_from_slice(&[0x55, 0x66, 0x77, 0x88, 0x81, 0xff, 0xff, 0xff]);
            assert_eq!(
                fxsave64_pointers(&area),
                (0xffff_ff80_4433_2211, 0x035, 0xffff_ff81_8877_6655)
            );
            assert_eq!(fxsave64_pointers(&[0u8; 512]), (0, 0, 0));
        }

        #[test]
        fn the_precision_flag_is_fsw_bit_5() {
            assert_eq!(FSW_PE, 0x0020);
        }

        #[test]
        fn env_pointers_reads_fip_fop_and_fdp() {
            // A 32-bit protected-mode FNSTENV image laid out by hand (FCW,
            // FSW, FTW, FIP offset, FCS and opcode, FDP offset, FDS), as
            // QEMU v10.2.0's `do_fstenv` (data32) stores it: the opcode is
            // bits 16..27 of the dword at byte 16.
            let mut env = [0u8; FNSTENV_LEN];
            env[0..4].copy_from_slice(&0x0000_037fu32.to_le_bytes());
            env[4..8].copy_from_slice(&0x0000_3800u32.to_le_bytes());
            env[8..12].copy_from_slice(&0x0000_ffffu32.to_le_bytes());
            env[12..16].copy_from_slice(&[0x78, 0x56, 0x34, 0x12]);
            env[16..20].copy_from_slice(&[0x08, 0x00, 0x23, 0x01]);
            env[20..24].copy_from_slice(&[0xef, 0xcd, 0xab, 0x89]);
            env[24..28].copy_from_slice(&0x0000_0010u32.to_le_bytes());
            assert_eq!(env_pointers(&env), (0x1234_5678, 0x123, 0x89ab_cdef));
            // Bits 27..32 of that dword are not part of the opcode.
            env[16..20].copy_from_slice(&[0x08, 0x00, 0xff, 0xff]);
            assert_eq!(env_pointers(&env).1, 0x7ff);
            assert_eq!(env_pointers(&[0u8; FNSTENV_LEN]), (0, 0, 0));
        }

        #[test]
        fn the_fldenv_image_is_all_empty_with_zero_pointers() {
            // Laid out by hand: FCW 0x037F, FSW 0, FTW 0xFFFF, then FIP,
            // FCS/FOP, FDP and FDS all 0.
            let want: [u8; FNSTENV_LEN] = [
                0x7f, 0x03, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0,
            ];
            assert_eq!(SCRUB_ENV, want);
            assert_eq!(env_pointers(&SCRUB_ENV), (0, 0, 0));
        }

        #[test]
        fn the_clean_image_zeroes_fop_fip_and_fdp() {
            // FXSAVE legacy area, 64-bit layout: FCW 0..2, FSW 2..4, FTW 4,
            // reserved 5, FOP 6..8, FIP 8..16, FDP 16..24, MXCSR 24..28.
            assert_eq!(FXSAVE_POINTERS, 6..24);
        }
    }
}
