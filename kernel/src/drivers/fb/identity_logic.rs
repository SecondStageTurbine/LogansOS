// SPDX-License-Identifier: MPL-2.0
//! OT-123 (docs/THINK-2026-12-04-lenovo-80e3-bringup.md §5 items 2(a), 5): the
//! boot-identity lines, printed once the fb progress console is up so a photo
//! of the screen carries them. Pure formatting over raw CPUID words and the
//! Limine framebuffer fields; host-tested by `tools/boot-identity-logic-tests`. Printed by
//! `fb::log_identity`, from `progress::start`.
//!
//! - `cpu:` names the vendor, family/model/stepping and the feature bits the
//!   THINK's audit turns on (x2APIC, TSC-deadline, RDRAND, SMEP/SMAP, XSAVE,
//!   AVX/AVX2, invariant TSC), so a photo from an unknown machine says which
//!   CPU paths the kernel took.
//! - `fb:` names the mode, pitch, depth and colour masks, and says plainly
//!   when the layout is not the x8r8g8b8 (`0x00RRGGBB` in a `u32`) every fb
//!   writer assumes: colours would then be wrong, but the boot goes on.

use core::fmt;

/// Raw CPUID words the `cpu:` line is built from. Leaves the CPU doesn't
/// have are `None` (leaf 7 needs max basic leaf ≥ 7; 0x8000_0007 needs max
/// extended leaf ≥ 0x8000_0007).
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuWords {
    /// Leaf 0: EAX (max basic leaf), EBX, EDX, ECX (the vendor string).
    pub leaf0: [u32; 4],
    /// Leaf 1: EAX (signature), ECX, EDX.
    pub leaf1: [u32; 3],
    /// Leaf 7 subleaf 0: EBX.
    pub leaf7_ebx: Option<u32>,
    /// Leaf 0x8000_0007: EDX.
    pub ext7_edx: Option<u32>,
}

/// Family, model and stepping from CPUID.01H:EAX. The extended family is
/// added when the base family is 0xF; the extended model is added when the
/// base family is 0x6 or 0xF (Intel SDM Vol. 2 CPUID; AMD APM Vol. 3).
pub fn signature(eax1: u32) -> (u32, u32, u32) {
    let stepping = eax1 & 0xf;
    let base_model = (eax1 >> 4) & 0xf;
    let base_family = (eax1 >> 8) & 0xf;
    let ext_model = (eax1 >> 16) & 0xf;
    let ext_family = (eax1 >> 20) & 0xff;
    let family = if base_family == 0xf {
        base_family + ext_family
    } else {
        base_family
    };
    let model = if base_family == 0x6 || base_family == 0xf {
        (ext_model << 4) | base_model
    } else {
        base_model
    };
    (family, model, stepping)
}

fn vendor(leaf0: &[u32; 4]) -> &'static str {
    match (leaf0[1], leaf0[2], leaf0[3]) {
        (0x756e_6547, 0x4965_6e69, 0x6c65_746e) => "GenuineIntel",
        (0x6874_7541, 0x6974_6e65, 0x444d_4163) => "AuthenticAMD",
        _ => "other",
    }
}

fn bit(word: u32, n: u32) -> u8 {
    ((word >> n) & 1) as u8
}

/// `Display` for the `cpu:` line (without the `[ kernel ]` prefix).
pub struct CpuLine(pub CpuWords);

impl fmt::Display for CpuLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let w = self.0;
        let (family, model, stepping) = signature(w.leaf1[0]);
        let ecx1 = w.leaf1[1];
        write!(
            f,
            "cpu: vendor={} family={:#x} model={:#x} stepping={} maxleaf={:#x} x2apic={} tsc-deadline={} rdrand={} xsave={} avx={}",
            vendor(&w.leaf0),
            family,
            model,
            stepping,
            w.leaf0[0],
            bit(ecx1, 21),
            bit(ecx1, 24),
            bit(ecx1, 30),
            bit(ecx1, 26),
            bit(ecx1, 28),
        )?;
        match w.leaf7_ebx {
            Some(b) => write!(
                f,
                " avx2={} smep={} smap={} rdseed={}",
                bit(b, 5),
                bit(b, 7),
                bit(b, 20),
                bit(b, 18)
            )?,
            None => write!(f, " leaf7=none")?,
        }
        match w.ext7_edx {
            Some(d) => write!(f, " invtsc={}", bit(d, 8)),
            None => write!(f, " invtsc=?"),
        }
    }
}

/// The Limine framebuffer fields the `fb:` line reports.
#[derive(Clone, Copy, Debug, Default)]
pub struct FbMode {
    pub width: u64,
    pub height: u64,
    pub pitch: u64,
    pub bpp: u16,
    /// (size, shift) for red, green, blue.
    pub red: (u8, u8),
    pub green: (u8, u8),
    pub blue: (u8, u8),
}

impl FbMode {
    /// The layout every fb writer assumes: 32 bpp, `0x00RRGGBB` in a `u32`.
    pub fn is_xrgb8888(&self) -> bool {
        self.bpp == 32 && self.red == (8, 16) && self.green == (8, 8) && self.blue == (8, 0)
    }
}

/// `Display` for the `fb:` line (without the `[ kernel ]` prefix).
pub struct FbLine(pub FbMode);

impl fmt::Display for FbLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.0;
        write!(
            f,
            "fb: {}x{} pitch={} ({} px) bpp={} r={}@{} g={}@{} b={}@{}",
            m.width,
            m.height,
            m.pitch,
            if m.bpp >= 8 {
                m.pitch / (m.bpp as u64 / 8)
            } else {
                0
            },
            m.bpp,
            m.red.0,
            m.red.1,
            m.green.0,
            m.green.1,
            m.blue.0,
            m.blue.1,
        )?;
        if m.is_xrgb8888() {
            write!(f, " layout=xrgb8888")
        } else {
            write!(f, " layout=OTHER (colours will be wrong; we draw xrgb8888)")
        }
    }
}
