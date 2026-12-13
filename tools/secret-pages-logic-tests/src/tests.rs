// SPDX-License-Identifier: MPL-2.0
use crate::kernel::*;
use crate::model::{Frame, Model, Order};

#[test]
fn size_rule() {
    assert_eq!(pages_for_request(4096), Ok(1));
    assert_eq!(pages_for_request(16 * 4096), Ok(16));
    for bad in [0, 1, 4095, 4097, 17 * 4096, u64::MAX] {
        assert_eq!(pages_for_request(bad), Err(SecretError::BadSize), "{bad}");
    }
}

#[test]
fn process_cap_is_all_or_nothing() {
    let mut c = ProcessCount::new();
    for _ in 0..4 {
        c.reserve(16).unwrap();
    }
    assert_eq!(c.held(), 64);
    assert_eq!(c.reserve(1), Err(SecretError::ProcessCap));
    assert_eq!(c.held(), 64, "a refused reservation takes nothing");
    c.release(1).unwrap();
    c.reserve(1).unwrap();
    let mut c = ProcessCount::new();
    assert_eq!(c.release(1), Err(SecretError::Bookkeeping));
    c.reserve(60).unwrap();
    assert_eq!(c.reserve(5), Err(SecretError::ProcessCap));
    assert_eq!(c.held(), 60);
}

#[test]
fn system_cap_and_draining() {
    let mut s = Slots::new();
    for _ in 0..64 {
        s.reserve(16).unwrap();
    }
    assert_eq!(s.snapshot().mapped, SECRET_PAGES_MAX);
    assert_eq!(s.reserve(1), Err(SecretError::NoSlots));
    let mut s = Slots::new();
    s.reserve(2).unwrap();
    s.set_draining();
    assert_eq!(s.reserve(1), Err(SecretError::Draining));
    // Retirement still works after draining.
    s.begin_retire(1).unwrap();
    s.push().unwrap();
    assert!(s.pop());
    s.zeroed_one().unwrap();
    s.release_slot().unwrap();
    assert_eq!(
        s.snapshot(),
        Snapshot {
            mapped: 1,
            ..Default::default()
        }
    );
}

#[test]
fn every_bad_move_is_refused_and_changes_nothing() {
    let mut s = Slots::new();
    assert_eq!(s.begin_retire(1), Err(SecretError::Bookkeeping));
    assert_eq!(s.push(), Err(SecretError::Bookkeeping));
    assert!(!s.pop());
    assert_eq!(s.zeroed_one(), Err(SecretError::Bookkeeping));
    assert_eq!(s.release_slot(), Err(SecretError::Bookkeeping));
    assert_eq!(s.unreserve(1), Err(SecretError::Bookkeeping));
    s.reserve(1).unwrap();
    s.begin_retire(1).unwrap();
    assert_eq!(
        s.unreserve(1),
        Err(SecretError::Bookkeeping),
        "a retiring slot is not unpublished"
    );
    assert_eq!(
        s.snapshot(),
        Snapshot {
            retiring: 1,
            ..Default::default()
        }
    );
}

#[test]
fn partial_failure_returns_the_unused_reservation() {
    // 5 reserved, 3 published, then an allocation fails: 2 unreserved, the 3
    // published go through the release path.
    let mut s = Slots::new();
    s.reserve(5).unwrap();
    s.unreserve(2).unwrap();
    s.begin_retire(3).unwrap();
    for _ in 0..3 {
        s.push().unwrap();
    }
    assert_eq!(
        s.snapshot(),
        Snapshot {
            queued: 3,
            ..Default::default()
        }
    );
}

/// Drive one frame through the whole design order, checking the cutoff at
/// every boundary.
fn full_order(order: Order) -> Result<Vec<Snapshot>, String> {
    let mut m = Model::new(order);
    let ids = m.map(1).unwrap();
    let mut seen = vec![m.check_cutoff()?];
    m.begin_unmap(&ids);
    seen.push(m.check_cutoff()?);
    m.shootdown(&ids);
    seen.push(m.check_cutoff()?);
    m.push(ids[0]);
    seen.push(m.check_cutoff()?);
    m.pop();
    seen.push(m.check_cutoff()?);
    m.zero();
    seen.push(m.check_cutoff()?);
    m.tail_step1();
    seen.push(m.check_cutoff()?);
    m.tail_step2();
    seen.push(m.check_cutoff()?);
    m.tail_step3();
    seen.push(m.check_cutoff()?);
    Ok(seen)
}

#[test]
fn design_order_passes_a_cutoff_at_every_boundary() {
    let seen = full_order(Order::DecrementBeforeFree).unwrap();
    let complete: Vec<bool> = seen.iter().map(Snapshot::complete).collect();
    // mapped, retiring (cleared), retiring (shot down), queued, worker,
    // zeroed, no slot, allocator, uncharged.
    assert_eq!(
        complete,
        [true, false, false, false, false, true, true, true, true]
    );
}

#[test]
fn the_decrement_after_free_control_fails() {
    let err = full_order(Order::DecrementAfterFree).unwrap_err();
    assert!(err.contains("allocator-owned"), "{err}");
}

/// Relay 995's schedule: F alone; after the slot return and before the
/// allocator's free, the line is all zero and complete, and F is zeroed,
/// still allocated (not the allocator's), and still charged.
#[test]
fn pre_free_cutoff_is_the_defined_line() {
    let mut m = Model::new(Order::DecrementBeforeFree);
    let ids = m.map(1).unwrap();
    m.begin_unmap(&ids);
    m.shootdown(&ids);
    m.push(ids[0]);
    m.pop();
    m.zero();
    m.tail_step1();
    let snap = m.check_cutoff().unwrap();
    assert_eq!(snap, Snapshot::default());
    assert!(snap.complete());
    let mut line = [0u8; 128];
    let n = format_cutoff_line(&snap, &mut line);
    assert_eq!(
        &line[..n],
        b"secret-pages: cutoff mapped=0 retiring=0 queued=0 worker=0 zeroed=0 complete=yes"
    );
    assert_eq!(m.frames[0], Frame::ZeroedNoSlot);
    assert!(m.zeroed_bytes[0] && m.charged(0));
    // After the allocator's return: the same line, charge still held.
    m.tail_step2();
    assert_eq!(m.check_cutoff().unwrap(), Snapshot::default());
    assert!(m.charged(0));
    // After the uncharge: the same line, and the account at its baseline.
    m.tail_step3();
    assert_eq!(m.check_cutoff().unwrap(), Snapshot::default());
    assert!(!m.charged(0));
}

/// Relay 980's missed producer: paused after the shootdown, before the push.
#[test]
fn missed_producer_is_never_complete() {
    let mut m = Model::new(Order::DecrementBeforeFree);
    let ids = m.map(1).unwrap();
    m.begin_unmap(&ids);
    m.shootdown(&ids);
    let snap = m.check_cutoff().unwrap();
    assert_eq!(snap.retiring, 1);
    assert!(!snap.complete());
    let mut line = [0u8; 128];
    let n = format_cutoff_line(&snap, &mut line);
    assert_eq!(
        &line[..n],
        b"secret-pages: cutoff mapped=0 retiring=1 queued=0 worker=0 zeroed=0 complete=no"
    );
}

/// The worker held after the pop, before the zero: `worker=1`, never complete.
#[test]
fn held_worker_is_never_complete() {
    let mut m = Model::new(Order::DecrementBeforeFree);
    let ids = m.map(3).unwrap();
    m.begin_unmap(&ids);
    m.shootdown(&ids);
    for &i in &ids {
        m.push(i);
    }
    m.pop();
    let snap = m.check_cutoff().unwrap();
    assert_eq!((snap.worker, snap.queued, snap.complete()), (1, 2, false));
    assert!(!m.zeroed_bytes[ids[0]]);
}

/// A mixed population, frames at every stage at once: every cutoff matches.
#[test]
fn interleaved_population_matches_at_every_step() {
    let mut m = Model::new(Order::DecrementBeforeFree);
    let a = m.map(4).unwrap();
    let b = m.map(2).unwrap();
    m.begin_unmap(&a);
    m.check_cutoff().unwrap();
    m.shootdown(&a);
    for &i in &a[..2] {
        m.push(i);
        m.check_cutoff().unwrap();
    }
    m.pop();
    m.check_cutoff().unwrap();
    m.zero();
    m.check_cutoff().unwrap();
    m.tail_step1();
    let s = m.check_cutoff().unwrap();
    assert_eq!(
        s,
        Snapshot {
            mapped: 2,
            retiring: 2,
            queued: 1,
            worker: 0,
            zeroed: 0
        }
    );
    assert!(!s.complete());
    m.tail_step2();
    m.tail_step3();
    for &i in &a[2..] {
        m.push(i);
    }
    while m.pop().is_some() {
        m.zero();
        m.check_cutoff().unwrap();
        m.tail_step1();
        m.check_cutoff().unwrap();
        m.tail_step2();
        m.tail_step3();
    }
    let s = m.check_cutoff().unwrap();
    assert_eq!(
        s,
        Snapshot {
            mapped: b.len() as u32,
            ..Default::default()
        }
    );
    assert!(s.complete());
}

/// Retired frames are zeroed before the allocator gets them, in any interleaving
/// the model allows; the control order can't even pass its cutoffs.
#[test]
fn never_freed_before_zero() {
    let mut m = Model::new(Order::DecrementBeforeFree);
    let ids = m.map(16).unwrap();
    m.begin_unmap(&ids);
    m.shootdown(&ids);
    for &i in &ids {
        m.push(i);
    }
    while m.pop().is_some() {
        m.zero();
        m.tail_step1();
        m.tail_step2();
        m.tail_step3();
    }
    for (i, f) in m.frames.iter().enumerate() {
        assert_eq!(*f, Frame::Allocator { charged: false });
        assert!(m.zeroed_bytes[i]);
    }
}
