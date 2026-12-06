// SPDX-License-Identifier: MPL-2.0
//! OT-128 M1: the streamed model load's pure rules
//! (docs/NOTE-2026-12-06-ot128-m1-large-models.md, revision 3).
//!
//! Weights already live in per-tensor buddy blocks, so a model larger than the
//! heap needs no staging copy: each tensor is read from the file straight into
//! its own storage. The rules here are kernel-free so the host tests run them,
//! and shaped so the kernel's transaction can run them under the frame
//! allocator's lock without allocating:
//! - [`exact_block`] / [`TailBlocks`] / [`PrefixBlocks`]: a tensor's storage is
//!   one power-of-two block with its unused tail given back, and freed later as
//!   its exact retained prefix, all as aligned buddy blocks;
//! - [`Pool::claim`] / [`Pool::release`]: the admission transaction claims every
//!   tensor's block or reports how many it took so the caller can release them
//!   (outside the lock); it keeps a floor of *blocks* of an order eviction can
//!   use, not a page count;
//! - [`working_bytes`]: the heap a model needs besides its weights.

/// One frame (a 4 KiB page).
pub const FRAME_BYTES: u64 = 4096;

/// Frames that hold `bytes`, rounded up.
pub const fn frames_for(bytes: u64) -> u64 {
    bytes.div_ceil(FRAME_BYTES)
}

/// The smallest order whose block holds `frames` (0 for 0 or 1 frame).
pub const fn order_for_frames(frames: u64) -> u32 {
    if frames <= 1 {
        0
    } else {
        64 - (frames - 1).leading_zeros()
    }
}

/// An exact-size block: one block of `order`, of which the first `frames`
/// frames are kept.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ExactBlock {
    pub order: u32,
    pub frames: u64,
}

impl ExactBlock {
    /// The tail given back at allocation: `(frame offset, order)` pairs, aligned,
    /// disjoint, covering exactly `frames..1 << order`. Allocation-free.
    pub fn tail(&self) -> TailBlocks {
        TailBlocks {
            at: self.frames,
            end: 1u64 << self.order,
            order: self.order,
        }
    }

    /// The retained prefix as freed later: aligned blocks covering exactly
    /// `0..frames`. Freeing the whole `order` block instead would free the tail
    /// a second time. Allocation-free.
    pub fn prefix(&self) -> PrefixBlocks {
        PrefixBlocks {
            at: 0,
            end: self.frames,
        }
    }
}

/// The exact-size block for `frames` frames, or `None` if it needs an order
/// above `max_order` (or `frames` is 0).
pub const fn exact_block(frames: u64, max_order: u32) -> Option<ExactBlock> {
    if frames == 0 {
        return None;
    }
    let order = order_for_frames(frames);
    if order > max_order {
        return None;
    }
    Some(ExactBlock { order, frames })
}

/// The largest aligned block that starts at `at` and ends by `end`.
const fn largest_aligned(at: u64, end: u64, cap: u32) -> u32 {
    let mut o = if at == 0 { cap } else { at.trailing_zeros() };
    if o > cap {
        o = cap;
    }
    while at + (1u64 << o) > end {
        o -= 1;
    }
    o
}

/// Iterator for [`ExactBlock::tail`].
#[derive(Clone, Debug)]
pub struct TailBlocks {
    at: u64,
    end: u64,
    order: u32,
}

impl Iterator for TailBlocks {
    type Item = (u64, u32);
    fn next(&mut self) -> Option<(u64, u32)> {
        if self.at >= self.end {
            return None;
        }
        let o = largest_aligned(self.at, self.end, self.order);
        let item = (self.at, o);
        self.at += 1u64 << o;
        Some(item)
    }
}

/// Iterator for [`ExactBlock::prefix`].
#[derive(Clone, Debug)]
pub struct PrefixBlocks {
    at: u64,
    end: u64,
}

impl Iterator for PrefixBlocks {
    type Item = (u64, u32);
    fn next(&mut self) -> Option<(u64, u32)> {
        if self.at >= self.end {
            return None;
        }
        let o = largest_aligned(self.at, self.end, 63);
        let item = (self.at, o);
        self.at += 1u64 << o;
        Some(item)
    }
}

/// Why a load may not proceed.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum LoadRefusal {
    /// A tensor of zero bytes, or one larger than the largest block.
    TensorTooLarge { index: usize },
    /// After the claim, fewer than the floor's blocks would remain.
    BelowFloor,
    /// No free block of a needed order (and none larger to split).
    Fragmented { index: usize, order: u32 },
    /// The caller's ownership array is shorter than its plans: nothing is
    /// claimed.
    PlanMismatch,
    /// The kernel allocator found a free list at `order` corrupt (a bad
    /// marker, or a count that disagrees with the list) while claiming. The
    /// claim stops with the list untouched and reports it after the lock
    /// (relay 614 F1). The host model never produces it.
    AllocatorFault { order: u32 },
}

/// The blocks that must stay available after a load: `count` blocks of at
/// least order `order` (eviction's migration demand: its bounded number of
/// victims, each at most `1 << order` frames). A page count can't stand in for
/// this: scattered single pages meet any page floor and hold no 1 MiB block.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BlockFloor {
    pub order: u32,
    pub count: u64,
}

/// OT-128 M1 (docs/NOTE-2026-12-06-ot128-m1-floor.md): the floor a model
/// load must leave for one eviction round, from the largest capacity a
/// registered accelerator reports. In page units: device allocations are
/// page-aligned, so a round's victims' page-rounded lengths total at most the
/// capacity in pages, and each host copy is under twice its page-rounded
/// length (a sub-page tensor still takes a whole page, so the bound is not in
/// bytes). One free block of `ceil_log2(capacity pages) + 1` then holds them
/// all, in any order (inside one
/// free power-of-two region, buddy allocation keeps at most one free block per
/// order). No capacity: nothing evicts, so `{0, 0}`. `None` when that order
/// exceeds `max_order`: no load can guarantee the round, and it is refused.
pub const fn eviction_floor(capacity_bytes: Option<u64>, max_order: u32) -> Option<BlockFloor> {
    let bytes = match capacity_bytes {
        Some(b) if b > 0 => b,
        _ => return Some(BlockFloor { order: 0, count: 0 }),
    };
    let order = order_for_frames(frames_for(bytes)) + 1;
    if order > max_order {
        return None;
    }
    Some(BlockFloor { order, count: 1 })
}

/// A model of the buddy free lists: `free[o]` blocks of order `o`. The
/// kernel's transaction does the same steps on the real allocator, under its
/// lock, using per-order counters (O(1) checks, no list walk) and pops (O(1);
/// a split pushes the unused half without searching for a buddy).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pool<const N: usize> {
    pub free: [u64; N],
}

impl<const N: usize> Pool<N> {
    /// Blocks of order `order` the free lists can supply, splitting larger ones.
    pub fn supply(&self, order: u32) -> u64 {
        let mut total = 0u64;
        let mut o = order as usize;
        while o < N {
            total = total.saturating_add(self.free[o] << (o - order as usize));
            o += 1;
        }
        total
    }

    fn take_order(&mut self, order: u32) -> bool {
        let mut o = order as usize;
        while o < N && self.free[o] == 0 {
            o += 1;
        }
        if o >= N {
            return false;
        }
        self.free[o] -= 1;
        while o > order as usize {
            o -= 1;
            self.free[o] += 1; // the split's other half
        }
        true
    }

    /// The admission transaction. `plans` are the tensors' exact blocks,
    /// already sorted largest order first by the caller (before the lock).
    /// Claims each in turn; on success returns `Ok(())` and the caller owns
    /// every block. On a refusal returns how many were claimed before it: the
    /// caller releases those ([`Self::release`]) after the lock, so the hold
    /// stays short. Nothing here allocates. Tails are not pushed here either:
    /// the caller frees them after the lock (they're owned by the load until
    /// then, and counted against it, which only makes the floor check stricter).
    pub fn claim(
        &mut self,
        plans: &[ExactBlock],
        floor: BlockFloor,
    ) -> Result<(), (LoadRefusal, usize)> {
        for (index, plan) in plans.iter().enumerate() {
            if !self.take_order(plan.order) {
                return Err((
                    LoadRefusal::Fragmented {
                        index,
                        order: plan.order,
                    },
                    index,
                ));
            }
            if self.supply(floor.order) < floor.count {
                // This block breached the floor. It stays claimed and is
                // counted in the cleanup (relay 610 F1): a raw push of its
                // order here would leave the larger block it was split from in
                // pieces. The caller's release coalesces it after the lock.
                return Err((LoadRefusal::BelowFloor, index + 1));
            }
        }
        Ok(())
    }

    /// Give back claimed blocks (whole, before their tails were split off),
    /// coalescing as buddy does. In the kernel this is an ordinary free, after
    /// the lock, which coalesces by address. This count model merges two free
    /// blocks of the released block's order and upward, which is exact for a
    /// block just split by [`Self::claim`] (its buddy is the split's other half).
    pub fn release(&mut self, plans: &[ExactBlock]) {
        for plan in plans {
            let mut o = plan.order as usize;
            self.free[o] += 1;
            while o + 1 < N && self.free[o] >= 2 {
                self.free[o] -= 2;
                self.free[o + 1] += 1;
                o += 1;
            }
        }
    }
}

/// The shape facts the working set depends on (from the model's config).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ReserveShape {
    pub layers: u64,
    pub kv_heads: u64,
    pub head_dim: u64,
    pub hidden: u64,
    pub ffn: u64,
    pub vocab: u64,
    /// The context the KV cache is sized for.
    pub context: u64,
    /// Prompt tokens per prefill chunk (`decode_logic::PREFILL_CHUNK`).
    pub chunk: u64,
}

/// Heap bytes the model needs besides its weights, all f32: the KV cache (K and
/// V, every layer, the whole context), one token's logits, and a prefill
/// chunk's activations. The load allocates these fallibly at admission and
/// holds them, so a later inference can't find the heap taken. `None` if any
/// product overflows.
pub fn working_bytes(shape: ReserveShape) -> Option<u64> {
    let f32_bytes = 4u64;
    let kv = shape
        .layers
        .checked_mul(shape.context)?
        .checked_mul(shape.kv_heads)?
        .checked_mul(shape.head_dim)?
        .checked_mul(2)?
        .checked_mul(f32_bytes)?;
    let logits = shape.vocab.checked_mul(f32_bytes)?;
    let per_row = shape
        .hidden
        .checked_mul(2)?
        .checked_add(shape.ffn.checked_mul(3)?)?;
    let activations = shape.chunk.checked_mul(per_row)?.checked_mul(f32_bytes)?;
    kv.checked_add(logits)?.checked_add(activations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    const MIB: u64 = 1 << 20;
    const NO_FLOOR: BlockFloor = BlockFloor { order: 0, count: 0 };

    fn covers(blocks: impl Iterator<Item = (u64, u32)>, start: u64, end: u64) {
        let mut at = start;
        for (offset, o) in blocks {
            assert_eq!(offset, at, "contiguous");
            assert_eq!(offset % (1u64 << o), 0, "aligned");
            at += 1u64 << o;
        }
        assert_eq!(at, end, "exact cover");
    }

    #[test]
    fn tails_and_prefixes_cover_exactly() {
        for frames in [
            1u64, 2, 3, 5, 7, 8, 9, 65_535, 65_536, 65_537, 141_372, 262_143, 262_144,
        ] {
            let plan = exact_block(frames, 18).unwrap();
            let end = 1u64 << plan.order;
            assert!(end >= frames && (plan.order == 0 || end / 2 < frames));
            covers(plan.tail(), frames, end);
            covers(plan.prefix(), 0, frames);
            assert!(plan.prefix().all(|(_, o)| o <= plan.order));
        }
        assert_eq!(exact_block(0, 18), None);
        assert_eq!(exact_block((1 << 18) + 1, 18), None);
        // Relay 609's example: a 3-page head of an order-2 block frees pages 0..3
        // as (0, order 1) + (2, order 0); page 3 went back as the tail.
        let three = exact_block(3, 18).unwrap();
        assert_eq!(three.prefix().collect::<Vec<_>>(), [(0, 1), (2, 0)]);
        assert_eq!(three.tail().collect::<Vec<_>>(), [(3, 0)]);
    }

    /// Relay 608's reserve input: 256 MiB + 4 KiB costs 65,537 frames.
    #[test]
    fn the_relay_608_reserve_input() {
        let mut pool = Pool::<19> { free: [0; 19] };
        pool.free[17] = 1;
        pool.free[0] = 1;
        let plan = exact_block(frames_for(256 * MIB + 4096), 18).unwrap();
        assert_eq!(plan.frames, 65_537);
        assert_eq!(pool.claim(&[plan], NO_FLOOR), Ok(()));
        // The tail goes back after the lock: 65,535 frames as aligned blocks,
        // which with the untouched page leaves 65,536 free.
        for (_, o) in plan.tail() {
            pool.free[o as usize] += 1;
        }
        let free: u64 = pool.free.iter().enumerate().map(|(o, &n)| n << o).sum();
        assert_eq!(free, 65_536);
    }

    /// Relay 609's floor input: a page floor met by 262,144 scattered single
    /// pages holds no 1 MiB block. A block floor refuses that load.
    /// Relay 610 F1: an order-16 block split for an order-15 claim that
    /// breaches the floor must come back whole. Claim reports the breaching
    /// block in its cleanup count, and release coalesces it: supply(16) is
    /// restored. With the old raw push it stayed two order-15 blocks.
    #[test]
    fn a_floor_breach_returns_the_split_block_whole() {
        let mut pool = Pool::<17> { free: [0; 17] };
        pool.free[16] = 1;
        let original = pool.clone();
        let plans = [exact_block(1 << 15, 16).unwrap()];
        let floor = BlockFloor {
            order: 16,
            count: 1,
        };
        match pool.claim(&plans, floor) {
            Err((LoadRefusal::BelowFloor, claimed)) => {
                assert_eq!(claimed, 1, "the breaching block is in the cleanup");
                pool.release(&plans[..claimed]);
            }
            other => panic!("expected a floor refusal: {other:?}"),
        }
        assert_eq!(pool, original);
        assert_eq!(pool.supply(16), 1);
    }

    #[test]
    fn the_floor_is_in_blocks_not_pages() {
        let mut pool = Pool::<19> { free: [0; 19] };
        pool.free[18] = 1;
        pool.free[0] = 262_144;
        let before = pool.clone();
        let plan = exact_block(262_144, 18).unwrap();
        let floor = BlockFloor { order: 8, count: 1 }; // one 1 MiB migration
        match pool.claim(&[plan], floor) {
            Err((LoadRefusal::BelowFloor, claimed)) => pool.release(&[plan][..claimed]),
            other => panic!("expected a floor refusal: {other:?}"),
        }
        assert_eq!(pool, before, "the refused block went back");
        // With an order-8 block spare, the same load fits.
        pool.free[8] = 1;
        assert_eq!(pool.claim(&[plan], floor), Ok(()));
        assert_eq!(pool.supply(8), 1);
    }

    /// Relay 609's rollback discriminator: the first claim succeeds, the
    /// second fragments, and after the caller releases what was claimed the
    /// pool equals its original state. Without the release it doesn't.
    #[test]
    fn a_partial_claim_is_released_exactly() {
        let original = Pool::<3> { free: [2, 0, 1] };
        let plans = [exact_block(4, 2).unwrap(), exact_block(2, 2).unwrap()];
        let mut pool = original.clone();
        match pool.claim(&plans, NO_FLOOR) {
            Err((LoadRefusal::Fragmented { index: 1, order: 1 }, claimed)) => {
                assert_eq!(claimed, 1);
                assert_ne!(pool, original, "the first block is still claimed");
                pool.release(&plans[..claimed]);
            }
            other => panic!("expected a fragmentation after one claim: {other:?}"),
        }
        assert_eq!(pool, original);
    }

    /// The race the kernel transaction closes (relay 609 point 2), on a model:
    /// two loads each observe the free pool, then claim. Observing and claiming
    /// in separate lock holds lets both pass the check and breach the floor;
    /// doing both in one hold admits one and refuses the other. The kernel's
    /// QEMU discriminator puts its barrier in the same place.
    #[test]
    fn observe_then_claim_breaches_the_floor_and_one_hold_does_not() {
        use std::sync::{Arc, Barrier, Mutex};
        let floor = BlockFloor {
            order: 16,
            count: 1,
        };
        let plan = exact_block(65_536, 18).unwrap();
        for split in [true, false] {
            let pool = Arc::new(Mutex::new(Pool::<19> { free: [0; 19] }));
            pool.lock().unwrap().free[16] = 2; // 131,072 frames
            let barrier = Arc::new(Barrier::new(2));
            let handles: Vec<_> = (0..2)
                .map(|_| {
                    let (pool, barrier) = (pool.clone(), barrier.clone());
                    std::thread::spawn(move || {
                        if split {
                            // Broken: observe, let go of the lock, claim later.
                            let ok = {
                                let p = pool.lock().unwrap();
                                p.supply(16) > floor.count
                            };
                            barrier.wait();
                            if ok {
                                let mut p = pool.lock().unwrap();
                                p.free[16] -= 1;
                            }
                            ok
                        } else {
                            barrier.wait();
                            {
                                let mut p = pool.lock().unwrap();
                                match p.claim(&[plan], floor) {
                                    Ok(()) => true,
                                    Err((_, claimed)) => {
                                        // The caller's cleanup (after the
                                        // lock in the kernel; here, the same
                                        // hold for brevity).
                                        p.release(&[plan][..claimed]);
                                        false
                                    }
                                }
                            }
                        }
                    })
                })
                .collect();
            let admitted = handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|&a| a)
                .count();
            let left = pool.lock().unwrap().supply(16);
            if split {
                assert_eq!(admitted, 2, "the broken split admits both");
                assert!(left < floor.count, "and breaches the floor");
            } else {
                assert_eq!(admitted, 1, "one hold admits one");
                assert!(left >= floor.count, "and keeps the floor");
            }
        }
    }

    /// Phase 2 of the concurrency discriminator (relay 610 F2): an ordinary
    /// one-page allocation runs beside the two loads, funded by its own free
    /// page so it never splits a load's block. In both builds it succeeds;
    /// the split build still admits both loads and breaches the floor, and the
    /// one-hold build admits exactly one and keeps it.
    #[test]
    fn an_ordinary_allocation_beside_the_loads() {
        use std::sync::{Arc, Barrier, Mutex};
        let floor = BlockFloor {
            order: 16,
            count: 1,
        };
        let plan = exact_block(65_536, 18).unwrap();
        for split in [true, false] {
            let mut start = Pool::<19> { free: [0; 19] };
            start.free[16] = 2;
            start.free[0] = 1;
            let pool = Arc::new(Mutex::new(start));
            let barrier = Arc::new(Barrier::new(3));
            let loads: Vec<_> = (0..2)
                .map(|_| {
                    let (pool, barrier) = (pool.clone(), barrier.clone());
                    std::thread::spawn(move || {
                        if split {
                            let ok = {
                                let p = pool.lock().unwrap();
                                p.supply(16) > floor.count
                            };
                            barrier.wait();
                            if ok {
                                pool.lock().unwrap().free[16] -= 1;
                            }
                            ok
                        } else {
                            barrier.wait();
                            let mut p = pool.lock().unwrap();
                            match p.claim(&[plan], floor) {
                                Ok(()) => true,
                                Err((_, claimed)) => {
                                    p.release(&[plan][..claimed]);
                                    false
                                }
                            }
                        }
                    })
                })
                .collect();
            let ordinary = {
                let (pool, barrier) = (pool.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    let mut p = pool.lock().unwrap();
                    // An order-0 allocation pops the smallest block that holds
                    // it, as buddy does: the funded page.
                    p.take_order(0)
                })
            };
            let admitted = loads
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(|&a| a)
                .count();
            assert!(ordinary.join().unwrap(), "the ordinary allocation succeeds");
            let p = pool.lock().unwrap();
            assert_eq!(p.free[0], 0, "from its own page");
            if split {
                assert_eq!(admitted, 2, "the broken split admits both");
                assert!(p.supply(16) < floor.count, "and breaches the floor");
            } else {
                assert_eq!(admitted, 1, "one hold admits one");
                assert!(p.supply(16) >= floor.count, "and keeps the floor");
            }
        }
    }

    /// The model-load floor (docs/NOTE-2026-12-06-ot128-m1-floor.md): accel-sim's
    /// 256 KiB arena (64 pages) needs one order-7 block (512 KiB); one page
    /// needs order 1; no reported capacity needs nothing; a capacity whose
    /// block would exceed MAX_ORDER is refused.
    #[test]
    fn the_eviction_floor_is_one_block_of_twice_the_capacity() {
        assert_eq!(
            eviction_floor(Some(256 * 1024), 18),
            Some(BlockFloor { order: 7, count: 1 })
        );
        assert_eq!(
            eviction_floor(Some(4096), 18),
            Some(BlockFloor { order: 1, count: 1 })
        );
        assert_eq!(
            eviction_floor(Some(1), 18),
            Some(BlockFloor { order: 1, count: 1 })
        );
        assert_eq!(
            eviction_floor(None, 18),
            Some(BlockFloor { order: 0, count: 0 })
        );
        assert_eq!(
            eviction_floor(Some(0), 18),
            Some(BlockFloor { order: 0, count: 0 })
        );
        // 2 GiB of VRAM: 524,288 pages, order 19 + 1 = 20 > 18.
        assert_eq!(eviction_floor(Some(2 << 30), 18), None);
        // 512 MiB: order 17 + 1 = 18, the largest that fits.
        assert_eq!(
            eviction_floor(Some(512 << 20), 18),
            Some(BlockFloor {
                order: 18,
                count: 1
            })
        );
        // The block always holds twice the capacity.
        for cap in [1u64, 4095, 4096, 4097, 256 * 1024, 300 * 1024, 64 << 20] {
            let f = eviction_floor(Some(cap), 40).unwrap();
            assert!((FRAME_BYTES << f.order) >= 2 * cap, "cap={cap}");
        }
    }

    /// Jarvis's exact-free input: 3 frames take an order-2 block; the tail is
    /// frame 3 (order 0) and the retained prefix frees as frames 0-1 (order 1)
    /// and frame 2 (order 0). Freeing order 2 instead would free frame 3 twice.
    #[test]
    fn three_pages_of_order_two() {
        let plan = exact_block(3, 18).unwrap();
        assert_eq!(plan.order, 2);
        assert_eq!(plan.tail().collect::<Vec<_>>(), vec![(3, 0)]);
        assert_eq!(plan.prefix().collect::<Vec<_>>(), vec![(0, 1), (2, 0)]);
    }

    /// Qwen2.5-7B at Q8_0: the two vocabulary matrices are 579,059,712 bytes
    /// each, which need order 18 (1 GiB): MAX_ORDER 16 can't hold them.
    #[test]
    fn a_7b_vocabulary_matrix_needs_order_18() {
        let bytes = 152_064u64 * 3_584 / 32 * 34;
        assert_eq!(bytes, 579_059_712);
        let frames = frames_for(bytes);
        assert_eq!(frames, 141_372);
        assert!(exact_block(frames, 16).is_none());
        let plan = exact_block(frames, 18).unwrap();
        assert_eq!(plan.order, 18);
        let tail: u64 = plan.tail().map(|(_, o)| 1u64 << o).sum();
        assert_eq!(frames + tail, 1 << 18);
    }

    /// Qwen2.5-7B's shape at a 4096-token context: the KV cache is
    /// 28 * 4096 * 4 * 128 * 2 * 4 = 469,762,048 bytes (448 MiB).
    #[test]
    fn the_7b_working_set_by_hand() {
        let shape = ReserveShape {
            layers: 28,
            kv_heads: 4,
            head_dim: 128,
            hidden: 3584,
            ffn: 18944,
            vocab: 152_064,
            context: 4096,
            chunk: 64,
        };
        let kv = 469_762_048u64;
        let logits = 152_064 * 4;
        let activations = 64 * (2 * 3584 + 3 * 18944) * 4;
        assert_eq!(working_bytes(shape), Some(kv + logits + activations));
        let absurd = ReserveShape {
            layers: u64::MAX,
            ..shape
        };
        assert_eq!(working_bytes(absurd), None);
    }
}
