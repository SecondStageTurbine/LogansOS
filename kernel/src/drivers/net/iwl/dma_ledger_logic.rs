// SPDX-License-Identifier: MPL-2.0
//! OT-131 item 5: the BE211 DMA allocation ledger. Every buffer the first
//! rungs (firmware boot → ALIVE → PNVM → init → passive scan) hand the
//! device, its size and count, when it is freed, and the total the fenced
//! arena must hold at peak. Pure, `core` only; host KATs in
//! `tools/iwl-logic-tests`.
//!
//! Every buffer comes from `dma_arena` (`DmaBuffer::alloc_in_arena`, page
//! granular) and reaches a descriptor only as a `FencedDmaAddr` from
//! `dma_arena::fence`; every address also passes the device's 2^32 rule
//! (`ring_logic::check_dma`). [`place`] simulates that placement over a
//! concrete arena so the boundary checks are tested, not assumed.
//!
//! Sizes come from the pinned firmware's container (`ucode_logic`) and the
//! transport layouts (`ring_logic`); counts are this driver's choices, each
//! stated with its reason in [`Config`].

#![allow(dead_code)] // host-oracled core; the allocator calls are a later rung

pub const PAGE: u64 = 4096;

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Lifetime {
    /// Freed once ALIVE arrives (the boot image, the IML).
    Boot,
    /// Held while the device is up.
    Runtime,
}

/// One kind of buffer: `count` allocations of `bytes` each.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Item {
    pub name: &'static str,
    pub bytes: u64,
    pub count: u64,
    pub life: Lifetime,
}

impl Item {
    /// Pages this item takes in a page-granular arena.
    pub fn pages(&self) -> Option<u64> {
        let per = self.bytes.checked_add(PAGE - 1)? / PAGE;
        per.checked_mul(self.count)
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum LedgerError {
    Overflow,
    /// An item with zero size or count.
    Empty {
        name: &'static str,
    },
    /// The arena is too small for the peak.
    TooSmall {
        need_pages: u64,
        have_pages: u64,
    },
    /// A placed buffer violates the 2^32 rule.
    Crosses4G {
        name: &'static str,
        addr: u64,
        len: u64,
    },
}

/// Totals: what the arena must hold at boot (everything) and after ALIVE.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Totals {
    pub peak_pages: u64,
    pub runtime_pages: u64,
    pub boot_only_pages: u64,
    pub buffers: u64,
}

pub fn totals(items: &[Item]) -> Result<Totals, LedgerError> {
    let mut t = Totals::default();
    for it in items {
        if it.bytes == 0 || it.count == 0 {
            return Err(LedgerError::Empty { name: it.name });
        }
        let p = it.pages().ok_or(LedgerError::Overflow)?;
        t.peak_pages = t.peak_pages.checked_add(p).ok_or(LedgerError::Overflow)?;
        match it.life {
            Lifetime::Boot => t.boot_only_pages += p,
            Lifetime::Runtime => t.runtime_pages += p,
        }
        t.buffers = t
            .buffers
            .checked_add(it.count)
            .ok_or(LedgerError::Overflow)?;
    }
    Ok(t)
}

/// The buddy order `dma_arena::init` needs for `pages` (it takes one
/// naturally aligned power-of-two block).
pub fn arena_order(pages: u64) -> Option<u32> {
    if pages == 0 {
        return None;
    }
    let p = pages.checked_next_power_of_two()?;
    Some(p.trailing_zeros())
}

/// What the firmware container contributes. Each section is a separate
/// allocation of at most 32 KiB; `*_pages` are the per-section page counts
/// summed (from `ucode_logic::for_each_section`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct FwFootprint {
    pub lmac_sections: u64,
    pub lmac_pages: u64,
    pub umac_sections: u64,
    pub umac_pages: u64,
    pub paging_sections: u64,
    pub paging_pages: u64,
    pub iml_bytes: u64,
    /// The largest PNVM SKU block's chunk bytes (loaded contiguously).
    pub pnvm_bytes: u64,
}

/// The driver's choices.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Config {
    /// RX descriptors per RX queue (the ring size). The reference driver
    /// uses 8192 for this part (WH's 4096 doubled for AX210 and later).
    pub num_rbds: u64,
    /// RX queues. Each has its own free/used rings and status word. This
    /// driver's first rungs use one (the default queue); the reference
    /// driver uses up to 16 (`IWL_MAX_RX_HW_QUEUES`) for RSS.
    pub rx_queues: u64,
    /// Receive buffer size (4 KiB is the reference default).
    pub rb_bytes: u64,
    /// Command-queue slots (`max(32, min_txq_size=128)` = 128).
    pub cmdq_slots: u64,
    /// Per-slot command buffer: holds the largest first-rung command
    /// (the 1948-byte scan request + 8-byte header).
    pub cmd_buf_bytes: u64,
}

/// The reference driver's RX buffer accounting (L `iwl-fh.h` `RX_POOL_SIZE`,
/// `pcie/rx.c` pool set-up): the default queue is filled with `N - 1`
/// buffers, and its background allocator holds `RX_CLAIM_REQ_ALLOC -
/// RX_POST_REQ_ALLOC` = 8 - 2 = 6 more per RX queue. The ledger counts the
/// same, so its peak is not an underestimate of what the firmware was
/// tested with.
pub const ALLOCATOR_EXTRA_PER_QUEUE: u64 = 6;

impl Config {
    /// Peak RX buffers: `num_rbds - 1 + rx_queues * 6`.
    pub fn rx_buffers(&self) -> u64 {
        self.num_rbds - 1 + self.rx_queues * ALLOCATOR_EXTRA_PER_QUEUE
    }

    /// Reference parity on one RX queue: 8192 × 4 KiB. **The justified
    /// default**: the ring size is the reference driver's for this part.
    pub const PARITY: Config = Config {
        num_rbds: 8192,
        rx_queues: 1,
        rb_bytes: 4096,
        cmdq_slots: 128,
        cmd_buf_bytes: 2048,
    };
    /// The reference driver's upper bound: 16 RX queues of 8192.
    pub const PARITY_16Q: Config = Config {
        num_rbds: 8192,
        rx_queues: 16,
        rb_bytes: 4096,
        cmdq_slots: 128,
        cmd_buf_bytes: 2048,
    };
    /// **CONDITIONAL, not justified for use** (relay 511 finding 4): 512 ×
    /// 4 KiB on one queue. The ring size is encodable (it is sent as log2),
    /// but no source and no hardware run shows this firmware accepts a
    /// 512-entry completion ring. Do not size an arena from it until one of
    /// those does (trap R5).
    pub const SMALL_RX_CONDITIONAL: Config = Config {
        num_rbds: 512,
        rx_queues: 1,
        rb_bytes: 4096,
        cmdq_slots: 128,
        cmd_buf_bytes: 2048,
    };
}

/// Bytes of the gen3 byte-count table per queue on BZ and later (4096
/// entries of 2 bytes).
pub const BC_TABLE_BYTES: u64 = 4096 * 2;

/// The ledger for the first rungs (boot → passive scan). No data TX queue
/// yet: association adds one (window 128: 32 KiB TFDs + 8 KiB first-TB +
/// 8 KiB byte-count + frame buffers) at a later rung.
pub fn first_rungs(fw: &FwFootprint, cfg: &Config) -> [Item; 14] {
    use Lifetime::*;
    // Sections are listed as (count, average page count) by putting the
    // whole image's pages in one item of `count = pages`, 1 page each: the
    // page total is exact either way.
    [
        Item {
            name: "fw lmac sections",
            bytes: PAGE,
            count: fw.lmac_pages,
            life: Boot,
        },
        Item {
            name: "fw umac sections",
            bytes: PAGE,
            count: fw.umac_pages,
            life: Boot,
        },
        Item {
            name: "fw paging sections",
            bytes: PAGE,
            count: fw.paging_pages,
            life: Runtime,
        },
        Item {
            name: "iml",
            bytes: fw.iml_bytes,
            count: 1,
            life: Boot,
        },
        Item {
            name: "pnvm (one sku, contiguous)",
            bytes: fw.pnvm_bytes,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "context info v2",
            bytes: 104,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "prph scratch",
            bytes: 1724,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "prph info page",
            bytes: PAGE,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "cmdq tfd ring",
            bytes: cfg.cmdq_slots * 256,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "cmdq first-tb slots",
            bytes: cfg.cmdq_slots * 64,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "cmdq byte-count table",
            bytes: BC_TABLE_BYTES,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "cmdq command buffers",
            bytes: cfg.cmdq_slots * cfg.cmd_buf_bytes,
            count: 1,
            life: Runtime,
        },
        Item {
            name: "rx free+used rings, status (per queue)",
            bytes: cfg.num_rbds * 16 + cfg.num_rbds * 4 + 4,
            count: cfg.rx_queues,
            life: Runtime,
        },
        Item {
            name: "rx buffers",
            bytes: cfg.rb_bytes,
            count: cfg.rx_buffers(),
            life: Runtime,
        },
    ]
}

/// One placed buffer.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Placed {
    pub name: &'static str,
    pub addr: u64,
    pub len: u64,
}

/// Place every buffer of `items` bump-style, page aligned, into the arena
/// `[base, base + len)`, and check each against the fence and the 2^32
/// rule. `f` sees each placement. First-fit over an empty arena is a bump,
/// so this is the arithmetic the real allocation performs.
///
/// The end-of-arena rule: a naturally aligned buddy block never straddles
/// a 4 GiB line, but it can END exactly on one. A buffer that ends at the
/// arena's end then has `addr + len` on the boundary, which the device's
/// rule counts as crossing. With `guard_4g_end`, the arena's last page is
/// withheld when the arena ends on a 4 GiB boundary, so that cannot happen;
/// without it, the per-buffer check refuses the placement.
pub fn place(
    base: u64,
    len: u64,
    items: &[Item],
    guard_4g_end: bool,
    mut f: impl FnMut(Placed),
) -> Result<(), LedgerError> {
    let t = totals(items)?;
    let end = base.checked_add(len).ok_or(LedgerError::Overflow)?;
    let usable_end = if guard_4g_end && end & 0xFFFF_FFFF == 0 && len >= PAGE {
        end - PAGE
    } else {
        end
    };
    let have = (usable_end - base) / PAGE;
    if t.peak_pages > have {
        return Err(LedgerError::TooSmall {
            need_pages: t.peak_pages,
            have_pages: have,
        });
    }
    let mut cur = base;
    for it in items {
        let per = it
            .bytes
            .checked_add(PAGE - 1)
            .ok_or(LedgerError::Overflow)?
            / PAGE
            * PAGE;
        for _ in 0..it.count {
            let next = cur.checked_add(per).ok_or(LedgerError::Overflow)?;
            if next > usable_end {
                return Err(LedgerError::TooSmall {
                    need_pages: t.peak_pages,
                    have_pages: have,
                });
            }
            // the device sees exactly `bytes`, starting at `cur`
            let dev_end = cur.checked_add(it.bytes).ok_or(LedgerError::Overflow)?;
            if cur >> 32 != dev_end >> 32 {
                return Err(LedgerError::Crosses4G {
                    name: it.name,
                    addr: cur,
                    len: it.bytes,
                });
            }
            f(Placed {
                name: it.name,
                addr: cur,
                len: it.bytes,
            });
            cur = next;
        }
    }
    Ok(())
}
