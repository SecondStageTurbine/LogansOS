// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0b: the machine measurements behind `SYS_MACHINE_REPORT`
//! (`machine_report_logic` is the record and the CPU-feature decode). The
//! kernel only measures; `tier-core` in userland decides the model tier.

use crate::machine_report_logic::{CpuidRegs, MachineReport, usable_features};
use core::arch::x86_64::{__cpuid, __cpuid_count};

/// CPUID and XCR0 on the calling CPU. A hybrid part reports the same feature
/// bits on every core, and every CPU runs the same XCR0 setup.
fn cpuid_regs() -> CpuidRegs {
    let max_leaf = __cpuid(0).eax;
    let leaf1_ecx = __cpuid(1).ecx;
    let (leaf7_eax, leaf7_ebx, leaf7_ecx, leaf7_edx) = if max_leaf >= 7 {
        let l = __cpuid_count(7, 0);
        (l.eax, l.ebx, l.ecx, l.edx)
    } else {
        (0, 0, 0, 0)
    };
    let leaf7_1_eax = if max_leaf >= 7 && leaf7_eax >= 1 {
        __cpuid_count(7, 1).eax
    } else {
        0
    };
    let xcr0 = if leaf1_ecx & (1 << 27) != 0 {
        // SAFETY: CPUID reports OSXSAVE, so CR4.OSXSAVE is set and XGETBV(0)
        // is valid.
        unsafe { core::arch::x86_64::_xgetbv(0) }
    } else {
        0
    };
    CpuidRegs {
        max_leaf,
        leaf1_ecx,
        leaf7_eax,
        leaf7_ebx,
        leaf7_ecx,
        leaf7_edx,
        leaf7_1_eax,
        xcr0,
    }
}

/// The bytes Limine's memory map calls usable (the whole machine's, not only
/// the frame allocator's zone).
fn ram_usable_bytes() -> u64 {
    let Some(resp) = crate::MEMMAP_REQUEST.response() else {
        return 0;
    };
    resp.entries()
        .iter()
        .filter(|e| e.type_ == limine::memmap::MEMMAP_USABLE)
        .fold(0u64, |sum, e| sum.saturating_add(e.length))
}

/// Free frames in every zone of the frame allocator, as bytes.
fn free_bytes() -> u64 {
    let (primary, admitted) = crate::mm::with_frame_alloc(|fa| fa.free_pages_by_zone());
    admitted
        .iter()
        .flatten()
        .fold(primary, |sum, &p| sum.saturating_add(p))
        .saturating_mul(4096)
}

/// The CPUs that came up, read once now: this CPU, and every reported CPU
/// whose `tlb_shootdown_ready` bit reads true (it finished scheduler init and
/// is entering its poll loop). An AP that bring-up rejected never sets the
/// bit, so it isn't counted, unlike Limine's reported count. The bit can lag
/// bring-up and shootdown quiesce withdraws it for a while, so this is a
/// snapshot (the lesson of OT-128 C0's relay 749), never more than reported.
fn cores_up() -> u32 {
    use crate::arch::x86_64::per_cpu::{MAX_CPUS, current_cpu_id, tlb_shootdown_ready};
    let reported = crate::arch::x86_64::smp::reported_cpu_count().min(MAX_CPUS) as u32;
    let me = current_cpu_id();
    (0..reported)
        .filter(|&c| c == me || tlb_shootdown_ready(c))
        .count() as u32
}

/// Measure now.
pub fn snapshot() -> MachineReport {
    MachineReport {
        features: usable_features(&cpuid_regs()),
        ram_usable_bytes: ram_usable_bytes(),
        free_bytes: free_bytes(),
        cores_online: cores_up(),
        // No bandwidth probe in this kernel (T0d adds one).
        bandwidth_mbps: 0,
        // No GPU driver has a logit oracle yet (OT-128 G6).
        usable_gpu_bytes: 0,
    }
}
