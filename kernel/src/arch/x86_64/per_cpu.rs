// SPDX-License-Identifier: MPL-2.0
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};

use x86_64::VirtAddr;
use x86_64::registers::control::Cr3Flags;
use x86_64::registers::model_specific::{GsBase, KernelGsBase};
use x86_64::structures::paging::PhysFrame;
use x86_64::structures::tss::TaskStateSegment;

use crate::mm::tlb_shootdown::ShootdownPayload;
use crate::serial_println;

/// Per-CPU state slots reserved for Phase 2 SMP.
pub const MAX_CPUS: usize = 64;

#[allow(dead_code)]
pub const KERNEL_RSP_OFFSET: usize = 0;
#[allow(dead_code)]
pub const USER_RSP_SAVE_OFFSET: usize = 8;
#[allow(dead_code)]
pub const SLAB_STATE_OFFSET: usize = 16;
#[allow(dead_code)]
pub const CPU_ID_OFFSET: usize = 24;
/// B-37 / OT-134 P0: `irq_depth`, the count of maskable-interrupt entries this
/// CPU is inside (0 in thread context). The entry stubs raise and lower it with
/// `gs:[28]`, so it has a fixed offset: the word that was padding after
/// `cpu_id`, so no other field moves.
#[allow(dead_code)]
pub const IRQ_DEPTH_OFFSET: usize = 28;

// B-38: the relay 1057 controls bring back the reviewed defects.
#[cfg(all(
    any(
        feature = "sink-gate-gs-unchecked",
        feature = "sink-gate-panic-by-id",
        feature = "sink-gate-nmi-unstaged"
    ),
    not(feature = "neo-test")
))]
compile_error!(
    "sink-gate-gs-unchecked, sink-gate-panic-by-id and sink-gate-nmi-unstaged are test-only controls"
);

// OT-134 P0b: its two test-only controls.
#[cfg(all(
    any(
        feature = "irq-tail-enable-unchecked",
        feature = "panic-flush-in-interrupt"
    ),
    not(feature = "neo-test")
))]
compile_error!("irq-tail-enable-unchecked and panic-flush-in-interrupt are test-only controls");

// B-37: the carry-off control leaves stale counts behind by design.
#[cfg(all(feature = "irq-depth-carry-off", not(feature = "neo-test")))]
compile_error!("irq-depth-carry-off is a test-only control");

/// Per-CPU data block addressed through IA32_GS_BASE in kernel mode.
///
/// Offsets 0 and 8 are consumed by syscall entry/exit assembly. Keep the
/// layout in sync with `kernel/src/arch/x86_64/syscall_entry.S`.
#[repr(C, align(64))]
pub struct PerCpu {
    pub kernel_rsp: UnsafeCell<u64>,
    pub user_rsp_save: UnsafeCell<u64>,
    pub slab_state: UnsafeCell<*mut ()>,
    pub cpu_id: UnsafeCell<u32>,
    /// See [`IRQ_DEPTH_OFFSET`]. Written only by this CPU (its entry stubs and
    /// the switch wrappers' carry); read by this CPU.
    pub irq_depth: UnsafeCell<u32>,
    pub active_pmap_cr3: AtomicU64,
    pub scheduler_ptr: AtomicPtr<()>,
    pub tss_ptr: AtomicPtr<TaskStateSegment>,
    pub current_thread_id: AtomicU64,
    /// The held-spin-lock counter of the thread this CPU runs
    /// (`sync::held`); null until this CPU's scheduler first publishes one,
    /// which charges the boot counter meanwhile.
    pub held_spin: AtomicPtr<core::sync::atomic::AtomicU32>,
    pub pending_shootdown: AtomicPtr<ShootdownPayload>,
    pub tlb_shootdown_ready: AtomicBool,
    /// The lowest address of the kernel stack of the thread this CPU last
    /// switched in (0: it owns none), and that thread's name, for the
    /// canary check in the timer interrupt (`sched::stack_canary`). Stored
    /// under the scheduler lock at every switch; read lock-free.
    #[cfg(not(feature = "kthread-stack-unchecked"))]
    pub current_stack_floor: AtomicU64,
    #[cfg(not(feature = "kthread-stack-unchecked"))]
    pub current_name_ptr: AtomicPtr<u8>,
    #[cfg(not(feature = "kthread-stack-unchecked"))]
    pub current_name_len: AtomicU64,
    /// OT-61 C1.3b: the pid of the thread this CPU last switched in, stored
    /// under its scheduler lock on every switch. A process retire reads it on
    /// every CPU to send the reschedule IPI to the ones running a sibling
    /// (CP-86). 0 (the kernel) until the first switch.
    #[cfg(feature = "browser-runtime")]
    pub current_pid: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub cr3_writes_skipped: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub cr3_writes_performed: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_ipis_received: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_request_sent_tsc: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_last_ack_cycles: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_max_ack_cycles: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_retry_ipis_sent: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_timeouts: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_self_invalidations: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_full_flushes: AtomicU64,
    #[cfg(feature = "neo-test-instrumentation")]
    pub shootdown_invlpg_pages: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_context_switches: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_dispatches: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_ready_queue_depth: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_ready_queue_high_water: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_run_ticks: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_idle_ticks: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_timer_preemptions: AtomicU64,
    #[cfg(feature = "kernel-observability")]
    pub sched_voluntary_yields: AtomicU64,
}

unsafe impl Sync for PerCpu {}

impl PerCpu {
    #[allow(clippy::declare_interior_mutable_const)] // per-CPU area template — UnsafeCell is the point
    pub const EMPTY: Self = Self {
        kernel_rsp: UnsafeCell::new(0),
        user_rsp_save: UnsafeCell::new(0),
        slab_state: UnsafeCell::new(core::ptr::null_mut()),
        cpu_id: UnsafeCell::new(0),
        irq_depth: UnsafeCell::new(0),
        active_pmap_cr3: AtomicU64::new(0),
        scheduler_ptr: AtomicPtr::new(core::ptr::null_mut()),
        tss_ptr: AtomicPtr::new(core::ptr::null_mut()),
        current_thread_id: AtomicU64::new(u64::MAX),
        held_spin: AtomicPtr::new(core::ptr::null_mut()),
        pending_shootdown: AtomicPtr::new(core::ptr::null_mut()),
        tlb_shootdown_ready: AtomicBool::new(false),
        #[cfg(not(feature = "kthread-stack-unchecked"))]
        current_stack_floor: AtomicU64::new(0),
        #[cfg(not(feature = "kthread-stack-unchecked"))]
        current_name_ptr: AtomicPtr::new(core::ptr::null_mut()),
        #[cfg(not(feature = "kthread-stack-unchecked"))]
        current_name_len: AtomicU64::new(0),
        #[cfg(feature = "browser-runtime")]
        current_pid: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        cr3_writes_skipped: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        cr3_writes_performed: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_ipis_received: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_request_sent_tsc: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_last_ack_cycles: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_max_ack_cycles: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_retry_ipis_sent: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_timeouts: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_self_invalidations: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_full_flushes: AtomicU64::new(0),
        #[cfg(feature = "neo-test-instrumentation")]
        shootdown_invlpg_pages: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_context_switches: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_dispatches: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_ready_queue_depth: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_ready_queue_high_water: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_run_ticks: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_idle_ticks: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_timer_preemptions: AtomicU64::new(0),
        #[cfg(feature = "kernel-observability")]
        sched_voluntary_yields: AtomicU64::new(0),
    };
}

pub static PER_CPU: [PerCpu; MAX_CPUS] = [const { PerCpu::EMPTY }; MAX_CPUS];

/// Read the current CPU's id from gs:[24]. Single instruction.
///
/// Caller must have GS-base wired to the calling CPU's PerCpu slot; safe in
/// any kernel context after `init_bsp()` (BSP) or `init_ap()` (AP).
#[inline]
pub fn current_cpu_id() -> u32 {
    let cpu_id: u32;
    unsafe {
        core::arch::asm!(
            "mov {0:e}, gs:[24]",
            out(reg) cpu_id,
            options(nostack, readonly, preserves_flags),
        );
    }
    cpu_id
}

const _: () = assert!(core::mem::offset_of!(PerCpu, irq_depth) == IRQ_DEPTH_OFFSET);

/// B-37 / B-38: set once the boot CPU's GS base names its slot. Before that no
/// interrupt is enabled, so nothing reads `irq_depth`, and [`kernel_gs_slot`]
/// answers `None`.
#[cfg(not(all(feature = "irq-depth-off", feature = "sink-gate-stage-off")))]
static BSP_GS_READY: AtomicBool = AtomicBool::new(false);

/// B-37 / B-38 (CP-44): this CPU's slot, if `IA32_GS_BASE` names one, read
/// without any `gs:` access. `None` before the boot CPU's GS is set, and on
/// any other base: a fatal trap or an NMI that arrived on the user's GS. Call
/// with interrupts off, so the slot stays this CPU's while it is used.
#[cfg(not(all(feature = "irq-depth-off", feature = "sink-gate-stage-off")))]
pub fn kernel_gs_slot() -> Option<&'static PerCpu> {
    if !BSP_GS_READY.load(Ordering::Acquire) {
        return None;
    }
    let base = GsBase::read().as_u64();
    let first = PER_CPU.as_ptr() as u64;
    let size = core::mem::size_of::<PerCpu>() as u64;
    if base < first
        || base >= first + size * MAX_CPUS as u64
        || !(base - first).is_multiple_of(size)
    {
        return None;
    }
    Some(&PER_CPU[((base - first) / size) as usize])
}

/// B-37: this CPU's `irq_depth`, read through `gs:` (kernel GS only). The
/// switch wrappers' assertion (OT-134 P0b), and in test builds the
/// syscall-entry check and the scenarios.
#[cfg(all(
    not(feature = "irq-depth-off"),
    any(feature = "neo-test", not(feature = "irq-tail-off"))
))]
#[inline(always)]
pub fn irq_depth() -> u32 {
    let depth: u32;
    // SAFETY: kernel GS names this CPU's slot (the callers above).
    unsafe {
        core::arch::asm!(
            "mov {0:e}, gs:[28]",
            out(reg) depth,
            options(nostack, readonly, preserves_flags),
        );
    }
    depth
}

/// B-37 test builds: an interrupt nests at most a few levels, so a larger
/// count is an unbalanced raise or lower (a wrap past 0 reads as ~4 billion).
#[cfg(all(
    feature = "neo-test",
    feature = "irq-tail-off",
    not(feature = "irq-depth-off")
))]
pub fn irq_depth_check_small(depth: u32, at: &str) {
    if depth > 8 {
        panic!("irq_depth={} at {}: the count is unbalanced", depth, at);
    }
}

/// B-37: whether this CPU is inside a maskable interrupt's body, safely from
/// any context, including a print before GS is set or a fatal trap that may
/// have arrived on the user's GS: false until the boot CPU's GS is set, false
/// with interrupts on (an interrupt body runs with IF=0, and the stage-only
/// rule is for those), and otherwise read through `IA32_GS_BASE` only if it
/// names a slot in `PER_CPU` (no `gs:` access).
#[cfg(not(feature = "irq-depth-off"))]
pub fn in_interrupt() -> bool {
    if x86_64::instructions::interrupts::are_enabled() {
        return false;
    }
    let Some(slot) = kernel_gs_slot() else {
        return false;
    };
    // SAFETY: this CPU's own slot; the word is only written by this CPU.
    unsafe { core::ptr::read_volatile(slot.irq_depth.get()) != 0 }
}

/// B-37: a context switch takes this CPU's count with the outgoing thread
/// (`scheduler::carry_irq_depth`): returns it and leaves 0 for the next.
/// Only with OT-134 P0b's kill switch, which brings the carry back.
#[cfg(all(feature = "irq-tail-off", not(feature = "irq-depth-off")))]
#[inline(always)]
pub fn irq_depth_take() -> u32 {
    let depth: u32;
    // SAFETY: kernel GS (the scheduler's switch wrappers); this CPU's word,
    // with interrupts off.
    unsafe {
        core::arch::asm!(
            "xchg {0:e}, gs:[28]",
            inout(reg) 0u32 => depth,
            options(nostack, preserves_flags),
        );
    }
    depth
}

/// B-37: the thread runs again (on whatever CPU): its count comes back.
#[cfg(all(feature = "irq-tail-off", not(feature = "irq-depth-off")))]
#[inline(always)]
pub fn irq_depth_restore(depth: u32) {
    // SAFETY: kernel GS; this CPU's word, with interrupts off.
    unsafe {
        core::arch::asm!(
            "mov dword ptr gs:[28], {0:e}",
            in(reg) depth,
            options(nostack, preserves_flags),
        );
    }
}

/// Return a reference to the current CPU's PerCpu slot.
#[inline]
pub fn current_per_cpu() -> &'static PerCpu {
    &PER_CPU[current_cpu_id() as usize]
}

#[inline]
pub fn encode_cr3(frame: PhysFrame, flags: Cr3Flags) -> u64 {
    frame.start_address().as_u64() | flags.bits()
}

#[inline]
#[allow(dead_code)]
pub fn current_thread_id() -> u64 {
    current_per_cpu().current_thread_id.load(Ordering::Relaxed)
}

#[inline]
pub fn set_current_thread_id(thread_id: u64) {
    current_per_cpu()
        .current_thread_id
        .store(thread_id, Ordering::Relaxed);
}

/// Publish the stack floor and name of the thread this CPU is switching in
/// (`sched::stack_canary::at_switch`). The floor goes to 0 first and is
/// stored last, so a reader that sees a floor sees that thread's name.
#[cfg(not(feature = "kthread-stack-unchecked"))]
#[inline]
pub fn set_current_stack(floor: u64, name: &'static str) {
    let pc = current_per_cpu();
    pc.current_stack_floor.store(0, Ordering::Relaxed);
    pc.current_name_ptr
        .store(name.as_ptr().cast_mut(), Ordering::Relaxed);
    pc.current_name_len
        .store(name.len() as u64, Ordering::Relaxed);
    pc.current_stack_floor.store(floor, Ordering::Relaxed);
}

/// The running CPU's published stack floor (0: none).
#[cfg(not(feature = "kthread-stack-unchecked"))]
#[inline]
pub fn current_stack_floor() -> u64 {
    current_per_cpu()
        .current_stack_floor
        .load(Ordering::Relaxed)
}

/// The name published with [`current_stack_floor`].
#[cfg(not(feature = "kthread-stack-unchecked"))]
pub fn current_name() -> &'static str {
    let pc = current_per_cpu();
    let ptr = pc.current_name_ptr.load(Ordering::Relaxed);
    let len = pc.current_name_len.load(Ordering::Relaxed) as usize;
    if ptr.is_null() {
        return "";
    }
    // SAFETY: the pair was stored from one `&'static str`. This CPU's own
    // interrupt handler reads it, and the only writer is this CPU's
    // scheduler with interrupts off, so the two words are never read
    // between two stores of a different name.
    unsafe { core::str::from_utf8_unchecked(core::slice::from_raw_parts(ptr, len)) }
}

/// The id of the thread this CPU last switched in.
#[cfg(not(feature = "kthread-stack-unchecked"))]
#[inline]
pub fn current_thread_id_relaxed() -> u64 {
    current_per_cpu().current_thread_id.load(Ordering::Relaxed)
}

/// `kthread_stack_overflow`: [`timer_stack_top`], or 0 with the canary's
/// kill-switch on.
#[cfg(feature = "neo-test-kthread-stack-overflow")]
pub fn timer_stack_top_for_test() -> u64 {
    #[cfg(not(feature = "kthread-stack-unchecked"))]
    let top = timer_stack_top();
    #[cfg(feature = "kthread-stack-unchecked")]
    let top = 0;
    top
}

/// The top of this CPU's timer interrupt stack, or 0 before its TSS exists.
#[cfg(not(feature = "kthread-stack-unchecked"))]
pub fn timer_stack_top() -> u64 {
    let tss = current_per_cpu().tss_ptr.load(Ordering::Acquire);
    if tss.is_null() {
        return 0;
    }
    // SAFETY: a non-null `tss_ptr` is this CPU's TSS in static storage,
    // written once at trap init and not changed in this field after.
    unsafe { (*tss).interrupt_stack_table[super::gdt::TIMER_IST_INDEX as usize].as_u64() }
}

/// OT-61 C1.3b: publish the pid of the thread this CPU is switching in
/// ([`PerCpu::current_pid`]). Called under the CPU's scheduler lock.
#[cfg(feature = "browser-runtime")]
#[inline]
pub fn set_current_pid(pid: u64) {
    current_per_cpu().current_pid.store(pid, Ordering::Release);
}

/// OT-61 C1.3b: the pid CPU `cpu` last switched in (see
/// [`PerCpu::current_pid`]).
#[cfg(feature = "browser-runtime")]
#[inline]
pub fn current_pid_of(cpu: usize) -> u64 {
    PER_CPU[cpu].current_pid.load(Ordering::Acquire)
}

pub fn init_bsp() {
    init_cpu(0, "BSP");
}

/// Initialize the calling AP's GS-base. Sub-commit 1a defines this entry point;
/// sub-commit 1b wires it into AP startup.
pub fn init_ap(cpu_id: u32) {
    init_cpu(cpu_id, "AP");
}

fn init_cpu(cpu_id: u32, role: &str) {
    let idx = cpu_id as usize;
    assert!(idx < MAX_CPUS, "per_cpu: cpu_id exceeds MAX_CPUS");

    let pc = &PER_CPU[idx];
    unsafe {
        *pc.cpu_id.get() = cpu_id;
    }

    let per_cpu_addr = pc as *const PerCpu as u64;

    GsBase::write(VirtAddr::new(per_cpu_addr));
    KernelGsBase::write(VirtAddr::new(0));
    #[cfg(not(all(feature = "irq-depth-off", feature = "sink-gate-stage-off")))]
    if cpu_id == 0 {
        BSP_GS_READY.store(true, Ordering::Release);
    }

    serial_println!(
        "[ kernel ] per_cpu: PER_CPU[{}] at 0x{:016x} → IA32_GS_BASE ({})",
        cpu_id,
        per_cpu_addr,
        role
    );
}

#[inline]
pub fn set_kernel_rsp(rsp: u64) {
    let pc = current_per_cpu();
    unsafe {
        *pc.kernel_rsp.get() = rsp;
    }
}

#[inline]
pub fn slab_state() -> *mut () {
    let pc = current_per_cpu();
    unsafe { *pc.slab_state.get() }
}

#[inline]
#[allow(dead_code)]
pub fn set_slab_state(ptr: *mut ()) {
    let pc = current_per_cpu();
    unsafe {
        *pc.slab_state.get() = ptr;
    }
}

#[inline]
pub fn set_slab_state_for_cpu(cpu_id: u32, ptr: *mut ()) {
    let idx = cpu_id as usize;
    assert!(idx < MAX_CPUS, "per_cpu: cpu_id exceeds MAX_CPUS");
    unsafe {
        *PER_CPU[idx].slab_state.get() = ptr;
    }
}

#[inline]
pub fn mark_tlb_shootdown_ready() {
    // Call only after this CPU has IDT/LAPIC/per-CPU/slab/scheduler state and IF=1.
    set_current_tlb_shootdown_ready(true);
}

#[inline]
pub fn set_current_tlb_shootdown_ready(ready: bool) -> bool {
    current_per_cpu()
        .tlb_shootdown_ready
        .swap(ready, Ordering::AcqRel)
}

#[inline]
pub fn tlb_shootdown_ready(cpu_id: u32) -> bool {
    let idx = cpu_id as usize;
    if idx >= MAX_CPUS {
        return false;
    }
    PER_CPU[idx].tlb_shootdown_ready.load(Ordering::Acquire)
}
