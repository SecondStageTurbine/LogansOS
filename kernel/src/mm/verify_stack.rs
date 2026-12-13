// SPDX-License-Identifier: MPL-2.0
//! OT-129 rung 2b.3: the signature-verification stack.
//!
//! A dual-signature check (Ed25519 and ML-DSA-87) needs up to about 160 KiB
//! of stack; a kernel thread has 32 KiB. This is one 192 KiB stack, mapped
//! once at boot, on which a caller runs **one check at a time and nothing
//! else** (`docs/THINK-2026-12-13-ot129-2b3-install-admission.md`, 3.1):
//!
//! - **What runs on it.** Pure computation over kernel memory: no I/O, no
//!   park, no logging, no call back into the caller's subsystem. The closure
//!   gets the stack's bounds and returns a value.
//! - **Interrupts are off for the whole time on the stack.** The runner
//!   masks them itself and restores the caller's state. So no timer frame
//!   lands here, and the thread cannot be preempted, migrated or killed on
//!   it. NMI and double fault have their own stacks on every CPU; with this
//!   feature machine check runs on the double-fault stack too
//!   (`arch::x86_64::idt`), because masking does not stop it.
//! - **One masked section is one check.** `run_one` is: an interrupt
//!   window, take the lock, run the check, release the lock, an interrupt
//!   window. A caller that finds the lock held does not spin masked: every
//!   failed try is followed by an interrupt window (an instruction run with
//!   interrupts on, CP-73) before the next. So no CPU stays masked for more
//!   than one check plus the runner's overhead, whatever the contention
//!   (CP-63, CP-74, CP-91). The longest masked section is recorded.
//! - **The lock** is always taken with interrupts off, and nothing under it
//!   waits for an interrupt, I/O or another CPU (CP-2, CP-37). It is not
//!   fair. Nobody parks holding it. It is not re-entrant: a check must not
//!   call `run_one`.
//! - **The caller** must be somewhere it may take an interrupt and be
//!   preempted: it holds no spin lock and is not in an interrupt handler.
//!   A syscall body qualifies (the inference stack's waiters do the same).
//! - **Overflow.** The kernel emits no stack probes, so a guard page proves
//!   nothing by itself. 1 MiB of address space below the stack is unmapped,
//!   and the build records the largest single frame in the image against
//!   that. With it, running out is a fault and a stop (`#DF`, named). The
//!   canary and the depth used are checked after every call.
//!
//! The 48 frames come from the boot frame allocator, like the heap's.

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use signed_manifest_core::StackBounds;
use x86_64::VirtAddr;
use x86_64::structures::paging::{
    FrameAllocator, Mapper, Page, PageTableFlags, Size4KiB, Translate,
};

use super::verify_stack_logic as logic;
use crate::serial_println;

/// The region base (the start of the unmapped extent), or 0 before `init`.
static REGION: AtomicU64 = AtomicU64::new(0);
/// The lock. Taken and released only with interrupts off.
static HELD: AtomicBool = AtomicBool::new(false);
static HIGH_WATER: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
/// Tries that found the lock held.
static FAILED_TRIES: AtomicU64 = AtomicU64::new(0);
/// The longest masked section so far, in TSC cycles: a holder's (one check)
/// or a waiter's (one failed try).
static MAX_MASKED_CYCLES: AtomicU64 = AtomicU64::new(0);

/// Map the verification stack. Runs once in single-threaded boot, after the
/// heap and the inference stack, with the same mapper and frame allocator.
pub fn init<M, A>(mapper: &mut M, frame_alloc: &mut A)
where
    M: Mapper<Size4KiB> + Translate,
    A: FrameAllocator<Size4KiB>,
{
    let region = choose_region(mapper)
        .expect("verify stack: no unmapped region beside the kernel heap and image");
    // GLOBAL: never remapped, so its TLB entries survive CR3 switches like
    // the rest of the kernel half. Mapped before any user pmap exists, so
    // every pmap shares it and nothing is mapped or unmapped at run time.
    let flags = PageTableFlags::PRESENT
        | PageTableFlags::WRITABLE
        | PageTableFlags::NO_EXECUTE
        | PageTableFlags::GLOBAL;
    let first = Page::<Size4KiB>::containing_address(VirtAddr::new(logic::stack_bottom(region)));
    let last = Page::<Size4KiB>::containing_address(VirtAddr::new(logic::stack_top(region) - 1));
    for page in Page::range_inclusive(first, last) {
        let frame = frame_alloc
            .allocate_frame()
            .expect("verify stack: out of physical frames");
        // SAFETY: single-threaded boot before any user pmap or AP exists;
        // `choose_region` verified every page of the region (the unmapped
        // extents included) is unmapped and clear of the kernel image, the
        // heap, the direct map and the inference stack; the frame is freshly
        // allocated and owned by this mapping for the kernel's life.
        unsafe {
            mapper
                .map_to(page, frame, flags, frame_alloc)
                .expect("verify stack: map_to failed")
                .flush();
        }
    }
    REGION.store(region, Ordering::Release);
    serial_println!(
        "[ kernel ] verify stack: {} KiB at {:#x}..{:#x} (unmapped below from {:#x}, {} KiB)",
        logic::SIZE / 1024,
        logic::stack_bottom(region),
        logic::stack_top(region),
        region,
        logic::GUARD_LOW / 1024
    );
}

fn choose_region<M: Translate>(mapper: &M) -> Option<u64> {
    let heap_lo = super::heap::heap_start().as_u64();
    let heap_hi = heap_lo.checked_add(super::heap::HEAP_SIZE as u64)?;
    let (image_lo, image_hi) = super::heap::kernel_image_range();
    let hhdm_lo = super::hhdm_offset();
    let hhdm_hi = hhdm_lo.saturating_add(super::HHDM_PHYS_END.load(Ordering::Acquire));
    let mut occupied = [(0u64, 0u64); 4];
    occupied[0] = (image_lo, image_hi);
    occupied[1] = (heap_lo, heap_hi);
    occupied[2] = (hhdm_lo, hhdm_hi);
    #[allow(unused_mut)] // grows only with the inference stack
    let mut used = 3;
    #[cfg(feature = "inference-stack")]
    if let Some(span) = super::inference_stack::region_span() {
        occupied[used] = span;
        used += 1;
    }
    let occupied = &occupied[..used];
    logic::region_candidates(occupied).find(|&region| unmapped(mapper, region))
}

fn unmapped<M: Translate>(mapper: &M, region: u64) -> bool {
    let mut addr = region;
    while addr < region + logic::REGION_LEN {
        if mapper.translate_addr(VirtAddr::new(addr)).is_some() {
            return false;
        }
        addr += 4096;
    }
    true
}

/// `#DF` and `#PF` support: does `addr` lie in one of the stack's unmapped
/// extents?
pub fn guard_hit(addr: u64) -> Option<logic::GuardHit> {
    logic::guard_hit(REGION.load(Ordering::Acquire), addr)
}

/// The deepest use of the stack so far, in bytes.
#[allow(dead_code)] // the scenario and the census
pub fn high_water() -> usize {
    HIGH_WATER.load(Ordering::Acquire)
}

/// Completed calls.
#[allow(dead_code)]
pub fn calls() -> u64 {
    CALLS.load(Ordering::Acquire)
}

/// Tries that found the lock held.
#[allow(dead_code)]
pub fn failed_tries() -> u64 {
    FAILED_TRIES.load(Ordering::Acquire)
}

/// The longest masked section so far, in TSC cycles.
#[allow(dead_code)]
pub fn max_masked_cycles() -> u64 {
    MAX_MASKED_CYCLES.load(Ordering::Acquire)
}

/// Forget the recorded maxima (a scenario measures one leg at a time).
#[cfg(feature = "neo-test")]
pub fn reset_measurements() {
    MAX_MASKED_CYCLES.store(0, Ordering::Release);
    FAILED_TRIES.store(0, Ordering::Release);
    HIGH_WATER.store(0, Ordering::Release);
}

/// The region base, for a scenario that checks the mapping on every CPU.
#[cfg(feature = "neo-test")]
pub fn region() -> u64 {
    REGION.load(Ordering::Acquire)
}

/// Is the lock held right now?
#[cfg(feature = "neo-test")]
pub fn is_held() -> bool {
    HELD.load(Ordering::Acquire)
}

/// What one call left behind.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct CallReport {
    /// Bytes of the stack the call used.
    pub depth: usize,
    pub canary_intact: bool,
    /// The masked section's length in TSC cycles: from the lock's try to
    /// its release, the stack's preparation and scan included.
    pub masked_cycles: u64,
    /// Tries that found the lock held before this call got it.
    pub failed_tries: u64,
}

/// Run one check on the verification stack, with interrupts off, and return
/// its result. `f` gets the stack's bounds for the verifier's entry check.
///
/// Panics if the canary was overwritten.
pub fn run_one<R, F: FnOnce(StackBounds) -> R>(f: F) -> R {
    let (result, report) = run_one_checked(f);
    if !report.canary_intact {
        panic!(
            "verify stack canary overwritten (depth {} of {} bytes)",
            report.depth,
            logic::SIZE
        );
    }
    result
}

/// `run_one`, returning the report instead of panicking on the canary.
pub fn run_one_checked<R, F: FnOnce(StackBounds) -> R>(f: F) -> (R, CallReport) {
    let region = REGION.load(Ordering::Acquire);
    assert!(region != 0, "verify stack used before init");
    let was_enabled = crate::arch::x86_64::interrupts_enabled();
    let mut failed_tries = 0u64;
    // Whatever the caller ran masked before this call ends here.
    interrupt_window();
    loop {
        // Interrupts are off from here to the next window.
        let start = rdtsc();
        if HELD
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            // SAFETY: the lock is held and we are on the caller's own stack.
            logic::prepare(unsafe { stack_bytes(region) });
            let bounds = StackBounds::from_lowest_address(logic::lowest_usable(region) as usize);
            // SAFETY: the stack is mapped, exclusively ours (lock held,
            // interrupts off), 16-aligned at its top.
            let result = unsafe { call_on_stack(logic::stack_top(region), || f(bounds)) };
            // SAFETY: as above; the call has returned to the caller's stack.
            let stack = unsafe { stack_bytes(region) };
            let depth = logic::depth_used(stack);
            let canary_intact = logic::canary_intact(stack);
            HELD.store(false, Ordering::Release);
            let masked_cycles = rdtsc().wrapping_sub(start);
            MAX_MASKED_CYCLES.fetch_max(masked_cycles, Ordering::AcqRel);
            HIGH_WATER.fetch_max(depth, Ordering::AcqRel);
            CALLS.fetch_add(1, Ordering::AcqRel);
            // The section ends with a window even for a caller that had
            // interrupts off, so two calls in a row are two sections.
            interrupt_window();
            if was_enabled {
                crate::arch::x86_64::enable_interrupts();
            }
            let report = CallReport {
                depth,
                canary_intact,
                masked_cycles,
                failed_tries,
            };
            return (result, report);
        }
        failed_tries += 1;
        FAILED_TRIES.fetch_add(1, Ordering::AcqRel);
        MAX_MASKED_CYCLES.fetch_max(rdtsc().wrapping_sub(start), Ordering::AcqRel);
        interrupt_window();
    }
}

/// One instruction run with interrupts on, then off again (CP-73: `sti`
/// takes effect after the next instruction, so `sti; cli` alone opens
/// nothing). Pending ticks, shootdown and reschedule IPIs are taken here;
/// the thread may be preempted here and resume on another CPU.
#[inline(never)]
fn interrupt_window() {
    crate::arch::x86_64::enable_interrupts();
    core::hint::spin_loop();
    core::hint::spin_loop();
    crate::arch::x86_64::disable_interrupts();
}

fn rdtsc() -> u64 {
    // SAFETY: RDTSC has no side effects.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// The mapped stack as bytes (lowest first).
///
/// # Safety
/// The caller holds the lock and is not running on the stack.
unsafe fn stack_bytes(region: u64) -> &'static mut [u8] {
    // SAFETY: `init` mapped `[stack_bottom, stack_top)` writable for the
    // kernel's life; the caller's lock gives exclusive access.
    unsafe {
        core::slice::from_raw_parts_mut(
            logic::stack_bottom(region) as *mut u8,
            logic::SIZE as usize,
        )
    }
}

/// Call `f` with `rsp` at `top`, then return to the caller's stack.
///
/// # Safety
/// `[top - SIZE, top)` is mapped, writable, 16-aligned at `top`, and used by
/// nothing else for the duration of the call; interrupts are off.
unsafe fn call_on_stack<R, F: FnOnce() -> R>(top: u64, f: F) -> R {
    struct Frame<F, R> {
        f: Option<F>,
        result: Option<R>,
    }

    extern "C" fn trampoline<F: FnOnce() -> R, R>(frame: *mut u8) {
        // SAFETY: `frame` is the `&mut Frame` the caller passed in `rdi`; it
        // lives on the caller's stack, which is untouched until we return.
        let frame = unsafe { &mut *frame.cast::<Frame<F, R>>() };
        if let Some(f) = frame.f.take() {
            frame.result = Some(f());
        }
    }

    let mut frame = Frame {
        f: Some(f),
        result: None,
    };
    let entry: extern "C" fn(*mut u8) = trampoline::<F, R>;
    // SAFETY: the caller guarantees the new stack. The old `rsp` is saved on
    // the new stack and restored with `pop rsp`; `top - 16` keeps the SysV
    // 16-byte alignment at the `call`. `clobber_abi("C")` covers everything
    // the callee may clobber, including `rax`, which holds the old `rsp`.
    // The same sequence as `inference_stack::call_on_stack`.
    unsafe {
        core::arch::asm!(
            "mov rax, rsp",
            "mov rsp, rsi",
            "push rax",
            "sub rsp, 8",
            "call rdx",
            "add rsp, 8",
            "pop rsp",
            in("rdi") (&mut frame as *mut Frame<F, R>).cast::<u8>(),
            in("rsi") top,
            in("rdx") entry,
            clobber_abi("C"),
        );
    }
    frame
        .result
        .take()
        .expect("verify stack: the call did not complete")
}
