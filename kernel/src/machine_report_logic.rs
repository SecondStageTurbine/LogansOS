// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0b: what the kernel measures for the model tier picker. Pure: the
//! `SYS_MACHINE_REPORT` record (one source for the kernel's encoder and
//! libneo's decoder) and the CPU-feature decode from raw CPUID and XCR0.
//! `tools/machine-report-logic-tests` checks both against hand-laid bytes and
//! register values. `docs/NOTE-2026-12-07-ot128-t0-tier-picker.md` is the
//! design; the kernel only measures, and userland (`tier-core`) decides.
//!
//! ## The record (version 1, 40 bytes, little-endian)
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 0 | 4 | version, 1 |
//! | 4 | 4 | CPU features ([`FEATURE_AVX2`] …): the caller's own, read now, intersected with the recorded features of every CPU ever admitted (a sticky set, never cleared). Independent of offset 24: a quiescing CPU still counts here |
//! | 8 | 8 | usable RAM: the bytes Limine's memory map calls usable |
//! | 16 | 8 | free now: the frame allocator's free bytes, every zone |
//! | 24 | 4 | CPUs up: the caller and every CPU whose ready bit is set, read once (a snapshot; not offset 4's membership) |
//! | 28 | 4 | streaming-read bandwidth, MB/s; 0 = not measured |
//! | 32 | 8 | memory of GPUs whose driver passed its logit oracle here; 0 = none |
//!
//! ## Version 2 (56 bytes; OT-128 T0c)
//!
//! Bytes 4 to 39 are version 1's, measured at the call. Offset 0 holds 2.
//! Offsets 40 to 55 are frozen once, right after bring-up
//! (`docs/THINK-2026-12-07-ot128-t0c-hardware-facts.md` §2.3, §2.7):
//!
//! | Offset | Size | Field |
//! |---|---|---|
//! | 40 | 4 | A: CPUs the firmware reported (raw, not clamped) |
//! | 44 | 4 | B: CPUs admitted at the freeze, the BSP included; 1 ≤ B ≤ A |
//! | 48 | 4 | CPU features usable on every admitted CPU |
//! | 52 | 4 | reserved, 0 |
//!
//! A feature counts only when the CPU reports it **and** XCR0 has the state
//! it needs enabled, since a kernel or program can't use it otherwise.

/// `SYS_MACHINE_REPORT` record version.
pub const MACHINE_REPORT_V1_VERSION: u32 = 1;
/// `SYS_MACHINE_REPORT` record length in bytes.
pub const MACHINE_REPORT_V1_LEN: usize = 40;

/// The feature bits (the same bits as `tier-core`'s `CpuFeatures`).
pub const FEATURE_AVX2: u32 = 1 << 0;
pub const FEATURE_AVX_VNNI: u32 = 1 << 1;
pub const FEATURE_AVX512_VNNI: u32 = 1 << 2;
pub const FEATURE_AMX_INT8: u32 = 1 << 3;
/// Every bit this version defines.
pub const FEATURES_ALL: u32 =
    FEATURE_AVX2 | FEATURE_AVX_VNNI | FEATURE_AVX512_VNNI | FEATURE_AMX_INT8;

/// `SYS_MACHINE_REPORT` record version 2 (T0c).
pub const MACHINE_REPORT_V2_VERSION: u32 = 2;
/// `SYS_MACHINE_REPORT` record version 2 length in bytes.
pub const MACHINE_REPORT_V2_LEN: usize = 56;

/// The frozen facts version 2 adds (T0c §2.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frozen {
    /// A: CPUs the firmware reported.
    pub cpus_reported: u32,
    /// B: CPUs admitted at the freeze, the BSP included.
    pub cpus_admitted: u32,
    /// Features usable on every admitted CPU.
    pub features: u32,
}

/// What `SYS_MACHINE_REPORT` reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MachineReport {
    pub features: u32,
    pub ram_usable_bytes: u64,
    pub free_bytes: u64,
    pub cores_online: u32,
    pub bandwidth_mbps: u32,
    pub usable_gpu_bytes: u64,
}

pub fn encode(r: &MachineReport) -> [u8; MACHINE_REPORT_V1_LEN] {
    let mut out = [0u8; MACHINE_REPORT_V1_LEN];
    out[0..4].copy_from_slice(&MACHINE_REPORT_V1_VERSION.to_le_bytes());
    out[4..8].copy_from_slice(&r.features.to_le_bytes());
    out[8..16].copy_from_slice(&r.ram_usable_bytes.to_le_bytes());
    out[16..24].copy_from_slice(&r.free_bytes.to_le_bytes());
    out[24..28].copy_from_slice(&r.cores_online.to_le_bytes());
    out[28..32].copy_from_slice(&r.bandwidth_mbps.to_le_bytes());
    out[32..40].copy_from_slice(&r.usable_gpu_bytes.to_le_bytes());
    out
}

/// `None` for a wrong length, another version, or a feature bit this version
/// doesn't define.
pub fn decode(bytes: &[u8]) -> Option<MachineReport> {
    if bytes.len() != MACHINE_REPORT_V1_LEN {
        return None;
    }
    let u32_at =
        |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    let u64_at = |o: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&bytes[o..o + 8]);
        u64::from_le_bytes(b)
    };
    if u32_at(0) != MACHINE_REPORT_V1_VERSION {
        return None;
    }
    let features = u32_at(4);
    if features & !FEATURES_ALL != 0 {
        return None;
    }
    Some(MachineReport {
        features,
        ram_usable_bytes: u64_at(8),
        free_bytes: u64_at(16),
        cores_online: u32_at(24),
        bandwidth_mbps: u32_at(28),
        usable_gpu_bytes: u64_at(32),
    })
}

/// Version 2: version 1's fields, measured now, then the frozen facts.
pub fn encode_v2(r: &MachineReport, f: &Frozen) -> [u8; MACHINE_REPORT_V2_LEN] {
    let mut out = [0u8; MACHINE_REPORT_V2_LEN];
    out[..MACHINE_REPORT_V1_LEN].copy_from_slice(&encode(r));
    out[0..4].copy_from_slice(&MACHINE_REPORT_V2_VERSION.to_le_bytes());
    out[40..44].copy_from_slice(&f.cpus_reported.to_le_bytes());
    out[44..48].copy_from_slice(&f.cpus_admitted.to_le_bytes());
    out[48..52].copy_from_slice(&f.features.to_le_bytes());
    out
}

/// `None` for a wrong length, a version other than 2, an undefined feature
/// bit in either feature word, a non-zero reserved word, or B outside
/// `1..=A`.
pub fn decode_v2(bytes: &[u8]) -> Option<(MachineReport, Frozen)> {
    if bytes.len() != MACHINE_REPORT_V2_LEN {
        return None;
    }
    let u32_at =
        |o: usize| u32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
    if u32_at(0) != MACHINE_REPORT_V2_VERSION || u32_at(52) != 0 {
        return None;
    }
    let mut v1 = [0u8; MACHINE_REPORT_V1_LEN];
    v1.copy_from_slice(&bytes[..MACHINE_REPORT_V1_LEN]);
    v1[0..4].copy_from_slice(&MACHINE_REPORT_V1_VERSION.to_le_bytes());
    let r = decode(&v1)?;
    let f = Frozen {
        cpus_reported: u32_at(40),
        cpus_admitted: u32_at(44),
        features: u32_at(48),
    };
    if f.features & !FEATURES_ALL != 0 || f.cpus_admitted == 0 || f.cpus_admitted > f.cpus_reported
    {
        return None;
    }
    Some((r, f))
}

/// The raw registers [`usable_features`] reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuidRegs {
    /// CPUID leaf 0 EAX: the highest standard leaf.
    pub max_leaf: u32,
    /// CPUID leaf 1 ECX.
    pub leaf1_ecx: u32,
    /// CPUID leaf 7 subleaf 0 EAX (the highest subleaf), EBX, ECX, EDX.
    pub leaf7_eax: u32,
    pub leaf7_ebx: u32,
    pub leaf7_ecx: u32,
    pub leaf7_edx: u32,
    /// CPUID leaf 7 subleaf 1 EAX.
    pub leaf7_1_eax: u32,
    /// XCR0, or 0 when OSXSAVE is clear (XGETBV would fault).
    pub xcr0: u64,
}

/// The features usable now: the CPUID bit **and** the XCR0 state.
/// - AVX2: leaf 1 ECX bit 28 (AVX) and leaf 7 EBX bit 5; XCR0 SSE and AVX
///   state (bits 1, 2).
/// - AVX-VNNI: AVX and leaf 7.1 EAX bit 4; XCR0 bits 1, 2.
/// - AVX-512 VNNI: leaf 7 EBX bit 16 (AVX-512F) and ECX bit 11; XCR0 bits 1, 2
///   and opmask, ZMM_Hi256, Hi16_ZMM (5, 6, 7).
/// - AMX-INT8: leaf 7 EDX bit 25; XCR0 XTILECFG and XTILEDATA (17, 18).
///
/// All need leaf 1 ECX OSXSAVE (bit 27) and leaf 7 present; AVX-VNNI also
/// needs subleaf 1 present.
pub fn usable_features(r: &CpuidRegs) -> u32 {
    const OSXSAVE: u32 = 1 << 27;
    const AVX: u32 = 1 << 28;
    const XCR0_AVX: u64 = 0b110;
    const XCR0_AVX512: u64 = 0b1110_0110;
    const XCR0_AMX: u64 = (1 << 17) | (1 << 18);
    if r.leaf1_ecx & OSXSAVE == 0 || r.max_leaf < 7 {
        return 0;
    }
    let has = |mask: u64| r.xcr0 & mask == mask;
    let avx = r.leaf1_ecx & AVX != 0 && has(XCR0_AVX);
    let mut f = 0;
    if avx && r.leaf7_ebx & (1 << 5) != 0 {
        f |= FEATURE_AVX2;
    }
    if avx && r.leaf7_eax >= 1 && r.leaf7_1_eax & (1 << 4) != 0 {
        f |= FEATURE_AVX_VNNI;
    }
    if r.leaf7_ebx & (1 << 16) != 0 && r.leaf7_ecx & (1 << 11) != 0 && has(XCR0_AVX512) {
        f |= FEATURE_AVX512_VNNI;
    }
    if r.leaf7_edx & (1 << 25) != 0 && has(XCR0_AMX) {
        f |= FEATURE_AMX_INT8;
    }
    f
}
