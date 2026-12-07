// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0b: the machine measurements behind `SYS_MACHINE_REPORT`
//! (`machine_report_logic` is the record and the CPU-feature decode). The
//! kernel only measures; `tier-core` in userland decides the model tier.

use crate::arch::x86_64::per_cpu::{MAX_CPUS, current_cpu_id, tlb_shootdown_ready};
use crate::machine_report_logic::{CpuidRegs, MachineReport, usable_features};
use core::arch::x86_64::{__cpuid, __cpuid_count};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Each CPU's usable features, read on that CPU by [`record_this_cpu`] before
/// it first marks itself ready (relay 778 F3). Nothing assumes the cores
/// agree: a hybrid part could, in principle, give a feature to some cores and
/// not others, and a feature one core lacks isn't one the machine has.
static CPU_FEATURES: [AtomicU32; MAX_CPUS] = [const { AtomicU32::new(0) }; MAX_CPUS];

/// Set once by [`record_this_cpu`], after its features, and never cleared
/// (relay 792 F3). Feature membership follows this, not the shootdown ready
/// bit: quiescing for a shootdown isn't leaving the machine, and a CPU that
/// resumes mid-call must still veto the features it lacks.
static CPU_ADMITTED: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];

/// Record this CPU's usable features. Called on each CPU, once, just before
/// its first `mark_tlb_shootdown_ready()` (the BSP's preemption-ready point
/// and `run_ap_bootstrap`). The ready bit's `AcqRel` swap publishes this
/// store; a reader that sees the bit with `Acquire` sees the features.
pub fn record_this_cpu(cpu: u32) {
    if (cpu as usize) < MAX_CPUS {
        let f = usable_features(&cpuid_regs());
        // Test only: CPU 1 claims no AVX2, as a core of a mixed part would,
        // so the scenario can see the intersection drop it.
        #[cfg(feature = "neo-test-machine-report-hetero")]
        let f = if cpu == 1 {
            f & !crate::machine_report_logic::FEATURE_AVX2
        } else {
            f
        };
        CPU_FEATURES[cpu as usize].store(f, Ordering::Relaxed);
        CPU_ADMITTED[cpu as usize].store(true, Ordering::Release);
    }
}

/// CPUID and XCR0 on the calling CPU; [`record_this_cpu`] runs it on each.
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

/// Free frames in every zone of the frame allocator, as bytes (relay 778 F2).
/// The allocator keeps each zone's free-page count as blocks enter and leave
/// its lists, so this reads at most three counts under the allocator lock:
/// constant work with interrupts off, whatever the memory size or how
/// fragmented it is. The only other wait is for the lock itself, as for any
/// frame allocation.
fn free_bytes() -> u64 {
    crate::mm::with_frame_alloc(|fa| fa.free_pages_counted()).saturating_mul(4096)
}

/// The CPUs up now, and the features every admitted CPU has, in one pass.
///
/// **CPUs up** (a snapshot): this CPU, and every reported CPU whose
/// `tlb_shootdown_ready` bit reads true. An AP that bring-up rejected never
/// sets the bit. The bit lags bring-up and quiesce withdraws it for a while,
/// so the count is at least 1 and never more than reported.
///
/// **Features** (relay 778 F3, relay 792): the intersection of the caller's
/// own, read now, and the recorded features of every CPU that was ever
/// admitted ([`CPU_ADMITTED`], set once, never cleared), whether or not it is
/// ready this instant. A CPU quiescing for a shootdown still vetoes what it
/// lacks, so it can't resume into a mask that promises it a feature. The
/// `Acquire` load of the flag makes its recorded features visible.
fn cpus_up_with(ready: impl Fn(u32) -> bool) -> (u32, u32) {
    let reported = crate::arch::x86_64::smp::reported_cpu_count().min(MAX_CPUS) as u32;
    let mut features = usable_features(&cpuid_regs());
    let me = current_cpu_id();
    let mut up = 0;
    for c in 0..reported {
        if CPU_ADMITTED[c as usize].load(Ordering::Acquire) {
            features &= CPU_FEATURES[c as usize].load(Ordering::Relaxed);
        }
        if c == me || ready(c) {
            up += 1;
        }
    }
    (up, features)
}

fn cpus_up() -> (u32, u32) {
    cpus_up_with(tlb_shootdown_ready)
}

/// Test only (relay 792 F3): the same pass with a CPU forced to read as not
/// ready, as if it were quiescing for a shootdown.
#[cfg(feature = "neo-test-machine-report")]
pub fn cpus_up_without_for_test(cpu: u32) -> (u32, u32) {
    cpus_up_with(|c| c != cpu && tlb_shootdown_ready(c))
}

/// Measure now.
pub fn snapshot() -> MachineReport {
    let (cores_online, features) = cpus_up();
    MachineReport {
        features,
        ram_usable_bytes: ram_usable_bytes(),
        free_bytes: free_bytes(),
        cores_online,
        // No bandwidth probe in this kernel (T0d adds one).
        bandwidth_mbps: 0,
        // No GPU driver has a logit oracle yet (OT-128 G6).
        usable_gpu_bytes: 0,
    }
}
