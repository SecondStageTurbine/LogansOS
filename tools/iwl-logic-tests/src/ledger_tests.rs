// SPDX-License-Identifier: MPL-2.0
//! DMA ledger KATs. The firmware footprint below is the pinned image's
//! (`iwlwifi-sc-a0-wh-b0-c109.ucode`, SHA-256 fe8e4cd4…): per-section page
//! counts summed per image, the IML length, and the largest PNVM SKU block.
//! `real_image` re-derives these from the file when it is supplied. The
//! expected totals are hand-summed in the comments.

use crate::dma_ledger_logic::*;

pub const PINNED_FW: FwFootprint = FwFootprint {
    lmac_sections: 29,
    lmac_pages: 164,
    umac_sections: 19,
    umac_pages: 125,
    paging_sections: 24,
    paging_pages: 181,
    iml_bytes: 13_944,
    pnvm_bytes: 33_772,
};

#[test]
fn parity_totals() {
    let items = first_rungs(&PINNED_FW, &Config::PARITY);
    let t = totals(&items).unwrap();
    // boot only: lmac 164 + umac 125 + iml 4 (13944 B) = 293
    assert_eq!(t.boot_only_pages, 293);
    // runtime, non-RX: paging 181 + pnvm 9 + ctxt 1 + scratch 1 + prph info 1
    //   + cmdq tfd 8 + first-tb 2 + byte-count 2 + cmd buffers 64 = 269
    // RX, one queue: rings 41 pages (8192*16 + 8192*4 + 4 = 163844 B)
    //   + buffers 8191 + 6 (the reference allocator's extra) = 8197
    assert_eq!(Config::PARITY.rx_buffers(), 8197);
    assert_eq!(t.runtime_pages, 269 + 41 + 8197); // 8507
    assert_eq!(t.peak_pages, 8800); // 34.4 MiB
    // one buddy block: next power of two of 8800 is 16384 pages = 64 MiB
    assert_eq!(arena_order(t.peak_pages), Some(14));
}

#[test]
fn reference_upper_bound_totals() {
    // 16 RX queues: 16 ring sets of 41 pages, buffers 8191 + 16 * 6 = 8287
    let t = totals(&first_rungs(&PINNED_FW, &Config::PARITY_16Q)).unwrap();
    assert_eq!(Config::PARITY_16Q.rx_buffers(), 8287);
    assert_eq!(t.runtime_pages, 269 + 16 * 41 + 8287); // 9212
    assert_eq!(t.peak_pages, 9505);
    assert_eq!(arena_order(t.peak_pages), Some(14)); // still 64 MiB
}

#[test]
fn small_rx_totals_conditional() {
    // CONDITIONAL (trap R5): only if the firmware is shown to accept 512.
    let t = totals(&first_rungs(&PINNED_FW, &Config::SMALL_RX_CONDITIONAL)).unwrap();
    // rings 3 pages (512*20 + 4 = 10244 B), buffers 511 + 6 = 517
    assert_eq!(t.runtime_pages, 269 + 3 + 517); // 789
    assert_eq!(t.peak_pages, 1082); // 4.2 MiB
    assert_eq!(arena_order(t.peak_pages), Some(11)); // 2048 pages = 8 MiB
}

#[test]
fn todays_arena_is_far_too_small() {
    // xhci.rs initialises the one shared arena first, at 128 pages (512 KiB).
    // Even the BE211's boot image alone (293 pages) does not fit.
    let items = first_rungs(&PINNED_FW, &Config::PARITY);
    assert_eq!(
        place(0x1_0000_0000, 128 * PAGE, &items, true, |_| {}),
        Err(LedgerError::TooSmall {
            need_pages: 8800,
            have_pages: 128
        })
    );
}

#[test]
fn placement_checks_every_buffer() {
    let items = first_rungs(&PINNED_FW, &Config::SMALL_RX_CONDITIONAL);
    // an 8 MiB arena at 6 GiB: everything placed, nothing crosses
    let mut n = 0u64;
    let mut last = 0u64;
    place(6 << 30, 2048 * PAGE, &items, true, |p| {
        n += 1;
        assert!(p.addr >= last);
        assert_eq!(p.addr % PAGE, 0);
        last = p.addr + p.len;
    })
    .unwrap();
    // 164 + 125 + 181 one-page section slots, 10 single buffers, 512 rx buffers
    assert_eq!(n, 470 + 10 + 517);
    assert_eq!(totals(&items).unwrap().buffers, n);
}

#[test]
fn arena_ending_on_a_4gib_line() {
    // A buddy block ending exactly at 4 GiB, filled to its last page: the
    // last buffer's end address is the boundary, which the device's rule
    // counts as crossing. Without the guard the placement is refused; with
    // it the last page is withheld (and an exactly-sized arena is short).
    let one = [Item {
        name: "buf",
        bytes: PAGE,
        count: 4,
        life: Lifetime::Runtime,
    }];
    let base = (1u64 << 32) - 4 * PAGE;
    assert_eq!(
        place(base, 4 * PAGE, &one, false, |_| {}),
        Err(LedgerError::Crosses4G {
            name: "buf",
            addr: (1u64 << 32) - PAGE,
            len: PAGE
        })
    );
    assert_eq!(
        place(base, 4 * PAGE, &one, true, |_| {}),
        Err(LedgerError::TooSmall {
            need_pages: 4,
            have_pages: 3
        })
    );
    let base8 = (1u64 << 32) - 8 * PAGE;
    let mut ends = Vec::new();
    place(base8, 8 * PAGE, &one, true, |p| ends.push(p.addr + p.len)).unwrap();
    assert!(ends.iter().all(|&e| e < 1u64 << 32));
    // an arena that does not end on a line needs no guard
    place(base8 - PAGE, 4 * PAGE, &one, false, |_| {}).unwrap();
}

#[test]
fn arithmetic_is_total() {
    let huge = [Item {
        name: "x",
        bytes: u64::MAX,
        count: 1,
        life: Lifetime::Runtime,
    }];
    assert_eq!(totals(&huge), Err(LedgerError::Overflow));
    let one_max = Item {
        name: "y",
        bytes: PAGE,
        count: u64::MAX,
        life: Lifetime::Runtime,
    };
    assert!(totals(&[one_max]).is_ok());
    assert_eq!(totals(&[one_max, one_max]), Err(LedgerError::Overflow));
    let zero = [Item {
        name: "z",
        bytes: 0,
        count: 1,
        life: Lifetime::Boot,
    }];
    assert_eq!(totals(&zero), Err(LedgerError::Empty { name: "z" }));
    assert_eq!(arena_order(0), None);
    assert_eq!(arena_order(1), Some(0));
    assert_eq!(arena_order(u64::MAX), None);
    assert!(place(u64::MAX - PAGE, 2 * PAGE, &zero[..0], true, |_| {}).is_err());
}
