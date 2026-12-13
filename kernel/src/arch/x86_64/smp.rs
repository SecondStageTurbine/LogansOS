// SPDX-License-Identifier: MPL-2.0
//! SMP application-processor bring-up via the Limine MP protocol.
//!
//! Sub-commit 2 brings APs from firmware-parked state into their per-CPU
//! scheduler bootstrap loops. APs do not receive routed user work yet.

use limine::mp::MpInfo;
use limine::request::MpRequest;

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::arch::halt_forever;
use crate::arch::x86_64::{self, apic, per_cpu};
use crate::mm;
use crate::sched;
use crate::serial_println;

/// Limine MP request. CP-68: x2APIC is requested (`MP_FLAG_X2APIC`), so
/// firmware that has x2APIC enabled or locked still boots: without the flag,
/// Limine must disable x2APIC before handoff and refuses to boot where it
/// cannot ("Kernel does not support x2APIC, but machine requires it"). Limine
/// enables x2APIC wherever the CPU supports it and reports the result in the
/// response's flags; `apic` drives that mode. The `xapic-only` kill-switch
/// keeps today's request (no flag): xAPIC wherever firmware allows it.
#[used]
#[unsafe(link_section = ".requests")]
pub static MP_REQUEST: MpRequest = MpRequest::new(MP_REQUEST_FLAGS);

#[cfg(not(feature = "xapic-only"))]
const MP_REQUEST_FLAGS: u64 = limine::mp::MP_FLAG_X2APIC;
#[cfg(feature = "xapic-only")]
const MP_REQUEST_FLAGS: u64 = 0;

/// Limine's MP response flag: x2APIC has been enabled.
const MP_RESPONSE_X2APIC: u32 = 1 << 0;

static BSP_APIC_INITIALIZED: AtomicBool = AtomicBool::new(false);

/// AP readiness-barrier counter. Each AP increments this once it has finished ALL
/// per-CPU heap/buddy init (`slab::init_per_cpu` + its scheduler `Box`) and is
/// about to idle. `bring_up_aps` waits on it so the BSP does not run
/// `init_bsp`/`smoke_test` — which spawn IF=0, heap-allocating threads — while APs
/// are still contending the shared heap/buddy locks during their own init. The
/// race is invisible under QEMU's serialized TCG but deadlocks on real multi-core
/// silicon once the heap is large (the 768 MiB Stage-B heap + MAX_ORDER 16 widen
/// the lock-hold window). See `run_ap_bootstrap`.
static APS_READY: AtomicU32 = AtomicU32::new(0);

/// APs that could not run under the boot CPU's FPU save policy and stayed
/// offline (#52 review, item 1). A census only: bringup decides from each
/// AP's own [`AP_REJECTED`] slot.
static APS_REJECTED: AtomicU32 = AtomicU32::new(0);

/// Per AP: set by that AP alone when it can't run under the FPU save policy
/// (relay 872 item 3). The BSP reads only the slot of the AP it launched, so
/// a rejection that lands after the BSP timed its AP out never touches the
/// next one's registration.
static AP_REJECTED: [AtomicBool; per_cpu::MAX_CPUS] =
    [const { AtomicBool::new(false) }; per_cpu::MAX_CPUS];

/// The rejection's verdict, for the BSP's line: kind, then its two values,
/// written before the flag (plain atomics: no lock before admission).
#[cfg(feature = "xsave-fpu")]
static AP_REJECTION: [[AtomicU64; 3]; per_cpu::MAX_CPUS] =
    [const { [const { AtomicU64::new(0) }; 3] }; per_cpu::MAX_CPUS];

/// This AP can't run under the FPU save policy: its own slot only.
fn record_rejection(cpu_id: u32, rejection: x86_64::Rejection) {
    #[cfg(feature = "xsave-fpu")]
    {
        use x86_64::fpu_logic::ApVerdict;
        let (kind, a, b) = match rejection {
            ApVerdict::Admit => (0, 0, 0),
            ApVerdict::NoXsave => (1, 0, 0),
            ApVerdict::Xcr0Mismatch { xcr0 } => (2, xcr0, 0),
            ApVerdict::AreaTooSmall { need, area } => (3, need as u64, area as u64),
        };
        let slot = &AP_REJECTION[cpu_id as usize];
        slot[0].store(kind, Ordering::Relaxed);
        slot[1].store(a, Ordering::Relaxed);
        slot[2].store(b, Ordering::Relaxed);
    }
    #[cfg(not(feature = "xsave-fpu"))]
    match rejection {}
    // The census first, so a reader that sees the flag sees the count too
    // (the late-sample control's hold relies on it).
    #[cfg_attr(not(feature = "xsave-fpu"), allow(unreachable_code))]
    APS_REJECTED.fetch_add(1, Ordering::Release);
    AP_REJECTED[cpu_id as usize].store(true, Ordering::Release);
}

/// The verdict `record_rejection` stored for `cpu_id` (after its flag).
#[cfg(feature = "xsave-fpu")]
fn recorded_rejection(cpu_id: u32) -> x86_64::Rejection {
    use x86_64::fpu_logic::ApVerdict;
    let slot = &AP_REJECTION[cpu_id as usize];
    let (a, b) = (
        slot[1].load(Ordering::Relaxed),
        slot[2].load(Ordering::Relaxed),
    );
    match slot[0].load(Ordering::Relaxed) {
        1 => ApVerdict::NoXsave,
        2 => ApVerdict::Xcr0Mismatch { xcr0: a },
        3 => ApVerdict::AreaTooSmall {
            need: a as usize,
            area: b as usize,
        },
        _ => ApVerdict::Admit,
    }
}

/// `xsave_ap_policy`: how many APs bringup counted as started.
#[cfg(feature = "neo-test-xsave-ap-policy")]
static APS_STARTED: AtomicU32 = AtomicU32::new(0);

/// `xsave_ap_policy`: (APs counted as started, APs that signalled ready).
#[cfg(feature = "neo-test-xsave-ap-policy")]
pub fn aps_started_ready_for_test() -> (u32, u32) {
    (
        APS_STARTED.load(Ordering::Acquire),
        APS_READY.load(Ordering::Acquire),
    )
}

/// `xsave_ap_policy`: whether `cpu_id` is in the registry IPIs and
/// `cpu_stop::stop_others` target.
#[cfg(feature = "neo-test-xsave-ap-policy")]
pub fn cpu_registered_for_test(cpu_id: u32) -> bool {
    apic::cpu_registered(cpu_id)
}

/// `xsave_ap_policy`: how many APs stayed offline for the FPU save policy.
#[cfg(feature = "neo-test-xsave-ap-policy")]
pub fn aps_rejected_for_test() -> u32 {
    APS_REJECTED.load(Ordering::Acquire)
}

/// Called by each AP from `run_ap_bootstrap` once it has completed per-CPU init,
/// releasing one count of the BSP's `bring_up_aps` readiness barrier.
pub fn signal_ap_ready() {
    APS_READY.fetch_add(1, Ordering::Release);
}

/// Total CPUs Limine reports (BSP + APs), clamped to `MAX_CPUS`; 1 if the MP
/// response is unavailable. Ungated (unlike `reported_cpu_count`, which is
/// scoped to specific test features) so the OT-34 fork-join can size its
/// partition count to the real core count at runtime, and the AVX2 census can
/// tell when every CPU has reported.
#[cfg(any(
    feature = "threaded-matmul",
    feature = "freeze-watchdog",
    feature = "phase9-quantized-matmul",
    feature = "phase9-real-quant",
    feature = "neo-test-audio-hda-storm"
))]
pub fn online_cpu_count() -> usize {
    MP_REQUEST
        .response()
        .map(|response| response.cpus().len())
        .unwrap_or(1)
        .min(per_cpu::MAX_CPUS)
}

#[cfg(any(
    feature = "kernel-sysstat",
    feature = "machine-report",
    feature = "neo-test-irqsafe-mutex-bench",
    feature = "neo-test-phase2-perf-proxy-baseline",
    feature = "neo-test-ai-latency-oracle",
    feature = "neo-test-inference-preemptible-liveness"
))]
pub fn reported_cpu_count() -> usize {
    MP_REQUEST
        .response()
        .map(|response| response.cpus().len())
        .unwrap_or(1)
}

/// Initialize the BSP local APIC without starting APs.
///
/// Real PCI devices can deliver MSI/MSI-X interrupts during early block probe.
/// Their IDT handlers must be able to acknowledge with a local-APIC EOI even
/// though AP startup still waits until later in the boot sequence.
pub fn init_bsp_apic() {
    let response = match MP_REQUEST.response() {
        Some(response) => response,
        None => {
            serial_println!(
                "[ kernel ] smp: no MP response from Limine - BSP local APIC unavailable"
            );
            return;
        }
    };

    init_bsp_apic_once(response.bsp_lapic_id, response.flags);
}

fn init_bsp_apic_once(bsp_lapic_id: u32, response_flags: u32) {
    if BSP_APIC_INITIALIZED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        apic::init_bsp(bsp_lapic_id, response_flags & MP_RESPONSE_X2APIC != 0);
    }
}

/// Bring up secondary processors. Called by the BSP after `mm::init()` and
/// before `sched::init_bsp()`. APs construct their own per-CPU schedulers from
/// their terminal bootstrap step; they do not depend on BSP scheduler state.
pub fn bring_up_aps() {
    let response = match MP_REQUEST.response() {
        Some(response) => response,
        None => {
            serial_println!("[ kernel ] smp: no MP response from Limine - single-CPU boot");
            return;
        }
    };

    let bsp_lapic_id = response.bsp_lapic_id;
    init_bsp_apic_once(bsp_lapic_id, response.flags);

    let cpus = response.cpus();
    serial_println!(
        "[ kernel ] smp: Limine reports {} cpu(s); bsp_lapic_id={}",
        cpus.len(),
        bsp_lapic_id
    );

    let mut next_cpu_id = 1u32;
    let mut started = 0u32;
    for cpu in cpus {
        if cpu.lapic_id == bsp_lapic_id {
            continue;
        }

        let cpu_id = next_cpu_id;
        next_cpu_id += 1;
        if cpu_id as usize >= per_cpu::MAX_CPUS {
            serial_println!(
                "[ kernel ] smp: skipping cpu_id={} lapic_id={} - exceeds MAX_CPUS={}",
                cpu_id,
                cpu.lapic_id,
                per_cpu::MAX_CPUS
            );
            continue;
        }
        // Jarvis note 3: in xAPIC mode an ID above 255 cannot be named by an
        // IPI (reschedule, shootdown); never start a CPU nothing can reach.
        if !apic::ipi_addressable(cpu.lapic_id) {
            serial_println!(
                "[ kernel ] smp: skipping cpu_id={} lapic_id={} - above 255, not addressable in {} mode",
                cpu_id,
                cpu.lapic_id,
                apic::mode().name()
            );
            continue;
        }

        apic::register_lapic_id(cpu_id, cpu.lapic_id);
        serial_println!(
            "[ kernel ] smp: starting cpu_id={} lapic_id={}",
            cpu_id,
            cpu.lapic_id
        );
        // OT-41 / CP-29: serialize AP bringup. Start THIS AP, then wait for it to
        // finish ALL per-CPU init (slab + scheduler Box — both buddy/heap users)
        // and signal `APS_READY` BEFORE starting the next AP. Concurrent AP init
        // deadlocks on real multi-core silicon (invisible under QEMU's serialized
        // TCG): (1) the APs contend the shared buddy/heap lock with a wide hold
        // window (768 MiB heap + MAX_ORDER 16), and (2) any TLB-shootdown IPI
        // raised during a heap op targets sibling APs still in per-CPU init with
        // IF=0 (init_traps_ap does not `sti`) — they cannot ACK, so the sender
        // spin-waits forever. What each guard actually covers (do NOT conflate —
        // AAG 2026-07-19): this serialization closes vector (1) ALONE — only one
        // AP allocates at a time, so there is no AP-vs-AP buddy-lock contention.
        // Vector (2) (shootdown to an IF=0 AP) is closed by OT-59's I-16
        // shootdown-ready mask (`shootdown_ready_cpus_mask`), NOT by this
        // ordering: `signal_ap_ready()` is called just BEFORE `enable_interrupts()`,
        // so a just-signaled AP still has an IF=0 tail — but it isn't in the
        // shootdown-ready mask until it `mark_tlb_shootdown_ready()` after `sti`,
        // so no shootdown can target it. Keep BOTH guards: removing the I-16 mask
        // on the belief that serialization covers the IF=0 case would reopen
        // vector (2). (Degrade path below is diagnostic-preserving but does NOT
        // recover a boot if a wedged AP holds the global buddy lock.)
        // OT-128 T0c test only: the late and delayed scenarios hold one AP back
        // on purpose, so they shorten this wait (and the barrier's below)
        // rather than spend minutes of TCG time on it. Production unchanged.
        // The late-reject legs wait out the limit about seven times (a
        // timed-out AP stays counted as started, so each later wait expects
        // one ready signal too many): shorter still.
        const AP_READY_SPIN_LIMIT: u64 = if cfg!(feature = "neo-test-xsave-ap-policy-late-reject") {
            15_000_000
        } else if cfg!(any(
            feature = "neo-test-machine-report-late",
            feature = "neo-test-machine-report-delayed"
        )) {
            50_000_000
        } else {
            4_000_000_000
        };
        let expected = started + 1;
        // Relay 872 item 3: the rejection is read from this AP's own slot,
        // never from the global count, so an earlier AP that was timed out
        // and rejects late can't be taken for this one (and unregister it).
        // A slot is written once, by its AP; the BSP launches each CPU once.
        // The late-reject control: the old global count, its baseline read
        // before `bootstrap`.
        #[cfg(feature = "neo-test-xsave-ap-policy-global-count")]
        let rejected_before = APS_REJECTED.load(Ordering::Acquire);
        cpu.bootstrap(ap_entry, cpu_id as u64);
        started += 1;
        // `xsave_ap_policy`: hold the BSP here until this AP has decided, so
        // the late-sample control's window is always open (deterministic).
        #[cfg(feature = "neo-test-xsave-ap-policy")]
        for _ in 0..AP_READY_SPIN_LIMIT {
            if AP_REJECTED[cpu_id as usize].load(Ordering::Acquire)
                || APS_READY.load(Ordering::Acquire) >= expected
            {
                break;
            }
            core::hint::spin_loop();
        }
        // The revert-check (#57 re-check, relay 274): the old global count
        // with its baseline read after `bootstrap`, so this AP's rejection
        // is already in it and is lost; the BSP times out instead.
        #[cfg(feature = "neo-test-xsave-ap-policy-late-sample")]
        let rejected_before = APS_REJECTED.load(Ordering::Acquire);
        let rejected = || {
            #[cfg(not(any(
                feature = "neo-test-xsave-ap-policy-late-sample",
                feature = "neo-test-xsave-ap-policy-global-count"
            )))]
            {
                AP_REJECTED[cpu_id as usize].load(Ordering::Acquire)
            }
            #[cfg(any(
                feature = "neo-test-xsave-ap-policy-late-sample",
                feature = "neo-test-xsave-ap-policy-global-count"
            ))]
            {
                APS_REJECTED.load(Ordering::Acquire) != rejected_before
            }
        };
        let mut spins: u64 = 0;
        while APS_READY.load(Ordering::Acquire) < expected
            && !rejected()
            && spins < AP_READY_SPIN_LIMIT
        {
            core::hint::spin_loop();
            spins += 1;
        }
        if rejected() {
            // It halted in `ap_entry` and never signals ready: not started,
            // and no longer a CPU anything may send an IPI or NMI to.
            started -= 1;
            apic::unregister_lapic_id(cpu_id);
            #[cfg(feature = "xsave-fpu")]
            x86_64::report_rejection(recorded_rejection(cpu_id));
            serial_println!(
                "[ kernel ] smp: cpu_id={} lapic_id={} left offline - it cannot run under the FPU save policy",
                cpu_id,
                cpu.lapic_id
            );
        } else if APS_READY.load(Ordering::Acquire) < expected {
            serial_println!(
                "[ kernel ] smp: cpu_id={} did not signal ready within limit - proceeding (AP degraded)",
                cpu_id
            );
        }
    }

    serial_println!(
        "[ kernel ] smp: started {} AP(s) (serialized bringup)",
        started
    );
    #[cfg(feature = "neo-test-xsave-ap-policy")]
    APS_STARTED.store(started, Ordering::Release);

    // Backstop barrier: with serialized bringup every started AP has already
    // signaled `APS_READY` by here, so this is normally a no-op. Kept to emit the
    // ready-count line and to fail-safe (warn + proceed degraded) rather than brick
    // the boot if an AP was skipped/degraded above.
    let mut spins: u64 = 0;
    const BARRIER_LIMIT: u64 = if cfg!(feature = "neo-test-xsave-ap-policy-late-reject") {
        15_000_000
    } else if cfg!(any(
        feature = "neo-test-machine-report-late",
        feature = "neo-test-machine-report-delayed"
    )) {
        50_000_000
    } else {
        4_000_000_000
    };
    while APS_READY.load(Ordering::Acquire) < started && spins < BARRIER_LIMIT {
        core::hint::spin_loop();
        spins += 1;
    }
    let ready = APS_READY.load(Ordering::Acquire);
    if ready >= started {
        serial_println!(
            "[ kernel ] smp: AP ready-barrier cleared ({}/{} AP(s) up)",
            ready,
            started
        );
    } else {
        serial_println!(
            "[ kernel ] smp: AP ready-barrier TIMEOUT - only {}/{} AP(s) signaled; an AP is stuck in per-CPU init - proceeding degraded",
            ready,
            started
        );
    }
}

/// `neo-test-xsave-ap-policy-late-reject`: the rejected AP (the first
/// checked) waits until a second AP has been checked, which needs the BSP to
/// have timed it out; every admitted AP waits until that rejection is
/// counted. Both waits are bounded.
#[cfg(feature = "neo-test-xsave-ap-policy-late-reject")]
fn late_reject_hold(rejected: bool) {
    for _ in 0..4_000_000_000u64 {
        let done = if rejected {
            x86_64::fpu::ap_policy_for_test().1 >= 2
        } else {
            APS_REJECTED.load(Ordering::Acquire) >= 1
        };
        if done {
            return;
        }
        core::hint::spin_loop();
    }
}

/// Limine AP handoff target. Must never return.
unsafe extern "C" fn ap_entry(info: &MpInfo) -> ! {
    // CR0/CR4 are CPU-local. Enable SSE/SMEP/SMAP before this AP executes any
    // meaningful Rust path that might use compiler-emitted SIMD or user-access
    // policy state.
    // #52 review item 1: an AP that cannot run under the boot CPU's FPU save
    // policy stays offline (it never changes the policy). It halts before it
    // touches any shared state, and the bringup loop moves on.
    // OT-128 T0c, relay 872 item 1: only the CPU-local half here. Until this
    // AP is admitted it takes no lock, prints nothing and writes no shared
    // state but its own rejection slot; `publish_cpu_setup` (the diagnostic
    // lines, SMAP_ACTIVE, the feature censuses) runs after admission.
    // SAFETY: this AP owns its CR0/CR4; nothing else runs on it yet.
    let local = unsafe { x86_64::enable_sse_local() };

    let cpu_id = info.extra_argument() as u32;
    if cpu_id as usize >= per_cpu::MAX_CPUS {
        // Silent: the BSP set this id, so it can't happen; if it did, the
        // BSP's wait times out and says so.
        halt_forever();
    }
    // Relay 872 item 3's sequence: the rejected AP waits until the BSP has
    // timed it out and the next AP has been checked; that AP waits for this
    // rejection to land.
    #[cfg(feature = "neo-test-xsave-ap-policy-late-reject")]
    late_reject_hold(local.is_err());
    if let Err(rejection) = local {
        // Its own slot; the BSP prints the line.
        record_rejection(cpu_id, rejection);
        halt_forever();
    }

    // OT-128 T0c: admission. Before any shared state: record this AP's
    // features and set its admission bit; once the freeze has closed
    // admission, halt as a rejected AP does (the freeze unregisters it).
    #[cfg(feature = "machine-report")]
    if !crate::machine_report::admit_this_ap(cpu_id) {
        halt_forever();
    }
    x86_64::publish_cpu_setup();

    per_cpu::init_ap(cpu_id);

    let observed = per_cpu::current_cpu_id();
    if observed != cpu_id {
        serial_println!(
            "[ kernel ] smp: AP cpu_id={} sentinel MISMATCH (gs:[24] reads {}) - halting",
            cpu_id,
            observed
        );
        halt_forever();
    }

    x86_64::init_traps_ap(cpu_id);
    mm::slab::init_per_cpu(cpu_id);

    serial_println!(
        "[ kernel ] smp: AP cpu_id={} ready (lapic_id={}, processor_id={})",
        cpu_id,
        info.lapic_id,
        info.processor_id
    );

    sched::run_ap_bootstrap(cpu_id);
}
