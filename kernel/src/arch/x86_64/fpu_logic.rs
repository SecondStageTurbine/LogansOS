// SPDX-License-Identifier: MPL-2.0
//! The XSAVE area size for an XCR0 mask, from CPUID, without trusting
//! CPUID.(EAX=0DH,ECX=0):EBX alone.
//!
//! EBX is architecturally "the size of the XSAVE area for the features
//! currently enabled in XCR0", so it is only right if whoever answers CPUID
//! knows the guest's XCR0. QEMU under Windows Hypervisor Platform (WHPX,
//! `kernel-irqchip=off`) reported 576 (x87 and SSE only) after the kernel had
//! set XCR0 to x87|SSE|AVX (2026-11-02, the preview). An area that small makes
//! every `xsave` write AVX state 256 bytes past its end, over the timer stub's
//! saved registers and iretq frame: the first tick then took a #GP(0) on
//! `iretq`.
//!
//! So the size is the largest of: EBX, the legacy region plus the XSAVE
//! header (576), and, for each enabled component i >= 2, its offset
//! (CPUID.(0DH,i):EBX) plus its size (CPUID.(0DH,i):EAX) in the standard
//! (non-compacted) format, which `xsave` uses. Those per-component values are
//! fixed properties of the CPU model, not of XCR0, so a hypervisor that gets
//! EBX wrong still reports them right. The result is rounded up to 64 bytes
//! (XSAVE's alignment).

/// The legacy (FXSAVE) region plus the 64-byte XSAVE header.
pub const XSAVE_LEGACY_AND_HEADER: usize = 512 + 64;

/// XSAVE area alignment.
pub const XSAVE_ALIGN: usize = 64;

/// One XSAVE state component's CPUID.(0DH,i) report: its size (EAX) and its
/// offset in the standard format (EBX).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Component {
    pub size: u32,
    pub offset: u32,
}

/// The XSAVE area size for `components` (each enabled component i >= 2),
/// given CPUID.(0DH,0):EBX as `ebx`.
pub fn xsave_area_size(ebx: u32, components: impl IntoIterator<Item = Component>) -> usize {
    let mut size = XSAVE_LEGACY_AND_HEADER.max(ebx as usize);
    for c in components {
        let end = (c.offset as usize).saturating_add(c.size as usize);
        size = size.max(end);
    }
    size.saturating_add(XSAVE_ALIGN - 1) & !(XSAVE_ALIGN - 1)
}

/// Whether `ebx` understates the size the components need.
pub fn ebx_understated(ebx: u32, area: usize) -> bool {
    (ebx as usize) < area
}

/// The save policy the boot CPU published (#52 review, item 1). It is fixed
/// once published: every CPU saves and restores with this mask into areas
/// of this size, so no CPU may change it afterwards.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Policy {
    /// XSAVE (`true`) or the legacy FXSAVE image (`false`).
    pub xsave: bool,
    /// The XCR0 mask every CPU saves with.
    pub mask: u64,
    /// The save-area size every buffer is allocated with.
    pub area: usize,
}

/// What an application processor found when it checked [`Policy`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ApXsave {
    /// CPUID reports XSAVE, AVX, leaf 0xD and the policy's components.
    pub plan_supported: bool,
    /// XCR0 as read back after writing the policy's mask (`None` if the CPU
    /// could not take it: no CR4.OSXSAVE).
    pub xcr0: Option<u64>,
    /// The area this CPU's own CPUID says the mask needs (`xsave_area_size`).
    pub need: usize,
}

/// Whether an application processor may come online under the policy.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ApVerdict {
    /// It can save and restore exactly the policy's state in the policy's
    /// area (always, for the FXSAVE policy: every x86-64 CPU has FXSAVE).
    Admit,
    /// The policy saves with XSAVE and this CPU cannot.
    NoXsave,
    /// XCR0 did not take the policy's mask.
    Xcr0Mismatch { xcr0: u64 },
    /// This CPU's XSAVE writes more than the policy's area holds.
    AreaTooSmall { need: usize, area: usize },
}

/// Decide whether an application processor can run under `policy`. A CPU
/// that cannot must stay offline: changing the policy to fit it would
/// resize areas other CPUs already allocated and save into.
pub fn ap_verdict(policy: Policy, ap: ApXsave) -> ApVerdict {
    if !policy.xsave {
        return ApVerdict::Admit;
    }
    if !ap.plan_supported {
        return ApVerdict::NoXsave;
    }
    match ap.xcr0 {
        None => return ApVerdict::NoXsave,
        Some(xcr0) if xcr0 != policy.mask => return ApVerdict::Xcr0Mismatch { xcr0 },
        Some(_) => {}
    }
    if ap.need > policy.area {
        return ApVerdict::AreaTooSmall {
            need: ap.need,
            area: policy.area,
        };
    }
    ApVerdict::Admit
}

// ── The x87 error-pointer leak (AMD) ─────────────────────────────────────────
//
// On AMD parts without XSaveErPtr, FXSAVE/XSAVE store and FXRSTOR/XRSTOR load
// the x87 last-instruction pointer, last-data pointer and opcode (FIP, FDP,
// FOP) only when the status word's exception summary (ES) is set. Otherwise a
// restore leaves the live values alone, so the previous thread's pointers show
// through to the next one. Linux v6.12 marks every AMD part (family >= 6)
// without `X86_FEATURE_XSAVEERPTR` (CPUID 8000_0008h EBX bit 2) with
// `X86_BUG_FXSAVE_LEAK` (`arch/x86/kernel/cpu/amd.c`), and FreeBSD scrubs on
// every AuthenticAMD part (`sys/amd64/amd64/fpu.c`, `fpu_clean_state`); both
// read for the principle only.

/// "AuthenticAMD", as CPUID leaf 0 returns it in (EBX, EDX, ECX).
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub const VENDOR_AMD: (u32, u32, u32) = (0x6874_7541, 0x6974_6e65, 0x444d_4163);

/// CPUID 8000_0008h EBX bit 2, XSaveErPtr: the CPU always saves and restores
/// the x87 error pointers.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub const XSAVEERPTR: u32 = 1 << 2;

/// Whether CPUID says this CPU leaks the x87 error pointers across a restore:
/// an AMD part whose 8000_0008h EBX lacks XSaveErPtr (or that has no such
/// leaf).
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub fn pointer_leak_expected(
    vendor: (u32, u32, u32),
    max_ext_leaf: u32,
    ebx_8000_0008: u32,
) -> bool {
    vendor == VENDOR_AMD && !(max_ext_leaf >= 0x8000_0008 && ebx_8000_0008 & XSAVEERPTR != 0)
}

/// What the restore shim runs before every restore, to overwrite the x87
/// error pointers the restore may leave behind. Both are verified on the boot
/// CPU through the real shim before one is chosen ([`choose_scrub`]).
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Scrub {
    /// FNCLEX; FNINIT, which sets FIP, FDP and FOP to 0. Preferred: it reads
    /// no memory, and it resets the whole 64-bit pointers.
    Fninit,
    /// FNCLEX; FLDENV from an all-empty environment whose pointer fields are
    /// 0. FLDENV is a control instruction: it loads FIP, FDP and FOP from that
    /// image instead of setting them to its own address or operand, so no
    /// kernel address shows. The 32-bit image carries only the low 32 bits of
    /// each pointer (Intel specifies the high halves are cleared; AMD's manual
    /// doesn't say), which is why FNINIT comes first and why FLDENV is
    /// measured only when it would be chosen, through the full-width observer
    /// when the CPU has one.
    Fldenv,
}

/// The decision: which scrub to publish, and whether the boot self-test saw
/// it clear the pointers on this CPU.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub struct Decision {
    /// `None`: no scrub, because neither CPUID nor the self-test says this CPU
    /// leaks. The restore then costs what it did without the feature.
    pub scrub: Option<Scrub>,
    /// The published scrub cleared FIP, FOP and FDP in the boot self-test
    /// (always true when nothing is published).
    pub verified: bool,
}

/// Choose the scrub. `needed`: CPUID expects the leak or the self-test saw
/// it. `fninit_clears` / `fldenv_clears`: that scrub, run by the restore shim
/// before restoring an image whose pointer fields are 0, left FIP, FOP and FDP
/// at 0, in the full 64 bits where the CPU lets them be observed (which needs
/// FNSTENV to work, so both are false when it doesn't; FLDENV unmeasured
/// counts as false).
///
/// A part that needs a scrub always gets one (fail closed). When neither was
/// verified it gets FNINIT, the one both vendors' manuals say clears the
/// pointers, and the boot line says UNVERIFIED.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub fn choose_scrub(needed: bool, fninit_clears: bool, fldenv_clears: bool) -> Decision {
    match (needed, fninit_clears, fldenv_clears) {
        (false, _, _) => Decision {
            scrub: None,
            verified: true,
        },
        (true, true, _) => Decision {
            scrub: Some(Scrub::Fninit),
            verified: true,
        },
        (true, false, true) => Decision {
            scrub: Some(Scrub::Fldenv),
            verified: true,
        },
        (true, false, false) => Decision {
            scrub: Some(Scrub::Fninit),
            verified: false,
        },
    }
}

/// The byte a scrub is published as, for the restore shim: 0 none, 1 FNINIT,
/// 2 FLDENV.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub const fn scrub_code(s: Option<Scrub>) -> u8 {
    match s {
        None => 0,
        Some(Scrub::Fninit) => 1,
        Some(Scrub::Fldenv) => 2,
    }
}

/// What the boot CPU found and chose, and the boot lines that report it.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub struct ScrubReport {
    /// CPUID predicts the leak (AMD without XSaveErPtr).
    pub expected: bool,
    /// The self-test saw any of the previous FIP, FOP or FDP survive a
    /// restore. Under QEMU this says what QEMU does, not what the silicon
    /// does. Always 0 when FNSTENV is unusable (nothing was measured).
    pub observed: bool,
    /// After the seed, FNSTENV read a non-zero FIP and an FDP naming the
    /// seed's operand, so the measurements below mean something.
    pub fnstenv_ok: bool,
    /// The seed left FOP non-zero, so the clears below cover FOP too. A part
    /// that records FOP only on an unmasked exception leaves it 0: untested.
    pub fop_seeded: bool,
    /// The full-width observer works: with an exception pending (ES=1),
    /// FXSAVE64 stored the seed's whole 64-bit FDP. The clears below then
    /// also require the 64-bit FIP, FOP and FDP that ring 3 can read that
    /// way to be 0. Without it only the FNSTENV (low 32-bit) view is checked.
    pub wide: bool,
    /// FNINIT, through the restore shim, left the pointers at 0.
    pub fninit_clears: bool,
    /// FLDENV of the zeroed environment, through the shim, did the same.
    /// `None`: not measured, because FNINIT verified (or nothing needs one).
    pub fldenv_clears: Option<bool>,
    pub decision: Decision,
}

#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
impl ScrubReport {
    /// The separate warning line when the published scrub wasn't seen to
    /// work: its own line, so it isn't lost at the end of a wrapped one.
    pub fn warning(&self) -> Option<&'static str> {
        (!self.decision.verified).then_some(
            "WARNING: x87 pointer scrub UNVERIFIED: the self-test did not see it clear the pointers; another thread's x87 pointers may be visible",
        )
    }
}

#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
impl core::fmt::Display for ScrubReport {
    /// `cpu: x87 pointers leak_expected=1 leak_seen=1 fnstenv=ok fop=seeded wide=fxsave64 fninit_clears=1 fldenv_clears=- scrub=fninit`
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "cpu: x87 pointers leak_expected={} leak_seen={} fnstenv={} fop={} wide={} fninit_clears={} fldenv_clears={} scrub={}",
            u8::from(self.expected),
            u8::from(self.observed),
            if self.fnstenv_ok { "ok" } else { "unusable" },
            if self.fop_seeded {
                "seeded"
            } else {
                "untested"
            },
            if self.wide {
                "fxsave64"
            } else {
                "unobservable"
            },
            u8::from(self.fninit_clears),
            match self.fldenv_clears {
                None => "-",
                Some(true) => "1",
                Some(false) => "0",
            },
            match self.decision.scrub {
                None => "none",
                Some(Scrub::Fninit) => "fninit",
                Some(Scrub::Fldenv) => "fldenv",
            }
        )?;
        if !self.decision.verified {
            write!(f, " UNVERIFIED")?;
        }
        Ok(())
    }
}

#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub const FNSTENV_LEN: usize = 28;

/// The x87 pointers in a 32-bit FNSTENV image, as (FIP, FOP, FDP): the
/// instruction pointer offset at byte 12, the opcode in bits 16..27 of the
/// dword at byte 16 (bits 0..16 are FCS), and the data pointer offset at
/// byte 20; little-endian.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub fn env_pointers(env: &[u8; FNSTENV_LEN]) -> (u32, u16, u32) {
    let dword = |at: usize| u32::from_le_bytes([env[at], env[at + 1], env[at + 2], env[at + 3]]);
    (dword(12), ((dword(16) >> 16) & 0x7ff) as u16, dword(20))
}

/// The environment the FLDENV scrub loads (the 32-bit FNSTENV layout): the
/// default control word 0x037F, a clear status word, every register tagged
/// empty (0xFFFF), and FIP, FCS/FOP, FDP and FDS all 0.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub const SCRUB_ENV: [u8; FNSTENV_LEN] = [
    0x7f, 0x03, 0, 0, // FCW
    0, 0, 0, 0, // FSW
    0xff, 0xff, 0, 0, // FTW
    0, 0, 0, 0, // FIP
    0, 0, 0, 0, // FCS, FOP
    0, 0, 0, 0, // FDP
    0, 0, 0, 0, // FDS
];

/// FXSAVE legacy-area offsets (64-bit layout) of FOP (2 bytes), FIP (8) and
/// FDP (8): the fields the self-test's clean image zeroes, bytes 6..24.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub const FXSAVE_POINTERS: core::ops::Range<usize> = 6..24;

/// The x87 pointers in a 64-bit FXSAVE (FXSAVE64/XSAVE64) legacy area, as
/// (FIP, FOP, FDP): FOP is the low 11 bits of bytes 6..8, FIP bytes 8..16 and
/// FDP bytes 16..24, little-endian, all 64 bits.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub fn fxsave64_pointers(area: &[u8]) -> (u64, u16, u64) {
    let q = |at: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&area[at..at + 8]);
        u64::from_le_bytes(b)
    };
    (q(8), u16::from_le_bytes([area[6], area[7]]) & 0x7ff, q(16))
}

/// FSW's precision-exception flag (PE, bit 5). The self-test's clean image
/// carries it with every exception masked, so ES stays 0 through the restore
/// (the leak path) and the full-width observer can still raise ES afterwards
/// by unmasking it.
#[cfg_attr(not(feature = "fpu-pointer-scrub"), allow(dead_code))]
pub const FSW_PE: u16 = 1 << 5;
