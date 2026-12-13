// SPDX-License-Identifier: MPL-2.0
//! OT-133: Arthur's `G` and the bound on his model load.
//!
//! Between `G` and `M` Arthur loads his model. The WM serves the lock all
//! the while, so the bound below only decides when a hung Arthur is declared
//! dead. It grows with the model he reports (backlog B-12: larger models on
//! capable machines), from a floor, at a per-MiB allowance for the slowest
//! machine we target (`docs/THINK-2026-12-05-ot133-arthur-contained.md` §2).
//!
//! `G` on the wire: the byte `G` alone (an Arthur that reports no size), or
//! `G` and the model file's size as a little-endian u64 (9 bytes). A bare `G`
//! gets the bound of an [`UNREPORTED_MODEL_BYTES`] model, so a slow, healthy
//! Arthur that couldn't learn his model's size is never declared dead early.

/// The floor: every load gets at least this long (ns).
pub const FLOOR_NS: u64 = 120_000_000_000;
/// The allowance per MiB of model (ns): 4 MiB/s, an assumed figure for the
/// Lenovo 80E3 (A8-6410) reading a USB 2.0 stick. To be replaced by Seat N's
/// measurement (OT-128), doubled for margin.
pub const NS_PER_MIB: u64 = 250_000_000;
/// The largest size the bound counts: a larger report is clamped here.
pub const MODEL_BYTES_MAX: u64 = 64 << 30;

/// The size a bare `G` is bounded as: 4 GiB (larger than any model Arthur
/// ships with today).
pub const UNREPORTED_MODEL_BYTES: u64 = 4 << 30;

const MIB: u64 = 1 << 20;

/// The `G` byte.
pub const READY: u8 = b'G';
/// `G` with a size: the byte and a little-endian u64.
pub const READY_SIZED_LEN: usize = 9;

/// The WM's bound on Arthur's model load, for a model of `size` bytes.
pub const fn load_bound_ns(size: u64) -> u64 {
    let size = if size > MODEL_BYTES_MAX {
        MODEL_BYTES_MAX
    } else {
        size
    };
    let mib = size.div_ceil(MIB);
    FLOOR_NS.saturating_add(mib.saturating_mul(NS_PER_MIB))
}

/// The bound for what a `G` reported ([`decode_ready`]'s answer).
pub const fn ready_bound_ns(reported: Option<u64>) -> u64 {
    load_bound_ns(match reported {
        Some(size) => size,
        None => UNREPORTED_MODEL_BYTES,
    })
}

/// The size of the model a `/boot/models/` path names, when that path is the
/// one a product kernel pins ([`super::boot_model_logic::QWEN25_05B`]): the
/// kernel builds that module only if its digest matches the pin, so its size
/// is the pinned file's. Any other path: `None` (the caller keeps its stat or
/// sends a bare `G`). A test kernel also accepts a small fixture under the same
/// name, so only the product Arthur (`arthur-pinned-size`) asks.
pub fn pinned_model_bytes(path: &str) -> Option<u64> {
    use super::boot_model_logic::{QWEN25_05B, QWEN25_05B_BYTES, module_suffix};
    (module_suffix(path)? == QWEN25_05B.module).then_some(QWEN25_05B_BYTES)
}

/// `G` with the model's size.
pub const fn encode_ready(size: u64) -> [u8; READY_SIZED_LEN] {
    let s = size.to_le_bytes();
    [READY, s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]
}

/// What a `G` reports: `Some(None)` for a bare `G` (no size),
/// `Some(Some(size))` for a sized one, `None` for anything that isn't a `G`.
pub fn decode_ready(bytes: &[u8]) -> Option<Option<u64>> {
    match bytes {
        [READY] => Some(None),
        [READY, size @ ..] if size.len() == 8 => {
            let mut le = [0u8; 8];
            le.copy_from_slice(size);
            Some(Some(u64::from_le_bytes(le)))
        }
        _ => None,
    }
}
