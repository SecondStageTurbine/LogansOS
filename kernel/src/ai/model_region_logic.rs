// SPDX-License-Identifier: MPL-2.0
//! OT-128 M1: the model region's pure rules (docs/NOTE-2026-12-06-ot128-m1-large-models.md).
//!
//! Model weights go in a region mapped on demand from buddy blocks, not in the
//! kernel heap. Two decisions live here, kernel-free so the host tests run them:
//! - [`admit`]: whether a model of `file_len` bytes may load, against the free
//!   frames, the reserve the governance invariants need, and the region window;
//! - [`block_orders`]: the buddy orders that cover the frames, largest first, so
//!   the region is assembled from as few blocks as possible.

/// One frame (a 4 KiB page).
pub const FRAME_BYTES: u64 = 4096;

/// Why a model may not load.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RegionRefusal {
    /// A zero-length file.
    Empty,
    /// The header's `total_size` isn't the file's length.
    LengthMismatch { header: u64, file: u64 },
    /// Larger than the region window: no model may be this large.
    LargerThanWindow { need_bytes: u64, window_bytes: u64 },
    /// It doesn't fit the free memory left after the reserve.
    OverBudget {
        need_frames: u64,
        available_frames: u64,
    },
}

/// A load that fits: how many frames, and the buddy blocks that hold them.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RegionPlan {
    pub frames: u64,
    pub bytes_mapped: u64,
}

/// Frames that hold `bytes`, rounded up.
pub const fn frames_for(bytes: u64) -> u64 {
    bytes.div_ceil(FRAME_BYTES)
}

/// Whether a model of `file_len` bytes, whose header says `header_total`, may
/// load. `free_frames` is the buddy allocator's free count now; `reserve_frames`
/// is what must stay free afterwards (the I-2 reclaim floor, the KV cache for
/// the model's context, the activations); `window_bytes` is the region's
/// virtual window. The length used is the file's own, never the header's.
pub fn admit(
    file_len: u64,
    header_total: u64,
    free_frames: u64,
    reserve_frames: u64,
    window_bytes: u64,
) -> Result<RegionPlan, RegionRefusal> {
    if file_len == 0 {
        return Err(RegionRefusal::Empty);
    }
    if header_total != file_len {
        return Err(RegionRefusal::LengthMismatch {
            header: header_total,
            file: file_len,
        });
    }
    let frames = frames_for(file_len);
    let bytes_mapped = frames.saturating_mul(FRAME_BYTES);
    if bytes_mapped > window_bytes {
        return Err(RegionRefusal::LargerThanWindow {
            need_bytes: bytes_mapped,
            window_bytes,
        });
    }
    let available = free_frames.saturating_sub(reserve_frames);
    if frames > available {
        return Err(RegionRefusal::OverBudget {
            need_frames: frames,
            available_frames: available,
        });
    }
    Ok(RegionPlan {
        frames,
        bytes_mapped,
    })
}

/// The buddy orders (block of `1 << order` frames) that cover exactly `frames`
/// frames, largest first: whole `max_order` blocks, then the binary digits of
/// the remainder. The sum of `1 << order` over the result is `frames`.
pub fn block_orders(frames: u64, max_order: u32) -> BlockOrders {
    BlockOrders {
        remaining: frames,
        max_order,
    }
}

/// Iterator for [`block_orders`].
#[derive(Clone, Debug)]
pub struct BlockOrders {
    remaining: u64,
    max_order: u32,
}

impl Iterator for BlockOrders {
    type Item = u32;

    fn next(&mut self) -> Option<u32> {
        if self.remaining == 0 {
            return None;
        }
        let max_block = 1u64 << self.max_order;
        let order = if self.remaining >= max_block {
            self.max_order
        } else {
            63 - self.remaining.leading_zeros()
        };
        self.remaining -= 1u64 << order;
        Some(order)
    }
}

/// The shape facts the reserve depends on (from the model's config).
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

/// Bytes the model needs besides its weights, all f32: the KV cache (K and V,
/// every layer, the whole context), one token's logits, and a prefill chunk's
/// activations (its rows of hidden plus the FFN's gate, up and SwiGLU).
/// `None` if any product overflows (a shape no real model has).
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

/// The frames a load must leave free: the model's working memory plus the
/// governance floor (`floor_frames`, the I-2 reclaim backstop and whatever the
/// rest of the kernel keeps). `None` on overflow; the caller refuses the load.
pub fn reserve_frames(shape: ReserveShape, floor_frames: u64) -> Option<u64> {
    frames_for(working_bytes(shape)?).checked_add(floor_frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;
    const MAX_ORDER: u32 = 16; // 256 MiB blocks under `real-lm`

    #[test]
    fn admits_a_7b_on_32_gb_and_refuses_it_on_8() {
        let file = 7_620_000_000u64; // a 7B Q8_0 .neom, roughly
        let reserve = frames_for(2 * GIB);
        let plan = admit(file, file, frames_for(30 * GIB), reserve, 64 * GIB).unwrap();
        assert_eq!(plan.frames, frames_for(file));
        assert_eq!(plan.bytes_mapped, plan.frames * FRAME_BYTES);
        assert!(plan.bytes_mapped >= file && plan.bytes_mapped - file < FRAME_BYTES);
        assert_eq!(
            admit(file, file, frames_for(7 * GIB), reserve, 64 * GIB),
            Err(RegionRefusal::OverBudget {
                need_frames: frames_for(file),
                available_frames: frames_for(7 * GIB) - reserve,
            })
        );
    }

    #[test]
    fn the_file_length_rules_not_the_header() {
        assert_eq!(admit(0, 0, 1 << 20, 0, GIB), Err(RegionRefusal::Empty));
        assert_eq!(
            admit(4096, 1 << 40, 1 << 20, 0, GIB),
            Err(RegionRefusal::LengthMismatch {
                header: 1 << 40,
                file: 4096
            })
        );
        assert_eq!(
            admit(1 << 40, 4096, 1 << 20, 0, GIB),
            Err(RegionRefusal::LengthMismatch {
                header: 4096,
                file: 1 << 40
            })
        );
    }

    #[test]
    fn the_window_bounds_every_model() {
        let window = 64 * GIB;
        assert!(admit(window, window, u64::MAX, 0, window).is_ok());
        assert_eq!(
            admit(window + 1, window + 1, u64::MAX, 0, window),
            Err(RegionRefusal::LargerThanWindow {
                need_bytes: window + FRAME_BYTES,
                window_bytes: window
            })
        );
        // Lengths near u64::MAX don't wrap into a small region.
        assert!(matches!(
            admit(u64::MAX, u64::MAX, u64::MAX, 0, window),
            Err(RegionRefusal::LargerThanWindow { .. })
        ));
    }

    #[test]
    fn the_reserve_is_never_lent() {
        // Exactly the free frames minus the reserve fits; one frame more doesn't.
        let free = 1000;
        let reserve = 300;
        let fits = 700 * FRAME_BYTES;
        assert!(admit(fits, fits, free, reserve, GIB).is_ok());
        assert!(matches!(
            admit(fits + 1, fits + 1, free, reserve, GIB),
            Err(RegionRefusal::OverBudget {
                need_frames: 701,
                available_frames: 700
            })
        ));
        // A reserve above the free count leaves nothing, without wrapping.
        assert!(matches!(
            admit(FRAME_BYTES, FRAME_BYTES, 10, 20, GIB),
            Err(RegionRefusal::OverBudget {
                need_frames: 1,
                available_frames: 0
            })
        ));
    }

    /// Qwen2.5-7B's shape (28 layers, 4 KV heads of 128, hidden 3584, FFN
    /// 18944, vocab 152064) at a 4096-token context: the KV cache is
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
        assert_eq!(
            reserve_frames(shape, 1000),
            Some(frames_for(kv + logits + activations) + 1000)
        );
        // With the weights, it still fits 30 GB free with a 2 GiB floor.
        let reserve = reserve_frames(shape, frames_for(2 * GIB)).unwrap();
        assert!(
            admit(
                7_620_000_000,
                7_620_000_000,
                frames_for(30 * GIB),
                reserve,
                64 * GIB
            )
            .is_ok()
        );
    }

    #[test]
    fn an_absurd_shape_overflows_to_none() {
        let shape = ReserveShape {
            layers: u64::MAX,
            kv_heads: 2,
            head_dim: 2,
            hidden: 1,
            ffn: 1,
            vocab: 1,
            context: 2,
            chunk: 1,
        };
        assert_eq!(working_bytes(shape), None);
        assert_eq!(reserve_frames(shape, 0), None);
        let fine = ReserveShape { layers: 1, ..shape };
        assert_eq!(reserve_frames(fine, u64::MAX), None, "floor overflow");
    }

    #[test]
    fn block_orders_cover_exactly_largest_first() {
        let block = 1u64 << MAX_ORDER;
        for frames in [
            0u64,
            1,
            2,
            3,
            block - 1,
            block,
            block + 1,
            3 * block + 12_345,
            frames_for(7_620_000_000),
        ] {
            let orders: std::vec::Vec<u32> = block_orders(frames, MAX_ORDER).collect();
            let sum: u64 = orders.iter().map(|&o| 1u64 << o).sum();
            assert_eq!(sum, frames, "frames {frames}");
            assert!(orders.iter().all(|&o| o <= MAX_ORDER));
            assert!(orders.windows(2).all(|w| w[0] >= w[1]), "largest first");
            // Below the top order each order appears at most once.
            let small: std::vec::Vec<u32> =
                orders.iter().copied().filter(|&o| o < MAX_ORDER).collect();
            let mut dedup = small.clone();
            dedup.dedup();
            assert_eq!(small, dedup);
            // Whole top blocks first: as many as fit.
            let top = orders.iter().filter(|&&o| o == MAX_ORDER).count() as u64;
            assert_eq!(top, frames / block);
        }
    }
}
