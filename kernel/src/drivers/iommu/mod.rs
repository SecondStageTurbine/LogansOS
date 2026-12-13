// SPDX-License-Identifier: MPL-2.0
//! Intel VT-d (DMA-remapping) driver — Phase 7.5 BUILD-V. Arms I-14(c2): the
//! arena and the IOMMU become one fence (software then hardware). The proven
//! substrate (GPU/NVMe/AHCI/virtio) goes into **identity domains** (GPA==HPA,
//! zero driver change, no regression); connectivity devices go into **fence
//! domains** mapping only the DMA arena's physical range, so a misbehaving
//! device physically cannot reach memory outside the arena — the IOMMU faults.
//!
//! **DMA-remapping only.** No interrupt remapping (out of scope). Legacy
//! (non-scalable) root/context mode, second-level translation, requests
//! without PASID.
//!
//! **I-14 fault-containment posture.** The fault path (`process_faults`)
//! acquires NO AI-governance lock (a) — it touches only this unit's MMIO and
//! local atomics — and is bounded per call (b) — at most `MAX_FAULTS_PER_DRAIN`
//! records processed, so a fault storm degrades VT-d handling, never the
//! governance ledger. The VT-d state lock is a leaf `SwitchMutex` (never nested
//! under the ordered AI band, whose ceiling is `USB_CORE=31`).
//!
//! **Kill-switch (ISC-6).** Compiled only under `vtd`; `vtd`-off ⇒ none of this
//! exists ⇒ bit-for-bit pre-VT-d. Within a `vtd` build, `disable()` clears
//! Translation-Enable on every unit, returning to physical DMA (the runtime
//! kill-switch form the dispatch names).
//!
//! Spec authority: VT-d spec §9 (translation structures), §10.4 (registers),
//! §6 (the enable + invalidation sequence). Cross-checked against Linux
//! `drivers/iommu/intel/iommu.c` (`iommu_enable_translation`,
//! `domain_context_mapping`, `iommu_flush_*`).

use alloc::vec::Vec;

use x86_64::PhysAddr;

use crate::drivers::pci::{self, IommuClass};
use crate::mm;
use crate::sync::SwitchMutex;

pub mod vtd_logic;
mod vtd_regs;
/// OT-132: the isolation state from what `init` did (pure, host-tested).
/// Consumers arrive with the rest of the OT-132 kernel side.
#[cfg(feature = "vtd")]
#[allow(dead_code)]
pub mod vtd_state_logic;
/// OT-90 P3b-2: K6's plan holds a unit's register handle.
#[cfg(feature = "power-quiesce")]
pub use vtd_regs::RemapRegs;

use vtd_logic as logic;
use vtd_regs as regs;
use vtd_state_logic as st;

/// Domain identifiers. The substrate shares one identity domain; connectivity
/// shares one fence domain; the iGPU has its own graphics domain (OT-63 Slice
/// 5). (Per-device domains are otherwise unnecessary.)
const DID_IDENTITY: u16 = 1;
const DID_FENCE: u16 = 2;
/// The fence domain's id, for the gate's read-back.
#[cfg(feature = "neo-test")]
pub const DID_FENCE_ID: u16 = DID_FENCE;
/// OT-63 GPU P1 Slice 5 (ADR-077 §Slice-5 + amendment 5): the iGPU's own
/// translated domain, mapping the named graphics arena (all GPU-reachable
/// allocations) and nothing else — I-14(c2) for the graphics device.
const DID_GRAPHICS: u16 = 3;
/// OT-132 §4.1: the blocked domain: a present context entry over an empty
/// second-level table, so every DMA from its requesters faults.
const DID_BLOCKED: u16 = 4;

/// Bound on the busy-poll loops waiting for a register status bit, so broken or
/// absent hardware fails safe (we abort enabling, leaving DMA physical) instead
/// of hanging the boot.
const SPIN_MAX: u32 = 50_000_000;

/// Bound on fault records drained per call — the I-14(b) liveness cap.
const MAX_FAULTS_PER_DRAIN: u16 = 64;

const ONE_GIB: u64 = 1 << 30;

// ── discriminator surface (atomics, like the arena's) ───────────────────────────
use core::sync::atomic::{AtomicU64, Ordering};
static FAULTS_RECORDED: AtomicU64 = AtomicU64::new(0);
static LAST_FAULT_ADDR: AtomicU64 = AtomicU64::new(0);
static LAST_FAULT_SID: AtomicU64 = AtomicU64::new(u64::MAX);
/// OT-132 §8.2: the last fault's reason code and unit, and primary fault
/// overflows seen.
static LAST_FAULT_REASON: AtomicU64 = AtomicU64::new(0);
static LAST_FAULT_UNIT: AtomicU64 = AtomicU64::new(0);
static FAULT_OVERFLOWS: AtomicU64 = AtomicU64::new(0);

/// A second-level translation domain: the physical address of its page-table
/// root (PML4 for 4-level, PDPT for 3-level) and its domain id.
#[derive(Copy, Clone)]
struct Domain {
    root_phys: u64,
    id: u16,
}

/// One DRHD remapping unit: its register accessor, capability snapshots, and the
/// GCMD shadow (the persistent command bits we must preserve across writes).
struct Unit {
    regs: regs::RemapRegs,
    cap: u64,
    ecap: u64,
    gcmd: u32,
    /// OT-132: the `VER` register and the invalidation interface it implies
    /// (design §4.4), and the queue when that interface is queued.
    ver: u32,
    iface: st::Interface,
    qi: Option<Qi>,
}

/// One unit's invalidation queue (design §4.4): a 4 KiB page of 256
/// 128-bit descriptors and a status dword, both kernel memory, never an
/// arena.
struct Qi {
    queue_phys: u64,
    status_phys: u64,
    /// The next free slot (the tail, in descriptors).
    tail: u32,
    /// The value the next wait descriptor writes, so a stale write from an
    /// earlier round is never mistaken for this one.
    seq: u32,
}

/// A fixed set of source ids: nothing in it allocates, so it can change
/// under `STATE` (relay 724 F9).
#[derive(Clone, Copy)]
struct SidSet {
    sids: [u16; SidSet::CAP],
    len: usize,
    /// An insert found it full.
    overflowed: bool,
}

impl SidSet {
    const CAP: usize = 64;
    const EMPTY: SidSet = SidSet {
        sids: [0; SidSet::CAP],
        len: 0,
        overflowed: false,
    };

    fn listed(&self, sid: u16) -> bool {
        self.sids[..self.len].contains(&sid)
    }

    /// Whether `sid` is in the set, or might be (it overflowed): the
    /// unconfirmed set fails closed.
    fn contains(&self, sid: u16) -> bool {
        self.overflowed || self.listed(sid)
    }

    fn insert(&mut self, sid: u16) {
        if self.listed(sid) {
            return;
        }
        if self.len < Self::CAP {
            self.sids[self.len] = sid;
            self.len += 1;
        } else {
            self.overflowed = true;
        }
    }

    fn as_slice(&self) -> &[u16] {
        &self.sids[..self.len]
    }
}

struct VtdState {
    units: Vec<Unit>,
    root_table_phys: u64,
    agaw: logic::AgawChoice,
    coherent: bool,
    identity: Domain,
    fence: Option<Domain>,
    /// OT-63 Slice 5: the iGPU's translated domain over the graphics arena,
    /// built on first use by `fence_graphics_source_id`.
    graphics: Option<Domain>,
    /// Source-ids classified display/graphics (the iGPU) — the set
    /// `narrow_graphics()` moves to the graphics domain (Slice 5).
    graphics_sids: SidSet,
    /// OT-132 §4.1: the blocked domain, built on first use.
    blocked: Option<Domain>,
    /// Relay 706 F4: functions no translating unit is proven to cover (no
    /// DRHD scope names them and no INCLUDE_PCI_ALL unit on segment 0, or a
    /// scope list that couldn't be resolved). A re-point for one refuses:
    /// writing its context entry proves nothing if no unit walks it.
    uncovered: Vec<u16>,
    /// OT-132 §4.3: requesters whose re-point failed with a cleanup round
    /// that didn't complete. Bus mastering is never granted to them again.
    unconfirmed: SidSet,
}

static STATE: SwitchMutex<Option<VtdState>> = SwitchMutex::new(None);

/// Relay 724 F9 (§4.3, design §4.5 E): which CPU holds `STATE`
/// (`u32::MAX`: none). The `neo-test` allocators count an allocation made on
/// that CPU while it holds the lock, and every `vtd` cell fails on a nonzero
/// count, so nothing allocates under the lock on success or failure paths.
static STATE_HOLDER: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(u32::MAX);

/// Allocations made while this CPU held `STATE` (`neo-test`).
#[cfg(feature = "neo-test")]
static ALLOC_UNDER_STATE: AtomicU64 = AtomicU64::new(0);

/// `STATE`, with its holder recorded (relay 724 F9).
struct StateGuard {
    guard: crate::sync::switch_mutex::SwitchMutexGuard<'static, Option<VtdState>>,
    previous: u32,
}

impl core::ops::Deref for StateGuard {
    type Target = Option<VtdState>;
    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl core::ops::DerefMut for StateGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.guard
    }
}

impl Drop for StateGuard {
    fn drop(&mut self) {
        STATE_HOLDER.store(self.previous, Ordering::Release);
    }
}

fn lock_state() -> StateGuard {
    let guard = STATE.lock();
    let previous = STATE_HOLDER.swap(
        crate::arch::x86_64::per_cpu::current_cpu_id(),
        Ordering::AcqRel,
    );
    StateGuard { guard, previous }
}

/// Called by the `neo-test` heap and frame allocators on every allocation:
/// counts one made while this CPU holds `STATE`.
#[cfg(feature = "neo-test")]
pub fn note_allocation() {
    // Nobody holds it (also every allocation before per-CPU init, when the
    // CPU id can't be read yet).
    let holder = STATE_HOLDER.load(Ordering::Acquire);
    if holder != u32::MAX && holder == crate::arch::x86_64::per_cpu::current_cpu_id() {
        ALLOC_UNDER_STATE.fetch_add(1, Ordering::Relaxed);
    }
}

/// Allocations made under `STATE` so far (`neo-test`).
#[cfg(feature = "neo-test")]
pub fn allocations_under_state() -> u64 {
    ALLOC_UNDER_STATE.load(Ordering::Relaxed)
}

// ── frame + table helpers ────────────────────────────────────────────────────────

/// Allocate one zeroed 4 KiB frame; returns its physical address.
fn alloc_zeroed_frame() -> Option<u64> {
    // order 0 = a single 4 KiB block (inherent buddy method, like dma_arena).
    let frame = mm::with_frame_alloc(|fa| fa.allocate_blocks(0))?;
    let phys = frame.start_address().as_u64();
    unsafe {
        let virt = mm::phys_to_virt(PhysAddr::new(phys));
        core::ptr::write_bytes(virt.as_mut_ptr::<u8>(), 0, 4096);
        // Relay 706 F5: when some unit's walks don't snoop the CPU caches,
        // the zeros are written back to RAM, every line, before any pointer
        // to this frame is published: a slot never written later must not
        // leave a stale entry for a non-coherent walk to find.
        if FLUSH_NEW_FRAMES.load(Ordering::Acquire) {
            let base = virt.as_u64();
            for line in (0..4096u64).step_by(64) {
                core::arch::x86_64::_mm_clflush((base + line) as *const u8);
            }
            core::sync::atomic::fence(Ordering::SeqCst);
            FRAMES_FLUSHED.fetch_add(1, Ordering::Relaxed);
        }
    }
    FRAMES_ZEROED.fetch_add(1, Ordering::Relaxed);
    Some(phys)
}

/// Set by `init` once the units are known: some unit's walks don't snoop.
static FLUSH_NEW_FRAMES: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
/// Table frames zeroed, and those flushed whole (gate read-back, F5).
static FRAMES_ZEROED: AtomicU64 = AtomicU64::new(0);
static FRAMES_FLUSHED: AtomicU64 = AtomicU64::new(0);

/// `(zeroed, flushed)` table frames since boot (gate read-back).
#[cfg(feature = "neo-test")]
pub fn frame_flush_counts() -> (u64, u64) {
    (
        FRAMES_ZEROED.load(Ordering::Relaxed),
        FRAMES_FLUSHED.load(Ordering::Relaxed),
    )
}

/// Write a 64-bit table slot (`index` in u64 units) and, on a non-coherent
/// unit, flush the line so the hardware table-walk sees it (ECAP.C handling).
fn write_slot(table_phys: u64, index: usize, value: u64, coherent: bool) {
    let virt = mm::phys_to_virt(PhysAddr::new(table_phys));
    let ptr = (virt.as_u64() as usize + index * 8) as *mut u64;
    unsafe {
        core::ptr::write_volatile(ptr, value);
        if !coherent {
            core::arch::x86_64::_mm_clflush(ptr as *const u8);
        }
    }
}

fn read_slot(table_phys: u64, index: usize) -> u64 {
    let virt = mm::phys_to_virt(PhysAddr::new(table_phys));
    let ptr = (virt.as_u64() as usize + index * 8) as *const u64;
    unsafe { core::ptr::read_volatile(ptr) }
}

// ── domain construction ──────────────────────────────────────────────────────────

/// Build an identity domain (GPA==HPA) covering the low 512 GiB with 1 GiB
/// second-level super-pages. 3-level: the root IS the PDPT (512 × 1 GiB =
/// 512 GiB). 4-level: PML4[0] → one PDPT (512 × 1 GiB). Requires 1 GiB
/// super-page support (checked by the caller); covers any realistic machine.
fn build_identity_domain(agaw: logic::AgawChoice, coherent: bool) -> Option<Domain> {
    let root = alloc_zeroed_frame()?;
    let pdpt = if agaw.levels == 3 {
        root
    } else {
        let pdpt = alloc_zeroed_frame()?;
        write_slot(root, 0, logic::sl_dir(pdpt), coherent);
        pdpt
    };
    for i in 0..logic::SL_ENTRIES_PER_TABLE {
        let pte = logic::sl_leaf_large((i as u64) * ONE_GIB, true, true);
        write_slot(pdpt, i, pte, coherent);
    }
    Some(Domain {
        root_phys: root,
        id: DID_IDENTITY,
    })
}

/// Build a translated domain mapping ONLY `[base, base+len)`, identity within
/// that range, 4 KiB leaves, tagged `did`. Every address outside the range is
/// not-present ⇒ a device DMA there faults — the I-14(c2) hardware guard. The
/// connectivity fence domain (`DID_FENCE`, over the connectivity DMA arena) and
/// the iGPU graphics domain (`DID_GRAPHICS`, over the graphics arena) are the
/// same construction over disjoint ranges — the amendment-5 isolation is that
/// each domain maps only its own arena.
fn build_translated_domain(
    base: u64,
    len: u64,
    did: u16,
    agaw: logic::AgawChoice,
    coherent: bool,
) -> Option<Domain> {
    let root = alloc_zeroed_frame()?;
    let mut addr = base;
    let end = base.checked_add(len)?;
    while addr < end {
        map_4k(root, agaw.levels, addr, addr, coherent)?;
        addr = addr.checked_add(4096)?;
    }
    Some(Domain {
        root_phys: root,
        id: did,
    })
}

/// Map one 4 KiB page `iova → phys` (R+W) in a second-level table, creating
/// intermediate tables as needed. `levels` is 3 or 4 (the AGAW choice).
fn map_4k(root: u64, levels: u8, iova: u64, phys: u64, coherent: bool) -> Option<()> {
    let indices = [
        logic::sl_pml4_index(iova),
        logic::sl_pdpt_index(iova),
        logic::sl_pd_index(iova),
        logic::sl_pt_index(iova),
    ];
    // 3-level walks PDPT→PD→PT (skip PML4); 4-level walks PML4→PDPT→PD→PT.
    let start = if levels == 4 { 0 } else { 1 };
    let walk = &indices[start..];
    let mut table = root;
    for &idx in &walk[..walk.len() - 1] {
        let entry = read_slot(table, idx);
        let next = if entry & (logic::SL_READ | logic::SL_WRITE) != 0 {
            entry & logic::SL_ADDR_MASK
        } else {
            let frame = alloc_zeroed_frame()?;
            write_slot(table, idx, logic::sl_dir(frame), coherent);
            frame
        };
        table = next;
    }
    let leaf_idx = walk[walk.len() - 1];
    write_slot(table, leaf_idx, logic::sl_leaf(phys, true, true), coherent);
    Some(())
}

// ── root / context tables ────────────────────────────────────────────────────────

/// Set the context entry for `sid` to point at `domain`. Allocates the bus's
/// context table (and its root entry) on first use. `bus_ctx` caches
/// bus → context-table-phys so each bus's context table is shared.
fn set_context(
    root_table_phys: u64,
    bus_ctx: &mut Vec<(u8, u64)>,
    sid: u16,
    domain: &Domain,
    agaw: logic::AgawChoice,
    coherent: bool,
) -> Option<()> {
    let bus = logic::source_id_bus(sid);
    let devfn = logic::source_id_devfn(sid) as usize;

    let ctx_phys = match bus_ctx.iter().find(|(b, _)| *b == bus) {
        Some((_, p)) => *p,
        None => {
            let ctx = alloc_zeroed_frame()?;
            // Point the root entry for this bus at the new context table.
            let re = logic::root_entry(ctx, true);
            write_slot(root_table_phys, (bus as usize) * 2, re[0], coherent);
            write_slot(root_table_phys, (bus as usize) * 2 + 1, re[1], coherent);
            bus_ctx.push((bus, ctx));
            ctx
        }
    };

    let ce = logic::context_entry(domain.root_phys, domain.id, agaw.aw_field, true);
    write_slot(ctx_phys, devfn * 2, ce[0], coherent);
    write_slot(ctx_phys, devfn * 2 + 1, ce[1], coherent);
    Some(())
}

// ── register sequences ───────────────────────────────────────────────────────────

/// Spin until `(read32(reg) & mask) == want_set`, bounded. Returns false on
/// timeout (fail-safe).
fn wait_status(unit: &Unit, reg: usize, mask: u32, set: bool) -> bool {
    for _ in 0..SPIN_MAX {
        let v = unit.regs.read32(reg);
        if ((v & mask) != 0) == set {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// TSC cycles that last at least `ms` on any TSC up to 10 GHz (VT-d init
/// runs before the timer is calibrated).
fn tsc_cycles_for_ms(ms: u64) -> u64 {
    ms.saturating_mul(10_000_000)
}

/// Wait at least `ms` milliseconds.
fn wait_ms(ms: u64) {
    // SAFETY: RDTSC has no side effects.
    let start = unsafe { core::arch::x86_64::_rdtsc() };
    let budget = tsc_cycles_for_ms(ms);
    while unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start) < budget {
        core::hint::spin_loop();
    }
}

/// The persistent `GCMD` bits a fresh shadow inherits from `GSTS` (the
/// matching status bits): TE, QIE, IRE, CFI. The one-shot acks (RTPS, FLS,
/// AFLS, WBFS, IRTPS) are not commands.
const PERSISTENT_FROM_GSTS: u32 = (1 << 31) | (1 << 26) | (1 << 25) | (1 << 23);

/// Change one persistent `GCMD` bit (the specification asks for one field
/// per write) and wait for its status bit to follow. The status bit sits at
/// the same position for TE and QIE.
fn gcmd_set(unit: &mut Unit, bit: u32, on: bool) -> bool {
    if on {
        unit.gcmd |= bit;
    } else {
        unit.gcmd &= !bit;
    }
    unit.regs.write32(regs::REG_GCMD, unit.gcmd);
    wait_status(unit, regs::REG_GSTS, bit, on)
}

const REG_PMEN: usize = 0x64;
const REG_IQH: usize = 0x80;
const REG_IQT: usize = 0x88;
const REG_IQA: usize = 0x90;
const GCMD_QIE: u32 = 1 << 26;

/// Clear `PMEN.EPM` and wait for `PRS` to read 0.
fn clear_pmr(unit: &Unit) -> bool {
    let pmen = unit.regs.read32(REG_PMEN);
    if pmen & (st::PMEN_EPM | st::PMEN_PRS) == 0 {
        return true;
    }
    unit.regs.write32(REG_PMEN, pmen & !st::PMEN_EPM);
    // Relay 707 F9: PRS clear is not enough; EPM itself must read back 0.
    wait_status(unit, REG_PMEN, st::PMEN_PRS, false) && st::pmr_off(unit.regs.read32(REG_PMEN))
}

/// Register-based global context-cache invalidation, checked (§4.4).
fn invalidate_context_register(unit: &Unit) -> st::Completion {
    unit.regs
        .write64(regs::REG_CCMD, regs::CCMD_ICC | regs::CCMD_CIRG_GLOBAL);
    let mut last = unit.regs.read64(regs::REG_CCMD);
    let mut in_bound = false;
    for _ in 0..SPIN_MAX {
        last = unit.regs.read64(regs::REG_CCMD);
        if last & regs::CCMD_ICC == 0 {
            in_bound = true;
            break;
        }
        core::hint::spin_loop();
    }
    st::register_context_done(last, in_bound)
}

/// Register-based global IOTLB invalidation, checked (§4.4), with the drain
/// bits where the unit supports them.
fn invalidate_iotlb_register(unit: &Unit) -> st::Completion {
    let off = (logic::ecap_iotlb_offset(unit.ecap) + regs::IOTLB_REG_OFFSET) as usize;
    let (drd, dwd) = st::cap_drain(unit.cap);
    let drain = if drd { 1 << 49 } else { 0 } | if dwd { 1 << 48 } else { 0 };
    unit.regs
        .write64(off, regs::IOTLB_IVT | regs::IOTLB_IIRG_GLOBAL | drain);
    let mut last = unit.regs.read64(off);
    let mut in_bound = false;
    for _ in 0..SPIN_MAX {
        last = unit.regs.read64(off);
        if last & regs::IOTLB_IVT == 0 {
            in_bound = true;
            break;
        }
        core::hint::spin_loop();
    }
    st::register_iotlb_done(last, in_bound)
}

/// Queued invalidation: a global context-cache descriptor, a global IOTLB
/// descriptor (with drain where supported), and a wait descriptor that
/// writes `seq` to the status dword; then the §4.4 completion contract.
fn invalidate_queued(unit: &mut Unit) -> st::Completion {
    let (drd, dwd) = st::cap_drain(unit.cap);
    let Some(qi) = unit.qi.as_mut() else {
        return st::Completion::Error;
    };
    qi.seq = qi.seq.wrapping_add(1).max(1);
    let seq = qi.seq;
    let status = mm::phys_to_virt(PhysAddr::new(qi.status_phys)).as_mut_ptr::<u32>();
    // SAFETY: the status dword is a kernel frame this unit owns.
    unsafe { core::ptr::write_volatile(status, 0) };
    let drain = if drd { 1 << 7 } else { 0 } | if dwd { 1 << 6 } else { 0 };
    let descriptors: [[u64; 2]; 3] = [
        // Context-cache invalidate, global granularity (type 1, bits 5:4 = 01).
        [0x1 | (1 << 4), 0],
        // IOTLB invalidate, global granularity (type 2, bits 5:4 = 01).
        [0x2 | (1 << 4) | drain, 0],
        // Invalidation wait: status write (bit 5), data in 63:32, address in
        // the second qword (bits 1:0 reserved).
        [0x5 | (1 << 5) | ((seq as u64) << 32), qi.status_phys & !0x3],
    ];
    for d in descriptors {
        let slot = qi.queue_phys + (qi.tail as u64) * 16;
        write_slot(slot, 0, d[0], false);
        write_slot(slot, 1, d[1], false);
        qi.tail = (qi.tail + 1) % 256;
    }
    // Descriptors before the tail update (and flushed above if non-coherent:
    // the queue is read by the unit like a table).
    core::sync::atomic::fence(Ordering::SeqCst);
    unit.regs.write64(REG_IQT, (qi.tail as u64) << 4);
    let mut written = false;
    for _ in 0..SPIN_MAX {
        // SAFETY: as above.
        if unsafe { core::ptr::read_volatile(status) } == seq {
            written = true;
            break;
        }
        if unit.regs.read32(regs::REG_FSTS) & st::FSTS_INVALIDATION_ERRORS != 0 {
            break;
        }
        core::hint::spin_loop();
    }
    let fsts = unit.regs.read32(regs::REG_FSTS);
    let done = st::queued_done(written, fsts);
    if done != st::Completion::Done {
        let head = unit.regs.read64(REG_IQH);
        crate::serial_println!(
            "[ kernel ] vtd: queued invalidation {} (fsts={:#x} head={:#x} tail={:#x})",
            if done == st::Completion::Timeout {
                "timed out"
            } else {
                "failed"
            },
            fsts,
            head,
            (qi.tail as u64) << 4
        );
        // Clear the error bits (RW1C) and drop the queue's unread part, so a
        // later round starts from an empty queue.
        unit.regs
            .write32(regs::REG_FSTS, fsts & st::FSTS_INVALIDATION_ERRORS);
        qi.tail = ((unit.regs.read64(REG_IQH) >> 4) % 256) as u32;
        unit.regs.write64(REG_IQT, (qi.tail as u64) << 4);
    }
    done
}

/// Test seam (OT-132 `vtd_invalidate_timeout`): fail the invalidations on
/// unit `INJECT_UNIT` in the rounds whose bit is set in `INJECT_ROUND`
/// (bit 1, 2, or 3 = cleanup) with `INJECT_KIND` (1 = timeout, 2 = error).
/// Zero disarms.
#[cfg(feature = "neo-test")]
pub static INJECT_ROUND: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
#[cfg(feature = "neo-test")]
pub static INJECT_UNIT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
#[cfg(feature = "neo-test")]
pub static INJECT_KIND: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// One invalidation round (context cache, then IOTLB) on every unit, each
/// checked. `round` names it for the test seam.
/// The most units init accepts: a round's results fit a fixed array, so an
/// invalidation round allocates nothing (relay 706 F9: no allocation under
/// the state lock).
const MAX_UNITS: usize = 8;

/// One round's per-unit results, without a heap allocation.
struct RoundResult {
    c: [st::Completion; MAX_UNITS],
    n: usize,
}

impl RoundResult {
    fn push(&mut self, c: st::Completion) {
        if self.n < MAX_UNITS {
            self.c[self.n] = c;
            self.n += 1;
        }
    }
    fn as_slice(&self) -> &[st::Completion] {
        &self.c[..self.n]
    }
    fn iter(&self) -> core::slice::Iter<'_, st::Completion> {
        self.as_slice().iter()
    }
    const EMPTY: RoundResult = RoundResult {
        c: [st::Completion::Done; MAX_UNITS],
        n: 0,
    };
}

fn invalidate_round(units: &mut [Unit], round: u8) -> RoundResult {
    let mut out = RoundResult::EMPTY;
    #[allow(clippy::unused_enumerate_index)]
    for (_i, unit) in units.iter_mut().enumerate() {
        #[allow(unused_mut)]
        let mut c = match unit.iface {
            st::Interface::Register => st::worse(
                invalidate_context_register(unit),
                invalidate_iotlb_register(unit),
            ),
            st::Interface::Queued => invalidate_queued(unit),
        };
        #[cfg(feature = "neo-test")]
        if INJECT_ROUND.load(Ordering::Acquire) & (1 << round) != 0
            && INJECT_UNIT.load(Ordering::Acquire) as usize == _i
        {
            c = match INJECT_KIND.load(Ordering::Acquire) {
                1 => st::Completion::Timeout,
                2 => st::Completion::Error,
                _ => c,
            };
        }
        #[cfg(not(feature = "neo-test"))]
        let _ = round;
        out.push(c);
    }
    out
}

/// Allocate and enable a unit's invalidation queue (§4.4).
fn enable_qi(unit: &mut Unit) -> bool {
    let (Some(queue_phys), Some(status_phys)) = (alloc_zeroed_frame(), alloc_zeroed_frame()) else {
        return false;
    };
    unit.qi = Some(Qi {
        queue_phys,
        status_phys,
        tail: 0,
        seq: 0,
    });
    // 128-bit descriptors (DW = 0), one page (QS = 0): 256 entries.
    unit.regs.write64(REG_IQT, 0);
    unit.regs.write64(REG_IQA, queue_phys & logic::ADDR_4K_MASK);
    gcmd_set(unit, GCMD_QIE, true)
}

/// The failure path (§3): turn translation off on every unit, clear every
/// protected region, and read each unit back for "proven off".
fn failure_path(units: &mut [Unit]) -> Vec<st::UnitReadback> {
    #[allow(clippy::unused_enumerate_index)]
    for (_i, unit) in units.iter_mut().enumerate() {
        // OT-132 gate seam (vtd_remap_failed): unit 0 stays translating.
        #[cfg(feature = "neo-test-vtd-remap-failed")]
        if _i == 0 {
            continue;
        }
        if unit.gcmd & regs::GCMD_TE != 0 || unit.regs.read32(regs::REG_GSTS) & regs::GSTS_TES != 0
        {
            gcmd_set(unit, regs::GCMD_TE, false);
        }
        clear_pmr(unit);
    }
    units
        .iter()
        .map(|unit| {
            let a = unit.regs.read32(regs::REG_GSTS);
            wait_ms(1);
            let b = unit.regs.read32(regs::REG_GSTS);
            st::UnitReadback {
                gsts: [a, b],
                gcmd_shadow: unit.gcmd,
                pmen: unit.regs.read32(REG_PMEN),
            }
        })
        .collect()
}

// ── fault processing (I-14 (a) no AI lock, (b) bounded) ──────────────────────────

/// Drain recorded faults on one unit, recording the most recent
/// (source-id, faulting address) into the discriminator atomics and clearing
/// each record (RW1C). Bounded by `MAX_FAULTS_PER_DRAIN`. Acquires no
/// AI-governance lock. Returns the number of faults handled.
fn process_faults(unit: &Unit) -> u32 {
    let fro = logic::cap_fault_recording_offset(unit.cap);
    let nfr = logic::cap_num_fault_recording(unit.cap).min(MAX_FAULTS_PER_DRAIN);
    let mut handled = 0u32;
    for i in 0..nfr {
        let off = (fro + (i as u64) * 16) as usize;
        let low = unit.regs.read64(off);
        let high = unit.regs.read64(off + 8);
        let rec = logic::decode_fault_record(low, high);
        if !rec.fault {
            continue;
        }
        FAULTS_RECORDED.fetch_add(1, Ordering::Relaxed);
        LAST_FAULT_ADDR.store(rec.fault_addr, Ordering::Relaxed);
        LAST_FAULT_SID.store(rec.source_id as u64, Ordering::Relaxed);
        LAST_FAULT_REASON.store(rec.reason as u64, Ordering::Relaxed);
        // RW1C the fault bit to clear the record.
        unit.regs.write64(off + 8, logic::FAULT_RECORD_CLEAR_F);
        handled += 1;
    }
    // Clear the primary fault status bits (RW1C).
    let fsts = unit.regs.read32(regs::REG_FSTS);
    if fsts & regs::FSTS_PFO != 0 {
        FAULT_OVERFLOWS.fetch_add(1, Ordering::Relaxed);
    }
    if fsts & (regs::FSTS_PPF | regs::FSTS_PFO) != 0 {
        unit.regs
            .write32(regs::REG_FSTS, fsts & (regs::FSTS_PPF | regs::FSTS_PFO));
    }
    handled
}

// ── public API ───────────────────────────────────────────────────────────────────

/// Usable RAM from the boot memory map, `[start, end)`, for the RMRR
/// preflight (§5). Set once by `kernel_main` before `init`.
static USABLE: SwitchMutex<Vec<(u64, u64)>> = SwitchMutex::new(Vec::new());

/// The boot framebuffer's physical `[start, end)`, for the preflight's
/// scanout check (§8.4 V8). Set once by `kernel_main` before `init`.
static FRAMEBUFFER: SwitchMutex<Option<(u64, u64)>> = SwitchMutex::new(None);

/// Record where the boot framebuffer is.
pub fn set_framebuffer(start: u64, end: u64) {
    *FRAMEBUFFER.lock() = Some((start, end));
}

/// Record the usable RAM ranges the RMRR preflight checks against.
pub fn set_usable_memory(ranges: Vec<(u64, u64)>) {
    *USABLE.lock() = ranges;
}

/// The §5 preflight, before any `TE` write: every RMRR well formed, inside
/// the identity coverage, on segment 0, clear of the arenas, and not in
/// usable RAM. One line per RMRR.
///
/// Usable RAM: the design reserves an RMRR's frames when they are usable but
/// not yet handed out. The frame allocator has no way to take a specific
/// range out of its free lists, and we can't tell a free usable frame from
/// one in use, so any overlap with usable RAM is treated as a conflict
/// (`rmrr-conflict`: the tables and the memory map disagree). Firmware marks
/// its RMRRs reserved; this refuses only a machine whose firmware doesn't.
fn rmrr_preflight() -> Result<(), st::Init> {
    use crate::acpi::dmar_logic::{DMAR_SCOPE_BRIDGE, DMAR_SCOPE_ENDPOINT, DeviceScope};
    use crate::acpi::dmar_scope_logic::{self as sl, Memory, Refusal, RmrrFacts};

    // §8.4 V8: the scanout must stay inside identity, or translation would
    // blank the screen the run reads.
    match *FRAMEBUFFER.lock() {
        Some((start, end)) => {
            let covered = end <= sl::IDENTITY_END;
            crate::serial_println!(
                "[ kernel ] vtd: framebuffer [{:#x},{:#x}) identity-covered={}",
                start,
                end,
                covered
            );
            if !covered {
                return Err(st::Init::Unsupported(st::Unsupported::FbAboveIdentity, 0));
            }
        }
        None => {
            // Relay 707 F12: an unchecked scanout is not enabled over.
            crate::serial_println!(
                "[ kernel ] vtd: framebuffer unknown (no Limine framebuffer): coverage unchecked, not enabling"
            );
            return Err(st::Init::Unsupported(st::Unsupported::FbUnknown, 0));
        }
    }
    let usable = USABLE.lock().clone();
    let read_bridge = |bus: u8, device: u8, function: u8| {
        crate::acpi::dmar_logic::pci_bridge_secondary_bus(|off| {
            pci::config_read32_bdf(bus, device, function, off)
        })
    };
    let is_usb = |sid: u16| {
        let (b, d, f) = ((sid >> 8) as u8, ((sid >> 3) & 0x1f) as u8, (sid & 7) as u8);
        let class = pci::config_read32_bdf(b, d, f, 0x08) >> 16;
        class == 0x0c03
    };
    let Some(facts) = crate::acpi::with_dmar(|info| {
        info.rmrrs
            .iter()
            .zip(info.rmrr_scopes.iter())
            .zip(info.rmrr_scopes_malformed.iter())
            .zip(info.rmrr_segments.iter())
            .map(|((((base, limit), scopes), &malformed), &segment)| {
                let mut usb_only = !malformed;
                let mut named: Vec<u16> = Vec::new();
                for o in scopes {
                    if o.entry_type != DMAR_SCOPE_ENDPOINT && o.entry_type != DMAR_SCOPE_BRIDGE {
                        continue;
                    }
                    let scope = DeviceScope {
                        entry_type: o.entry_type,
                        start_bus: o.start_bus,
                        path: &o.path,
                    };
                    let sid = crate::acpi::dmar_logic::scope_source_id(&scope, read_bridge);
                    if let Some(sid) = sid {
                        named.push(sid);
                    }
                    usb_only &= o.entry_type == DMAR_SCOPE_ENDPOINT && sid.is_some_and(is_usb);
                }
                (
                    RmrrFacts {
                        segment,
                        base: *base,
                        limit: *limit,
                        usb_only,
                    },
                    named,
                )
            })
            .collect::<Vec<_>>()
    }) else {
        return Ok(());
    };
    let memory = |base: u64, end: u64| {
        if usable.iter().any(|&(a, b)| base < b && a < end) {
            Memory::UsableAllocated
        } else {
            Memory::Reserved
        }
    };
    let mut arenas = Vec::new();
    if let Some((b, l)) = crate::drivers::dma_arena::bounds() {
        arenas.push((b, b + l));
    }
    #[cfg(feature = "accel-intel")]
    if let Some((b, l)) = crate::drivers::graphics_arena::bounds() {
        arenas.push((b, b + l));
    }
    for (i, (r, named)) in facts.iter().enumerate() {
        crate::serial_println!(
            "[ kernel ] vtd: rmrr {} [{:#x},{:#x}] seg={} usb_only={} scope={:x?}",
            i,
            r.base,
            r.limit,
            r.segment,
            r.usb_only,
            named
        );
        // §5: a USB RMRR is never mapped into the fence or blocked domain,
        // and its frames stay reserved. Per named controller: one that
        // quiesced retires it; a withheld EHCI/UHCI/OHCI is placed in the
        // blocked domain (relay 788: firmware's legacy USB use of this range
        // ends there, a firmware-emulated keyboard on it included); one
        // whose quiesce failed keeps identity, and the range with it.
        if r.usb_only {
            for &sid in named.iter() {
                let bdf = ((sid >> 8) as u8, ((sid >> 3) & 0x1f) as u8, (sid & 7) as u8);
                #[cfg(feature = "usb-host")]
                let quiesced =
                    crate::drivers::usb::quiesce::outcome(bdf).is_some_and(|o| o.quiesced());
                #[cfg(not(feature = "usb-host"))]
                let quiesced = false;
                crate::serial_println!(
                    "[ kernel ] vtd: rmrr {} usb {:02x}:{:02x}.{}: {}",
                    i,
                    bdf.0,
                    bdf.1,
                    bdf.2,
                    if withheld(bdf) {
                        "withheld: the blocked domain once translation is on, the range not mapped for it (firmware's legacy USB on it ends)"
                    } else if quiesced {
                        "retired after quiesce"
                    } else {
                        "kept (did not quiesce: it stays identity, the range with it)"
                    }
                );
            }
        }
    }
    let facts: Vec<RmrrFacts> = facts.into_iter().map(|(f, _)| f).collect();
    match sl::preflight(&facts, memory, &arenas) {
        Ok(lines) => {
            for (i, line) in lines.iter().enumerate() {
                crate::serial_println!("[ kernel ] vtd: rmrr {} preflight {:?}", i, line);
            }
            Ok(())
        }
        Err((i, why)) => {
            crate::serial_println!("[ kernel ] vtd: rmrr {} preflight refused: {:?}", i, why);
            Err(match why {
                Refusal::Range(_) => st::Init::Unsupported(st::Unsupported::RmrrRange, i),
                Refusal::AboveIdentity => {
                    st::Init::Unsupported(st::Unsupported::RmrrAboveIdentity, i)
                }
                Refusal::Segment => st::Init::Unsupported(st::Unsupported::Segment, i),
                Refusal::Conflict => st::Init::RmrrConflict,
            })
        }
    }
}

/// The outcome `init` recorded (OT-132 §3), for the census and the holds.
static OUTCOME: SwitchMutex<Option<(st::State, st::Reason)>> = SwitchMutex::new(None);

/// What `init` decided, once it has run.
pub fn outcome() -> Option<(st::State, st::Reason)> {
    *OUTCOME.lock()
}

/// The reason, as the boot line prints it.
pub fn reason_text(reason: st::Reason) -> alloc::string::String {
    use alloc::format;
    match reason {
        st::Reason::None => "-".into(),
        st::Reason::NoIommuTable => "no-iommu-table".into(),
        st::Reason::TablesUnreadable => "tables-unreadable".into(),
        st::Reason::AmdViNotDriven => "amd-vi-not-driven".into(),
        st::Reason::Unsupported(what, unit) => format!("unsupported:{}:{}", what.name(), unit),
        st::Reason::Alloc => "alloc".into(),
        st::Reason::RmrrConflict => "rmrr-conflict".into(),
        st::Reason::StartupFailed(step) => format!("startup-failed:{}", step.name()),
        st::Reason::RemapFailed(unit, what) => format!("remap-failed:{}:{}", unit, what.name()),
        st::Reason::Skipped(skip) => skip.name().into(),
    }
}

/// The boot entry's VT-d mode (§8): `vtd=preflight` or `vtd=off` on the
/// command line, else normal.
fn boot_skip() -> Option<st::Skip> {
    let line = crate::boot_medium::cmdline()?;
    let skip = line.split(|b| *b == b' ').find_map(|w| match w {
        b"vtd=preflight" => Some(st::Skip::Preflight),
        b"vtd=off" => Some(st::Skip::Disabled),
        _ => None,
    })?;
    // Relay 707 F11: only the run image's kernel (`iso --vtd-menu` builds
    // it with `vtd-boot-menu`) honours the token; any other kernel says it
    // saw one and starts VT-d anyway.
    if cfg!(feature = "vtd-boot-menu") {
        Some(skip)
    } else {
        crate::serial_println!(
            "[ kernel ] vtd: boot entry asks {}: ignored (only the run image's kernel honours it)",
            skip.name()
        );
        None
    }
}

/// Bring up VT-d (OT-132 §3): read every unit before writing anything, turn
/// off translation firmware left on, check the units are compatible, build
/// the identity domain, then set the root pointer, the invalidation queue
/// where used, a checked invalidation round, translation, and clear the
/// protected regions, on every unit. Any failure runs the failure path and
/// the state comes from `vtd_state_logic::outcome`. Returns whether every
/// unit is translating.
pub fn init() -> bool {
    if lock_state().is_some() {
        return enabled();
    }

    // The table class comes from the machine-wide decision (#171): VT-d init
    // can only refine a DMAR row, never relabel a damaged or AMD table.
    #[cfg(feature = "dma-isolation")]
    {
        use crate::drivers::dma_isolation_logic::Isolation;
        let class = crate::drivers::dma_isolation::state();
        if class != Isolation::Remapping {
            crate::serial_println!("[ kernel ] vtd: not started (isolation={})", class.name());
            return false;
        }
    }

    // The boot entry's mode (§8). Gate seam: `vtd_off_firmware_te` boots as
    // if the entry said `vtd=off`.
    let skip = if cfg!(feature = "neo-test-vtd-off-firmware-te") {
        Some(st::Skip::Disabled)
    } else {
        boot_skip()
    };

    // V1: the DMAR must exist (else "enable VT-d in BIOS"). Relay 706 F3: a
    // DMAR the table walk found intact but the detailed parse rejects (no
    // usable DRHD) is not "no IOMMU": the tables and the parse disagree, so
    // the state becomes tables-unreadable, which refuses every DMA driver.
    let parsed = crate::acpi::with_dmar(|info| {
        // Relay 707 F6: each unit's segment, from its own DRHD bytes
        // (index-parallel with `drhd_bases`).
        let segments: Vec<Option<u16>> = info
            .drhd_structs
            .iter()
            .map(|bytes| {
                crate::acpi::dmar_logic::drhd_segment(&crate::acpi::dmar_logic::RemapStruct {
                    kind: crate::acpi::dmar_logic::DMAR_TYPE_DRHD,
                    bytes,
                })
            })
            .collect();
        (
            info.drhd_bases.clone(),
            segments,
            info.host_addr_width,
            info.flags,
        )
    })
    .filter(|(bases, _, _, _)| !bases.is_empty());
    #[cfg(any(
        feature = "neo-test-vtd-dmar-unparsable",
        feature = "neo-test-vtd-sweep-unnamed",
        feature = "neo-test-vtd-virtio-accel-refused"
    ))]
    let parsed: Option<(Vec<u64>, Vec<Option<u16>>, u8, u8)> = {
        let _ = parsed;
        None
    };
    let Some((drhd_bases, drhd_segments, host_aw, dmar_flags)) = parsed else {
        crate::serial_println!(
            "[ kernel ] vtd: DMAR present but unusable (no DRHD the parse accepts)"
        );
        let (state, reason) = st::outcome(st::TableClass::Unreadable, st::Init::Enabled, &[]);
        crate::serial_println!(
            "[ kernel ] vtd: state={:?} reason={}",
            state,
            reason_text(reason)
        );
        *OUTCOME.lock() = Some((state, reason));
        #[cfg(feature = "dma-isolation")]
        crate::drivers::dma_isolation::record_vtd(state, &reason_text(reason));
        return false;
    };
    crate::serial_println!(
        "[ kernel ] vtd: dmar flags={:#x} platform-opt-in={}",
        dmar_flags,
        dmar_flags & (1 << 2) != 0
    );

    // Map each unit's register block (uncacheable) and read it, writing
    // nothing yet.
    let mut units: Vec<Unit> = Vec::new();
    for (i, base) in drhd_bases.iter().enumerate() {
        let virt = mm::map_kernel_mmio_page(PhysAddr::new(*base));
        let unit = unsafe { regs::RemapRegs::new(virt) };
        let ver = unit.read32(regs::REG_VER);
        let cap = unit.read64(regs::REG_CAP);
        let ecap = unit.read64(regs::REG_ECAP);
        let gsts = unit.read32(regs::REG_GSTS);
        let pmen = unit.read32(REG_PMEN);
        // OT-132 gate seam (vtd_not_driven): unit 0 loses the 39-bit walk,
        // so §3.1 aborts before any TE write.
        #[cfg(any(
            feature = "neo-test-vtd-not-driven",
            feature = "neo-test-usb-ehci-vtd-fallback"
        ))]
        let cap = if i == 0 {
            cap & !((st::SAGAW_39BIT as u64) << 8)
        } else {
            cap
        };
        let caps = st::UnitCaps { ver, cap, ecap };
        let iface = st::interface(caps).unwrap_or(st::Interface::Register);
        // OT-132 gate seam: the queued interface on a unit that offers it
        // (QEMU's reports VER 1.0, so registers would be chosen).
        #[cfg(feature = "neo-test-vtd-invalidate-timeout-qi")]
        let iface = if st::ecap_qi(ecap) {
            st::Interface::Queued
        } else {
            iface
        };
        crate::serial_println!(
            "[ kernel ] vtd: unit {} base={:#x} ver={}.{} cap={:#x} ecap={:#x} gsts={:#x} pmen={:#x} sagaw={:#x} mgaw={} coherent={} qi={} iface={:?}",
            i,
            base,
            st::ver_major(ver),
            ver & 0xf,
            cap,
            ecap,
            gsts,
            pmen,
            st::cap_sagaw(cap),
            st::cap_mgaw_bits(cap),
            st::ecap_coherent(ecap),
            st::ecap_qi(ecap),
            iface,
        );
        units.push(Unit {
            regs: unit,
            cap,
            ecap,
            gcmd: gsts & PERSISTENT_FROM_GSTS,
            ver,
            iface,
            qi: None,
        });
    }

    let mut failed: Option<st::Init> = None;
    if units.len() > MAX_UNITS {
        failed = Some(st::Init::Unsupported(
            st::Unsupported::TooManyUnits,
            units.len(),
        ));
    }
    // Relay 707 F6 (§5): every unit must be on segment 0, the only one this
    // kernel enumerates; a unit elsewhere would get a root table built from
    // segment 0's functions.
    if failed.is_none()
        && let Err(i) = st::segments_supported(&drhd_segments)
    {
        failed = Some(st::Init::Unsupported(st::Unsupported::Segment, i));
    }

    // §3.2: translation firmware left on is turned off first; a queue it left
    // enabled is turned off so ours can be programmed.
    for (i, unit) in units.iter_mut().enumerate() {
        if unit.gcmd & regs::GCMD_TE != 0 {
            crate::serial_println!(
                "[ kernel ] vtd: unit {} translating at entry; turning it off",
                i
            );
            if !gcmd_set(unit, regs::GCMD_TE, false) {
                failed = Some(st::Init::FirmwareTranslation(i));
                break;
            }
        }
        if unit.gcmd & GCMD_QIE != 0 && !gcmd_set(unit, GCMD_QIE, false) {
            failed = Some(st::Init::StartupFailed(st::Step::Qi));
            break;
        }
    }

    // `vtd=off` (relay 706 F2): translation stays off, but only after the
    // units are read, firmware's translation turned off, and every unit
    // proven off (the failure path below); a unit that won't is RemapFailed.
    if failed.is_none() && skip == Some(st::Skip::Disabled) {
        crate::serial_println!("[ kernel ] vtd: vtd=off on the boot entry: proving every unit off");
        failed = Some(st::Init::Skipped(st::Skip::Disabled));
    }

    // §3.1: every unit's capabilities, before any TE write.
    let mut common = None;
    if failed.is_none() {
        let caps: Vec<st::UnitCaps> = units
            .iter()
            .map(|u| st::UnitCaps {
                ver: u.ver,
                cap: u.cap,
                ecap: u.ecap,
            })
            .collect();
        match st::intersect(&caps) {
            Ok(c) => common = Some(c),
            Err((what, unit)) => failed = Some(st::Init::Unsupported(what, unit)),
        }
    }
    let agaw = common.and_then(|c| logic::select_agaw(c.sagaw));
    if failed.is_none() && agaw.is_none() {
        failed = Some(st::Init::Unsupported(st::Unsupported::Sagaw, 0));
    }
    let coherent = common.is_some_and(|c| !c.flush_tables);
    // F5: from here every table frame is flushed whole on a non-coherent unit.
    FLUSH_NEW_FRAMES.store(common.is_some_and(|c| c.flush_tables), Ordering::Release);
    FRAMES_ZEROED.store(0, Ordering::Relaxed);

    // §5: the RMRR preflight, still before any TE write.
    if failed.is_none() {
        failed = rmrr_preflight().err();
    }

    // The identity domain and the root table, every enumerated function in it.
    let mut built = None;
    if let (None, Some(agaw)) = (failed, agaw) {
        crate::serial_println!(
            "[ kernel ] vtd: agaw levels={} aw_field={:#x} addr_width={} host_aw={} flush_tables={}",
            agaw.levels,
            agaw.aw_field,
            agaw.addr_width,
            host_aw,
            !coherent
        );
        match build_identity(agaw, coherent) {
            Some(b) => built = Some(b),
            None => failed = Some(st::Init::Alloc),
        }
    }

    // `vtd=preflight`: everything up to the first TE write, then stop and
    // hold it on screen.
    if failed.is_none() && skip == Some(st::Skip::Preflight) {
        crate::serial_println!(
            "[ kernel ] vtd: vtd=preflight on the boot entry: stopping before TE"
        );
        failed = Some(st::Init::Skipped(st::Skip::Preflight));
    }

    // After this point every failure runs the failure path.
    if let (None, Some((_, root_table_phys, _, _))) = (failed, built.as_ref()) {
        failed = enable_all(&mut units, *root_table_phys).err();
        // OT-132 gate seam (vtd_remap_failed): a late step fails, and the
        // failure path below can't turn unit 0 off.
        #[cfg(feature = "neo-test-vtd-remap-failed")]
        if failed.is_none() {
            failed = Some(st::Init::StartupFailed(st::Step::Pmr));
        }
    }

    let init = failed.unwrap_or(st::Init::Enabled);
    let readback = if init == st::Init::Enabled {
        Vec::new()
    } else {
        failure_path(&mut units)
    };
    let (state, reason) = st::outcome(st::TableClass::Dmar, init, &readback);
    crate::serial_println!(
        "[ kernel ] vtd: state={:?} reason={}",
        state,
        reason_text(reason)
    );
    *OUTCOME.lock() = Some((state, reason));
    #[cfg(feature = "dma-isolation")]
    crate::drivers::dma_isolation::record_vtd(state, &reason_text(reason));
    #[cfg(feature = "boot-evidence-holds")]
    if skip == Some(st::Skip::Preflight) {
        wait_ms(30_000);
    }

    if state != st::State::Remapping {
        // Nothing is armed. Whatever was allocated stays allocated: a cache
        // may still name it until the units are proven off, and on
        // `RemapFailed` they aren't.
        return false;
    }
    let (identity, root_table_phys, graphics_sids, blocked) =
        built.expect("Enabled implies the identity domain was built");
    *lock_state() = Some(VtdState {
        units,
        root_table_phys,
        agaw: agaw.expect("Enabled implies an AGAW"),
        coherent,
        identity,
        fence: None,
        graphics: None,
        graphics_sids: {
            let mut set = SidSet::EMPTY;
            for sid in &graphics_sids {
                set.insert(*sid);
            }
            set
        },
        blocked,
        uncovered: coverage_gaps(),
        unconfirmed: SidSet::EMPTY,
    });
    crate::serial_println!("[ kernel ] vtd: translation ENABLED on every unit (identity)");
    true
}

/// The identity domain, the root table, and every enumerated function placed
/// in identity, except a withheld USB controller, which is placed in the
/// blocked domain in this first table (relay 788 F6: no window between
/// translation turning on and the block). Returns the domain, the root
/// table, the graphics functions and the blocked domain if one was built.
type Built = (Domain, u64, Vec<u16>, Option<Domain>);

fn build_identity(agaw: logic::AgawChoice, coherent: bool) -> Option<Built> {
    let identity = build_identity_domain(agaw, coherent)?;
    let root_table_phys = alloc_zeroed_frame()?;
    let devices = pci::enumerate_all();
    let withheld: Vec<Bdf> = WITHHELD.lock().iter().map(|w| w.bdf).collect();
    let blocked = if withheld.is_empty() {
        None
    } else {
        Some(Domain {
            root_phys: alloc_zeroed_frame()?,
            id: DID_BLOCKED,
        })
    };
    let mut bus_ctx: Vec<(u8, u64)> = Vec::new();
    let mut connectivity = 0usize;
    let mut graphics_sids: Vec<u16> = Vec::new();
    for dev in &devices {
        let sid = logic::source_id(dev.bus, dev.device, dev.function);
        let domain = match &blocked {
            Some(b) if withheld.contains(&dev.bdf()) => b,
            _ => &identity,
        };
        set_context(root_table_phys, &mut bus_ctx, sid, domain, agaw, coherent)?;
        match pci::iommu_class(*dev) {
            IommuClass::Connectivity => connectivity += 1,
            IommuClass::Display => graphics_sids.push(sid),
            IommuClass::Substrate => {}
        }
    }
    crate::serial_println!(
        "[ kernel ] vtd: identity-domained {} devices across {} buses ({} connectivity, {} graphics)",
        devices.len(),
        bus_ctx.len(),
        connectivity,
        graphics_sids.len()
    );
    // The table edits are globally visible before any unit is pointed at them.
    core::sync::atomic::fence(Ordering::SeqCst);
    Some((identity, root_table_phys, graphics_sids, blocked))
}

/// Root pointer, queue, a checked invalidation round, translation, then the
/// protected regions, on every unit (§3, §3.2, §4.4).
fn enable_all(units: &mut [Unit], root_table_phys: u64) -> Result<(), st::Init> {
    // Fault MSI stays masked: faults are drained by polling.
    for unit in units.iter_mut() {
        unit.regs.write32(regs::REG_FECTL, regs::FECTL_IM);
        unit.regs.write64(
            regs::REG_RTADDR,
            (root_table_phys & logic::ADDR_4K_MASK) | regs::RTADDR_RTT_LEGACY,
        );
        unit.regs
            .write32(regs::REG_GCMD, unit.gcmd | regs::GCMD_SRTP);
        if !wait_status(unit, regs::REG_GSTS, regs::GSTS_RTPS, true) {
            return Err(st::Init::StartupFailed(st::Step::RootPointer));
        }
        if unit.iface == st::Interface::Queued && !enable_qi(unit) {
            return Err(st::Init::StartupFailed(st::Step::Qi));
        }
    }
    if invalidate_round(units, 1)
        .iter()
        .any(|c| *c != st::Completion::Done)
    {
        return Err(st::Init::StartupFailed(st::Step::Invalidate));
    }
    for (i, unit) in units.iter_mut().enumerate() {
        let ok = gcmd_set(unit, regs::GCMD_TE, true);
        crate::serial_println!("[ kernel ] vtd: unit {} enabling, TES={}", i, ok);
        if !ok {
            return Err(st::Init::StartupFailed(st::Step::Enable));
        }
    }
    for unit in units.iter() {
        if !clear_pmr(unit) {
            return Err(st::Init::StartupFailed(st::Step::Pmr));
        }
    }
    Ok(())
}

/// Relay 706 F4: every enumerated function that no remapping unit is proven
/// to cover, from Seat K's scope walk over each DRHD (`covering_unit`).
fn coverage_gaps() -> Vec<u16> {
    use crate::acpi::dmar_logic::{
        DMAR_TYPE_DRHD, RemapStruct, device_scopes, drhd_include_pci_all, drhd_segment, scope_match,
    };
    use crate::acpi::dmar_scope_logic::{UnitScope, covering_unit};
    let read_bridge = |bus: u8, device: u8, function: u8| {
        crate::acpi::dmar_logic::pci_bridge_secondary_bus(|off| {
            pci::config_read32_bdf(bus, device, function, off)
        })
    };
    let devices = pci::enumerate_all();
    let gaps = crate::acpi::with_dmar(|info| {
        let mut gaps = Vec::new();
        for dev in &devices {
            let sid = logic::source_id(dev.bus, dev.device, dev.function);
            let units: Vec<UnitScope> = info
                .drhd_structs
                .iter()
                .map(|bytes| {
                    let s = RemapStruct {
                        kind: DMAR_TYPE_DRHD,
                        bytes,
                    };
                    let mut scopes = device_scopes(&s);
                    let names = scope_match(scopes.by_ref(), sid, read_bridge);
                    UnitScope {
                        segment: drhd_segment(&s).unwrap_or(u16::MAX),
                        include_all: drhd_include_pci_all(&s).unwrap_or(false),
                        names: names.cut_short(scopes.malformed()),
                    }
                })
                .collect();
            if !matches!(covering_unit(&units), Ok(Some(_))) {
                gaps.push(sid);
            }
        }
        gaps
    })
    .unwrap_or_default();
    // Gate seam (usb_ehci_vtd_five, relay 843 R4-1): the last EHCI's scope
    // is dropped from its unit, so its stored blocked entry is not in force.
    #[cfg(feature = "neo-test-usb-ehci-vtd-five")]
    let gaps = {
        let mut gaps = gaps;
        if let Some(dev) = devices
            .iter()
            .rfind(|d| d.class_code == 0x0c && d.subclass == 0x03 && d.prog_if == 0x20)
        {
            gaps.push(logic::source_id(dev.bus, dev.device, dev.function));
        }
        gaps
    };
    // Gate seam (vtd_uncovered): the xHCI's scope is dropped from its unit.
    #[cfg(feature = "neo-test-vtd-uncovered")]
    let gaps = {
        let mut gaps = gaps;
        for dev in &devices {
            if dev.class_code == 0x0c && dev.subclass == 0x03 && dev.prog_if == 0x30 {
                gaps.push(logic::source_id(dev.bus, dev.device, dev.function));
            }
        }
        gaps
    };
    for sid in &gaps {
        crate::serial_println!(
            "[ kernel ] vtd: {:02x}:{:02x}.{} not covered by any unit: it can't be fenced",
            sid >> 8,
            (sid >> 3) & 0x1f,
            sid & 7
        );
    }
    gaps
}

/// Relay 707 F4: what a function's DMA reaches when this kernel holds no
/// translation state. Physical only where every unit was proven off (or
/// none exists); on `Unreadable`/`RemapFailed` a unit may still translate
/// with tables this kernel didn't build, so it is unknown.
fn untranslated_domain() -> &'static str {
    match outcome() {
        Some((st::State::Unreadable | st::State::RemapFailed, _)) => {
            "unknown (a unit may translate with tables this kernel didn't build)"
        }
        #[cfg(feature = "dma-isolation")]
        None if crate::drivers::dma_isolation::refuses_all_dma().is_some() => {
            "unknown (the tables couldn't be read)"
        }
        _ => "physical (translation off)",
    }
}

/// The census's `policy=` (relay 725 N2): what actually holds for the
/// function, from `vtd_policy_logic::census_policy`, the §6 table refined by
/// whether its driver is built, a failed quiesce, the domain the hardware
/// walks and bus mastering read now.
fn policy(dev: &pci::Device, seen: PolicySeen, bme: bool) -> &'static str {
    #[cfg(feature = "dma-isolation")]
    {
        use crate::drivers::vtd_policy_logic::{Class, Observed, census_policy, classify};
        let class = classify(
            dev.class_code,
            dev.subclass,
            dev.prog_if,
            dev.vendor_id,
            dev.device_id,
            cfg!(feature = "rtl8125-dma-without-iommu"),
        );
        let driver_built = match class {
            Some(Class::UsbBound | Class::UsbUnbound | Class::UsbQuiesceFailed) => {
                cfg!(feature = "usb-host")
            }
            Some(Class::Rtl8125 { .. }) => cfg!(feature = "rtl8125"),
            Some(Class::Audio) => cfg!(feature = "audio-hda"),
            // No BE211 driver binds yet (the probe binds nothing).
            Some(Class::Wifi) => false,
            _ => true,
        };
        #[cfg(feature = "usb-host")]
        let quiesce_failed = matches!(
            crate::drivers::usb::quiesce::outcome((dev.bus, dev.device, dev.function)),
            Some(o) if !o.quiesced()
        );
        #[cfg(not(feature = "usb-host"))]
        let quiesce_failed = false;
        let withheld = withheld((dev.bus, dev.device, dev.function));
        let firmware_kept = withheld_firmware_kept((dev.bus, dev.device, dev.function));
        let observed = Observed {
            class,
            driver_built,
            quiesce_failed,
            withheld,
            firmware_kept,
            seen,
            bme,
        };
        match census_policy(crate::drivers::dma_isolation::state(), observed) {
            Some(a) => a.line(),
            None => "-",
        }
    }
    #[cfg(not(feature = "dma-isolation"))]
    {
        let _ = (dev, seen, bme);
        "-"
    }
}

/// The domain id the context entry names, as the census policy reads it.
#[cfg(feature = "dma-isolation")]
fn seen_of(did: Option<u16>) -> PolicySeen {
    use crate::drivers::vtd_policy_logic::Seen;
    match did {
        Some(DID_IDENTITY) => Seen::Identity,
        Some(DID_FENCE) => Seen::Fence,
        Some(DID_GRAPHICS) => Seen::Graphics,
        Some(DID_BLOCKED) => Seen::Blocked,
        _ => Seen::Other,
    }
}
#[cfg(not(feature = "dma-isolation"))]
fn seen_of(did: Option<u16>) -> PolicySeen {
    did
}

#[cfg(feature = "dma-isolation")]
fn seen_untranslated() -> PolicySeen {
    crate::drivers::vtd_policy_logic::Seen::Untranslated
}
#[cfg(not(feature = "dma-isolation"))]
fn seen_untranslated() -> PolicySeen {
    None
}

/// The census's domain, for [`policy`].
#[cfg(feature = "dma-isolation")]
type PolicySeen = crate::drivers::vtd_policy_logic::Seen;
#[cfg(not(feature = "dma-isolation"))]
type PolicySeen = Option<u16>;

/// The census when translation isn't on: every function, the domain that
/// state implies, and bus mastering as read now (V4's next-boot
/// discriminator on a `vtd=preflight` boot).
fn census_untranslated() {
    let domain = untranslated_domain();
    let devices = pci::enumerate_all();
    crate::serial_println!(
        "[ kernel ] vtd: census functions={} translation=off domain={}",
        devices.len(),
        domain
    );
    for dev in &devices {
        let command = pci::command(*dev);
        crate::serial_println!(
            "[ kernel ] vtd: census {:02x}:{:02x}.{} class={:02x}{:02x} bme={} policy={}",
            dev.bus,
            dev.device,
            dev.function,
            dev.class_code,
            dev.subclass,
            (command >> 2) & 1,
            policy(dev, seen_untranslated(), command & 0x4 != 0)
        );
    }
}

/// Whether translation is on on **every** unit (OT-132 §3; it used to be
/// any unit).
pub fn enabled() -> bool {
    let guard = lock_state();
    let Some(state) = guard.as_ref() else {
        return false;
    };
    !state.units.is_empty()
        && state
            .units
            .iter()
            .all(|u| u.regs.read32(regs::REG_GSTS) & regs::GSTS_TES != 0)
}

/// Whether bus mastering may be granted to `sid` (OT-132 §4.3): not after a
/// re-point whose cleanup round didn't complete.
pub fn grant_allowed(sid: u16) -> bool {
    lock_state()
        .as_ref()
        .is_some_and(|s| !s.unconfirmed.contains(sid))
}

/// Bus mastering may be granted to `sid` as far as VT-d is concerned: no
/// translation is on (nothing to be stale), or it's on and `sid` isn't marked
/// `vtd-unconfirmed` (relay 706 F1).
pub fn grant_allowed_or_untranslated(sid: u16) -> bool {
    lock_state()
        .as_ref()
        .is_none_or(|s| !s.unconfirmed.contains(sid))
}

/// Set where AP bring-up begins: every context-entry writer runs on the BSP
/// before it, and a re-point after it is refused (§10).
static APS_STARTED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Called where AP bring-up begins.
pub fn note_aps_starting() {
    APS_STARTED.store(true, Ordering::Release);
}

/// Test seam: the gate's VT-d scenarios re-point devices from the harness,
/// which runs after AP bring-up, so a `neo-test` kernel enforces the
/// late-repoint refusal only once a scenario arms it (the refusal scenario
/// does). A product kernel always enforces it.
#[cfg(feature = "neo-test")]
pub static ENFORCE_LATE_REPOINT: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

/// Whether a re-point now is refused (§10): after AP bring-up began. The
/// `vtd_late_repoint_product` cell builds this exactly as a product kernel
/// does (no arming).
fn late_repoint_refused() -> bool {
    #[cfg(all(
        feature = "neo-test",
        not(feature = "neo-test-vtd-late-repoint-product")
    ))]
    if !ENFORCE_LATE_REPOINT.load(Ordering::Acquire) {
        return false;
    }
    APS_STARTED.load(Ordering::Acquire)
}

/// Move a device (by source-id) into the fence domain (arena-only) and
/// invalidate the context cache (V6). Builds the fence domain on first use from
/// the current DMA-arena bounds; returns false if no arena is registered or
/// VT-d is not up. The (c2) test hook: after this, the device's DMA outside the
/// arena faults.
pub fn fence_source_id(sid: u16) -> bool {
    let Some(fence) = ensure_fence_domain() else {
        return false;
    };
    let mut guard = lock_state();
    let Some(state) = guard.as_mut() else {
        return false;
    };
    repoint(state, sid, &fence)
}

/// The fence domain over the DMA arena, built on first use **outside** the
/// state lock (design §4.3, relay 706 F9), then published under it. If
/// another caller published one first, theirs is kept and this one stays
/// allocated, unused.
fn ensure_fence_domain() -> Option<Domain> {
    let (existing, agaw, coherent) = {
        let guard = lock_state();
        let state = guard.as_ref()?;
        (state.fence, state.agaw, state.coherent)
    };
    if existing.is_some() {
        return existing;
    }
    let Some((base, len)) = crate::drivers::dma_arena::bounds() else {
        crate::serial_println!("[ kernel ] vtd: fence requested but arena unset");
        return None;
    };
    let built = build_translated_domain(base, len, DID_FENCE, agaw, coherent)?;
    crate::serial_println!(
        "[ kernel ] vtd: fence domain built over arena [{:#x},{:#x})",
        base,
        base + len
    );
    let mut guard = lock_state();
    let state = guard.as_mut()?;
    Some(*state.fence.get_or_insert(built))
}

/// The graphics domain over the graphics arena, built outside the state lock
/// (as [`ensure_fence_domain`]).
fn ensure_graphics_domain() -> Option<Domain> {
    let (existing, agaw, coherent) = {
        let guard = lock_state();
        let state = guard.as_ref()?;
        (state.graphics, state.agaw, state.coherent)
    };
    if existing.is_some() {
        return existing;
    }
    let Some((base, len)) = crate::drivers::graphics_arena::bounds() else {
        crate::serial_println!("[ kernel ] vtd: graphics fence requested but graphics arena unset");
        return None;
    };
    let built = build_translated_domain(base, len, DID_GRAPHICS, agaw, coherent)?;
    crate::serial_println!(
        "[ kernel ] vtd: graphics domain built over graphics arena [{:#x},{:#x})",
        base,
        base + len
    );
    let mut guard = lock_state();
    let state = guard.as_mut()?;
    Some(*state.graphics.get_or_insert(built))
}

/// OT-63 Slice 5: move a device (the iGPU, by source-id) into the GRAPHICS
/// domain — its own translated domain over the named graphics arena (all
/// GPU-reachable allocations, and nothing else), and invalidate the context
/// cache (V6). Builds the graphics domain on first use from the current
/// graphics-arena bounds; returns false if no graphics arena is registered or
/// VT-d is not up. After this, the device's DMA outside the graphics arena
/// faults — the I-14(c2) hardware guard for the iGPU (the falsifiable negative
/// control). Mirrors `fence_source_id`, over the graphics arena + `DID_GRAPHICS`.
pub fn fence_graphics_source_id(sid: u16) -> bool {
    let Some(graphics) = ensure_graphics_domain() else {
        return false;
    };
    let mut guard = lock_state();
    let Some(state) = guard.as_mut() else {
        return false;
    };
    repoint(state, sid, &graphics)
}

/// OT-63 Slice 5 production path: narrow every display/graphics-class device
/// (the iGPU) to the graphics domain.
/// Gated by the Slice-5 narrowing kill-switch (default OFF ⇒ this is a no-op
/// and the iGPU stays identity-domained, bit-for-bit Slice-4). Requires the
/// graphics arena to be initialized (enforced by `set_narrowing`). Returns the
/// count narrowed.
pub fn narrow_graphics() -> usize {
    if !crate::drivers::graphics_arena::narrowing_enabled() {
        return 0; // kill-switch OFF: iGPU stays in the identity domain (≡ Slice-4)
    }
    // Snapshot the sids and drop the lock before re-locking in
    // fence_graphics_source_id (SwitchMutex is not reentrant).
    // Relay 724 F9: a copy of a fixed array, no allocation under the lock.
    let sids: SidSet = match lock_state().as_ref() {
        Some(s) => s.graphics_sids,
        None => return 0,
    };
    let mut count = 0;
    for &sid in sids.as_slice() {
        if fence_graphics_source_id(sid) {
            count += 1;
        }
    }
    if count > 0 {
        // I-14(c): containment is now a hardware fact, not just policy. This
        // is the ONLY writer of the armed flag the accel probe and the
        // GPU-allocation chokepoint gate on.
        crate::drivers::graphics_arena::mark_domain_armed();
    }
    count
}

// ── audio admission (OT-126 rung 1A) ─────────────────────────────────────────────

/// Proof that one requester's context entry names the arena-only fence
/// domain on a translating unit, with both caches flushed.
#[cfg(feature = "audio-hda")]
#[derive(Copy, Clone, Debug)]
pub struct AudioAdmitted {
    pub source_id: u16,
    pub domain_id: u16,
    pub domain_root: u64,
    pub arena: (u64, u64),
}

/// Test seam: make the next admission see its unit as not translating (1)
/// or its IOTLB invalidation as timed out (2).
#[cfg(feature = "neo-test-audio-hda-admit-fail")]
pub static AUDIO_ADMIT_INJECT: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// The audio admission check: move the requester `bus:dev.func` into the
/// arena-only fence domain and prove it is there. `Ok` only when the DMAR
/// describes one unit on segment 0 that covers the requester (INCLUDE_PCI_ALL
/// or a device scope naming it), no RMRR names the
/// requester, that unit translates, the arena fits its address width, the
/// context entry reads back as the fence domain's, and both invalidations
/// completed. A failed re-point leaves the entry not present (OT-132 §4.3);
/// a refusal after a completed one leaves it pointing at the fence domain
/// (the narrower state). It is never put back to identity here.
#[cfg(feature = "audio-hda")]
pub fn admit_audio_requester(
    bus: u8,
    dev: u8,
    func: u8,
) -> Result<AudioAdmitted, crate::drivers::audio::admit_logic::Refusal> {
    use crate::drivers::audio::admit_logic::{self as admit, Refusal};

    let sid = logic::source_id(bus, dev, func);
    let Some(topology) = crate::acpi::with_dmar(|info| {
        let (segment, covers) = info
            .drhd_structs
            .first()
            .map(|d| admit::drhd_coverage(d, bus, dev, func))
            .unwrap_or((u16::MAX, false));
        admit::Topology {
            units: info.drhd_bases.len(),
            covers,
            segment,
            rmrr: admit::combine(
                info.rmrr_structs
                    .iter()
                    .map(|r| admit::rmrr_verdict(r, bus, dev, func)),
            ),
        }
    }) else {
        return Err(Refusal::NotInitialised);
    };

    // The fence domain, built outside the state lock (relay 706 F9). `None`
    // here (no arena yet) is refused by `precheck` below as before.
    let prebuilt_fence = ensure_fence_domain();

    let mut guard = lock_state();
    let Some(state) = guard.as_mut() else {
        return Err(Refusal::NotInitialised);
    };
    // The unit this requester is behind: the only one (checked by
    // `precheck` against the DMAR; the driver's own count must agree).
    if state.units.len() != topology.units {
        return Err(Refusal::MultipleUnits);
    }
    #[allow(unused_mut)]
    let mut unit_translating = state
        .units
        .first()
        .is_some_and(|u| u.regs.read32(regs::REG_GSTS) & regs::GSTS_TES != 0);
    #[cfg(feature = "neo-test-audio-hda-admit-fail")]
    if AUDIO_ADMIT_INJECT.load(Ordering::Acquire) == 1 {
        unit_translating = false;
    }
    let arena = crate::drivers::dma_arena::bounds();
    let width = state
        .units
        .first()
        .map(|u| logic::cap_mgaw_bits(u.cap).min(state.agaw.addr_width))
        .unwrap_or(0);
    admit::precheck(topology, unit_translating, arena, width)?;
    let Some(arena) = arena else {
        return Err(Refusal::ArenaUnset);
    };

    // The fence domain over the arena, built above, outside the lock.
    let _ = arena;
    let Some(fence) = state.fence.or(prebuilt_fence) else {
        return Err(Refusal::DomainUnavailable);
    };

    // The requester's bus must have a context table from `init`; then the
    // checked re-point (OT-132 §4.3), the path every writer takes.
    let root_low = read_slot(state.root_table_phys, (bus as usize) * 2);
    if root_low & logic::ROOT_PRESENT == 0 {
        return Err(Refusal::ContextMismatch);
    }
    let ctx_phys = root_low & logic::ADDR_4K_MASK;
    let devfn = logic::source_id_devfn(sid) as usize;
    let repointed = repoint(state, sid, &fence);
    let context_ok = repointed;
    #[allow(unused_mut)]
    let mut iotlb_ok = repointed;
    #[cfg(feature = "neo-test-audio-hda-admit-fail")]
    if AUDIO_ADMIT_INJECT.load(Ordering::Acquire) == 2 {
        iotlb_ok = false;
    }

    // Read the entry back from the table the hardware walks.
    let readback = [
        read_slot(ctx_phys, devfn * 2),
        read_slot(ctx_phys, devfn * 2 + 1),
    ];
    admit::postcheck(readback, fence.root_phys, fence.id, context_ok, iotlb_ok)?;
    Ok(AudioAdmitted {
        source_id: sid,
        domain_id: fence.id,
        domain_root: fence.root_phys,
        arena,
    })
}

/// OT-132 §4.1: move a quiesced, unbound requester into the blocked domain
/// (checked re-point). Its table is built before the state lock is taken
/// for the re-point (§4.3: the lock never covers an allocation).
pub fn block_source_id(sid: u16) -> bool {
    let needs_table = lock_state().as_ref().is_some_and(|s| s.blocked.is_none());
    let table = if needs_table {
        alloc_zeroed_frame()
    } else {
        None
    };
    let mut guard = lock_state();
    let Some(state) = guard.as_mut() else {
        return false;
    };
    if state.blocked.is_none() {
        let Some(root_phys) = table else {
            return false;
        };
        state.blocked = Some(Domain {
            root_phys,
            id: DID_BLOCKED,
        });
    }
    let blocked = state.blocked.unwrap();
    repoint(state, sid, &blocked)
}

/// The domain id the context entry for `sid` names, read from the table the
/// hardware walks, or `None` if the entry isn't present (or translation
/// isn't on).
pub fn context_domain(sid: u16) -> Option<u16> {
    let guard = lock_state();
    let state = guard.as_ref()?;
    let bus = logic::source_id_bus(sid);
    let root_low = read_slot(state.root_table_phys, (bus as usize) * 2);
    if root_low & logic::ROOT_PRESENT == 0 {
        return None;
    }
    let ctx = root_low & logic::ADDR_4K_MASK;
    let devfn = logic::source_id_devfn(sid) as usize;
    if read_slot(ctx, devfn * 2) & logic::CTX_PRESENT == 0 {
        return None;
    }
    Some(((read_slot(ctx, devfn * 2 + 1) >> 8) & 0xffff) as u16)
}

/// OT-132 §7: the runtime census, one line per PCI function: its domain as
/// the table the hardware walks names it, and bus mastering as read now.
/// Printed once the drivers have bound.
pub fn census() {
    // Relay 724 F9: enumerate and size the rows before the lock, print after
    // it; under the lock only the context entries are read.
    let devices = pci::enumerate_all();
    let mut rows: Vec<(Option<u16>, bool, bool)> = Vec::with_capacity(devices.len());
    {
        let guard = lock_state();
        let Some(state) = guard.as_ref() else {
            drop(guard);
            census_untranslated();
            return;
        };
        for dev in &devices {
            let sid = logic::source_id(dev.bus, dev.device, dev.function);
            let root_low = read_slot(state.root_table_phys, (dev.bus as usize) * 2);
            let did = if root_low & logic::ROOT_PRESENT == 0 {
                None
            } else {
                let ctx = root_low & logic::ADDR_4K_MASK;
                let devfn = logic::source_id_devfn(sid) as usize;
                (read_slot(ctx, devfn * 2) & logic::CTX_PRESENT != 0)
                    .then(|| ((read_slot(ctx, devfn * 2 + 1) >> 8) & 0xffff) as u16)
            };
            rows.push((
                did,
                state.unconfirmed.contains(sid),
                state.uncovered.contains(&sid),
            ));
        }
    }
    crate::serial_println!("[ kernel ] vtd: census functions={}", devices.len());
    for (dev, &(did, unconfirmed, uncovered)) in devices.iter().zip(rows.iter()) {
        // Relay 843 R4-1: a stored blocked entry is in force only for a
        // covered, confirmed requester; otherwise the policy reads it as
        // "other" (the domain field still prints what is stored).
        let seen_did = match did {
            Some(DID_BLOCKED) if unconfirmed || uncovered => Some(u16::MAX),
            _ => did,
        };
        let domain = match did {
            None => "none",
            Some(DID_IDENTITY) if dev.vendor_id == 0x1af4 => "identity (paravirtual)",
            Some(DID_IDENTITY) => "identity",
            Some(DID_FENCE) => "fence",
            Some(DID_GRAPHICS) => "graphics",
            Some(DID_BLOCKED) => "blocked",
            Some(_) => "other",
        };
        let command = pci::command(*dev);
        crate::serial_println!(
            "[ kernel ] vtd: census {:02x}:{:02x}.{} {:04x}:{:04x} class={:02x}{:02x}{:02x} domain={} bme={} policy={}{}{}",
            dev.bus,
            dev.device,
            dev.function,
            dev.vendor_id,
            dev.device_id,
            dev.class_code,
            dev.subclass,
            dev.prog_if,
            domain,
            command & 0x4 != 0,
            policy(dev, seen_of(seen_did), command & 0x4 != 0),
            if unconfirmed { " vtd-unconfirmed" } else { "" },
            if uncovered { " vtd-uncovered" } else { "" }
        );
    }
}

/// A context entry's domain, as the boot prints it.
pub fn domain_name(did: Option<u16>) -> &'static str {
    match did {
        None => "none",
        Some(DID_IDENTITY) => "identity",
        Some(DID_FENCE) => "fence",
        Some(DID_GRAPHICS) => "graphics",
        Some(DID_BLOCKED) => "blocked",
        Some(_) => "other",
    }
}

/// Restore a device to the identity domain (+ context invalidation).
pub fn identity_source_id(sid: u16) -> bool {
    let mut guard = lock_state();
    let Some(state) = guard.as_mut() else {
        return false;
    };
    let identity = state.identity;
    repoint(state, sid, &identity)
}

/// The checked re-point (OT-132 §4.3). The requester is already quiesced.
/// Never rewrites a present entry in place: the entry goes not-present, a
/// checked round clears every unit's caches, the new entry is published, and
/// a second checked round runs. On any failure the entry is left not present
/// and a cleanup round runs; if that doesn't complete either, the requester
/// is marked `vtd-unconfirmed` and is never granted bus mastering again.
/// Nothing is freed on a failure. Refused once APs have started (§10).
fn repoint(state: &mut VtdState, sid: u16, domain: &Domain) -> bool {
    if late_repoint_refused() {
        crate::serial_println!("[ kernel ] vtd: late repoint sid={:#06x} refused", sid);
        return false;
    }
    if state.uncovered.contains(&sid) {
        crate::serial_println!(
            "[ kernel ] vtd: repoint sid={:#06x} refused (no unit covers it)",
            sid
        );
        return false;
    }
    let bus = logic::source_id_bus(sid);
    let devfn = logic::source_id_devfn(sid) as usize;
    let re_low = read_slot(state.root_table_phys, (bus as usize) * 2);
    // Relay 706 F9 (§4.3, nothing allocated under the state lock): every
    // enumerated bus got its context table in `build_identity`; a bus without
    // one was never placed, so it is refused rather than given a frame here.
    if re_low & logic::ROOT_PRESENT == 0 {
        crate::serial_println!(
            "[ kernel ] vtd: repoint sid={:#06x} refused (bus {:#04x} has no context table)",
            sid,
            bus
        );
        return false;
    }
    let ctx_phys = re_low & logic::ADDR_4K_MASK;

    // 1. Not present.
    write_slot(ctx_phys, devfn * 2, 0, state.coherent);
    core::sync::atomic::fence(Ordering::SeqCst);
    // 2. Round 1.
    let round1 = invalidate_round(&mut state.units, 1);
    let mut round2 = RoundResult::EMPTY;
    if round1.iter().all(|c| *c == st::Completion::Done) {
        // 3. The high word, then the low word with P = 1.
        let ce = logic::context_entry(domain.root_phys, domain.id, state.agaw.aw_field, true);
        write_slot(ctx_phys, devfn * 2 + 1, ce[1], state.coherent);
        core::sync::atomic::fence(Ordering::SeqCst);
        write_slot(ctx_phys, devfn * 2, ce[0], state.coherent);
        core::sync::atomic::fence(Ordering::SeqCst);
        // 4. Round 2.
        round2 = invalidate_round(&mut state.units, 2);
    }
    let failed = round1
        .iter()
        .chain(round2.iter())
        .any(|c| *c != st::Completion::Done)
        || round2.n == 0;
    let mut cleanup = RoundResult::EMPTY;
    if failed {
        write_slot(ctx_phys, devfn * 2, 0, state.coherent);
        core::sync::atomic::fence(Ordering::SeqCst);
        cleanup = invalidate_round(&mut state.units, 3);
    }
    match st::repoint_result(round1.as_slice(), round2.as_slice(), cleanup.as_slice()) {
        st::Repoint::Ok => true,
        st::Repoint::Refused(round) => {
            crate::serial_println!(
                "[ kernel ] vtd: repoint sid={:#06x} refused (round {:?} failed; entry not present, caches confirmed clear)",
                sid,
                round
            );
            false
        }
        st::Repoint::Unconfirmed(round, unit) => {
            crate::serial_println!(
                "[ kernel ] vtd: sid={:#06x}: dma refused (vtd-unconfirmed unit={}; round {:?} failed)",
                sid,
                unit,
                round
            );
            if !state.unconfirmed.contains(sid) {
                state.unconfirmed.insert(sid);
            }
            false
        }
    }
}

/// Drain faults across all units (poll-driven; a production fault MSI would
/// call the same bounded path). Returns the total handled this call.
pub fn poll_faults() -> u32 {
    let guard = lock_state();
    let Some(state) = guard.as_ref() else {
        return 0;
    };
    let mut total = 0u32;
    for (i, unit) in state.units.iter().enumerate() {
        let n = process_faults(unit);
        if n > 0 {
            LAST_FAULT_UNIT.store(i as u64, Ordering::Relaxed);
        }
        total += n;
    }
    total
}

/// OT-132 §8.2, the run image's fault hold: poll every 100 ms for 30 s
/// (process context, no ISR), printing a running line each second and a last
/// one with the poll count, so an unpolled zero can't pass for a clean hold.
#[cfg(feature = "boot-evidence-holds")]
pub fn fault_hold() {
    const POLLS: u32 = 300;
    // Relay 707 F4: with no unit under this kernel's control there is no
    // fault log to read; say so instead of counting zero.
    if lock_state().is_none() {
        let why = untranslated_domain();
        for poll in 1..=POLLS {
            wait_ms(100);
            if poll % 10 == 0 || poll == POLLS {
                crate::serial_println!(
                    "[ kernel ] vtd: faults=unknown (no unit under this kernel's control: {}) polls={}",
                    why,
                    poll
                );
            }
        }
        return;
    }
    for poll in 1..=POLLS {
        poll_faults();
        wait_ms(100);
        if poll % 10 == 0 || poll == POLLS {
            let sid = LAST_FAULT_SID.load(Ordering::Relaxed);
            crate::serial_println!(
                "[ kernel ] vtd: faults={} overflow={} last sid={} addr={:#x} reason={:#x} unit={} polls={}",
                FAULTS_RECORDED.load(Ordering::Relaxed),
                FAULT_OVERFLOWS.load(Ordering::Relaxed),
                if sid == u64::MAX {
                    alloc::string::String::from("-")
                } else {
                    alloc::format!("{:02x}:{:02x}.{}", sid >> 8, (sid >> 3) & 0x1f, sid & 7)
                },
                LAST_FAULT_ADDR.load(Ordering::Relaxed),
                LAST_FAULT_REASON.load(Ordering::Relaxed),
                LAST_FAULT_UNIT.load(Ordering::Relaxed),
                poll
            );
        }
    }
}

/// OT-90 P3b-2 (K6): each unit's registers and command word, copied before
/// K4 (`STATE` is a lock a parked CPU could hold).
#[cfg(feature = "power-quiesce")]
pub fn shutdown_plan() -> alloc::vec::Vec<(regs::RemapRegs, u32)> {
    // Relay 760 F9: copied into a fixed array under the lock, the Vec built
    // after it (init refuses more than MAX_UNITS units).
    let mut fixed: [Option<(regs::RemapRegs, u32)>; MAX_UNITS] = core::array::from_fn(|_| None);
    {
        let guard = lock_state();
        if let Some(state) = guard.as_ref() {
            for (slot, u) in fixed.iter_mut().zip(state.units.iter()) {
                *slot = Some((u.regs, u.gcmd));
            }
        }
    }
    fixed.into_iter().flatten().collect()
}

/// OT-90 P3b-2 (K6), last: clear Translation Enable on each unit of the
/// plan, registers only, after every bus master has stopped. Returns how
/// many units confirmed it (GSTS.TES clear).
#[cfg(feature = "power-quiesce")]
pub fn shutdown_disable(plan: &[(regs::RemapRegs, u32)]) -> usize {
    let mut off = 0;
    for &(unit_regs, gcmd) in plan {
        unit_regs.write32(regs::REG_GCMD, gcmd & !regs::GCMD_TE);
        for _ in 0..SPIN_MAX {
            if unit_regs.read32(regs::REG_GSTS) & regs::GSTS_TES == 0 {
                off += 1;
                break;
            }
            core::hint::spin_loop();
        }
    }
    off
}

/// Runtime kill-switch: clear Translation-Enable on every unit, returning to
/// physical DMA (≡ pre-VT-d). The dispatch's "translation never enabled" form.
pub fn disable() {
    let mut guard = lock_state();
    let Some(state) = guard.as_mut() else {
        return;
    };
    for unit in state.units.iter_mut() {
        unit.gcmd &= !regs::GCMD_TE;
        unit.regs.write32(regs::REG_GCMD, unit.gcmd);
        wait_status(unit, regs::REG_GSTS, regs::GSTS_TES, false);
    }
    crate::serial_println!("[ kernel ] vtd: translation DISABLED (kill-switch)");
}

/// The arena range the fence domain covers, if built.
pub fn fence_bounds() -> Option<(u64, u64)> {
    crate::drivers::dma_arena::bounds()
}

// ── discriminator accessors (Rule 5: gate-consumed, never dead) ──────────────────
pub fn faults_recorded() -> u64 {
    FAULTS_RECORDED.load(Ordering::Relaxed)
}
pub fn last_fault_addr() -> u64 {
    LAST_FAULT_ADDR.load(Ordering::Relaxed)
}
pub fn last_fault_source_id() -> u16 {
    LAST_FAULT_SID.load(Ordering::Relaxed) as u16
}
pub fn reset_fault_counters() {
    FAULTS_RECORDED.store(0, Ordering::Relaxed);
    LAST_FAULT_ADDR.store(0, Ordering::Relaxed);
    LAST_FAULT_SID.store(u64::MAX, Ordering::Relaxed);
}

/// Whether a DMAR table was found (VT-d exposed by the platform).
pub fn available() -> bool {
    crate::acpi::dmar_available()
}

// --- EHCI and its companions on a VT-d boot (design §4.1, relays 760/788 F6) -----

/// A function's bus, device and function numbers.
pub type Bdf = (u8, u8, u8);

use crate::drivers::usb_firmware_logic as fw;

/// The functions withheld, in enumeration order.
static WITHHELD: spin::Mutex<Vec<fw::Withheld>> = spin::Mutex::new(Vec::new());
/// VT-d was attempted on this boot, so EHCI is never driven, on any outcome
/// (design §4.1; set once, never cleared).
static EHCI_WITHHELD: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Config space of one function, for the firmware take.
struct Cfg(pci::Device);

impl fw::ConfigRegs for Cfg {
    fn read16(&mut self, offset: u8) -> u16 {
        pci::config_read16(self.0, offset)
    }
    fn write16(&mut self, offset: u8, value: u16) {
        pci::config_write16(self.0, offset, value)
    }
    fn read32(&mut self, offset: u8) -> u32 {
        pci::config_read32(self.0, offset)
    }
    fn write32(&mut self, offset: u8, value: u32) {
        pci::config_write32(self.0, offset, value)
    }
    fn write8(&mut self, offset: u8, value: u8) {
        pci::config_write8(self.0, offset, value)
    }
    fn wait_until(&mut self, timeout_ms: u64, done: &mut dyn FnMut(&mut Self) -> bool) -> bool {
        // SAFETY: RDTSC has no side effects.
        let start = unsafe { core::arch::x86_64::_rdtsc() };
        let budget = tsc_cycles_for_ms(timeout_ms);
        loop {
            if done(self) {
                return true;
            }
            if unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start) >= budget {
                return done(self);
            }
            core::hint::spin_loop();
        }
    }
}

/// EHCI's EECP, from HCCPARAMS (capability register 0x08, bits 15:8): one
/// read of a read-only capability register, only when BAR0 is a memory BAR
/// the function already decodes. `None` otherwise (nothing is enabled to get
/// it).
fn ehci_eecp(dev: pci::Device) -> Option<u8> {
    if pci::command(dev) & 0x2 == 0 {
        return None;
    }
    let base = pci::map_bar_region(dev, 0, 0, 0x10)?;
    // SAFETY: BAR0 is a decoded memory BAR, mapped uncached for 16 bytes;
    // HCCPARAMS is a read-only capability register with no read side effect.
    let hcc = unsafe { core::ptr::read_volatile((base.as_u64() + 0x08) as *const u32) };
    (hcc != u32::MAX).then_some(((hcc >> 8) & 0xff) as u8)
}

/// Design §4.1 (relays 760/788 F6): on a boot where VT-d is being enabled,
/// every EHCI and UHCI/OHCI function is taken from firmware as far as config
/// space allows (EHCI: OS semaphore by a byte write, a bounded wait for the
/// BIOS semaphore, the SMI enables off; UHCI: LEGSUP's enables off; OHCI:
/// nothing config space can do), then its bus mastering is cleared, as a
/// COMMAND dword with a zero STATUS half (trap R14), and read back, all
/// before VT-d's first write. Nothing in its operational registers is
/// touched. It doesn't depend on the EHCI driver being built. The EHCI driver
/// then doesn't bind on this boot, on any outcome ([`ehci_withheld`]).
pub fn withhold_ehci() {
    #[cfg(feature = "dma-isolation")]
    let attempting = crate::drivers::dma_isolation::state()
        == crate::drivers::dma_isolation_logic::Isolation::Remapping;
    #[cfg(not(feature = "dma-isolation"))]
    let attempting = true;
    if !attempting {
        return;
    }
    EHCI_WITHHELD.store(true, Ordering::Release);
    // Gate seam (the EHCI cells): firmware left bus mastering on.
    #[cfg(any(
        feature = "neo-test-usb-ehci-vtd",
        feature = "neo-test-usb-ehci-vtd-five",
        feature = "neo-test-usb-ehci-vtd-fallback",
        feature = "neo-test-vtd-ehci-no-driver"
    ))]
    for d in pci::enumerate_all() {
        if d.class_code == 0x0c && d.subclass == 0x03 && fw::Kind::from_prog_if(d.prog_if).is_some()
        {
            pci::write_command_dword(d, pci::command(d) | 0x2 | 0x4);
        }
    }
    let before_vtd = outcome().is_none();
    for d in pci::enumerate_all() {
        if d.class_code != 0x0c || d.subclass != 0x03 {
            continue;
        }
        let Some(kind) = fw::Kind::from_prog_if(d.prog_if) else {
            continue;
        };
        let mut cfg = Cfg(d);
        let take = match kind {
            fw::Kind::Ehci => match ehci_eecp(d) {
                Some(eecp) => fw::take_ehci(&mut cfg, eecp),
                None => fw::Take::EhciUnknown,
            },
            fw::Kind::Uhci => fw::take_uhci(&mut cfg),
            fw::Kind::Ohci => fw::Take::Ohci,
        };
        let command = pci::command(d);
        if command & 0x4 != 0 {
            pci::write_command_dword(d, command & !0x4);
        }
        let now = pci::command(d);
        WITHHELD.lock().push(fw::Withheld {
            bdf: d.bdf(),
            kind,
            take,
            off_early: now != 0xffff && now & 0x4 == 0,
            before_vtd,
        });
    }
}

/// Whether the blocked domain is in force for `sid` (relay 843 R4-1), from
/// the live VT-d state: translation on (every unit's GSTS.TES, read now;
/// relay 865), the entry the hardware walks reads back `DID_BLOCKED`, a unit
/// covers it, and no update for it is unconfirmed. Valid at any time, after
/// `disable()` included. Nothing is allocated under the lock.
pub fn blocking(sid: u16) -> fw::Blocking {
    let guard = lock_state();
    let Some(state) = guard.as_ref() else {
        return fw::Blocking::NONE;
    };
    let bus = logic::source_id_bus(sid);
    let root_low = read_slot(state.root_table_phys, (bus as usize) * 2);
    let entry_blocked = root_low & logic::ROOT_PRESENT != 0 && {
        let ctx = root_low & logic::ADDR_4K_MASK;
        let devfn = logic::source_id_devfn(sid) as usize;
        read_slot(ctx, devfn * 2) & logic::CTX_PRESENT != 0
            && ((read_slot(ctx, devfn * 2 + 1) >> 8) & 0xffff) as u16 == DID_BLOCKED
    };
    // Relay 865: translation is read from every unit's GSTS.TES under the
    // lock, as `enabled()` does, not inferred from the state being present
    // (`disable()` clears TE and keeps the state), so this holds at any time.
    let translating = !state.units.is_empty()
        && state
            .units
            .iter()
            .all(|u| u.regs.read32(regs::REG_GSTS) & regs::GSTS_TES != 0);
    fw::Blocking {
        translating,
        entry_blocked,
        covered: !state.uncovered.contains(&sid),
        confirmed: !state.unconfirmed.contains(sid),
    }
}

/// After `iommu::init`: every withheld function reads COMMAND again (the
/// second sample: firmware may have set bus mastering after the first), its
/// blocked domain is checked from the live state ([`blocking`]), and it gets
/// one line; then one line counts them. Nothing is released to a driver on
/// any outcome (relay 843 R4-2: E1's bring-up would grant bus mastering
/// before halting a controller firmware may have left running).
pub fn withheld_after_init() {
    #[cfg(feature = "dma-isolation")]
    let (state_name, remapping) = {
        use crate::drivers::vtd_policy_logic::{Action, Class, action};
        let s = crate::drivers::dma_isolation::state();
        (s.name(), action(s, Class::UsbWithheld) == Action::Blocked)
    };
    #[cfg(not(feature = "dma-isolation"))]
    let (state_name, remapping) = ("-", enabled());
    // Gate seam (relay 788 F6): firmware sets one function's bus mastering
    // again after the first sample, as an SMI handler that ignores the take
    // would; the second sample must report it UNCONTAINED.
    #[cfg(any(
        feature = "neo-test-usb-ehci-vtd",
        feature = "neo-test-usb-ehci-vtd-fallback"
    ))]
    {
        let bdf = if cfg!(feature = "neo-test-usb-ehci-vtd-fallback") {
            (0, 0x1d, 1)
        } else {
            (0, 0x1d, 2)
        };
        if let Some(d) = pci::enumerate_all().into_iter().find(|d| d.bdf() == bdf) {
            pci::write_command_dword(d, pci::command(d) | 0x4);
        }
    }
    let list: Vec<fw::Withheld> = WITHHELD.lock().clone();
    let mut counts = [0usize; 4];
    for w in &list {
        let (b, d, f) = w.bdf;
        let sid = ((b as u16) << 8) | ((d as u16) << 3) | f as u16;
        if remapping && context_domain(sid) != Some(DID_BLOCKED) {
            // A backstop: the first table placed it there; re-point it if
            // that didn't hold (the checked re-point refuses an uncovered
            // requester).
            block_source_id(sid);
        }
        let did = context_domain(sid);
        let blk = blocking(sid);
        let command = pci_command_bdf(w.bdf);
        let bme_now = command == 0xffff || command & 0x4 != 0;
        let v = fw::verdict(*w, bme_now, blk);
        counts[v as usize] += 1;
        crate::serial_println!(
            "[ kernel ] usb: {:02x}:{:02x}.{} {} withheld (VT-d attempted at boot; isolation={}): {} bme_early={} bme_now={} domain={}{}{} -> {}",
            b,
            d,
            f,
            w.kind.name(),
            state_name,
            w.take.line(),
            if w.off_early { "0" } else { "1" },
            if bme_now { "1" } else { "0" },
            domain_name(did),
            if blk.translating && !blk.covered {
                " (no unit covers it)"
            } else {
                ""
            },
            if blk.translating && !blk.confirmed {
                " vtd-unconfirmed"
            } else {
                ""
            },
            v.name()
        );
    }
    if !list.is_empty() {
        crate::serial_println!(
            "[ kernel ] usb: withheld {}: contained (blocked domain in force) {}, UNCONTAINED {}, firmware may still own {}, not driven by this kernel {}",
            list.len(),
            counts[fw::Verdict::Contained as usize],
            counts[fw::Verdict::Uncontained as usize],
            counts[fw::Verdict::FirmwareKept as usize],
            counts[fw::Verdict::NotDriven as usize],
        );
        // Relay 788 (c): nothing contains these; say so plainly, on any
        // state.
        let off_domain =
            counts[fw::Verdict::NotDriven as usize] + counts[fw::Verdict::FirmwareKept as usize];
        if off_domain != 0 {
            crate::serial_println!(
                "[ kernel ] NOTICE: {} USB controller(s) are not driven by this kernel and not contained: firmware may still own them",
                off_domain
            );
        }
    }
}

/// COMMAND of the enumerated function at `bdf` (0xffff if it's gone).
fn pci_command_bdf(bdf: Bdf) -> u16 {
    pci::config_read16_bdf(bdf.0, bdf.1, bdf.2, 0x04)
}

/// Whether this boot withheld EHCI (VT-d was attempted): the EHCI driver
/// never binds, on any outcome.
pub fn ehci_withheld() -> bool {
    EHCI_WITHHELD.load(Ordering::Acquire)
}

/// Whether `bdf` is a withheld EHCI/UHCI/OHCI function (the census).
pub fn withheld(bdf: Bdf) -> bool {
    WITHHELD.lock().iter().any(|w| w.bdf == bdf)
}

/// Whether the withheld function at `bdf` is one firmware may still own (the
/// take didn't complete): the census never counts it as contained.
pub fn withheld_firmware_kept(bdf: Bdf) -> bool {
    WITHHELD
        .lock()
        .iter()
        .any(|w| w.bdf == bdf && !w.take.taken())
}

/// Gate read-back: every withheld function.
#[cfg(feature = "neo-test")]
pub fn withheld_list() -> Vec<fw::Withheld> {
    WITHHELD.lock().clone()
}
