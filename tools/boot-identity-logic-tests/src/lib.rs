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
}
