// SPDX-License-Identifier: MPL-2.0
//! OT-128 M1c: the streamed model load (`model-stream-load`;
//! docs/NOTE-2026-12-06-ot128-m1-large-models.md, revision 4).
//!
//! Each tensor is read from the file straight into its own exact buddy block:
//! no staging copy of the model in the heap, so a model larger than the heap
//! loads. The order:
//! 1. the file's length and generation, once ([`OpenFile::len_snapshot`]);
//! 2. the header, then the bytes before the weight blob (the tables, bounded by
//!    [`TABLE_CAP`]), validated against that length
//!    (`model_logic::validate_neom_tables`);
//! 3. every tensor's exact block, planned and sorted largest first, then
//!    claimed in one allocator transaction (`mm::frame::claim_model_blocks`);
//! 4. the weights, read into the claimed blocks with interrupts enabled on the
//!    loader's own thread, each read bounded by its block;
//! 5. the commit point: the generation is unchanged and a one-byte read at the
//!    length returns EOF;
//! 6. the model, built over the blocks.
//!
//! A failure after the claim frees every claimed block (their exact prefixes,
//! the tails having gone back at the claim), outside any global lock. A source
//! with no stable length, or a layout whose tables don't all precede the
//! weights, is [`Streamed::NotStreamable`]: the caller loads it through the
//! whole-file path, with that path's fixed ceiling.

use alloc::vec::Vec;

use crate::ai::model::{Model, model_errno};
use crate::ai::model_logic::{self, NEOM_HEADER_SIZE_V4};
use crate::ai::model_region_logic::{BlockFloor, ExactBlock, LoadRefusal, exact_block, frames_for};
use crate::ai::tensor::HostTensorStorage;
use crate::errno::{EINVAL, EIO, ENOMEM};
use crate::fs::{FileProvenance, OpenFile, VfsError};
use crate::mm::frame::{self, MAX_ORDER};
use crate::sched::process::ProcessId;

/// The most bytes the header and tables may take (they are read into the
/// heap; the weights never are).
pub const TABLE_CAP: u64 = 64 * 1024 * 1024;

/// The blocks a model load must leave free (an admission invariant, NOTE r4):
/// one eviction round's host copies, sized from the largest capacity a
/// registered accelerator reports (docs/NOTE-2026-12-06-ot128-m1-floor.md).
/// Computed at each load, outside every lock. `None` when no block of
/// `MAX_ORDER` could cover such a round: the load is refused (`ENOMEM`).
pub fn model_load_floor() -> Option<BlockFloor> {
    crate::ai::model_region_logic::eviction_floor(
        crate::drivers::accel::largest_capacity_bytes(),
        MAX_ORDER as u32,
    )
}

/// The outcome of a streamed load.
pub enum Streamed {
    Loaded(alloc::boxed::Box<Model>),
    /// The source can't be streamed (no stable length, or tables after the
    /// weights); nothing was claimed. Load it whole.
    NotStreamable,
    /// Refused, with everything it claimed freed.
    Refused(i64),
}

fn vfs_errno(e: VfsError) -> i64 {
    crate::arch::x86_64::syscall::vfs_errno(e)
}

/// Read exactly `out.len()` bytes at `offset`. An early EOF is `EIO`.
fn read_exact(file: &OpenFile, mut offset: u64, out: &mut [u8]) -> Result<(), i64> {
    let mut done = 0usize;
    while done < out.len() {
        #[cfg(feature = "neo-test-model-stream-load")]
        if let Err(e) = debug::before_read(offset) {
            debug::note_failed_read(done, out.len());
            return Err(e);
        }
        let off = usize::try_from(offset).map_err(|_| EINVAL)?;
        let n = file
            .read_at_offset(off, &mut out[done..])
            .map_err(vfs_errno)?;
        if n == 0 {
            return Err(EIO);
        }
        // `read_at_offset` can't return more than the slice it was given; a
        // count beyond it would be a filesystem bug, refused rather than
        // trusted.
        if n > out.len() - done {
            return Err(EIO);
        }
        done += n;
        offset = offset.checked_add(n as u64).ok_or(EINVAL)?;
    }
    Ok(())
}

/// Load the model in `file` by streaming each tensor into its own block.
pub fn load(file: &OpenFile, provenance: FileProvenance, owner: Option<ProcessId>) -> Streamed {
    let (len, generation) = match file.len_snapshot() {
        Ok(snapshot) => snapshot,
        Err(VfsError::Unsupported) => return Streamed::NotStreamable,
        Err(e) => return Streamed::Refused(vfs_errno(e)),
    };
    let cap = crate::ai::model::effective_neom_cap();

    // The header, then the tables before the weight blob.
    let header_len = core::cmp::min(len, NEOM_HEADER_SIZE_V4 as u64) as usize;
    let mut header = [0u8; NEOM_HEADER_SIZE_V4];
    if let Err(e) = read_exact(file, 0, &mut header[..header_len]) {
        return Streamed::Refused(e);
    }
    let blob_off = match model_logic::neom_weight_blob_off(&header[..header_len], len, cap) {
        Ok(off) => off,
        Err(_) => return Streamed::NotStreamable,
    };
    if blob_off > TABLE_CAP {
        return Streamed::NotStreamable;
    }
    let mut tables: Vec<u8> = Vec::new();
    if tables.try_reserve_exact(blob_off as usize).is_err() {
        return Streamed::Refused(ENOMEM);
    }
    tables.resize(blob_off as usize, 0);
    if let Err(e) = read_exact(file, 0, &mut tables) {
        return Streamed::Refused(e);
    }
    let validated = match model_logic::validate_neom_tables(&tables, len, cap) {
        Ok(v) => v,
        Err(_) => return Streamed::NotStreamable,
    };

    // The floor (floor NOTE), right after the tables validate and before
    // anything is prepared for this load (relay 652 F2): a load no floor can
    // guarantee is refused before the KV reserve or the plans are built.
    // Computed outside every lock.
    #[cfg(feature = "neo-test-model-stream-load")]
    let floor = debug::floor();
    #[cfg(not(feature = "neo-test-model-stream-load"))]
    let floor = model_load_floor();
    let Some(floor) = floor else {
        return Streamed::Refused(ENOMEM);
    };

    // The decode reserve (NOTE working-set r2; with the OT-16 walker, the GDN
    // state too), fallibly, before any block is claimed: a heap that can't
    // fund it refuses the load here.
    #[cfg(all(feature = "model-stream-load", feature = "real-lm"))]
    let kv_reserve = match crate::ai::model::prepare_reserve_from_tables(&tables, &validated) {
        Ok(set) => set,
        Err(e) => return Streamed::Refused(model_errno(e)),
    };
    #[cfg(not(all(feature = "model-stream-load", feature = "real-lm")))]
    let kv_reserve = ();

    // The plan, prepared before the lock with fallible allocation: each
    // tensor's exact block, in claim order (largest first).
    let count = validated.tensors.len();
    let mut order: Vec<u32> = Vec::new();
    let mut plans: Vec<ExactBlock> = Vec::new();
    let mut addrs: Vec<u64> = Vec::new();
    let mut storages: Vec<Option<HostTensorStorage>> = Vec::new();
    if order.try_reserve_exact(count).is_err()
        || plans.try_reserve_exact(count).is_err()
        || addrs.try_reserve_exact(count).is_err()
        || storages.try_reserve_exact(count).is_err()
    {
        return Streamed::Refused(ENOMEM);
    }
    let mut tensor_plans: Vec<ExactBlock> = Vec::new();
    if tensor_plans.try_reserve_exact(count).is_err() {
        return Streamed::Refused(ENOMEM);
    }
    for meta in &validated.tensors {
        let Some(plan) = exact_block(frames_for(meta.weight_len), MAX_ORDER as u32) else {
            return Streamed::Refused(EINVAL);
        };
        tensor_plans.push(plan);
    }
    for i in 0..count as u32 {
        order.push(i);
    }
    order.sort_unstable_by(|&a, &b| {
        tensor_plans[b as usize]
            .order
            .cmp(&tensor_plans[a as usize].order)
            .then(a.cmp(&b))
    });
    for &i in &order {
        plans.push(tensor_plans[i as usize]);
        addrs.push(0);
    }

    // Observation and claim are one hold; the test pause sits just before it.
    #[cfg(not(feature = "neo-test-model-stream-load-split-control"))]
    let claimed = {
        #[cfg(feature = "neo-test-model-stream-load")]
        debug::before_claim();
        frame::claim_model_blocks(&plans, floor, &mut addrs)
    };
    // The control build (the race the transaction closes): observe the
    // budget in one hold, pause, claim in another without the floor.
    #[cfg(feature = "neo-test-model-stream-load-split-control")]
    let claimed = {
        let need: u64 = plans
            .iter()
            .filter(|p| p.order >= floor.order)
            .map(|p| 1u64 << (p.order - floor.order))
            .sum();
        let ok = crate::mm::with_frame_alloc(|fa| {
            fa.supply(floor.order as usize) >= floor.count.saturating_add(need)
        });
        debug::before_claim();
        if ok {
            frame::claim_model_blocks(&plans, BlockFloor { order: 0, count: 0 }, &mut addrs)
        } else {
            Err(LoadRefusal::BelowFloor)
        }
    };
    if let Err(refusal) = claimed {
        #[cfg(feature = "neo-test-model-stream-load")]
        debug::note_refusal(refusal);
        return Streamed::Refused(match refusal {
            LoadRefusal::TensorTooLarge { .. } | LoadRefusal::PlanMismatch => EINVAL,
            // `claim_model_blocks` stops the kernel on this; never returned.
            LoadRefusal::AllocatorFault { .. } => EIO,
            LoadRefusal::BelowFloor | LoadRefusal::Fragmented { .. } => ENOMEM,
        });
    }

    // The reads: outside every lock, interrupts on, each bounded by its block.
    let mut result = Ok(());
    for (k, &i) in order.iter().enumerate() {
        let meta = &validated.tensors[i as usize];
        let base = crate::mm::phys_to_virt(x86_64::PhysAddr::new(addrs[k])).as_mut_ptr::<u8>();
        // SAFETY: the claim gave this load `plans[k].frames` frames at
        // `addrs[k]` (HHDM-mapped), and `weight_len` fits them (the plan was
        // made from it); nothing else can reach them until they're published.
        let dst = unsafe { core::slice::from_raw_parts_mut(base, meta.weight_len as usize) };
        // The control reads tensor 0 one page late (the file's first tensor,
        // so the read stays inside the file and only the bytes are wrong).
        #[cfg(feature = "neo-test-model-stream-load-offset-control")]
        let file_off = meta.weight_off + if i == 0 { 4096 } else { 0 };
        #[cfg(not(feature = "neo-test-model-stream-load-offset-control"))]
        let file_off = meta.weight_off;
        if let Err(e) = read_exact(file, file_off, dst) {
            result = Err(e);
            break;
        }
    }
    // The commit point: the same version, and nothing past the length.
    if result.is_ok() {
        result = commit_check(file, len, generation);
    }
    if let Err(e) = result {
        frame::release_model_blocks(&plans, &addrs);
        return Streamed::Refused(e);
    }

    // Hand each block to its tensor's storage, in tensor order.
    for _ in 0..count {
        storages.push(None);
    }
    for (k, &i) in order.iter().enumerate() {
        let frame = x86_64::structures::paging::PhysFrame::containing_address(
            x86_64::PhysAddr::new(addrs[k]),
        );
        let len = validated.tensors[i as usize].weight_len as usize;
        match HostTensorStorage::from_exact(frame, plans[k], len) {
            Ok(storage) => storages[i as usize] = Some(storage),
            Err(_) => {
                // Unreachable (the plan was made from this length); free the
                // blocks no storage owns yet, and the owned ones drop.
                frame::release_model_blocks(&plans[k..], &addrs[k..]);
                return Streamed::Refused(EINVAL);
            }
        }
    }
    let storages: Vec<HostTensorStorage> = storages.into_iter().flatten().collect();
    match Model::from_neom_streamed(&tables, validated, storages, provenance, owner, kv_reserve) {
        Ok(model) => Streamed::Loaded(alloc::boxed::Box::new(model)),
        Err(e) => Streamed::Refused(model_errno(e)),
    }
}

fn commit_check(file: &OpenFile, len: u64, generation: Option<u32>) -> Result<(), i64> {
    #[cfg(feature = "neo-test-model-stream-load")]
    debug::before_commit();
    match file.current_generation() {
        Ok(g) if g == generation => {}
        Ok(_) => return Err(EIO),
        Err(e) => return Err(vfs_errno(e)),
    }
    let mut probe = [0u8; 1];
    let off = usize::try_from(len).map_err(|_| EINVAL)?;
    match file.read_at_offset(off, &mut probe) {
        Ok(0) => Ok(()),
        Ok(_) => Err(EIO),
        Err(e) => Err(vfs_errno(e)),
    }
}

/// `model_stream_load` scenario hooks: a pause before the claim, an injected
/// read failure, and a hook before the commit point.
#[cfg(feature = "neo-test-model-stream-load")]
pub mod debug {
    use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

    use crate::ai::model_region_logic::{BlockFloor, LoadRefusal};
    use crate::errno::EIO;

    /// Fail the read that starts at or past this file offset (`u64::MAX`: off).
    pub static FAIL_READ_AT: AtomicU64 = AtomicU64::new(u64::MAX);
    /// Loads that must reach [`before_claim`] before any passes it (0: off).
    pub static CLAIM_BARRIER: AtomicU32 = AtomicU32::new(0);
    static ARRIVED: AtomicU32 = AtomicU32::new(0);
    /// Refusals at the claim, by kind: `[below floor, fragmented, other]`.
    pub static REFUSALS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
    /// The floor the scenario sets (`None`: [`super::model_load_floor`]).
    pub static FLOOR: spin::Mutex<Option<BlockFloor>> = spin::Mutex::new(None);

    pub(super) fn floor() -> Option<BlockFloor> {
        // Copy the override out first, so the guard is dropped before the
        // fallback reads the driver registry (relay 652 F1).
        let override_floor = *FLOOR.lock();
        match override_floor {
            Some(f) => Some(f),
            None => super::model_load_floor(),
        }
    }

    /// Run once at the commit point (truncation through another handle).
    pub static BEFORE_COMMIT: spin::Mutex<Option<fn()>> = spin::Mutex::new(None);

    /// Reads the loader has issued (each `read_at_offset` call).
    pub static READS: AtomicU64 = AtomicU64::new(0);
    /// The injected failure's read: bytes of the destination already filled,
    /// and its length (relay 622 F2: the failure lands inside a tensor).
    pub static FAILED_DONE: AtomicU64 = AtomicU64::new(0);
    pub static FAILED_LEN: AtomicU64 = AtomicU64::new(0);

    pub(super) fn note_failed_read(done: usize, len: usize) {
        FAILED_DONE.store(done as u64, Ordering::Release);
        FAILED_LEN.store(len as u64, Ordering::Release);
    }

    pub(super) fn before_read(offset: u64) -> Result<(), i64> {
        READS.fetch_add(1, Ordering::AcqRel);
        if offset >= FAIL_READ_AT.load(Ordering::Acquire) {
            FAIL_READ_AT.store(u64::MAX, Ordering::Release);
            return Err(EIO);
        }
        Ok(())
    }

    /// The pause point: every participant arrives before any claims. Interrupts
    /// are on and no lock is held here.
    pub(super) fn before_claim() {
        arrive_and_wait();
    }

    /// Arrive at the barrier and wait for the rest (a no-op when it's off).
    pub fn arrive_and_wait() {
        let n = CLAIM_BARRIER.load(Ordering::Acquire);
        if n == 0 {
            return;
        }
        ARRIVED.fetch_add(1, Ordering::AcqRel);
        while ARRIVED.load(Ordering::Acquire) < n {
            crate::sched::yield_now();
        }
    }

    pub fn reset_barrier(n: u32) {
        ARRIVED.store(0, Ordering::Release);
        CLAIM_BARRIER.store(n, Ordering::Release);
    }

    pub(super) fn note_refusal(r: LoadRefusal) {
        let i = match r {
            LoadRefusal::BelowFloor => 0,
            LoadRefusal::Fragmented { .. } => 1,
            _ => 2,
        };
        REFUSALS[i].fetch_add(1, Ordering::AcqRel);
    }

    pub(super) fn before_commit() {
        let hook = BEFORE_COMMIT.lock().take();
        if let Some(hook) = hook {
            hook();
        }
    }
}
