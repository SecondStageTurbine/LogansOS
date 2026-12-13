// SPDX-License-Identifier: MPL-2.0
//! OT-128 T0b: the machine measurements behind `SYS_MACHINE_REPORT`
//! (`machine_report_logic` is the record and the CPU-feature decode). The
//! kernel only measures; `tier-core` in userland decides the model tier.

use crate::arch::x86_64::per_cpu::{MAX_CPUS, current_cpu_id, tlb_shootdown_ready};
use crate::machine_report_logic::{CpuidRegs, Frozen, MachineReport, usable_features};
use core::arch::x86_64::{__cpuid, __cpuid_count};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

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
        CPU_FEATURES[cpu as usize].store(this_cpus_features(cpu), Ordering::Relaxed);
        CPU_ADMITTED[cpu as usize].store(true, Ordering::Release);
    }
}

/// This CPU's usable features (CPUID AND its own XCR0).
fn this_cpus_features(cpu: u32) -> u32 {
    let f = usable_features(&cpuid_regs());
    // Test only: CPU 1 claims no AVX2, as a core of a mixed part would, so the
    // scenario can see the intersection drop it.
    #[cfg(feature = "neo-test-machine-report-hetero")]
    let f = if cpu == 1 {
        f & !crate::machine_report_logic::FEATURE_AVX2
    } else {
        f
    };
    let _ = cpu;
    f
}

// ---- T0c: admission closes at the freeze (THINK 2026-12-07 §2.3) ----

/// The admission word: bit `i` (1 to 63) is AP `i`, admitted; bit 0 is
/// [`CLOSED`]. The BSP is always admitted and isn't in the word.
static ADMISSION: AtomicU64 = AtomicU64::new(0);
const CLOSED: u64 = 1;
/// APs that reached admission after the freeze and halted.
static APS_LATE: AtomicU32 = AtomicU32::new(0);

static FROZEN: AtomicBool = AtomicBool::new(false);
static FROZEN_A: AtomicU32 = AtomicU32::new(0);
static FROZEN_B: AtomicU32 = AtomicU32::new(0);
static FROZEN_FEATURES: AtomicU32 = AtomicU32::new(0);

/// Test only: released by the scenario (the post-CAS delayed AP).
#[cfg(feature = "neo-test-machine-report-delayed")]
static DELAY_RELEASE: AtomicBool = AtomicBool::new(false);

/// The AP the late and delayed tests hold back: the highest reported id.
#[cfg(any(
    feature = "neo-test-machine-report-late",
    feature = "neo-test-machine-report-delayed"
))]
pub fn held_cpu() -> u32 {
    (crate::arch::x86_64::smp::reported_cpu_count().min(MAX_CPUS) as u32).saturating_sub(1)
}

/// Called on each AP in `ap_entry`, after `enable_sse` (which applies the
/// BSP's XSAVE policy, so XGETBV reads the XCR0 this AP will run with) and the
/// `cpu_id` check, before the AP touches any shared state. Records the AP's
/// features, then sets its admission bit by CAS, which fails once [`CLOSED`]
/// is set. `false`: admission had closed. The caller halts, as for a rejected
/// AP; this function prints nothing (the serial lock is shared state).
pub fn admit_this_ap(cpu: u32) -> bool {
    if cpu == 0 || cpu as usize >= MAX_CPUS {
        return false;
    }
    // Test only: hold the last AP before its CAS until after the freeze.
    #[cfg(feature = "neo-test-machine-report-late")]
    if cpu == held_cpu() {
        while !FROZEN.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }
    CPU_FEATURES[cpu as usize].store(this_cpus_features(cpu), Ordering::Relaxed);
    let bit = 1u64 << cpu;
    let mut seen = ADMISSION.load(Ordering::Acquire);
    loop {
        if seen & CLOSED != 0 {
            APS_LATE.fetch_add(1, Ordering::Release);
            return false;
        }
        match ADMISSION.compare_exchange_weak(seen, seen | bit, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => break,
            Err(now) => seen = now,
        }
    }
    // Test only: hold the last AP after a successful CAS, before its per-CPU
    // init, until the scenario releases it.
    #[cfg(feature = "neo-test-machine-report-delayed")]
    if cpu == held_cpu() {
        while !DELAY_RELEASE.load(Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }
    true
}

/// The freeze: once, from `main.rs` right after `bring_up_aps()`. Closes
/// admission (one `fetch_or`, linearized with every AP's CAS), computes A, B
/// and the features of every admitted CPU, unregisters every launched AP that
/// isn't admitted (relay 852 1a: a late or never-resuming AP must not be a
/// `stop_others` target), then publishes the three values behind one
/// `Release` flag.
pub fn freeze() {
    // Control only: leave admission open, so a late AP is admitted.
    #[cfg(not(feature = "neo-test-machine-report-late-open"))]
    let word = ADMISSION.fetch_or(CLOSED, Ordering::AcqRel);
    #[cfg(feature = "neo-test-machine-report-late-open")]
    let word = ADMISSION.load(Ordering::Acquire);
    let admitted = word & !CLOSED;
    let reported = crate::arch::x86_64::smp::reported_cpu_count();
    let me = current_cpu_id();
    let mut features = this_cpus_features(me);
    for cpu in 1..MAX_CPUS as u32 {
        if admitted & (1u64 << cpu) != 0 {
            features &= CPU_FEATURES[cpu as usize].load(Ordering::Relaxed);
        } else if cpu != me && crate::arch::x86_64::apic::cpu_registered(cpu) {
            // Launched (registered) but not admitted. Controls only: skip it.
            // The open-admission control models revision 3, which had no
            // unregistering; with it unregistered, the admitted late AP would
            // become ready with no LAPIC id and the first IPI to it would trip
            // `send_fixed_ipi`'s assertion instead of the scenario's check.
            #[cfg(not(any(
                feature = "neo-test-machine-report-late-noreg",
                feature = "neo-test-machine-report-late-open"
            )))]
            crate::arch::x86_64::apic::unregister_lapic_id(cpu);
            crate::serial_println!(
                "[ kernel ] smp: cpu_id={} left offline - not admitted by the freeze",
                cpu
            );
        }
    }
    let b = admitted.count_ones() + 1;
    FROZEN_A.store(reported as u32, Ordering::Relaxed);
    FROZEN_B.store(b, Ordering::Relaxed);
    FROZEN_FEATURES.store(features, Ordering::Relaxed);
    FROZEN.store(true, Ordering::Release);
    crate::serial_println!(
        "[ kernel ] machine: frozen reported={} admitted={} features={:#x}",
        reported,
        b,
        features
    );
}

/// The frozen facts, or `None` before the freeze.
pub fn frozen() -> Option<Frozen> {
    if !FROZEN.load(Ordering::Acquire) {
        return None;
    }
    Some(Frozen {
        cpus_reported: FROZEN_A.load(Ordering::Relaxed),
        cpus_admitted: FROZEN_B.load(Ordering::Relaxed),
        features: FROZEN_FEATURES.load(Ordering::Relaxed),
    })
}

/// Test only: the admission word, and the late count.
#[cfg(feature = "neo-test-machine-report")]
pub fn admission_for_test() -> (u64, u32) {
    (
        ADMISSION.load(Ordering::Acquire),
        APS_LATE.load(Ordering::Acquire),
    )
}

/// Test only: release the delayed AP.
#[cfg(feature = "neo-test-machine-report-delayed")]
pub fn release_delayed_for_test() {
    DELAY_RELEASE.store(true, Ordering::Release);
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
