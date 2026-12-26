// SPDX-License-Identifier: MPL-2.0
//! The per-CPU reporter words and the slot state machine (OT-134 note
//! 22.3). Statics in `.bss`: mapped from boot, never unmapped.
//!
//! A slot is written only by its own CPU. Publishing never waits and never
//! spins on `WRITING`:
//! 1. `state: EMPTY -> WRITING` by compare-exchange;
//! 2. on success: the record's words, then `state = READY` with release
//!    ordering;
//! 3. on failure (a nested entry on the same CPU): the record is not
//!    touched; `nested` is written by compare-exchange from zero, and if
//!    that fails too, `nested_more` is bumped.
//!
//! A reader loads `state` with acquire ordering and reads the record only
//! when it is `READY`; the record is immutable from then on.

use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use crate::cpu::MAX_CPUS;
use crate::record::{Record, WORDS};

/// Slots: one per registered CPU, and the shared early set.
pub const SLOTS: usize = MAX_CPUS + 1;
/// The early set's index: a CPU with no entry in the registration table.
pub const EARLY: usize = MAX_CPUS;

pub const EMPTY: u8 = 0;
pub const WRITING: u8 = 1;
pub const READY: u8 = 2;

/// Slot indices are masked into a power of two so that no index needs a
/// bounds check; the arrays are that long.
const LEN: usize = 128;
const MASK: usize = LEN - 1;
const _: () = assert!(SLOTS <= LEN);

static DEPTH: [AtomicU32; LEN] = [const { AtomicU32::new(0) }; LEN];
static STATE: [AtomicU8; LEN] = [const { AtomicU8::new(EMPTY) }; LEN];
static NESTED: [AtomicU64; LEN] = [const { AtomicU64::new(0) }; LEN];
static NESTED_MORE: [AtomicU32; LEN] = [const { AtomicU32::new(0) }; LEN];
static RECORDS: [[AtomicU64; WORDS]; LEN] = [const { [const { AtomicU64::new(0) }; WORDS] }; LEN];

/// The durable copy's state for this slot's record: [`UNLOGGED`], reserved
/// by one reader ([`RESERVED`]), or accepted by the log ([`LOGGED_DONE`]).
/// A reader reserves by compare-exchange, so two never deliver the same
/// record; it commits only after the log accepted the whole line, and
/// gives the reservation back if the log refused it.
static LOGGED: [AtomicU8; LEN] = [const { AtomicU8::new(0) }; LEN];
const UNLOGGED: u8 = 0;
const RESERVED: u8 = 1;
const LOGGED_DONE: u8 = 2;
/// Records published (`READY` stores), and records the log has accepted.
static PUBLISHED: AtomicU32 = AtomicU32::new(0);
static TAKEN: AtomicU32 = AtomicU32::new(0);

/// The identity plus one of the unregistered CPU that holds the early set,
/// or zero.
static EARLY_OWNER: AtomicU32 = AtomicU32::new(0);
/// Fatal entries on CPUs that had no slot at all (a second unregistered
/// CPU): counted, not recorded.
static UNRECORDED: AtomicU32 = AtomicU32::new(0);

/// The slot of the CPU with identity `id`, whose registration-table index
/// is `found` ([`crate::cpu::lookup`]). An unregistered CPU takes the
/// shared early set, or, if another unregistered CPU holds it, has none
/// (counted).
#[inline(never)]
pub fn slot_for(found: usize, id: u32) -> Option<usize> {
    if found < MAX_CPUS {
        return Some(found);
    }
    let me = id.wrapping_add(1);
    match EARLY_OWNER.compare_exchange(0, me, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => Some(EARLY),
        Err(owner) if owner == me => Some(EARLY),
        Err(_) => {
            UNRECORDED.fetch_add(1, Ordering::AcqRel);
            None
        }
    }
}

/// Count this entry on `slot`; returns how many ran there before it.
#[inline(always)]
pub fn enter(slot: usize) -> u32 {
    DEPTH[slot & MASK].fetch_add(1, Ordering::AcqRel)
}

pub fn depth(slot: usize) -> u32 {
    DEPTH[slot & MASK].load(Ordering::Acquire)
}

pub fn state(slot: usize) -> u8 {
    STATE[slot & MASK].load(Ordering::Acquire)
}

pub fn nested(slot: usize) -> u64 {
    NESTED[slot & MASK].load(Ordering::Acquire)
}

pub fn nested_more(slot: usize) -> u32 {
    NESTED_MORE[slot & MASK].load(Ordering::Acquire)
}

pub fn unrecorded() -> u32 {
    UNRECORDED.load(Ordering::Acquire)
}

/// The identity of the CPU that holds the early set (valid when its state
/// is not `EMPTY`, or its depth is non-zero).
pub fn early_owner_id() -> u32 {
    EARLY_OWNER.load(Ordering::Acquire).wrapping_sub(1)
}

/// The nested word: kind, vector (0xff: none) and the low 40 bits of the
/// record's `link_rip` (or `rip`), with bit 63 set so it is never zero.
pub const fn nested_word(kind: u8, vector: Option<u8>, rip: u64) -> u64 {
    let vector = match vector {
        Some(v) => v as u64,
        None => 0xff,
    };
    1 << 63 | (rip & 0xff_ffff_ffff) << 16 | vector << 8 | kind as u64
}

/// A stage of [`publish`], for the test hook that raises a fault there
/// (22.7 group 4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Stage {
    /// Before step 1.
    BeforeReserve = 1,
    /// Between step 1 and the `READY` store, half the record copied.
    MidCopy = 2,
    /// After the `READY` store.
    AfterReady = 3,
}

/// Publish `record` into `slot` (the three steps above). `nested_rip` is
/// what a nested entry leaves of itself when the slot is already taken.
#[inline(never)]
pub fn publish(slot: usize, record: &Record, nested_rip: u64) {
    // 22.7 group 4a's control: nothing is stored.
    if cfg!(feature = "slot-store-off") {
        return;
    }
    crate::test_tail::at_stage(Stage::BeforeReserve);
    let state = &STATE[slot & MASK];
    #[cfg(not(feature = "slot-flag-only"))]
    let reserved = state
        .compare_exchange(EMPTY, WRITING, Ordering::AcqRel, Ordering::Acquire)
        .is_ok();
    // 22.7 group 4's control: the first version's protocol, a flag stored
    // last and nothing that keeps a nested entry out of the record.
    #[cfg(feature = "slot-flag-only")]
    let reserved = true;
    if reserved {
        let words = &RECORDS[slot & MASK];
        let mut i = 0;
        while i < WORDS {
            words[i].store(record.words[i], Ordering::Relaxed);
            if i == WORDS / 2 {
                crate::test_tail::at_stage(Stage::MidCopy);
            }
            i += 1;
        }
        state.store(READY, Ordering::Release);
        PUBLISHED.fetch_add(1, Ordering::AcqRel);
        crate::test_tail::at_stage(Stage::AfterReady);
        return;
    }
    let word = nested_word(record.kind(), record.vector(), nested_rip);
    if NESTED[slot & MASK]
        .compare_exchange(0, word, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        NESTED_MORE[slot & MASK].fetch_add(1, Ordering::AcqRel);
    }
}

/// Whether a published record has not been accepted by the log yet. One
/// load each of two counters: the fast path of the kernel's reader.
pub fn any_unlogged() -> bool {
    PUBLISHED.load(Ordering::Acquire) != TAKEN.load(Ordering::Acquire)
}

/// For the kernel's durable copy (an ordinary CPU, in ordinary context, on
/// its own stack; not part of the closed chain): the next `READY` slot
/// whose record the log has not accepted and no other reader holds,
/// **reserved** for this caller by compare-exchange. The record of a slot
/// that is not `READY` is never read; a slot still being written is left
/// for a later call.
///
/// The caller must then call exactly one of [`commit_logged`] (the log
/// accepted the whole line) or [`release_unlogged`] (it did not: a later
/// call reserves the slot again). Until then no other reader gets the slot,
/// so the record is never delivered twice.
///
/// Stated limit: a reader that never returns (its CPU halts between the
/// reservation and the commit) leaves the slot reserved for good, and that
/// record is not logged.
pub fn reserve_unlogged() -> Option<(usize, Record)> {
    let mut slot = 0;
    while slot < SLOTS {
        if STATE[slot & MASK].load(Ordering::Acquire) == READY
            && LOGGED[slot & MASK]
                .compare_exchange(UNLOGGED, RESERVED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            return Some((slot, read(slot)));
        }
        slot += 1;
    }
    None
}

/// The log accepted the reserved slot's whole line. Only the reserver.
pub fn commit_logged(slot: usize) {
    if LOGGED[slot & MASK]
        .compare_exchange(RESERVED, LOGGED_DONE, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        TAKEN.fetch_add(1, Ordering::AcqRel);
    }
}

/// The log refused the reserved slot's line: give the reservation back, so
/// a later drain tries again. Only the reserver.
pub fn release_unlogged(slot: usize) {
    let _ = LOGGED[slot & MASK].compare_exchange(
        RESERVED,
        UNLOGGED,
        Ordering::AcqRel,
        Ordering::Acquire,
    );
}

/// Whether the log has accepted `slot`'s record.
pub fn logged(slot: usize) -> bool {
    LOGGED[slot & MASK].load(Ordering::Acquire) == LOGGED_DONE
}

/// A `READY` slot's record. Only call after [`state`] read `READY`.
#[inline(never)]
pub fn read(slot: usize) -> Record {
    let words = &RECORDS[slot & MASK];
    let mut record = Record { words: [0; WORDS] };
    let mut i = 0;
    while i < WORDS {
        record.words[i] = words[i].load(Ordering::Relaxed);
        i += 1;
    }
    record
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Kind;

    // Each test uses slots of its own: the statics are shared.

    #[test]
    fn a_published_record_reads_back_whole() {
        let slot = 10;
        let record = Record::new(Kind::Exception)
            .with_vector(6)
            .with_frame(1, 2, 3, 4, 5)
            .with_extra([6, 7, 8, 9]);
        assert_eq!(state(slot), EMPTY);
        publish(slot, &record, 1);
        assert_eq!(state(slot), READY);
        assert_eq!(read(slot).words, record.words);
        assert_eq!(nested(slot), 0);
    }

    #[test]
    fn a_second_publication_leaves_the_record_and_writes_the_nested_word() {
        let slot = 11;
        let first = Record::new(Kind::Exception)
            .with_vector(6)
            .with_frame(0x10, 0, 0, 0, 0);
        let second = Record::new(Kind::Nmi)
            .with_vector(2)
            .with_frame(0x20, 0, 0, 0, 0);
        publish(slot, &first, 0x10);
        publish(slot, &second, 0x20);
        assert_eq!(
            read(slot).words,
            first.words,
            "the first record is immutable"
        );
        assert_eq!(nested(slot), nested_word(Kind::Nmi as u8, Some(2), 0x20));
        assert_eq!(nested_more(slot), 0);
        // A third only counts.
        publish(slot, &second, 0x30);
        assert_eq!(nested(slot), nested_word(Kind::Nmi as u8, Some(2), 0x20));
        assert_eq!(nested_more(slot), 1);
    }

    #[test]
    fn the_nested_word_is_never_zero_and_keeps_its_fields() {
        let word = nested_word(0, None, 0);
        assert_ne!(word, 0);
        assert_eq!(word & 0xff, 0);
        assert_eq!((word >> 8) & 0xff, 0xff);
        let word = nested_word(3, Some(13), 0xffff_ffff_8012_3456);
        assert_eq!(word & 0xff, 3);
        assert_eq!((word >> 8) & 0xff, 13);
        assert_eq!((word >> 16) & 0xff_ffff_ffff, 0xff_8012_3456);
    }

    #[test]
    fn a_registered_cpu_gets_its_own_slot() {
        assert_eq!(slot_for(7, 99), Some(7));
    }

    #[test]
    fn the_early_set_goes_to_one_unregistered_cpu() {
        // The only test that touches the early owner.
        assert_eq!(slot_for(MAX_CPUS, 40), Some(EARLY));
        assert_eq!(
            slot_for(MAX_CPUS, 40),
            Some(EARLY),
            "the same CPU, re-entered"
        );
        assert_eq!(early_owner_id(), 40);
        let before = unrecorded();
        assert_eq!(slot_for(MAX_CPUS, 41), None, "another unregistered CPU");
        assert_eq!(unrecorded(), before + 1);
    }

    #[test]
    fn a_ready_record_is_reserved_by_one_reader_and_logged_only_on_commit() {
        // Slots 20 (READY) and 21 (left WRITING, as an interrupted copy).
        // (Other tests publish other slots; this one only looks at its own.)
        let record = Record::new(Kind::Nmi).with_vector(2);
        publish(20, &record, 0);
        STATE[21].store(WRITING, Ordering::Release);
        let reserve_20 = || {
            let mut held = [false; SLOTS];
            let mut found = None;
            while let Some((slot, got)) = reserve_unlogged() {
                assert_eq!(state(slot), READY, "only a READY slot is read");
                assert_ne!(slot, 21, "a slot being written is never read");
                if slot == 20 {
                    assert_eq!(got.words, record.words);
                    found = Some(slot);
                    break;
                }
                held[slot] = true;
            }
            // Give back what belongs to other tests.
            for (slot, held) in held.iter().enumerate() {
                if *held {
                    release_unlogged(slot);
                }
            }
            found
        };
        // Reserved: no second reader gets it, and it is not logged yet.
        assert_eq!(reserve_20(), Some(20));
        assert_eq!(
            reserve_20(),
            None,
            "a reserved slot is not handed out again"
        );
        assert!(!logged(20), "a reservation is not a logged record");
        assert!(any_unlogged());
        // The log refused the line: the slot comes back for a later drain.
        release_unlogged(20);
        assert!(!logged(20));
        assert_eq!(reserve_20(), Some(20), "a released slot is retried");
        // The log accepted it: logged, once, for good.
        commit_logged(20);
        assert!(logged(20));
        assert_eq!(
            reserve_20(),
            None,
            "a logged slot is never handed out again"
        );
        release_unlogged(20);
        commit_logged(20);
        assert!(logged(20), "a late release or commit changes nothing");
        assert!(!logged(21));
    }

    #[test]
    fn depth_counts_entries() {
        let slot = 12;
        assert_eq!(enter(slot), 0);
        assert_eq!(enter(slot), 1);
        assert_eq!(depth(slot), 2);
    }
}
