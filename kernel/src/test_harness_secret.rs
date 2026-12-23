// SPDX-License-Identifier: MPL-2.0
// OT-131 secret pages: the kernel-side scenario `secret_pages`
// (docs/DESIGN-2026-12-13-secret-pages.md §4). Included by test_harness.rs.
//
// It drives the Pmap API and the real `secret-zero` thread, and reads frames
// through the test quarantine:
//   L1 refusals (size, the 64 cap), L2 execute refused / read-only keeps the
//   bit, L3 replace / single unmap / the bit from a caller, L4 the second
//   guard on a live secret frame, L5 run (a) unmap, L6 run (b) teardown with
//   the ordinary control and the charge, L7 the queued window, L8 the
//   part-way failure, L9 the stalled worker at full capacity (1024).
// After every leg the five classes are read in one locked snapshot.

#[cfg(feature = "neo-test-secret-pages")]
mod secret_pages_scenario {
    use super::{fail, pass, serial_println};
    use crate::mm::mem_account_logic::MemAccount;
    use crate::mm::pmap::{Pmap, PmapError, UserFrameToken, flags as pf};
    use crate::mm::secret::{self, test as sq, test_hooks};
    use crate::mm::secret_logic::{SecretError, Snapshot};
    use alloc::sync::Arc;
    use alloc::vec::Vec;
    use core::sync::atomic::Ordering;
    use x86_64::VirtAddr;
    use x86_64::structures::paging::PhysFrame;

    const PAGE: u64 = 4096;
    const WAIT_TICKS: u64 = 3000;

    fn ticks() -> u64 {
        crate::arch::x86_64::timer::TICKS.load(Ordering::Relaxed)
    }

    fn wait_until(what: &str, mut pred: impl FnMut() -> bool) {
        let start = ticks();
        while !pred() {
            if ticks().saturating_sub(start) > WAIT_TICKS {
                serial_println!(
                    "[ secret-pages ] timed out waiting for {}: {:?} pushes={} zeroed={}",
                    what,
                    secret::snapshot(),
                    secret::pushes(),
                    secret::zeroed_total()
                );
                fail("reason=wait_timeout");
            }
            crate::sched::yield_now();
        }
    }

    fn check(cond: bool, reason: &str) {
        if !cond {
            serial_println!("[ secret-pages ] FAIL {}", reason);
            fail("reason=check_failed");
        }
    }

    fn snap_is(want: Snapshot, leg: &str) {
        let s = secret::snapshot();
        if s != want {
            serial_println!("[ secret-pages ] {}: snapshot {:?} != {:?}", leg, s, want);
            fail("reason=class_snapshot");
        }
    }

    fn drained() -> bool {
        let s = secret::snapshot();
        s.complete() && s.zeroed == 0
    }

    fn pfn(pmap: &Pmap, va: u64) -> u64 {
        pmap.translate(VirtAddr::new(va))
            .unwrap_or_else(|| fail("reason=translate"))
            .as_u64()
            / PAGE
    }

    fn fill(pfn: u64, word: u64) {
        let p = crate::mm::phys_to_virt(x86_64::PhysAddr::new(pfn * PAGE)).as_mut_ptr::<u64>();
        // SAFETY: a page this scenario mapped and still owns; through the HHDM.
        for i in 0..512 {
            unsafe { core::ptr::write_volatile(p.add(i), word) };
        }
    }

    fn forged(pfn: u64) -> UserFrameToken {
        // SAFETY: deliberately forged, to test the second guard (§4).
        unsafe {
            UserFrameToken::forge_for_test(PhysFrame::containing_address(x86_64::PhysAddr::new(
                pfn * PAGE,
            )))
        }
    }

    fn expect_err(r: Result<impl core::fmt::Debug, PmapError>, want: &str, leg: &str) {
        match r {
            Err(e) if alloc::format!("{e:?}") == want => {}
            other => {
                serial_println!("[ secret-pages ] {}: got {:?}, want {}", leg, other, want);
                fail("reason=refusal");
            }
        }
    }

    pub fn run() -> ! {
        let root = crate::sched::process::root_mem_account();
        snap_is(Snapshot::default(), "boot");

        // L1: the size rule and the per-process cap.
        let p = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        for bad in [0u64, 4095, 17 * PAGE] {
            expect_err(p.map_secret(bad), "Secret(BadSize)", "L1 size");
        }
        for _ in 0..4 {
            p.map_secret(16 * PAGE).unwrap_or_else(|_| fail("reason=L1_map_16"));
        }
        expect_err(p.map_secret(PAGE), "Secret(ProcessCap)", "L1 65th");
        snap_is(Snapshot { mapped: 64, ..Default::default() }, "L1 mapped");
        drop(p);
        wait_until("L1 drain", drained);
        serial_println!("[ secret-pages ] L1 size+cap ok");

        // L2: execute refused for the whole range; read-only keeps the bit.
        let p = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        let s = p.map_secret(2 * PAGE).unwrap_or_else(|_| fail("reason=L2_map"));
        let exec = x86_64::structures::paging::PageTableFlags::PRESENT
            | x86_64::structures::paging::PageTableFlags::USER_ACCESSIBLE;
        expect_err(p.protect_user(VirtAddr::new(s), 2 * PAGE as usize, exec), "SecretExec", "L2 exec");
        for va in [s, s + PAGE] {
            let f = p.leaf_flags_for_test(VirtAddr::new(va)).unwrap_or_else(|| fail("reason=L2_leaf"));
            check(f == pf::USER_DATA_RW | secret::SECRET_LEAF, "L2 a leaf changed after a refused protect");
        }
        p.protect_user(VirtAddr::new(s), PAGE as usize, pf::USER_DATA_RO)
            .unwrap_or_else(|_| fail("reason=L2_ro"));
        let f = p.leaf_flags_for_test(VirtAddr::new(s)).unwrap_or_else(|| fail("reason=L2_leaf"));
        check(f.contains(secret::SECRET_LEAF), "L2 read-only dropped the secret bit");
        drop(p);
        wait_until("L2 drain", drained);
        serial_println!("[ secret-pages ] L2 exec refused, ro keeps the bit ok");

        // L3 + L4: replace, single unmap, the bit from a caller; the second
        // guard on a live secret frame, same Pmap and another.
        let p = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        let q = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        let s = p.map_secret(PAGE).unwrap_or_else(|_| fail("reason=L3_map"));
        let f = pfn(&p, s);
        let fresh = UserFrameToken::alloc().unwrap_or_else(|| fail("reason=alloc"));
        let fresh_pfn = fresh.frame().start_address().as_u64() / PAGE;
        expect_err(p.map_user(VirtAddr::new(s), fresh, pf::USER_DATA_RW), "SecretLeaf", "L3 replace");
        expect_err(p.unmap_user(VirtAddr::new(s)).map(|t| t.map(|t| t.frame())), "SecretLeaf", "L3 single unmap");
        let fresh = forged(fresh_pfn);
        expect_err(
            q.map_user(VirtAddr::new(0x60_0000), fresh, pf::USER_DATA_RW | secret::SECRET_LEAF),
            "SecretLeaf",
            "L3 caller bit",
        );
        crate::mm::with_frame_alloc(|fa| fa.free(PhysFrame::containing_address(x86_64::PhysAddr::new(fresh_pfn * PAGE))));
        expect_err(p.map_user(VirtAddr::new(0x70_0000), forged(f), pf::USER_DATA_RW), "SecretFrame", "L4 same pmap");
        expect_err(q.map_user(VirtAddr::new(0x70_0000), forged(f), pf::USER_DATA_RW), "SecretFrame", "L4 other pmap");
        drop(p);
        drop(q);
        wait_until("L3 drain", drained);
        serial_println!("[ secret-pages ] L3 replace/unmap/bit refused, L4 live forged install refused ok");

        // L5: run (a), the unmap path. Only the secret PFN is expected; the
        // ordinary page stays mapped.
        let canary = 0x5ec7_e7c0_dead_beefu64;
        let p = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        let s = p.map_secret(PAGE).unwrap_or_else(|_| fail("reason=L5_map"));
        let o = p.allocate_user_region(PAGE as usize, pf::USER_DATA_RW).unwrap_or_else(|_| fail("reason=L5_ord"));
        let (sp, op) = (pfn(&p, s), pfn(&p, o));
        fill(sp, canary);
        fill(op, canary);
        sq::begin_run(5, alloc::vec![sp], canary);
        p.unmap_user_range(VirtAddr::new(s), PAGE as usize).unwrap_or_else(|_| fail("reason=L5_unmap"));
        wait_until("L5 retirement", sq::run_complete);
        check(sq::probe_zero(sp, 5) == Some(true), "L5 secret frame not zero in quarantine");
        check(sq::probe_zero(sp, 4).is_none(), "L5 an older generation matched");
        // The zeroed-but-not-freed window: the bit is still set.
        expect_err(p.map_user(VirtAddr::new(0x70_0000), forged(sp), pf::USER_DATA_RW), "SecretFrame", "L5 zeroed-not-freed");
        snap_is(Snapshot { zeroed: 1, ..Default::default() }, "L5 quarantined");
        sq::release_quarantine();
        snap_is(Snapshot::default(), "L5 released");
        drop(p);
        serial_println!("[ secret-pages ] L5 run (a) unmap: secret frame zero ok");

        // L6: run (b), teardown; the ordinary frame is the negative control,
        // and the secret frame's charge travels with it.
        let acct = MemAccount::child(&root, 4096);
        let p = Pmap::new_charged(acct.clone()).unwrap_or_else(|_| fail("reason=pmap_new"));
        let s = p.map_secret(PAGE).unwrap_or_else(|_| fail("reason=L6_map"));
        let o = p.allocate_user_region(PAGE as usize, pf::USER_DATA_RW).unwrap_or_else(|_| fail("reason=L6_ord"));
        let (sp, op) = (pfn(&p, s), pfn(&p, o));
        fill(sp, canary);
        fill(op, canary);
        sq::begin_run(6, alloc::vec![sp, op], canary);
        drop(p);
        wait_until("L6 retirement", sq::run_complete);
        check(sq::probe_zero(sp, 6) == Some(true), "L6 secret frame not zero");
        check(sq::probe_zero(op, 6) == Some(false), "L6 ordinary control read zero: the probe can't see stale bytes");
        check(sq::probe_registered(op) == Some(2), "L6 ordinary canary not intact");
        check(acct.used() == 1, "L6 the secret frame's charge did not stay with it");
        snap_is(Snapshot { zeroed: 1, ..Default::default() }, "L6 quarantined");
        sq::release_quarantine();
        check(acct.used() == 0 && acct.underflows() == 0, "L6 account not back to zero");
        snap_is(Snapshot::default(), "L6 released");
        serial_println!("[ secret-pages ] L6 run (b) teardown: secret zero, control stale, charge travels ok");

        // L7: the queued window (worker held before its pop).
        secret::HOLD_WORKER.store(true, Ordering::Release);
        let p = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        let s = p.map_secret(PAGE).unwrap_or_else(|_| fail("reason=L7_map"));
        let sp = pfn(&p, s);
        fill(sp, canary);
        sq::begin_run(7, alloc::vec![sp], canary);
        drop(p);
        wait_until("L7 queued", || secret::snapshot().queued == 1);
        expect_err(Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new")).map_user(VirtAddr::new(0x70_0000), forged(sp), pf::USER_DATA_RW), "SecretFrame", "L7 queued");
        check(sq::probe_registered(sp) == Some(2), "L7 queued frame written before its zero");
        secret::HOLD_WORKER.store(false, Ordering::Release);
        secret::kick();
        wait_until("L7 retirement", sq::run_complete);
        check(sq::probe_zero(sp, 7) == Some(true), "L7 frame not zero");
        sq::release_quarantine();
        snap_is(Snapshot::default(), "L7 released");
        serial_println!("[ secret-pages ] L7 queued window refused ok");

        // L8: an allocation failure after 3 of 5 pages.
        serial_println!("[ secret-pages ] L8 start: run_complete={} snapshot={:?}", sq::run_complete(), secret::snapshot());
        let p = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        let before = (secret::pushes(), secret::zeroed_total());
        test_hooks::FAIL_AT.store(3, Ordering::Release);
        expect_err(p.map_secret(5 * PAGE), "OutOfFrames", "L8 part-way");
        serial_println!("[ secret-pages ] L8 map_secret returned: snapshot={:?}", secret::snapshot());
        wait_until("L8 drain", drained);
        check(secret::pushes() - before.0 == 3, "L8 not exactly the 3 published pages queued");
        check(secret::zeroed_total() - before.1 == 3, "L8 not exactly 3 zeroed");
        check(p.secret_count().held() == 0, "L8 the unused reservation was not returned");
        snap_is(Snapshot::default(), "L8 drained");
        drop(p);
        serial_println!("[ secret-pages ] L8 part-way failure: 3 queued and zeroed, reservation back ok");

        // L9: the stalled worker at full capacity.
        let acct = MemAccount::child(&root, 1 << 20);
        secret::HOLD_WORKER.store(true, Ordering::Release);
        let mut pfns = Vec::new();
        let mut held: Vec<Pmap> = Vec::new();
        for _ in 0..16 {
            let p = Pmap::new_charged(acct.clone()).unwrap_or_else(|_| fail("reason=pmap_new"));
            for _ in 0..4 {
                let base = p.map_secret(16 * PAGE).unwrap_or_else(|_| fail("reason=L9_map"));
                for i in 0..16 {
                    pfns.push(pfn(&p, base + i * PAGE));
                }
            }
            held.push(p);
        }
        let spare = Pmap::new().unwrap_or_else(|_| fail("reason=pmap_new"));
        expect_err(spare.map_secret(PAGE), "Secret(NoSlots)", "L9 1025th");
        for &f in &pfns {
            fill(f, canary);
        }
        sq::begin_run(9, pfns.clone(), canary);
        drop(held);
        wait_until("L9 all queued", || secret::snapshot().queued == 1024);
        check(acct.used() == 1024, "L9 the held frames' charges are not all held");
        expect_err(spare.map_secret(PAGE), "Secret(NoSlots)", "L9 while queued");
        secret::HOLD_WORKER.store(false, Ordering::Release);
        secret::kick();
        wait_until("L9 retirement", sq::run_complete);
        for &f in &pfns {
            check(sq::probe_zero(f, 9) == Some(true), "L9 a frame not zero");
        }
        snap_is(Snapshot { zeroed: 1024, ..Default::default() }, "L9 quarantined");
        check(acct.used() == 1024, "L9 charges released before the free");
        sq::release_quarantine();
        snap_is(Snapshot::default(), "L9 released");
        check(acct.used() == 0 && acct.underflows() == 0, "L9 account not back to zero");
        spare.map_secret(PAGE).unwrap_or_else(|_| fail("reason=L9_after"));
        drop(spare);
        wait_until("L9 final drain", drained);
        let _ = SecretError::BadSize;
        let _: Option<Arc<MemAccount>> = None;
        serial_println!("[ secret-pages ] L9 stalled worker at 1024: refused at the cap, all zeroed, slots and charges back ok");

        pass("secret_pages=ok legs=L1-L9 runs=unmap,teardown windows=live,queued,zeroed-not-freed cap=1024");
    }
}
