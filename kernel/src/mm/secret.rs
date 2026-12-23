// SPDX-License-Identifier: MPL-2.0
//! Secret pages (OT-131; `docs/DESIGN-2026-12-13-secret-pages.md`, cleared at
//! `beb205ddb`): user memory whose frames are zeroed before any reuse.
//!
//! - [`SECRET_LEAF`]: the PTE bit on a secret leaf (4 KiB only).
//! - The frame bitmap: one bit per physical frame, set before a secret leaf is
//!   published and cleared only inside [`free_secret`], in the same
//!   `FRAME_ALLOC` section that frees the frame. The second guard: no
//!   installer may map a marked frame (§3.4).
//! - [`SecretCount`]: the per-process count (64), lock-free.
//! - The retirement queue: a fixed ring of [`SECRET_PAGES_MAX`] entries under
//!   one leaf lock, holding each retired frame's token, its moved charge and
//!   its process count, with the slot classes ([`Slots`]) beside it.
//! - `secret-zero`: the kernel thread that zeroes each frame with interrupts
//!   on, returns its slot (locked), frees it, then releases its charge.
//! - [`shutdown_drain`]: the clean-shutdown step (§3.2b); it writes no frame.
//!
//! Lock order: the queue lock is a leaf (nothing is taken under it); it may be
//! taken under a `Pmap`'s `inner`. `FRAME_ALLOC` is never taken under it.

extern crate alloc;

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering, compiler_fence};

use x86_64::structures::paging::{PageTableFlags, PhysFrame, Size4KiB};

use super::pmap::UserFrameToken;
use super::secret_logic::{SECRET_PAGES_MAX, SecretError, Slots, Snapshot};
use super::{phys_to_virt, with_frame_alloc};
use crate::sched::kthread::{self, KthreadExitState};
use crate::sched::{ThreadWakeToken, block_current_with_token_and_guard, wake_thread_token};
use crate::sync::irqsafe_mutex::IrqSafeMutex;

/// The PTE bit on a secret leaf. `BIT_9` is `BORROWED_LEAF`; nothing else uses
/// `BIT_10` (§3.1).
pub const SECRET_LEAF: PageTableFlags = PageTableFlags::BIT_10;

// --- The frame bitmap --------------------------------------------------------

static BITMAP: spin::Once<Box<[AtomicU64]>> = spin::Once::new();

static MAX_PHYS_END: AtomicU64 = AtomicU64::new(0);

/// Record the highest usable physical address (`mm::init`, before the heap
/// exists); [`start`] sizes the bitmap from it. 32 KiB per GiB.
pub fn init(max_phys_end: u64) {
    MAX_PHYS_END.store(max_phys_end, Ordering::Release);
}

fn alloc_bitmap() {
    BITMAP.call_once(|| {
        let max_phys_end = MAX_PHYS_END.load(Ordering::Acquire);
        let frames = max_phys_end.div_ceil(4096);
        let words = frames.div_ceil(64) as usize;
        (0..words)
            .map(|_| AtomicU64::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice()
    });
}

fn bit(frame: PhysFrame<Size4KiB>) -> Option<(&'static AtomicU64, u64)> {
    let pfn = frame.start_address().as_u64() / 4096;
    let words = BITMAP.get()?;
    let word = words.get((pfn / 64) as usize)?;
    Some((word, 1u64 << (pfn % 64)))
}

/// Is `frame` a secret frame (mapped, retiring, queued, or held by the worker
/// before its free)? One word load.
pub fn is_marked(frame: PhysFrame<Size4KiB>) -> bool {
    bit(frame).is_some_and(|(w, m)| w.load(Ordering::Acquire) & m != 0)
}

/// Mark `frame` secret: after all fallible preparation, immediately before
/// its secret leaf is written, under the destination's `inner`.
pub(super) fn mark(frame: PhysFrame<Size4KiB>) {
    let (w, m) = bit(frame).expect("secret: frame outside the bitmap");
    let prev = w.fetch_or(m, Ordering::AcqRel);
    assert!(prev & m == 0, "secret: frame marked twice");
}

/// Free a secret frame: its bit is cleared and the frame returned in one
/// `FRAME_ALLOC` section, so the bit is never clear while the frame is not yet
/// the allocator's. Consumes the frame's token.
pub fn free_secret(token: UserFrameToken) {
    let frame = token.frame();
    let (w, m) = bit(frame).expect("secret: frame outside the bitmap");
    with_frame_alloc(|fa| {
        let prev = w.fetch_and(!m, Ordering::AcqRel);
        assert!(prev & m != 0, "secret: free of an unmarked frame");
        fa.free(frame);
    });
}

// --- The per-process count ---------------------------------------------------

/// The per-process secret count (64), shared by the `Pmap` and every queue
/// entry of its frames, so it outlives the `Pmap` if it must.
#[derive(Default)]
pub struct SecretCount {
    held: AtomicU32,
}

impl SecretCount {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn held(&self) -> u32 {
        self.held.load(Ordering::Acquire)
    }

    /// Reserve `n` pages for a whole request, all or nothing.
    pub fn reserve(&self, n: u32) -> Result<(), SecretError> {
        let mut cur = self.held.load(Ordering::Acquire);
        loop {
            let next = super::secret_logic::process_reserve(cur, n)?;
            match self
                .held
                .compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return Ok(()),
                Err(seen) => cur = seen,
            }
        }
    }

    /// Return `n` pages (the unused part of a reservation, or one after its
    /// zero).
    pub fn release(&self, n: u32) {
        let r = self
            .held
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |h| h.checked_sub(n));
        assert!(r.is_ok(), "secret: process count released below zero");
    }
}

// --- The retirement queue ------------------------------------------------------

/// One retired frame on its way to the zero.
pub struct Entry {
    pub token: UserFrameToken,
    #[cfg(feature = "mem-quota")]
    pub charge: Option<super::mem_account_logic::MovedCharge>,
    pub count: Arc<SecretCount>,
}

const RING: usize = SECRET_PAGES_MAX as usize;

struct Queue {
    ring: [Option<Entry>; RING],
    head: usize,
    len: usize,
    slots: Slots,
    waiter: Option<ThreadWakeToken>,
    kicked: bool,
}

static QUEUE: IrqSafeMutex<Queue> = IrqSafeMutex::new(Queue {
    ring: [const { None }; RING],
    head: 0,
    len: 0,
    slots: Slots::new(),
    waiter: None,
    kicked: false,
});

/// Pushes and pops: test witnesses for the ACK-latency and spin legs.
static PUSHES: AtomicU64 = AtomicU64::new(0);
static ZEROED: AtomicU64 = AtomicU64::new(0);

fn ok(r: Result<(), SecretError>, what: &str) {
    assert!(r.is_ok(), "secret: slot bookkeeping refused {what}");
}

/// Reserve `n` system-wide slots for a request (they enter `mapped`).
pub fn reserve_slots(n: u32) -> Result<(), SecretError> {
    QUEUE.lock().slots.reserve(n)
}

/// Return `n` reserved slots whose pages were never published.
pub fn unreserve_slots(n: u32) {
    if n > 0 {
        ok(QUEUE.lock().slots.unreserve(n), "unreserve");
    }
}

/// `mapped` → `retiring` for `n` slots, before their leaves are cleared.
pub fn begin_retire(n: u32) {
    if n > 0 {
        ok(QUEUE.lock().slots.begin_retire(n), "begin_retire");
    }
}

/// Queue one retired frame (after its shootdown completed): `retiring` →
/// `queued`, then wake the worker. The ring's capacity was reserved at
/// creation, so this can't fail.
pub fn push(entry: Entry) {
    let waiter = {
        let mut q = QUEUE.lock();
        ok(q.slots.push(), "push");
        assert!(q.len < RING, "secret: ring full despite reserved capacity");
        let idx = (q.head + q.len) % RING;
        q.ring[idx] = Some(entry);
        q.len += 1;
        q.kicked = true;
        q.waiter.take()
    };
    PUSHES.fetch_add(1, Ordering::Relaxed);
    if let Some(token) = waiter {
        let _ = wake_thread_token(token, 0);
    }
}

/// A snapshot of the slot classes, in one locked read.
pub fn snapshot() -> Snapshot {
    QUEUE.lock().slots.snapshot()
}

/// Test hook: hold the worker before its next pop (the stalled-worker legs).
#[cfg(feature = "neo-test-secret-pages")]
pub static HOLD_WORKER: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Test hook: hold the worker after its pop and before its zero.
#[cfg(feature = "neo-test-secret-pages")]
pub static HOLD_AFTER_POP: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
/// Test witness: the worker is currently held at a hook.
#[cfg(feature = "neo-test-secret-pages")]
pub static WORKER_HELD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Wake the worker (after a test releases a hold, or at shutdown).
pub fn kick() {
    let waiter = {
        let mut q = QUEUE.lock();
        q.kicked = true;
        q.waiter.take()
    };
    if let Some(token) = waiter {
        let _ = wake_thread_token(token, 0);
    }
}

/// Start `secret-zero` (after the scheduler is up).
pub fn start() {
    // The bitmap needs the heap, so it is allocated here, before any process
    // can ask for a secret page.
    alloc_bitmap();
    let id = kthread::spawn_detached("secret-zero", worker);
    crate::serial_println!(
        "[ kernel ] secret-pages: secret-zero started (slot={})",
        id.slot()
    );
}

#[cfg(feature = "neo-test-secret-pages")]
fn hold_at(flag: &core::sync::atomic::AtomicBool) {
    while flag.load(Ordering::Acquire) {
        WORKER_HELD.store(true, Ordering::Release);
        crate::sched::tick_sleep::sleep_ticks(1);
    }
    WORKER_HELD.store(false, Ordering::Release);
}

fn worker(_stop: kthread::KthreadStopToken) -> KthreadExitState {
    loop {
        #[cfg(feature = "neo-test-secret-pages")]
        hold_at(&HOLD_WORKER);
        // 1. Pop one entry under the queue lock, or park. The park installs its
        // token under the same lock `push` and `kick` take, so a racing push
        // either finds the token or sets `kicked` first (no lost wakeup,
        // I-11). It parks from an IF-off section, as the guard's context-switch
        // release requires.
        let empty = crate::arch::x86_64::without_interrupts(|| {
            let mut q = QUEUE.lock();
            if q.len > 0 {
                return false;
            }
            if q.kicked {
                q.kicked = false;
                return true;
            }
            let _ = block_current_with_token_and_guard(q, |q, token| {
                debug_assert!(q.waiter.is_none(), "secret-zero double-parked");
                q.waiter = Some(token);
            });
            true
        });
        if empty {
            continue;
        }
        let entry = {
            let mut q = QUEUE.lock();
            let idx = q.head;
            let e = q.ring[idx].take().expect("secret: empty ring slot");
            q.head = (q.head + 1) % RING;
            q.len -= 1;
            assert!(q.slots.pop(), "secret: ring and slots disagree");
            e
        };
        // 2. The lock is released; interrupts are on again.
        assert!(
            x86_64::instructions::interrupts::are_enabled(),
            "secret-zero: zeroing with interrupts off (CP-64)"
        );
        #[cfg(feature = "neo-test-secret-pages")]
        hold_at(&HOLD_AFTER_POP);
        // 3. Zero 4 KiB through the HHDM.
        let frame = entry.token.frame();
        // SAFETY: the frame is unmapped from every user address space, its
        // shootdown completed before the push, and only this thread holds its
        // token: nothing else can write it.
        unsafe {
            core::ptr::write_bytes(
                phys_to_virt(frame.start_address()).as_mut_ptr::<u8>(),
                0,
                4096,
            );
        }
        compiler_fence(Ordering::SeqCst);
        ok(QUEUE.lock().slots.zeroed_one(), "zeroed_one");
        ZEROED.fetch_add(1, Ordering::Relaxed);
        // Test builds: a recorded frame goes to quarantine here, keeping its
        // slot, charge and count until the probe releases it.
        #[cfg(feature = "neo-test-secret-pages")]
        let entry = match test::quarantine_secret(entry) {
            None => continue,
            Some(e) => e,
        };
        release(entry);
    }
}

/// The worker's tail for one zeroed entry: the locked slot return and count
/// decrement (step 4), then the allocator's free (step 5), then the charge
/// release (step 6). Never under the queue lock and `FRAME_ALLOC` together.
pub fn release(entry: Entry) {
    {
        let mut q = QUEUE.lock();
        ok(q.slots.release_slot(), "release_slot");
        entry.count.release(1);
    }
    #[cfg(feature = "mem-quota")]
    let charge = entry.charge;
    free_secret(entry.token);
    #[cfg(feature = "mem-quota")]
    if let Some(c) = charge {
        let r = c.release();
        assert!(r.is_ok(), "secret: moved charge released below zero");
    }
}

// --- Clean shutdown (§3.2b) ------------------------------------------------------

/// The step's bound: 25 timer ticks (100 Hz), 250 ms, on the clock the
/// other shutdown steps use.
pub const DRAIN_TICKS: u64 = 25;

/// The shutdown step: close admission, wait for the retired slots to be
/// zeroed or the deadline, print the cutoff snapshot. Writes no frame and
/// takes no allocator lock. Returns the snapshot.
pub fn shutdown_drain(deadline_ticks: u64) -> Snapshot {
    QUEUE.lock().slots.set_draining();
    kick();
    let now = || crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed);
    let start = now();
    let snap = loop {
        let snap = QUEUE.lock().slots.snapshot();
        if snap.complete() || now().saturating_sub(start) >= deadline_ticks {
            break snap;
        }
        crate::sched::tick_sleep::sleep_ticks(1);
    };
    let mut line = [0u8; 128];
    let n = super::secret_logic::format_cutoff_line(&snap, &mut line);
    crate::serial_println!(
        "{}",
        core::str::from_utf8(&line[..n]).unwrap_or("secret-pages: ?")
    );
    snap
}

/// Counters for tests and the log.
pub fn pushes() -> u64 {
    PUSHES.load(Ordering::Relaxed)
}

pub fn zeroed_total() -> u64 {
    ZEROED.load(Ordering::Relaxed)
}

#[cfg(feature = "neo-test-secret-pages")]
pub mod test {
    //! The quarantine (§4): recorded frames go here after the zero instead of
    //! to the allocator, keeping their slot, charge and count until the probe
    //! releases them through the real free.
    use super::*;
    use crate::sync::SwitchMutex;

    pub struct Quarantined {
        pub entry: Entry,
        pub generation: u64,
    }

    /// The run's expected PFNs and their completion.
    pub struct Run {
        pub generation: u64,
        pub expected: Vec<u64>,
        pub done: Vec<bool>,
        pub canary: u64,
    }

    pub static RUN: IrqSafeMutex<Option<Run>> = IrqSafeMutex::new(None);
    pub static QUARANTINE: SwitchMutex<Vec<Quarantined>> = SwitchMutex::new(Vec::new());
    pub static COMPLETED: AtomicU64 = AtomicU64::new(0);

    fn mark_complete(pfn: u64) -> Option<u64> {
        let mut run = RUN.lock();
        let r = run.as_mut()?;
        let i = r.expected.iter().position(|&p| p == pfn)?;
        if !r.done[i] {
            r.done[i] = true;
            COMPLETED.fetch_add(1, Ordering::Release);
        }
        Some(r.generation)
    }

    /// Called by `secret-zero` after the zero. A frame in the run's set goes
    /// to quarantine (returns `None`); any other continues to the free.
    pub fn quarantine_secret(entry: Entry) -> Option<Entry> {
        let pfn = entry.token.frame().start_address().as_u64() / 4096;
        match mark_complete(pfn) {
            Some(generation) => {
                QUARANTINE.lock().push(Quarantined { entry, generation });
                None
            }
            None => Some(entry),
        }
    }

    /// The ordinary control frame's free paths call this instead of freeing:
    /// `true` if the frame was the run's and is now quarantined (the caller
    /// must not free it).
    pub fn quarantine_ordinary(frame: PhysFrame<Size4KiB>) -> bool {
        let pfn = frame.start_address().as_u64() / 4096;
        let Some(generation) = mark_complete(pfn) else {
            return false;
        };
        ORDINARY.lock().push((frame, generation));
        true
    }

    /// Ordinary control frames held in quarantine (freed at release).
    pub static ORDINARY: SwitchMutex<Vec<(PhysFrame<Size4KiB>, u64)>> =
        SwitchMutex::new(Vec::new());

    /// End the run, then release every quarantined frame through the real
    /// free. The run's record ends first: the frees below hand its frames back
    /// to the allocator, and a later leg that reallocates one must not be
    /// caught by this run's record (the L8 hang and the stray non-zero probes,
    /// 2026-12-23 diagnosis).
    pub fn release_quarantine() {
        *RUN.lock() = None;
        let secret: Vec<Quarantined> = core::mem::take(&mut *QUARANTINE.lock());
        for q in secret {
            super::release(q.entry);
        }
        let ordinary: Vec<(PhysFrame<Size4KiB>, u64)> = core::mem::take(&mut *ORDINARY.lock());
        for (f, _) in ordinary {
            with_frame_alloc(|fa| fa.free(f));
        }
    }

    /// Is `pfn` in quarantine for `generation`? `Some(all_zero)`, or `None`.
    pub fn probe_zero(pfn: u64, generation: u64) -> Option<bool> {
        let in_secret = QUARANTINE.lock().iter().any(|q| {
            q.generation == generation
                && q.entry.token.frame().start_address().as_u64() / 4096 == pfn
        });
        let in_ordinary = ORDINARY
            .lock()
            .iter()
            .any(|(f, g)| *g == generation && f.start_address().as_u64() / 4096 == pfn);
        if !in_secret && !in_ordinary {
            return None;
        }
        Some(frame_is_zero(pfn))
    }

    pub fn frame_is_zero(pfn: u64) -> bool {
        let p = phys_to_virt(x86_64::PhysAddr::new(pfn * 4096)).as_ptr::<u64>();
        // SAFETY: a quarantined or registered frame, read through the HHDM; the
        // probe returns a classification, never contents.
        let first = (0..512).find(|&i| unsafe { core::ptr::read_volatile(p.add(i)) } != 0);
        if let Some(i) = first {
            // Diagnostic only: where the first non-zero word is and how many
            // are non-zero (never the contents of a secret).
            let n = (0..512)
                .filter(|&i| unsafe { core::ptr::read_volatile(p.add(i)) } != 0)
                .count();
            crate::serial_println!(
                "[ secret-pages ] probe: pfn={:#x} first_nonzero_word={} nonzero_words={} marked={}",
                pfn,
                i,
                n,
                super::is_marked(PhysFrame::containing_address(x86_64::PhysAddr::new(
                    pfn * 4096
                )))
            );
        }
        first.is_none()
    }

    /// For a PFN in the run's registered set: 1 all zero, 2 canary intact,
    /// 0 otherwise; `None` if not registered.
    pub fn probe_registered(pfn: u64) -> Option<u64> {
        let canary = {
            let run = RUN.lock();
            let r = run.as_ref()?;
            if !r.expected.contains(&pfn) {
                return None;
            }
            r.canary
        };
        if frame_is_zero(pfn) {
            return Some(1);
        }
        let p = phys_to_virt(x86_64::PhysAddr::new(pfn * 4096)).as_ptr::<u64>();
        // SAFETY: a registered frame, read through the HHDM.
        let intact = (0..512).all(|i| unsafe { core::ptr::read_volatile(p.add(i)) } == canary);
        Some(if intact { 2 } else { 0 })
    }

    /// Start a run: its generation, expected PFNs, and canary word.
    pub fn begin_run(generation: u64, expected: Vec<u64>, canary: u64) {
        let n = expected.len();
        COMPLETED.store(0, Ordering::Release);
        let mut run = RUN.lock();
        // A run's record must end (release_quarantine) before the next one
        // starts; a record that outlives its leg catches reallocated frames.
        assert!(
            run.is_none(),
            "secret test: begin_run while the previous run is not released"
        );
        *run = Some(Run {
            generation,
            expected,
            done: alloc::vec![false; n],
            canary,
        });
    }

    pub fn run_complete() -> bool {
        RUN.lock()
            .as_ref()
            .is_some_and(|r| r.done.iter().all(|&d| d))
    }
}

#[cfg(feature = "neo-test-secret-pages")]
pub mod test_hooks {
    //! Seams for the scenario's windows (§4): a pause right after a frame is
    //! marked and before its leaf is written, and an injected allocation
    //! failure part-way through a request.
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use x86_64::structures::paging::{PhysFrame, Size4KiB};

    /// While set, `map_secret_locked` waits after marking a frame.
    pub static PAUSE_AFTER_MARK: AtomicBool = AtomicBool::new(false);
    /// The frame marked while paused (its PFN), 0 when none.
    pub static PAUSED_PFN: AtomicU64 = AtomicU64::new(0);
    /// Fail the allocation of page `n` of the next request (`u32::MAX`: never).
    pub static FAIL_AT: AtomicU32 = AtomicU32::new(u32::MAX);

    pub fn fail_alloc_at(i: u32) -> bool {
        if FAIL_AT.load(Ordering::Acquire) == i {
            FAIL_AT.store(u32::MAX, Ordering::Release);
            return true;
        }
        false
    }

    /// While set, the shutdown sequence waits right after the drain line so
    /// the probes can run before K4; the scenario clears it.
    pub static HOLD_AFTER_DRAIN: AtomicBool = AtomicBool::new(false);
    /// Set once the drain line has been printed (the scenario's rendezvous).
    pub static DRAIN_DONE: AtomicBool = AtomicBool::new(false);

    pub fn after_drain() {
        DRAIN_DONE.store(true, Ordering::Release);
        while HOLD_AFTER_DRAIN.load(Ordering::Acquire) {
            crate::sched::tick_sleep::sleep_ticks(1);
        }
    }

    pub fn after_mark(frame: PhysFrame<Size4KiB>) {
        if !PAUSE_AFTER_MARK.load(Ordering::Acquire) {
            return;
        }
        PAUSED_PFN.store(frame.start_address().as_u64() / 4096, Ordering::Release);
        let mut spins: u64 = 0;
        while PAUSE_AFTER_MARK.load(Ordering::Acquire) {
            spins += 1;
            assert!(
                spins < 4_000_000_000,
                "secret: after-mark pause never released"
            );
            core::hint::spin_loop();
        }
        PAUSED_PFN.store(0, Ordering::Release);
    }
}
