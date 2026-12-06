// SPDX-License-Identifier: MPL-2.0
//! OT-128 M1: the streamed model load's pure rules
//! (docs/NOTE-2026-12-06-ot128-m1-large-models.md, revision 2).
//!
//! Weights already live in per-tensor buddy blocks, so a model larger than the
//! heap needs no staging copy: each tensor is read from the file straight into
//! its own storage. Three rules live here, kernel-free so the host tests run them:
//! - [`exact_block`]: a tensor's storage is the smallest power-of-two block
//!   that holds it, with the unused tail returned as aligned buddy blocks, so a
//!   tensor costs its own frames, not up to twice them;
//! - [`Pool::take_all`]: the load's admission transaction, which claims every
//!   tensor's block or none, keeping a floor free; the kernel runs the same
//!   steps under the frame allocator's lock, which every allocation takes;
//! - [`working_bytes`]: the heap a model needs besides its weights (the KV
//!   cache, logits, a prefill chunk), checked against the heap, which is a
//!   separate, already-committed pool.

extern crate alloc;

use alloc::vec::Vec;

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

/// An exact-size block: take one block of `order`, keep its first `frames`
/// frames, and give back `tail` (frame offset within the block, order), each
/// aligned to its own size, disjoint, covering exactly `frames..1 << order`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExactBlock {
    pub order: u32,
    pub frames: u64,
    pub tail: Vec<(u64, u32)>,
}

/// The exact-size block for `frames` frames, or `None` if it needs an order
/// above `max_order` (or `frames` is 0).
pub fn exact_block(frames: u64, max_order: u32) -> Option<ExactBlock> {
    if frames == 0 {
        return None;
    }
    let order = order_for_frames(frames);
    if order > max_order {
        return None;
    }
    let end = 1u64 << order;
    let mut tail = Vec::new();
    let mut at = frames;
    while at < end {
        // The largest block that starts aligned at `at` and fits before `end`.
        let mut o = at.trailing_zeros().min(order);
        while at + (1u64 << o) > end {
            o -= 1;
        }
        tail.push((at, o));
        at += 1u64 << o;
    }
    Some(ExactBlock {
        order,
        frames,
        tail,
    })
}

/// Why a load may not proceed.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum LoadRefusal {
    /// A tensor of zero bytes, or one larger than the largest block.
    TensorTooLarge { index: usize },
    /// Free frames minus the floor can't hold every tensor.
    OverBudget {
        need_frames: u64,
        spendable_frames: u64,
    },
    /// Enough frames in total, but no free block of a needed order (and none
    /// larger to split): fragmentation.
    Fragmented { index: usize, order: u32 },
}

/// A model of the buddy free lists, the transaction's state: `free[o]` blocks
/// of order `o` are free. The kernel's transaction does the same steps on the
/// real allocator, under its lock, with nothing else (no I/O, no mapping, no
/// other allocation) inside.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pool {
    pub free: Vec<u64>,
}

impl Pool {
    pub fn free_frames(&self) -> u64 {
        self.free.iter().enumerate().map(|(o, &n)| n << o).sum()
    }

    /// Take one block of `order`, splitting a larger one as buddy does.
    fn take_order(&mut self, order: u32) -> bool {
        let mut o = order as usize;
        while o < self.free.len() && self.free[o] == 0 {
            o += 1;
        }
        if o >= self.free.len() {
            return false;
        }
        self.free[o] -= 1;
        while o > order as usize {
            o -= 1;
            self.free[o] += 1; // the split's other half
        }
        true
    }

    /// The load's admission: claim an exact block for every tensor (sizes in
    /// frames), all or nothing, leaving at least `keep_free` frames free. On
    /// any refusal the pool is unchanged. Returns the frames claimed.
    pub fn take_all(
        &mut self,
        tensor_frames: &[u64],
        keep_free: u64,
        max_order: u32,
    ) -> Result<u64, LoadRefusal> {
        let mut plans = Vec::with_capacity(tensor_frames.len());
        let mut need = 0u64;
        for (index, &frames) in tensor_frames.iter().enumerate() {
            let plan =
                exact_block(frames, max_order).ok_or(LoadRefusal::TensorTooLarge { index })?;
            need = need
                .checked_add(plan.frames)
                .ok_or(LoadRefusal::TensorTooLarge { index })?;
            plans.push(plan);
        }
        let spendable = self.free_frames().saturating_sub(keep_free);
        if need > spendable {
            return Err(LoadRefusal::OverBudget {
                need_frames: need,
                spendable_frames: spendable,
            });
        }
        let before = self.clone();
        // Largest first, so big blocks are claimed before small ones split them.
        let mut order_of: Vec<usize> = (0..plans.len()).collect();
        order_of.sort_by(|&a, &b| plans[b].order.cmp(&plans[a].order).then(a.cmp(&b)));
        for index in order_of {
            let plan = &plans[index];
            if !self.take_order(plan.order) {
                *self = before;
                return Err(LoadRefusal::Fragmented {
                    index,
                    order: plan.order,
                });
            }
            for &(_, o) in &plan.tail {
                self.free[o as usize] += 1;
            }
        }
        Ok(need)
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
/// chunk's activations (its rows of hidden plus the FFN's gate, up and
/// SwiGLU). Checked against the heap's free space, not the buddy pool. `None`
/// if any product overflows.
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

    const MIB: u64 = 1 << 20;

    #[test]
    fn exact_blocks_give_back_their_tail() {
        for frames in [
            1u64, 2, 3, 5, 7, 8, 9, 65_535, 65_536, 65_537, 141_313, 262_143,
        ] {
            let plan = exact_block(frames, 18).unwrap();
            let end = 1u64 << plan.order;
            assert!(end >= frames && (plan.order == 0 || end / 2 < frames));
            let mut at = frames;
            for &(offset, o) in &plan.tail {
                assert_eq!(offset, at, "frames {frames}: contiguous tail");
                assert_eq!(offset % (1u64 << o), 0, "frames {frames}: aligned");
                at += 1u64 << o;
            }
            assert_eq!(at, end, "frames {frames}: tail ends at the block end");
        }
        assert_eq!(exact_block(0, 18), None);
        assert_eq!(exact_block((1 << 18) + 1, 18), None);
    }

    /// Jarvis's relay 608 input: 256 MiB + 4 KiB with 131,073 free frames and
    /// a 65,536-frame floor. The exact block costs 65,537 frames, not two
    /// order-16 blocks, so it fits with the floor intact (given an order-17
    /// block to split).
    #[test]
    fn the_relay_608_reserve_input() {
        let mut pool = Pool { free: vec![0; 19] };
        pool.free[17] = 1; // 131,072 frames
        pool.free[0] = 1; // + 1
        let need = frames_for(256 * MIB + 4096);
        assert_eq!(need, 65_537);
        let before = pool.free_frames();
        assert_eq!(pool.take_all(&[need], 65_536, 18), Ok(65_537));
        assert_eq!(pool.free_frames(), before - 65_537);
        assert!(pool.free_frames() >= 65_536, "the floor is intact");
    }

    #[test]
    fn take_all_is_all_or_nothing() {
        // Enough frames in total, but only order-16 blocks: a 300 MiB tensor
        // needs order 17 and can't be built from two order-16 blocks.
        let mut pool = Pool { free: vec![0; 19] };
        pool.free[16] = 4;
        let before = pool.clone();
        assert_eq!(
            pool.take_all(&[10, frames_for(300 * MIB)], 0, 18),
            Err(LoadRefusal::Fragmented {
                index: 1,
                order: 17
            })
        );
        assert_eq!(pool, before, "a refusal leaves the pool unchanged");
        // Over budget once the floor is kept.
        assert!(matches!(
            pool.take_all(&[65_536, 65_536], 2 * 65_536 + 1, 18),
            Err(LoadRefusal::OverBudget { .. })
        ));
        assert_eq!(pool, before);
        // A tensor larger than the largest block.
        assert_eq!(
            pool.take_all(&[1, 1 << 19], 0, 18),
            Err(LoadRefusal::TensorTooLarge { index: 1 })
        );
        assert_eq!(pool, before);
    }

    /// Qwen2.5-7B at Q8_0: the two vocabulary matrices are 152,064 x 3,584
    /// values at 34 bytes per 32, about 579 MB each, which need order 18
    /// (1 GiB) blocks: today's MAX_ORDER 16 (256 MiB) can't hold them at all.
    #[test]
    fn a_7b_vocabulary_matrix_needs_order_18() {
        let bytes = 152_064u64 * 3_584 / 32 * 34;
        assert_eq!(bytes, 579_059_712);
        let frames = frames_for(bytes);
        assert!(exact_block(frames, 16).is_none(), "MAX_ORDER 16 refuses it");
        let plan = exact_block(frames, 18).unwrap();
        assert_eq!(plan.order, 18);
        let tail: u64 = plan.tail.iter().map(|&(_, o)| 1u64 << o).sum();
        assert_eq!(frames + tail, 1 << 18, "the tail goes back, nothing lost");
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
